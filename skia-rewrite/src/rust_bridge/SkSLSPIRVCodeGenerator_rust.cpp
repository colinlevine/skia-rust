/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++/Rust FFI bridge for `SkSL::ToSPIRV` (backed by `skia-rs-sksl-spirv`).

#include "src/sksl/codegen/SkSLSPIRVCodeGenerator.h"

#include "src/core/SkTraceEvent.h"
#include "src/rust_bridge/SkSLBridgeCommon.h"
#include "src/rust_bridge/gen/skia_rs_sksl_spirv.h"
#include "src/sksl/SkSLContext.h"
#include "src/sksl/SkSLProgramSettings.h"
#include "src/sksl/SkSLUtil.h"
#include "src/sksl/analysis/SkSLSpecialization.h"
#include "src/sksl/ir/SkSLProgram.h"
#include "src/sksl/ir/SkSLType.h"
#include "src/sksl/ir/SkSLVariable.h"

#include <vector>

namespace {

struct SpirvCallbackCtx {
    std::vector<uint32_t>* out;
    SkSL::ErrorReporter* errors;
};

void spirv_on_words(void* ctx, const uint32_t* ptr, size_t word_count) {
    if (word_count > 0 && ptr != nullptr) {
        static_cast<SpirvCallbackCtx*>(ctx)->out->assign(ptr, ptr + word_count);
    }
}

void spirv_on_error(void* ctx,
                    int32_t start_offset,
                    int32_t end_offset,
                    const uint8_t* msg_ptr,
                    size_t msg_len) {
    SkSL::Position pos =
            start_offset < 0 ? SkSL::Position() : SkSL::Position::Range(start_offset, end_offset);
    static_cast<SpirvCallbackCtx*>(ctx)->errors->error(pos, skia_rs_sksl::sv_from_raw(msg_ptr, msg_len));
}

}  // namespace

namespace SkSL {

bool ToSPIRV(Program& program,
             const ShaderCaps* caps,
             OutputStream& out,
             ValidateSPIRVProc validateSPIRV) {
    std::vector<uint32_t> buffer;
    if (!ToSPIRV(program, caps, &buffer, validateSPIRV)) {
        return false;
    }
    out.write(buffer.data(), buffer.size() * sizeof(uint32_t));
    return true;
}

bool ToSPIRV(Program& program,
             const ShaderCaps* caps,
             std::vector<uint32_t>* out,
             ValidateSPIRVProc validateSPIRV) {
    TRACE_EVENT0("skia.shaders", "SkSL::ToSPIRV");
    SkASSERT(caps != nullptr);

    out->clear();
    program.fContext->fErrors->setSource(*program.fSource);
    SkASSERT(!program.fContext->fErrors->errorCount());

    Analysis::SpecializationInfo specInfo;
    Analysis::FindFunctionsToSpecialize(program, &specInfo, [](const Variable& param) {
        return param.type().isSampler() || param.type().isUnsizedArray();
    });

    skia_rs_sksl::ScopedCodegenProgram rustProg(
            program, caps, &specInfo, skia_rs_sksl::kLowerSpirv);

    FfiSpirvCaps ffiCaps{
        caps->fForceStd430ArrayLayout,
        caps->fSubgroupSupport,
        caps->fCannotUseRelaxedPrecisionOnImageSample,
        caps->fDualSourceBlendingSupport,
        caps->fRewriteMatrixVectorMultiply,
        caps->fMustDeclareFragmentFrontFacing,
        caps->fSubgroupMaximalReconvergence,
    };

    const ProgramSettings& s = program.fConfig->fSettings;
    FfiSpirvSettings ffiSettings{
        s.fRTFlipOffset,
        s.fRTFlipBinding,
        s.fRTFlipSet,
        s.fDefaultUniformSet,
        s.fDefaultUniformBinding,
        static_cast<int8_t>(program.fConfig->fKind),
        program.fInterface.fRTFlipUniform,
        s.fForceHighPrecision,
        s.fSharpenTextures,
        s.fForceNoRTFlip,
        s.fUseVulkanPushConstantsForGaneshRTAdjust,
    };

    SpirvCallbackCtx cbCtx{out, program.fContext->fErrors};
    skia_rs_sksl_spirv_generate(
            rustProg.ptr, &ffiCaps, &ffiSettings, &cbCtx, spirv_on_words, spirv_on_error);

    bool result = program.fContext->fErrors->errorCount() == 0;
    if (validateSPIRV && result && s.fValidateSPIRV) {
        result = validateSPIRV(*program.fContext->fErrors, *out);
    }

    program.fContext->fErrors->setSource(std::string_view());
    return result;
}

}  // namespace SkSL
