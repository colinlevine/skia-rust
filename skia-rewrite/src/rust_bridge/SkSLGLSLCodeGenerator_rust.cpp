/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++/Rust FFI bridge for `SkSL::ToGLSL` (backed by `skia-rs-sksl-glsl`).

#include "src/sksl/codegen/SkSLGLSLCodeGenerator.h"

#include "src/core/SkTraceEvent.h"
#include "src/rust_bridge/SkSLBridgeCommon.h"
#include "src/rust_bridge/gen/skia_rs_sksl_glsl.h"
#include "src/sksl/SkSLContext.h"
#include "src/sksl/SkSLProgramSettings.h"
#include "src/sksl/SkSLStringStream.h"
#include "src/sksl/SkSLUtil.h"
#include "src/sksl/codegen/SkSLCodeGenTypes.h"
#include "src/sksl/codegen/SkSLNativeShader.h"
#include "src/sksl/ir/SkSLProgram.h"

namespace SkSL {

bool ToGLSL(Program& program, const ShaderCaps* caps, OutputStream& out, PrettyPrint pp) {
    TRACE_EVENT0("skia.shaders", "SkSL::ToGLSL");
    SkASSERT(caps != nullptr);

    program.fContext->fErrors->setSource(*program.fSource);
    skia_rs_sksl::ScopedCodegenProgram rustProg(program, caps, nullptr, skia_rs_sksl::kLowerGlsl);

    FfiShaderCaps ffiCaps{};
    skia_rs_sksl::pack_cstr(
            caps->fVersionDeclString, ffiCaps.version_decl_ptr, ffiCaps.version_decl_len);
    skia_rs_sksl::pack_cstr(caps->fShaderDerivativeExtensionString,
                            ffiCaps.shader_derivative_ext_ptr,
                            ffiCaps.shader_derivative_ext_len);
    skia_rs_sksl::pack_cstr(caps->fExternalTextureExtensionString,
                            ffiCaps.external_texture_ext_ptr,
                            ffiCaps.external_texture_ext_len);
    skia_rs_sksl::pack_cstr(caps->fSecondExternalTextureExtensionString,
                            ffiCaps.second_external_texture_ext_ptr,
                            ffiCaps.second_external_texture_ext_len);
    skia_rs_sksl::pack_cstr(
            caps->fFBFetchColorName, ffiCaps.fb_fetch_color_name_ptr, ffiCaps.fb_fetch_color_name_len);
    ffiCaps.glsl_generation = static_cast<int32_t>(caps->fGLSLGeneration);
    ffiCaps.uses_precision_modifiers = caps->fUsesPrecisionModifiers;
    ffiCaps.dual_source_blending_support = caps->fDualSourceBlendingSupport;
    ffiCaps.shader_derivative_support = caps->fShaderDerivativeSupport;
    ffiCaps.external_texture_support = caps->fExternalTextureSupport;
    ffiCaps.builtin_fma_support = caps->fBuiltinFMASupport;
    ffiCaps.builtin_determinant_support = caps->fBuiltinDeterminantSupport;
    ffiCaps.can_use_void_in_sequence_expressions = caps->fCanUseVoidInSequenceExpressions;
    ffiCaps.can_use_min_and_abs_together = caps->fCanUseMinAndAbsTogether;
    ffiCaps.can_use_fract_for_negative_values = caps->fCanUseFractForNegativeValues;
    ffiCaps.must_force_negated_atan_param_to_float = caps->fMustForceNegatedAtanParamToFloat;
    ffiCaps.must_force_negated_ldexp_param_to_multiply =
            caps->fMustForceNegatedLdexpParamToMultiply;
    ffiCaps.can_use_frag_coord = caps->fCanUseFragCoord;
    ffiCaps.rewrite_switch_statements = caps->fRewriteSwitchStatements;
    ffiCaps.no_default_precision_for_external_samplers =
            caps->fNoDefaultPrecisionForExternalSamplers;
    ffiCaps.rewrite_matrix_comparisons = caps->fRewriteMatrixComparisons;
    ffiCaps.remove_const_from_function_parameters = caps->fRemoveConstFromFunctionParameters;
    ffiCaps.float_is_32_bits = caps->fFloatIs32Bits;
    ffiCaps.integer_support = caps->fIntegerSupport;
    ffiCaps.atan2_implemented_as_atan_y_over_x = caps->fAtan2ImplementedAsAtanYOverX;
    ffiCaps.must_do_op_between_floor_and_abs = caps->fMustDoOpBetweenFloorAndAbs;
    ffiCaps.must_guard_division_even_after_explicit_zero_check =
            caps->fMustGuardDivisionEvenAfterExplicitZeroCheck;
    ffiCaps.rewrite_matrix_vector_multiply = caps->fRewriteMatrixVectorMultiply;
    ffiCaps.perlin_noise_rounding_fix = caps->fPerlinNoiseRoundingFix;

    const ProgramSettings& s = program.fConfig->fSettings;
    FfiGlslSettings ffiSettings{
        static_cast<int8_t>(program.fConfig->fKind),
        s.fFragColorIsInOut,
        s.fForceHighPrecision,
        s.fSharpenTextures,
        s.fForceNoRTFlip,
        s.fOptimize,
        program.fInterface.fRTFlipUniform,
        static_cast<uint8_t>(pp),
    };

    skia_rs_sksl::StreamErrorCtx cbCtx{&out, program.fContext->fErrors};
    skia_rs_sksl_glsl_generate(rustProg.ptr,
                               &ffiCaps,
                               &ffiSettings,
                               &cbCtx,
                               skia_rs_sksl::on_stream_output,
                               skia_rs_sksl::on_report_error);

    bool result = program.fContext->fErrors->errorCount() == 0;
    program.fContext->fErrors->setSource(std::string_view());
    return result;
}

bool ToGLSL(Program& program, const ShaderCaps* caps, OutputStream& out) {
#if defined(SK_DEBUG)
    constexpr PrettyPrint defaultPrintOpts = PrettyPrint::kYes;
#else
    constexpr PrettyPrint defaultPrintOpts = PrettyPrint::kNo;
#endif
    return ToGLSL(program, caps, out, defaultPrintOpts);
}

bool ToGLSL(Program& program, const ShaderCaps* caps, NativeShader* out) {
    StringStream buffer;
    if (!ToGLSL(program, caps, buffer)) {
        return false;
    }
    out->fText = buffer.str();
    return true;
}

}  // namespace SkSL
