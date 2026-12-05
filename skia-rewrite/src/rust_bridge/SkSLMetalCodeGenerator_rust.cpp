/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++/Rust FFI bridge for `SkSL::ToMetal` (backed by `skia-rs-sksl-metal`).

#include "src/sksl/codegen/SkSLMetalCodeGenerator.h"

#include "src/core/SkTraceEvent.h"
#include "src/rust_bridge/SkSLBridgeCommon.h"
#include "src/rust_bridge/gen/skia_rs_sksl_metal.h"
#include "src/sksl/SkSLContext.h"
#include "src/sksl/SkSLProgramSettings.h"
#include "src/sksl/SkSLStringStream.h"
#include "src/sksl/SkSLUtil.h"
#include "src/sksl/codegen/SkSLCodeGenTypes.h"
#include "src/sksl/codegen/SkSLNativeShader.h"
#include "src/sksl/ir/SkSLProgram.h"

namespace SkSL {

bool ToMetal(Program& program, const ShaderCaps* caps, OutputStream& out, PrettyPrint pp) {
    TRACE_EVENT0("skia.shaders", "SkSL::ToMetal");
    SkASSERT(caps != nullptr);
    SkASSERT(!program.fConfig->fSettings.fFragColorIsInOut);

    program.fContext->fErrors->setSource(*program.fSource);
    skia_rs_sksl::ScopedCodegenProgram rustProg(program, caps, nullptr, skia_rs_sksl::kLowerMetal);

    FfiMetalShaderCaps ffiCaps{};
    skia_rs_sksl::pack_cstr(
            caps->fFBFetchColorName, ffiCaps.fb_fetch_color_name_ptr, ffiCaps.fb_fetch_color_name_len);
    ffiCaps.subgroup_support = caps->fSubgroupSupport;
    ffiCaps.vector_clamp_min_max_support = caps->fVectorClampMinMaxSupport;
    ffiCaps.dual_source_blending_support = caps->fDualSourceBlendingSupport;
    ffiCaps.must_do_op_between_floor_and_abs = caps->fMustDoOpBetweenFloorAndAbs;
    ffiCaps.must_guard_division_even_after_explicit_zero_check =
            caps->fMustGuardDivisionEvenAfterExplicitZeroCheck;
    ffiCaps.atan2_implemented_as_atan_y_over_x = caps->fAtan2ImplementedAsAtanYOverX;
    ffiCaps.float_is_32_bits = caps->fFloatIs32Bits;
    ffiCaps.integer_support = caps->fIntegerSupport;
    ffiCaps.builtin_determinant_support = caps->fBuiltinDeterminantSupport;
    ffiCaps.rewrite_matrix_vector_multiply = caps->fRewriteMatrixVectorMultiply;
    ffiCaps.perlin_noise_rounding_fix = caps->fPerlinNoiseRoundingFix;

    const ProgramSettings& s = program.fConfig->fSettings;
    FfiMetalSettings ffiSettings{
        s.fDefaultUniformBinding,
        s.fDefaultUniformSet,
        static_cast<int8_t>(program.fConfig->fKind),
        s.fSharpenTextures,
        s.fOptimize,
        s.fFragColorIsInOut,
        program.fInterface.fRTFlipUniform,
        program.fInterface.fUseLastFragColor,
        program.fInterface.fOutputSecondaryColor,
        static_cast<uint8_t>(pp),
    };

    skia_rs_sksl::StreamErrorCtx cbCtx{&out, program.fContext->fErrors};
    skia_rs_sksl_metal_generate(rustProg.ptr,
                                &ffiCaps,
                                &ffiSettings,
                                &cbCtx,
                                skia_rs_sksl::on_stream_output,
                                skia_rs_sksl::on_report_error);

    bool result = program.fContext->fErrors->errorCount() == 0;
    program.fContext->fErrors->setSource(std::string_view());
    return result;
}

bool ToMetal(Program& program, const ShaderCaps* caps, OutputStream& out) {
#if defined(SK_DEBUG)
    constexpr PrettyPrint defaultPrintOpts = PrettyPrint::kYes;
#else
    constexpr PrettyPrint defaultPrintOpts = PrettyPrint::kNo;
#endif
    return ToMetal(program, caps, out, defaultPrintOpts);
}

bool ToMetal(Program& program, const ShaderCaps* caps, NativeShader* out) {
    StringStream buffer;
    if (!ToMetal(program, caps, buffer)) {
        return false;
    }
    out->fText = buffer.str();
    return true;
}

}  // namespace SkSL
