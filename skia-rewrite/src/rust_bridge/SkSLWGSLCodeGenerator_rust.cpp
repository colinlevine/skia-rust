/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++/Rust FFI bridge for `SkSL::ToWGSL` (backed by `skia-rs-sksl-wgsl`).

#include "src/sksl/codegen/SkSLWGSLCodeGenerator.h"

#include "src/core/SkTraceEvent.h"
#include "src/rust_bridge/SkSLBridgeCommon.h"
#include "src/rust_bridge/gen/skia_rs_sksl_wgsl.h"
#include "src/sksl/SkSLContext.h"
#include "src/sksl/SkSLProgramSettings.h"
#include "src/sksl/SkSLStringStream.h"
#include "src/sksl/SkSLUtil.h"
#include "src/sksl/codegen/SkSLCodeGenTypes.h"
#include "src/sksl/codegen/SkSLNativeShader.h"
#include "src/sksl/ir/SkSLProgram.h"

namespace {

bool generate_wgsl_into(SkSL::Program& program,
                        const SkSL::ShaderCaps* caps,
                        SkSL::OutputStream& out,
                        SkSL::PrettyPrint pp,
                        SkSL::IncludeSyntheticCode isc) {
    skia_rs_sksl::ScopedCodegenProgram rustProg(program, caps, nullptr, skia_rs_sksl::kLowerWgsl);

    FfiWgslShaderCaps ffiCaps{
        caps->fSubgroupSupport,
        caps->fSubgroupMaximalReconvergence,
        caps->fMustDoOpBetweenFloorAndAbs,
        caps->fMustGuardDivisionEvenAfterExplicitZeroCheck,
        caps->fAtan2ImplementedAsAtanYOverX,
        caps->fFloatIs32Bits,
        caps->fIntegerSupport,
        caps->fBuiltinDeterminantSupport,
        caps->fRewriteMatrixVectorMultiply,
        caps->fPerlinNoiseRoundingFix,
    };

    const SkSL::ProgramSettings& s = program.fConfig->fSettings;
#if defined(SK_DEBUG)
    constexpr bool kEmitDebugComments = true;
#else
    constexpr bool kEmitDebugComments = false;
#endif
    FfiWgslSettings ffiSettings{
        s.fDefaultUniformBinding,
        s.fDefaultUniformSet,
        static_cast<int8_t>(program.fConfig->fKind),
        s.fForceHighPrecision,
        s.fSharpenTextures,
        s.fOptimize,
        program.fInterface.fUseLastFragColor,
        program.fInterface.fOutputSecondaryColor,
        program.fInterface.fUseSubgroups,
        static_cast<uint8_t>(pp),
        static_cast<uint8_t>(isc),
        kEmitDebugComments,
    };

    skia_rs_sksl::StreamErrorCtx cbCtx{&out, program.fContext->fErrors};
    skia_rs_sksl_wgsl_generate(rustProg.ptr,
                               &ffiCaps,
                               &ffiSettings,
                               &cbCtx,
                               skia_rs_sksl::on_stream_output,
                               skia_rs_sksl::on_report_error);

    return program.fContext->fErrors->errorCount() == 0;
}

}  // namespace

namespace SkSL {

bool ToWGSL(Program& program,
            const ShaderCaps* caps,
            OutputStream& out,
            PrettyPrint pp,
            IncludeSyntheticCode isc,
            ValidateWGSLProc validateWGSL) {
    TRACE_EVENT0("skia.shaders", "SkSL::ToWGSL");
    SkASSERT(caps != nullptr);

    program.fContext->fErrors->setSource(*program.fSource);
    bool result;
    if (validateWGSL) {
        StringStream wgsl;
        result = generate_wgsl_into(program, caps, wgsl, pp, isc);
        if (result) {
            std::string_view wgslBytes = wgsl.str();
            std::string warnings;
            result = validateWGSL(*program.fContext->fErrors, *caps, wgslBytes, &warnings);
            if (!warnings.empty()) {
                out.writeText("/* Tint reported warnings. */\n\n");
            }
            out.write(wgslBytes.data(), wgslBytes.size());
        }
    } else {
        result = generate_wgsl_into(program, caps, out, pp, isc);
    }
    program.fContext->fErrors->setSource(std::string_view());
    return result;
}

bool ToWGSL(Program& program, const ShaderCaps* caps, OutputStream& out) {
#if defined(SK_DEBUG)
    constexpr PrettyPrint defaultPrintOpts = PrettyPrint::kYes;
#else
    constexpr PrettyPrint defaultPrintOpts = PrettyPrint::kNo;
#endif
    return ToWGSL(program, caps, out, defaultPrintOpts, IncludeSyntheticCode::kNo, nullptr);
}

bool ToWGSL(Program& program, const ShaderCaps* caps, NativeShader* out) {
    StringStream buffer;
    if (!ToWGSL(program, caps, buffer)) {
        return false;
    }
    out->fText = buffer.str();
    return true;
}

}  // namespace SkSL
