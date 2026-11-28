/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Rust bridge replacing 4 SkSL IR function files (Phase 3 Module P3.3):
//   SkSLChildCall.cpp, SkSLFunctionCall.cpp, SkSLFunctionDeclaration.cpp,
//   SkSLFunctionDefinition.cpp

#include "include/core/SkSpan.h"
#include "include/core/SkTypes.h"
#include "include/private/SkEnumBitMask.h"
#include "include/private/SkTArray.h"
#include "include/private/SkTo.h"
#include "src/sksl/SkSLAnalysis.h"
#include "src/sksl/SkSLBuiltinTypes.h"
#include "src/sksl/SkSLCompiler.h"
#include "src/sksl/SkSLConstantFolder.h"
#include "src/sksl/SkSLContext.h"
#include "src/sksl/SkSLDefines.h"
#include "src/sksl/SkSLErrorReporter.h"
#include "src/sksl/SkSLIntrinsicList.h"
#include "src/sksl/SkSLOperator.h"
#include "src/sksl/SkSLPosition.h"
#include "src/sksl/SkSLProgramKind.h"
#include "src/sksl/SkSLProgramSettings.h"
#include "src/sksl/ir/SkSLBinaryExpression.h"
#include "src/sksl/ir/SkSLBlock.h"
#include "src/sksl/ir/SkSLChildCall.h"
#include "src/sksl/ir/SkSLConstructor.h"
#include "src/sksl/ir/SkSLConstructorCompound.h"
#include "src/sksl/ir/SkSLExpression.h"
#include "src/sksl/ir/SkSLExpressionStatement.h"
#include "src/sksl/ir/SkSLFieldAccess.h"
#include "src/sksl/ir/SkSLFieldSymbol.h"
#include "src/sksl/ir/SkSLFunctionCall.h"
#include "src/sksl/ir/SkSLFunctionDeclaration.h"
#include "src/sksl/ir/SkSLFunctionDefinition.h"
#include "src/sksl/ir/SkSLFunctionReference.h"
#include "src/sksl/ir/SkSLIRHelpers.h"
#include "src/sksl/ir/SkSLIndexExpression.h"
#include "src/sksl/ir/SkSLLayout.h"
#include "src/sksl/ir/SkSLLiteral.h"
#include "src/sksl/ir/SkSLMethodReference.h"
#include "src/sksl/ir/SkSLModifierFlags.h"
#include "src/sksl/ir/SkSLModifiers.h"
#include "src/sksl/ir/SkSLNop.h"
#include "src/sksl/ir/SkSLReturnStatement.h"
#include "src/sksl/ir/SkSLSwizzle.h"
#include "src/sksl/ir/SkSLSymbol.h"
#include "src/sksl/ir/SkSLSymbolTable.h"
#include "src/sksl/ir/SkSLType.h"
#include "src/sksl/ir/SkSLTypeReference.h"
#include "src/sksl/ir/SkSLVarDeclarations.h"
#include "src/sksl/ir/SkSLVariable.h"
#include "src/sksl/ir/SkSLVariableReference.h"
#include "src/sksl/transform/SkSLProgramWriter.h"

#include <cstddef>
#include <cstdint>
#include <memory>
#include <optional>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

using namespace skia_private;

namespace {

struct SkiaRsSkSLExprString {
    uint8_t* ptr;
    size_t len;
    size_t cap;
};

struct SkiaRsSkSLExprStrView {
    const uint8_t* ptr;
    size_t len;
};

struct SkiaRsMainParamDesc {
    bool is_vector;
    bool high_precision;
    int32_t columns;
    bool component_is_float;
    bool is_struct_attributes;
    bool is_struct_varyings;
    int32_t modifier_flags;
};

struct SkiaRsMainReturnDesc {
    bool is_void;
    bool is_vector;
    bool high_precision;
    int32_t columns;
    bool component_is_float;
    bool is_struct_varyings;
};

struct SkiaRsMainParamFlags {
    bool has_coords;
    bool has_input_color;
    bool has_dest_color;
};

struct SkiaRsIntrinsicArgValue {
    double values[16];
    uint8_t slot_count;
    uint8_t columns;
    uint8_t rows;
    bool is_scalar;
    bool is_vector;
    int8_t component_kind;
};

struct SkiaRsIntrinsicReturnInfo {
    uint8_t slot_count;
    uint8_t columns;
    uint8_t rows;
    int8_t component_kind;
    double min_value;
    double max_value;
};

struct SkiaRsIntrinsicEvalOutput {
    bool ok;
    bool is_scalar_literal;
    uint8_t count;
    double values[16];
};

struct SkiaRsFinalizerState;

// ============================================================================
// Mandatory compile-time static_asserts verifying FFI ABI & enum discriminants
// ============================================================================

static_assert(sizeof(SkSL::CoercionCost) == 12);
static_assert(offsetof(SkSL::CoercionCost, fNormalCost) == 0);
static_assert(offsetof(SkSL::CoercionCost, fNarrowingCost) == 4);
static_assert(offsetof(SkSL::CoercionCost, fImpossible) == 8);

static_assert(sizeof(SkiaRsMainParamDesc) == 16);
static_assert(offsetof(SkiaRsMainParamDesc, is_vector) == 0);
static_assert(offsetof(SkiaRsMainParamDesc, high_precision) == 1);
static_assert(offsetof(SkiaRsMainParamDesc, columns) == 4);
static_assert(offsetof(SkiaRsMainParamDesc, component_is_float) == 8);
static_assert(offsetof(SkiaRsMainParamDesc, is_struct_attributes) == 9);
static_assert(offsetof(SkiaRsMainParamDesc, is_struct_varyings) == 10);
static_assert(offsetof(SkiaRsMainParamDesc, modifier_flags) == 12);

static_assert(sizeof(SkiaRsMainReturnDesc) == 12);
static_assert(offsetof(SkiaRsMainReturnDesc, is_void) == 0);
static_assert(offsetof(SkiaRsMainReturnDesc, is_vector) == 1);
static_assert(offsetof(SkiaRsMainReturnDesc, high_precision) == 2);
static_assert(offsetof(SkiaRsMainReturnDesc, columns) == 4);
static_assert(offsetof(SkiaRsMainReturnDesc, component_is_float) == 8);
static_assert(offsetof(SkiaRsMainReturnDesc, is_struct_varyings) == 9);

static_assert(sizeof(SkiaRsMainParamFlags) == 3);
static_assert(offsetof(SkiaRsMainParamFlags, has_coords) == 0);
static_assert(offsetof(SkiaRsMainParamFlags, has_input_color) == 1);
static_assert(offsetof(SkiaRsMainParamFlags, has_dest_color) == 2);

static_assert(sizeof(SkiaRsIntrinsicArgValue) == 136);
static_assert(offsetof(SkiaRsIntrinsicArgValue, values) == 0);
static_assert(offsetof(SkiaRsIntrinsicArgValue, slot_count) == 128);
static_assert(offsetof(SkiaRsIntrinsicArgValue, columns) == 129);
static_assert(offsetof(SkiaRsIntrinsicArgValue, rows) == 130);
static_assert(offsetof(SkiaRsIntrinsicArgValue, is_scalar) == 131);
static_assert(offsetof(SkiaRsIntrinsicArgValue, is_vector) == 132);
static_assert(offsetof(SkiaRsIntrinsicArgValue, component_kind) == 133);

static_assert(sizeof(SkiaRsIntrinsicReturnInfo) == 24);
static_assert(offsetof(SkiaRsIntrinsicReturnInfo, slot_count) == 0);
static_assert(offsetof(SkiaRsIntrinsicReturnInfo, columns) == 1);
static_assert(offsetof(SkiaRsIntrinsicReturnInfo, rows) == 2);
static_assert(offsetof(SkiaRsIntrinsicReturnInfo, component_kind) == 3);
static_assert(offsetof(SkiaRsIntrinsicReturnInfo, min_value) == 8);
static_assert(offsetof(SkiaRsIntrinsicReturnInfo, max_value) == 16);

static_assert(sizeof(SkiaRsIntrinsicEvalOutput) == 136);
static_assert(offsetof(SkiaRsIntrinsicEvalOutput, ok) == 0);
static_assert(offsetof(SkiaRsIntrinsicEvalOutput, is_scalar_literal) == 1);
static_assert(offsetof(SkiaRsIntrinsicEvalOutput, count) == 2);
static_assert(offsetof(SkiaRsIntrinsicEvalOutput, values) == 8);

static_assert(static_cast<int8_t>(SkSL::Type::TypeKind::kArray) == 0);
static_assert(static_cast<int8_t>(SkSL::Type::TypeKind::kColorFilter) == 13);
static_assert(static_cast<int8_t>(SkSL::Type::TypeKind::kShader) == 14);
static_assert(static_cast<int8_t>(SkSL::Type::TypeKind::kBlender) == 15);

static_assert(static_cast<int8_t>(SkSL::ProgramKind::kFragment) == 0);
static_assert(static_cast<int8_t>(SkSL::ProgramKind::kVertex) == 1);
static_assert(static_cast<int8_t>(SkSL::ProgramKind::kCompute) == 2);
static_assert(static_cast<int8_t>(SkSL::ProgramKind::kGraphiteFragment) == 3);
static_assert(static_cast<int8_t>(SkSL::ProgramKind::kGraphiteVertex) == 4);
static_assert(static_cast<int8_t>(SkSL::ProgramKind::kRuntimeColorFilter) == 5);
static_assert(static_cast<int8_t>(SkSL::ProgramKind::kRuntimeShader) == 6);
static_assert(static_cast<int8_t>(SkSL::ProgramKind::kRuntimeBlender) == 7);
static_assert(static_cast<int8_t>(SkSL::ProgramKind::kPrivateRuntimeColorFilter) == 8);
static_assert(static_cast<int8_t>(SkSL::ProgramKind::kPrivateRuntimeShader) == 9);
static_assert(static_cast<int8_t>(SkSL::ProgramKind::kPrivateRuntimeBlender) == 10);
static_assert(static_cast<int8_t>(SkSL::ProgramKind::kMeshVertex) == 11);
static_assert(static_cast<int8_t>(SkSL::ProgramKind::kMeshFragment) == 12);

static_assert(static_cast<int8_t>(SkSL::Variable::Storage::kGlobal) == 0);
static_assert(static_cast<int8_t>(SkSL::Variable::Storage::kInterfaceBlock) == 1);
static_assert(static_cast<int8_t>(SkSL::Variable::Storage::kLocal) == 2);
static_assert(static_cast<int8_t>(SkSL::Variable::Storage::kParameter) == 3);

static_assert(static_cast<int>(SkSL::ModifierFlag::kNone) == 0);
static_assert(static_cast<int>(SkSL::ModifierFlag::kConst) == (1 << 2));
static_assert(static_cast<int>(SkSL::ModifierFlag::kIn) == (1 << 4));
static_assert(static_cast<int>(SkSL::ModifierFlag::kOut) == (1 << 5));
static_assert(static_cast<int>(SkSL::ModifierFlag::kReadOnly) == (1 << 9));
static_assert(static_cast<int>(SkSL::ModifierFlag::kWriteOnly) == (1 << 10));
static_assert(static_cast<int>(SkSL::ModifierFlag::kWorkgroup) == (1 << 13));
static_assert(static_cast<int>(SkSL::ModifierFlag::kExport) == (1 << 14));
static_assert(static_cast<int>(SkSL::ModifierFlag::kES3) == (1 << 15));
static_assert(static_cast<int>(SkSL::ModifierFlag::kPure) == (1 << 16));
static_assert(static_cast<int>(SkSL::ModifierFlag::kInline) == (1 << 17));
static_assert(static_cast<int>(SkSL::ModifierFlag::kNoInline) == (1 << 18));

static_assert(static_cast<int>(SkSL::LayoutFlag::kNone) == 0);
static_assert(static_cast<int>(SkSL::LayoutFlag::kRGBA8) == (1 << 17));
static_assert(static_cast<int>(SkSL::LayoutFlag::kRGBA32F) == (1 << 18));
static_assert(static_cast<int>(SkSL::LayoutFlag::kR32F) == (1 << 19));
static_assert(static_cast<int>(SkSL::LayoutFlag::kAllPixelFormats) ==
              ((1 << 17) | (1 << 18) | (1 << 19)));

static_assert(SkSL::kVariableSlotLimit == 100000);

// Verify IntrinsicKind discriminants (key landmarks + all evaluated intrinsics)
static_assert(static_cast<int8_t>(SkSL::kNotIntrinsic) == -1);
static_assert(static_cast<int8_t>(SkSL::k_abs_IntrinsicKind) == 0);
static_assert(static_cast<int8_t>(SkSL::k_acosh_IntrinsicKind) == 1);
static_assert(static_cast<int8_t>(SkSL::k_acos_IntrinsicKind) == 2);
static_assert(static_cast<int8_t>(SkSL::k_all_IntrinsicKind) == 3);
static_assert(static_cast<int8_t>(SkSL::k_any_IntrinsicKind) == 4);
static_assert(static_cast<int8_t>(SkSL::k_asinh_IntrinsicKind) == 5);
static_assert(static_cast<int8_t>(SkSL::k_asin_IntrinsicKind) == 6);
static_assert(static_cast<int8_t>(SkSL::k_atanh_IntrinsicKind) == 7);
static_assert(static_cast<int8_t>(SkSL::k_atan_IntrinsicKind) == 8);
static_assert(static_cast<int8_t>(SkSL::k_ceil_IntrinsicKind) == 15);
static_assert(static_cast<int8_t>(SkSL::k_clamp_IntrinsicKind) == 16);
static_assert(static_cast<int8_t>(SkSL::k_cosh_IntrinsicKind) == 17);
static_assert(static_cast<int8_t>(SkSL::k_cos_IntrinsicKind) == 18);
static_assert(static_cast<int8_t>(SkSL::k_cross_IntrinsicKind) == 19);
static_assert(static_cast<int8_t>(SkSL::k_degrees_IntrinsicKind) == 20);
static_assert(static_cast<int8_t>(SkSL::k_determinant_IntrinsicKind) == 21);
static_assert(static_cast<int8_t>(SkSL::k_distance_IntrinsicKind) == 24);
static_assert(static_cast<int8_t>(SkSL::k_dot_IntrinsicKind) == 25);
static_assert(static_cast<int8_t>(SkSL::k_equal_IntrinsicKind) == 26);
static_assert(static_cast<int8_t>(SkSL::k_eval_IntrinsicKind) == 27);
static_assert(static_cast<int8_t>(SkSL::k_exp2_IntrinsicKind) == 28);
static_assert(static_cast<int8_t>(SkSL::k_exp_IntrinsicKind) == 29);
static_assert(static_cast<int8_t>(SkSL::k_faceforward_IntrinsicKind) == 30);
static_assert(static_cast<int8_t>(SkSL::k_floatBitsToInt_IntrinsicKind) == 33);
static_assert(static_cast<int8_t>(SkSL::k_floatBitsToUint_IntrinsicKind) == 34);
static_assert(static_cast<int8_t>(SkSL::k_floor_IntrinsicKind) == 35);
static_assert(static_cast<int8_t>(SkSL::k_fma_IntrinsicKind) == 36);
static_assert(static_cast<int8_t>(SkSL::k_fract_IntrinsicKind) == 37);
static_assert(static_cast<int8_t>(SkSL::k_greaterThanEqual_IntrinsicKind) == 41);
static_assert(static_cast<int8_t>(SkSL::k_greaterThan_IntrinsicKind) == 42);
static_assert(static_cast<int8_t>(SkSL::k_intBitsToFloat_IntrinsicKind) == 43);
static_assert(static_cast<int8_t>(SkSL::k_inversesqrt_IntrinsicKind) == 44);
static_assert(static_cast<int8_t>(SkSL::k_inverse_IntrinsicKind) == 45);
static_assert(static_cast<int8_t>(SkSL::k_length_IntrinsicKind) == 49);
static_assert(static_cast<int8_t>(SkSL::k_lessThanEqual_IntrinsicKind) == 50);
static_assert(static_cast<int8_t>(SkSL::k_lessThan_IntrinsicKind) == 51);
static_assert(static_cast<int8_t>(SkSL::k_log2_IntrinsicKind) == 52);
static_assert(static_cast<int8_t>(SkSL::k_log_IntrinsicKind) == 53);
static_assert(static_cast<int8_t>(SkSL::k_matrixCompMult_IntrinsicKind) == 54);
static_assert(static_cast<int8_t>(SkSL::k_max_IntrinsicKind) == 56);
static_assert(static_cast<int8_t>(SkSL::k_min_IntrinsicKind) == 57);
static_assert(static_cast<int8_t>(SkSL::k_mix_IntrinsicKind) == 58);
static_assert(static_cast<int8_t>(SkSL::k_mod_IntrinsicKind) == 60);
static_assert(static_cast<int8_t>(SkSL::k_normalize_IntrinsicKind) == 61);
static_assert(static_cast<int8_t>(SkSL::k_notEqual_IntrinsicKind) == 62);
static_assert(static_cast<int8_t>(SkSL::k_not_IntrinsicKind) == 63);
static_assert(static_cast<int8_t>(SkSL::k_outerProduct_IntrinsicKind) == 64);
static_assert(static_cast<int8_t>(SkSL::k_packHalf2x16_IntrinsicKind) == 65);
static_assert(static_cast<int8_t>(SkSL::k_packSnorm2x16_IntrinsicKind) == 66);
static_assert(static_cast<int8_t>(SkSL::k_packUnorm2x16_IntrinsicKind) == 68);
static_assert(static_cast<int8_t>(SkSL::k_pow_IntrinsicKind) == 70);
static_assert(static_cast<int8_t>(SkSL::k_radians_IntrinsicKind) == 71);
static_assert(static_cast<int8_t>(SkSL::k_reflect_IntrinsicKind) == 72);
static_assert(static_cast<int8_t>(SkSL::k_refract_IntrinsicKind) == 73);
static_assert(static_cast<int8_t>(SkSL::k_roundEven_IntrinsicKind) == 74);
static_assert(static_cast<int8_t>(SkSL::k_round_IntrinsicKind) == 75);
static_assert(static_cast<int8_t>(SkSL::k_saturate_IntrinsicKind) == 79);
static_assert(static_cast<int8_t>(SkSL::k_sign_IntrinsicKind) == 80);
static_assert(static_cast<int8_t>(SkSL::k_sinh_IntrinsicKind) == 81);
static_assert(static_cast<int8_t>(SkSL::k_sin_IntrinsicKind) == 82);
static_assert(static_cast<int8_t>(SkSL::k_smoothstep_IntrinsicKind) == 83);
static_assert(static_cast<int8_t>(SkSL::k_sqrt_IntrinsicKind) == 84);
static_assert(static_cast<int8_t>(SkSL::k_step_IntrinsicKind) == 85);
static_assert(static_cast<int8_t>(SkSL::k_subgroupBroadcast_IntrinsicKind) == 91);
static_assert(static_cast<int8_t>(SkSL::k_subgroupShuffle_IntrinsicKind) == 97);
static_assert(static_cast<int8_t>(SkSL::k_tanh_IntrinsicKind) == 99);
static_assert(static_cast<int8_t>(SkSL::k_tan_IntrinsicKind) == 100);
static_assert(static_cast<int8_t>(SkSL::k_transpose_IntrinsicKind) == 107);
static_assert(static_cast<int8_t>(SkSL::k_trunc_IntrinsicKind) == 108);
static_assert(static_cast<int8_t>(SkSL::k_uintBitsToFloat_IntrinsicKind) == 109);
static_assert(static_cast<int8_t>(SkSL::k_unpackHalf2x16_IntrinsicKind) == 110);
static_assert(static_cast<int8_t>(SkSL::k_unpackSnorm2x16_IntrinsicKind) == 111);
static_assert(static_cast<int8_t>(SkSL::k_unpackUnorm2x16_IntrinsicKind) == 113);
static_assert(static_cast<int8_t>(SkSL::k_workgroupUniformLoad_IntrinsicKind) == 116);

extern "C" {
void skia_rs_sksl_expr_free_string(SkiaRsSkSLExprString s);

SkiaRsSkSLExprString skia_rs_sksl_expr_format_child_call_description(
        SkiaRsSkSLExprStrView child_name,
        const SkiaRsSkSLExprStrView* args,
        size_t args_len);
int32_t skia_rs_sksl_expr_child_call_expected_arg_count(int8_t child_type_kind);

bool skia_rs_sksl_expr_check_fn_modifiers(bool is_builtin_code,
                                          int32_t flags,
                                          int32_t* out_permitted,
                                          SkiaRsSkSLExprString* out_error);
int32_t skia_rs_sksl_expr_apply_force_no_inline(int32_t flags, bool force_no_inline);
bool skia_rs_sksl_expr_check_fn_return_type(bool is_array,
                                            bool strict_es2,
                                            bool is_or_contains_array,
                                            bool is_builtin_code,
                                            bool comp_is_opaque,
                                            SkiaRsSkSLExprStrView return_display,
                                            SkiaRsSkSLExprString* out_error);
bool skia_rs_sksl_expr_check_fn_param(int8_t program_kind,
                                      int32_t fn_mod_flags,
                                      int8_t intrinsic_kind,
                                      bool param_is_opaque,
                                      bool param_is_storage_tex,
                                      bool param_is_readonly_tex,
                                      bool param_is_effect_child,
                                      int32_t param_mod_flags,
                                      int32_t param_layout_flags,
                                      SkiaRsSkSLExprStrView param_display,
                                      int32_t* out_permitted_mods,
                                      int32_t* out_permitted_layout,
                                      bool* out_error_at_mods_pos,
                                      bool* out_fail_before_permitted,
                                      SkiaRsSkSLExprString* out_error);
bool skia_rs_sksl_expr_check_main_signature(int8_t program_kind,
                                            SkiaRsMainReturnDesc ret,
                                            const SkiaRsMainParamDesc* params,
                                            size_t params_len,
                                            SkiaRsSkSLExprString* out_error);
SkiaRsMainParamFlags skia_rs_sksl_expr_compute_main_param_flags(bool is_main,
                                                                int8_t program_kind,
                                                                const SkiaRsMainParamDesc* params,
                                                                size_t params_len);
SkiaRsSkSLExprString skia_rs_sksl_expr_format_fn_mangled_name(
        SkiaRsSkSLExprStrView name,
        bool is_builtin,
        bool has_definition,
        bool is_main,
        SkiaRsSkSLExprStrView return_abbrev,
        const SkiaRsSkSLExprStrView* param_abbrevs,
        size_t param_len);
SkiaRsSkSLExprString skia_rs_sksl_expr_format_fn_decl_description(
        SkiaRsSkSLExprStrView mod_desc,
        SkiaRsSkSLExprStrView ret_display,
        SkiaRsSkSLExprStrView name,
        const SkiaRsSkSLExprStrView* param_descs,
        size_t param_len);
SkiaRsSkSLExprString skia_rs_sksl_expr_format_fn_decl_error(int32_t kind,
                                                            SkiaRsSkSLExprStrView s1,
                                                            SkiaRsSkSLExprStrView s2,
                                                            size_t param_idx);

bool skia_rs_sksl_expr_validate_fn_def_convert(bool is_intrinsic,
                                               bool body_is_braced_block,
                                               bool already_defined,
                                               SkiaRsSkSLExprStrView fn_name,
                                               SkiaRsSkSLExprStrView fn_desc,
                                               SkiaRsSkSLExprString* out_error);
SkiaRsSkSLExprString skia_rs_sksl_expr_format_can_exit_without_returning(
        SkiaRsSkSLExprStrView fn_name);
SkiaRsFinalizerState* skia_rs_sksl_expr_finalizer_create(bool is_vertex_main, bool returns_value);
void skia_rs_sksl_expr_finalizer_destroy(SkiaRsFinalizerState* state);
bool skia_rs_sksl_expr_finalizer_add_local(SkiaRsFinalizerState* state,
                                           bool is_unsized,
                                           int8_t storage,
                                           size_t slot_count,
                                           SkiaRsSkSLExprStrView var_name,
                                           SkiaRsSkSLExprString* out_error);
void skia_rs_sksl_expr_finalizer_enter_loop(SkiaRsFinalizerState* state);
void skia_rs_sksl_expr_finalizer_leave_loop(SkiaRsFinalizerState* state);
void skia_rs_sksl_expr_finalizer_enter_switch(SkiaRsFinalizerState* state);
void skia_rs_sksl_expr_finalizer_leave_switch(SkiaRsFinalizerState* state);
bool skia_rs_sksl_expr_finalizer_check_break(const SkiaRsFinalizerState* state,
                                             SkiaRsSkSLExprString* out_error);
bool skia_rs_sksl_expr_finalizer_check_continue(const SkiaRsFinalizerState* state,
                                                SkiaRsSkSLExprString* out_error);
int32_t skia_rs_sksl_expr_finalizer_check_return(const SkiaRsFinalizerState* state,
                                                 bool has_expr,
                                                 SkiaRsSkSLExprStrView ret_display,
                                                 SkiaRsSkSLExprString* out_early_err,
                                                 SkiaRsSkSLExprString* out_val_err);

SkiaRsSkSLExprString skia_rs_sksl_expr_format_fn_call_description(
        SkiaRsSkSLExprStrView fn_name,
        const SkiaRsSkSLExprStrView* args,
        size_t args_len);
SkiaRsSkSLExprString skia_rs_sksl_expr_format_fn_call_no_match(
        SkiaRsSkSLExprStrView fn_name,
        const SkiaRsSkSLExprStrView* arg_types,
        size_t args_len);
SkiaRsSkSLExprString skia_rs_sksl_expr_format_method_call_no_match(
        SkiaRsSkSLExprStrView self_type,
        SkiaRsSkSLExprStrView raw_method_name,
        const SkiaRsSkSLExprStrView* arg_types,
        size_t args_len);
SkiaRsSkSLExprString skia_rs_sksl_expr_format_es3_call_error(SkiaRsSkSLExprStrView fn_desc);
SkiaRsSkSLExprString skia_rs_sksl_expr_format_wrong_arg_count(
        SkiaRsSkSLExprStrView fn_name, size_t expected, size_t found);
SkiaRsSkSLExprString skia_rs_sksl_expr_format_expected_arg_type(
        SkiaRsSkSLExprStrView layout_padded,
        SkiaRsSkSLExprStrView mod_padded,
        SkiaRsSkSLExprStrView type_desc);
bool skia_rs_sksl_expr_validate_subgroup_id(int8_t intrinsic,
                                            SkiaRsSkSLExprStrView fn_name,
                                            bool is_const_int,
                                            int64_t id,
                                            SkiaRsSkSLExprString* out_error);
ptrdiff_t skia_rs_sksl_expr_select_best_overload(const SkSL::CoercionCost* costs, size_t len);
bool skia_rs_sksl_expr_pixel_format_flags_match(bool param_is_tex,
                                                bool has_root_var,
                                                int32_t arg_layout_flags,
                                                int32_t param_layout_flags);
SkiaRsIntrinsicEvalOutput skia_rs_sksl_expr_evaluate_intrinsic(
        int8_t intrinsic,
        size_t arg_count,
        const SkiaRsIntrinsicArgValue* args,
        SkiaRsIntrinsicReturnInfo ret);
}

static inline SkiaRsSkSLExprStrView to_view(std::string_view sv) {
    return {reinterpret_cast<const uint8_t*>(sv.data()), sv.size()};
}

static inline std::string take_string(SkiaRsSkSLExprString s) {
    std::string out;
    if (s.ptr && s.len > 0) {
        out.assign(reinterpret_cast<const char*>(s.ptr), s.len);
    }
    skia_rs_sksl_expr_free_string(s);
    return out;
}

static SkiaRsMainParamDesc make_main_param_desc(const SkSL::Variable& p) {
    const SkSL::Type& t = p.type();
    return {
        t.isVector(),
        t.highPrecision(),
        t.columns(),
        t.componentType().isFloat(),
        t.isStruct() && t.name() == "Attributes",
        t.isStruct() && t.name() == "Varyings",
        p.modifierFlags().value(),
    };
}

}  // namespace

namespace SkSL {

// ============================================================================
// SkSLChildCall.cpp
// ============================================================================

std::unique_ptr<Expression> ChildCall::clone(Position pos) const {
    return std::make_unique<ChildCall>(pos, &this->type(), &this->child(),
                                       this->arguments().clone());
}

std::string ChildCall::description(OperatorPrecedence) const {
    std::vector<std::string> argStrs;
    argStrs.reserve(this->arguments().size());
    std::vector<SkiaRsSkSLExprStrView> argViews;
    argViews.reserve(this->arguments().size());
    for (const std::unique_ptr<Expression>& arg : this->arguments()) {
        argStrs.push_back(arg->description(OperatorPrecedence::kSequence));
    }
    for (const std::string& s : argStrs) {
        argViews.push_back(to_view(s));
    }
    return take_string(skia_rs_sksl_expr_format_child_call_description(
            to_view(this->child().name()), argViews.data(), argViews.size()));
}

[[maybe_unused]] static bool call_signature_is_valid(const Context& context,
                                                     const Variable& child,
                                                     const ExpressionArray& arguments) {
    int32_t expected = skia_rs_sksl_expr_child_call_expected_arg_count(
            static_cast<int8_t>(child.type().typeKind()));
    if (expected < 0 || expected != arguments.size()) {
        return false;
    }
    const Type* half4 = context.fTypes.fHalf4.get();
    const Type* float2 = context.fTypes.fFloat2.get();
    switch (child.type().typeKind()) {
        case Type::TypeKind::kBlender:
            return arguments[0]->type().matches(*half4) && arguments[1]->type().matches(*half4);
        case Type::TypeKind::kColorFilter:
            return arguments[0]->type().matches(*half4);
        case Type::TypeKind::kShader:
            return arguments[0]->type().matches(*float2);
        default:
            return false;
    }
}

std::unique_ptr<Expression> ChildCall::Make(const Context& context,
                                            Position pos,
                                            const Type* returnType,
                                            const Variable& child,
                                            ExpressionArray arguments) {
    SkASSERT(call_signature_is_valid(context, child, arguments));
    return std::make_unique<ChildCall>(pos, returnType, &child, std::move(arguments));
}

// ============================================================================
// SkSLFunctionCall.cpp
// ============================================================================

static bool has_compile_time_constant_arguments(const ExpressionArray& arguments) {
    for (const std::unique_ptr<Expression>& arg : arguments) {
        const Expression* expr = ConstantFolder::GetConstantValueForVariable(*arg);
        if (!Analysis::IsCompileTimeConstant(*expr)) {
            return false;
        }
    }
    return true;
}

static std::unique_ptr<Expression> optimize_intrinsic_call(const Context& context,
                                                           Position /*pos*/,
                                                           IntrinsicKind intrinsic,
                                                           const ExpressionArray& argArray,
                                                           const Type& returnType) {
    if (argArray.empty() || argArray.size() > 3) {
        return nullptr;
    }

    const Expression* resolved[3] = {nullptr, nullptr, nullptr};
    SkiaRsIntrinsicArgValue ffiArgs[3] = {};
    for (int i = 0; i < argArray.size(); ++i) {
        const Expression* expr = ConstantFolder::GetConstantValueForVariable(*argArray[i]);
        resolved[i] = expr;
        const Type& t = expr->type();
        size_t slots = t.slotCount();
        if (slots == 0 || slots > 16) {
            return nullptr;
        }
        ffiArgs[i].slot_count = static_cast<uint8_t>(slots);
        ffiArgs[i].columns = static_cast<uint8_t>(t.columns());
        ffiArgs[i].rows = static_cast<uint8_t>(t.rows());
        ffiArgs[i].is_scalar = t.isScalar();
        ffiArgs[i].is_vector = t.isVector();
        ffiArgs[i].component_kind = static_cast<int8_t>(t.componentType().numberKind());
        for (size_t s = 0; s < slots; ++s) {
            std::optional<double> v = expr->getConstantValue(static_cast<int>(s));
            if (!v.has_value()) {
                return nullptr;
            }
            ffiArgs[i].values[s] = *v;
        }
    }

    const Type& retComp = returnType.componentType();
    SkiaRsIntrinsicReturnInfo retInfo{};
    retInfo.slot_count = static_cast<uint8_t>(returnType.slotCount());
    retInfo.columns = static_cast<uint8_t>(returnType.columns());
    retInfo.rows = static_cast<uint8_t>(returnType.rows());
    retInfo.component_kind = static_cast<int8_t>(retComp.numberKind());
    retInfo.min_value = retComp.isNumber() || retComp.isBoolean() ? retComp.minimumValue() : 0.0;
    retInfo.max_value = retComp.isNumber() || retComp.isBoolean() ? retComp.maximumValue() : 0.0;

    SkiaRsIntrinsicEvalOutput out = skia_rs_sksl_expr_evaluate_intrinsic(
            static_cast<int8_t>(intrinsic),
            static_cast<size_t>(argArray.size()),
            ffiArgs,
            retInfo);
    if (!out.ok) {
        return nullptr;
    }

    Position arg0Pos = resolved[0]->fPosition;
    if (out.is_scalar_literal) {
        return Literal::Make(arg0Pos, out.values[0], &returnType);
    }
    return ConstructorCompound::MakeFromConstants(context, arg0Pos, returnType, out.values);
}

std::unique_ptr<Expression> FunctionCall::clone(Position pos) const {
    return std::make_unique<FunctionCall>(pos, &this->type(), &this->function(),
                                          this->arguments().clone(), this->stablePointer());
}

std::string FunctionCall::description(OperatorPrecedence) const {
    std::vector<std::string> argStrs;
    argStrs.reserve(this->arguments().size());
    std::vector<SkiaRsSkSLExprStrView> argViews;
    argViews.reserve(this->arguments().size());
    for (const std::unique_ptr<Expression>& arg : this->arguments()) {
        argStrs.push_back(arg->description(OperatorPrecedence::kSequence));
    }
    for (const std::string& s : argStrs) {
        argViews.push_back(to_view(s));
    }
    return take_string(skia_rs_sksl_expr_format_fn_call_description(
            to_view(this->function().name()), argViews.data(), argViews.size()));
}

static bool argument_and_parameter_flags_match(const Expression& argument,
                                               const Variable& parameter) {
    bool isTex = parameter.type().isStorageTexture() || parameter.type().isReadOnlyTexture();
    const Variable* var = isTex ? Analysis::GetRootVariable(argument) : nullptr;
    return skia_rs_sksl_expr_pixel_format_flags_match(
            isTex,
            var != nullptr,
            var ? var->layout().fFlags.value() : 0,
            parameter.layout().fFlags.value());
}

static CoercionCost call_cost(const Context& context,
                              const FunctionDeclaration& function,
                              const ExpressionArray& arguments) {
    if (context.fConfig->strictES2Mode() && function.modifierFlags().isES3()) {
        return CoercionCost::Impossible();
    }
    if (function.parameters().size() != SkToSizeT(arguments.size())) {
        return CoercionCost::Impossible();
    }
    FunctionDeclaration::ParamTypes types;
    const Type* ignored;
    if (!function.determineFinalTypes(arguments, &types, &ignored)) {
        return CoercionCost::Impossible();
    }
    for (int i = 0; i < arguments.size(); i++) {
        const Expression& arg = *arguments[i];
        const Variable& param = *function.parameters()[i];
        if (!argument_and_parameter_flags_match(arg, param)) {
            return CoercionCost::Impossible();
        }
    }
    CoercionCost total = CoercionCost::Free();
    for (int i = 0; i < arguments.size(); i++) {
        total = total + arguments[i]->coercionCost(*types[i]);
    }
    return total;
}

const FunctionDeclaration* FunctionCall::FindBestFunctionForCall(
        const Context& context,
        const FunctionDeclaration* overloadChain,
        const ExpressionArray& arguments) {
    if (!overloadChain->nextOverload()) {
        return overloadChain;
    }
    std::vector<const FunctionDeclaration*> candidates;
    std::vector<CoercionCost> costs;
    for (const FunctionDeclaration* f = overloadChain; f != nullptr; f = f->nextOverload()) {
        candidates.push_back(f);
        costs.push_back(call_cost(context, *f, arguments));
    }
    ptrdiff_t bestIdx = skia_rs_sksl_expr_select_best_overload(costs.data(), costs.size());
    return bestIdx >= 0 ? candidates[static_cast<size_t>(bestIdx)] : nullptr;
}

static std::string format_no_match_fn(std::string_view name,
                                      SkSpan<const std::unique_ptr<Expression>> arguments) {
    std::vector<std::string> types;
    types.reserve(arguments.size());
    std::vector<SkiaRsSkSLExprStrView> views;
    views.reserve(arguments.size());
    for (const std::unique_ptr<Expression>& arg : arguments) {
        types.push_back(arg->type().displayName());
    }
    for (const std::string& t : types) {
        views.push_back(to_view(t));
    }
    return take_string(
            skia_rs_sksl_expr_format_fn_call_no_match(to_view(name), views.data(), views.size()));
}

std::unique_ptr<Expression> FunctionCall::Convert(const Context& context,
                                                  Position pos,
                                                  std::unique_ptr<Expression> functionValue,
                                                  ExpressionArray arguments) {
    switch (functionValue->kind()) {
        case Expression::Kind::kTypeReference:
            return Constructor::Convert(context,
                                        pos,
                                        functionValue->as<TypeReference>().value(),
                                        std::move(arguments));
        case Expression::Kind::kFunctionReference: {
            const FunctionReference& ref = functionValue->as<FunctionReference>();
            const FunctionDeclaration* best =
                    FindBestFunctionForCall(context, ref.overloadChain(), arguments);
            if (best) {
                return FunctionCall::Convert(context, pos, *best, std::move(arguments));
            }
            context.fErrors->error(pos, format_no_match_fn(ref.overloadChain()->name(), arguments));
            return nullptr;
        }
        case Expression::Kind::kMethodReference: {
            MethodReference& ref = functionValue->as<MethodReference>();
            arguments.push_back(std::move(ref.self()));

            const FunctionDeclaration* best =
                    FindBestFunctionForCall(context, ref.overloadChain(), arguments);
            if (best) {
                return FunctionCall::Convert(context, pos, *best, std::move(arguments));
            }
            std::string selfType = arguments.back()->type().displayName();
            SkSpan<const std::unique_ptr<Expression>> methodArgs =
                    SkSpan(arguments).first(arguments.size() - 1);
            std::vector<std::string> types;
            types.reserve(methodArgs.size());
            std::vector<SkiaRsSkSLExprStrView> views;
            views.reserve(methodArgs.size());
            for (const std::unique_ptr<Expression>& arg : methodArgs) {
                types.push_back(arg->type().displayName());
            }
            for (const std::string& t : types) {
                views.push_back(to_view(t));
            }
            context.fErrors->error(
                    pos,
                    take_string(skia_rs_sksl_expr_format_method_call_no_match(
                            to_view(selfType),
                            to_view(ref.overloadChain()->name()),
                            views.data(),
                            views.size())));
            return nullptr;
        }
        case Expression::Kind::kPoison:
            functionValue->fPosition = pos;
            return functionValue;
        default:
            context.fErrors->error(pos, "not a function");
            return nullptr;
    }
}

std::unique_ptr<Expression> FunctionCall::Convert(const Context& context,
                                                  Position pos,
                                                  const FunctionDeclaration& function,
                                                  ExpressionArray arguments) {
    if (context.fConfig->strictES2Mode() && function.modifierFlags().isES3()) {
        std::string fnDesc = function.description();
        context.fErrors->error(
                pos, take_string(skia_rs_sksl_expr_format_es3_call_error(to_view(fnDesc))));
        return nullptr;
    }

    if (function.parameters().size() != SkToSizeT(arguments.size())) {
        context.fErrors->error(
                pos,
                take_string(skia_rs_sksl_expr_format_wrong_arg_count(
                        to_view(function.name()),
                        function.parameters().size(),
                        static_cast<size_t>(arguments.size()))));
        return nullptr;
    }

    for (int i = 0; i < arguments.size(); i++) {
        const Expression& arg = *arguments[i];
        const Variable& param = *function.parameters()[i];
        if (!argument_and_parameter_flags_match(arg, param)) {
            std::string layoutDesc = param.layout().paddedDescription();
            std::string modDesc = param.modifierFlags().paddedDescription();
            std::string typeDesc = param.type().description();
            context.fErrors->error(
                    arg.position(),
                    take_string(skia_rs_sksl_expr_format_expected_arg_type(
                            to_view(layoutDesc), to_view(modDesc), to_view(typeDesc))));
            return nullptr;
        }
    }

    FunctionDeclaration::ParamTypes types;
    const Type* returnType;
    if (!function.determineFinalTypes(arguments, &types, &returnType)) {
        context.fErrors->error(pos, format_no_match_fn(function.name(), arguments));
        return nullptr;
    }

    for (int i = 0; i < arguments.size(); i++) {
        arguments[i] = types[i]->coerceExpression(std::move(arguments[i]), context);
        if (!arguments[i]) {
            return nullptr;
        }
        ModifierFlags paramFlags = function.parameters()[i]->modifierFlags();
        if (paramFlags & ModifierFlag::kOut) {
            const VariableRefKind refKind = (paramFlags & ModifierFlag::kIn)
                                                    ? VariableReference::RefKind::kReadWrite
                                                    : VariableReference::RefKind::kPointer;
            if (!Analysis::UpdateVariableRefKind(arguments[i].get(), refKind, context.fErrors)) {
                return nullptr;
            }
        }
    }

    if (function.isMain()) {
        context.fErrors->error(pos, "call to 'main' is not allowed");
        return nullptr;
    }

    if (function.intrinsicKind() == k_workgroupUniformLoad_IntrinsicKind) {
        SkASSERT(arguments.size() == 1);
        const Expression* expr = arguments[0].get();
        const Variable* rootVar = nullptr;
        while (expr) {
            if (expr->is<VariableReference>()) {
                rootVar = expr->as<VariableReference>().variable();
                break;
            }
            if (expr->is<FieldAccess>()) {
                expr = expr->as<FieldAccess>().base().get();
                continue;
            }
            if (expr->is<IndexExpression>()) {
                const IndexExpression& indexExpr = expr->as<IndexExpression>();
                if (indexExpr.base()->type().isVector()) {
                    break;
                }
                expr = indexExpr.base().get();
                continue;
            }
            break;
        }
        if (!rootVar || !rootVar->modifierFlags().isWorkgroup()) {
            context.fErrors->error(pos,
                                   "workgroupUniformLoad must be called with a variable expression "
                                   "in workgroup address space");
            return nullptr;
        }
    }

    if (function.intrinsicKind() == k_subgroupBroadcast_IntrinsicKind ||
        function.intrinsicKind() == k_subgroupShuffle_IntrinsicKind) {
        SkASSERT(arguments.size() == 2);
        SKSL_INT id = 0;
        bool isConstInt = ConstantFolder::GetConstantInt(*arguments[1], &id);
        SkiaRsSkSLExprString err{};
        if (!skia_rs_sksl_expr_validate_subgroup_id(
                    static_cast<int8_t>(function.intrinsicKind()),
                    to_view(function.name()),
                    isConstInt,
                    id,
                    &err)) {
            context.fErrors->error(arguments[1]->position(), take_string(err));
            return nullptr;
        }
        skia_rs_sksl_expr_free_string(err);
    }

    if (function.intrinsicKind() == k_eval_IntrinsicKind) {
        const Variable& child = *arguments.back()->as<VariableReference>().variable();
        arguments.pop_back();
        return ChildCall::Make(context, pos, returnType, child, std::move(arguments));
    }

    return Make(context, pos, returnType, function, std::move(arguments));
}

std::unique_ptr<Expression> FunctionCall::Make(const Context& context,
                                               Position pos,
                                               const Type* returnType,
                                               const FunctionDeclaration& function,
                                               ExpressionArray arguments) {
    SkASSERT(function.parameters().size() == SkToSizeT(arguments.size()));

    if (function.isIntrinsic() && has_compile_time_constant_arguments(arguments)) {
        if (std::unique_ptr<Expression> expr = optimize_intrinsic_call(
                    context, pos, function.intrinsicKind(), arguments, *returnType)) {
            expr->fPosition = pos;
            return expr;
        }
    }

    return std::make_unique<FunctionCall>(pos, returnType, &function, std::move(arguments),
                                          /*stablePointer=*/nullptr);
}

// ============================================================================
// SkSLFunctionDeclaration.cpp
// ============================================================================

static bool check_modifiers(const Context& context, Position pos, ModifierFlags modifierFlags) {
    int32_t permittedRaw = 0;
    SkiaRsSkSLExprString err{};
    bool ok = skia_rs_sksl_expr_check_fn_modifiers(
            context.fConfig->isBuiltinCode(), modifierFlags.value(), &permittedRaw, &err);
    modifierFlags.checkPermittedFlags(context, pos, static_cast<ModifierFlag>(permittedRaw));
    if (!ok) {
        context.fErrors->error(pos, take_string(err));
        return false;
    }
    skia_rs_sksl_expr_free_string(err);
    return true;
}

static bool check_return_type(const Context& context, Position pos, const Type& returnType) {
    std::string display = returnType.displayName();
    SkiaRsSkSLExprString err{};
    if (!skia_rs_sksl_expr_check_fn_return_type(
                returnType.isArray(),
                context.fConfig->strictES2Mode(),
                returnType.isOrContainsArray(),
                context.fConfig->isBuiltinCode(),
                returnType.componentType().isOpaque(),
                to_view(display),
                &err)) {
        context.fErrors->error(pos, take_string(err));
        return false;
    }
    skia_rs_sksl_expr_free_string(err);
    return true;
}

static bool check_parameters(const Context& context,
                             TArray<std::unique_ptr<Variable>>& parameters,
                             ModifierFlags modifierFlags,
                             IntrinsicKind intrinsicKind) {
    for (auto& param : parameters) {
        const Type& type = param->type();
        std::string display = type.displayName();
        int32_t permittedMods = 0;
        int32_t permittedLayout = 0;
        bool errAtModsPos = false;
        bool failBeforePermitted = false;
        SkiaRsSkSLExprString err{};
        bool ok = skia_rs_sksl_expr_check_fn_param(
                static_cast<int8_t>(context.fConfig->fKind),
                modifierFlags.value(),
                static_cast<int8_t>(intrinsicKind),
                type.isOpaque(),
                type.isStorageTexture(),
                type.isReadOnlyTexture(),
                type.isEffectChild(),
                param->modifierFlags().value(),
                param->layout().fFlags.value(),
                to_view(display),
                &permittedMods,
                &permittedLayout,
                &errAtModsPos,
                &failBeforePermitted,
                &err);
        if (!ok && failBeforePermitted) {
            context.fErrors->error(param->fPosition, take_string(err));
            return false;
        }
        param->modifierFlags().checkPermittedFlags(
                context, param->modifiersPosition(), static_cast<ModifierFlag>(permittedMods));
        param->layout().checkPermittedLayout(
                context, param->modifiersPosition(), static_cast<LayoutFlag>(permittedLayout));
        if (!ok) {
            context.fErrors->error(
                    errAtModsPos ? param->modifiersPosition() : param->fPosition, take_string(err));
            return false;
        }
        skia_rs_sksl_expr_free_string(err);
    }
    return true;
}

static bool check_main_signature(const Context& context, Position pos, const Type& returnType,
                                 TArray<std::unique_ptr<Variable>>& parameters) {
    SkiaRsMainReturnDesc retDesc{
        returnType.matches(*context.fTypes.fVoid),
        returnType.isVector(),
        returnType.highPrecision(),
        returnType.columns(),
        returnType.componentType().isFloat(),
        returnType.isStruct() && returnType.name() == "Varyings",
    };
    std::vector<SkiaRsMainParamDesc> paramDescs;
    paramDescs.reserve(parameters.size());
    for (const std::unique_ptr<Variable>& p : parameters) {
        paramDescs.push_back(make_main_param_desc(*p));
    }
    SkiaRsSkSLExprString err{};
    if (!skia_rs_sksl_expr_check_main_signature(
                static_cast<int8_t>(context.fConfig->fKind),
                retDesc,
                paramDescs.data(),
                paramDescs.size(),
                &err)) {
        context.fErrors->error(pos, take_string(err));
        return false;
    }
    skia_rs_sksl_expr_free_string(err);
    return true;
}

static int find_generic_index(const Type& concreteType,
                              const Type& genericType,
                              bool allowNarrowing) {
    SkSpan<const Type* const> genericTypes = genericType.coercibleTypes();
    for (size_t index = 0; index < genericTypes.size(); ++index) {
        if (concreteType.canCoerceTo(*genericTypes[index], allowNarrowing)) {
            return static_cast<int>(index);
        }
    }
    return -1;
}

static bool type_generically_matches(const Type& concreteType, const Type& maybeGenericType) {
    return maybeGenericType.isGeneric()
            ? find_generic_index(concreteType, maybeGenericType, /*allowNarrowing=*/false) != -1
            : concreteType.matches(maybeGenericType);
}

static bool parameters_match(SkSpan<const std::unique_ptr<Variable>> params,
                             SkSpan<Variable* const> otherParams) {
    if (params.size() != otherParams.size()) {
        return false;
    }
    int genericIndex = -1;
    for (size_t i = 0; i < params.size(); ++i) {
        const Type* paramType = &params[i]->type();
        const Type* otherParamType = &otherParams[i]->type();
        if (otherParamType->isGeneric()) {
            int genericIndexForThisParam =
                    find_generic_index(*paramType, *otherParamType, /*allowNarrowing=*/false);
            if (genericIndexForThisParam == -1) {
                return false;
            }
            if (genericIndex != -1 && genericIndex != genericIndexForThisParam) {
                return false;
            }
            genericIndex = genericIndexForThisParam;
        }
    }
    for (size_t i = 0; i < params.size(); i++) {
        const Type* paramType = &params[i]->type();
        const Type* otherParamType = &otherParams[i]->type();
        if (otherParamType->isGeneric()) {
            SkASSERT(genericIndex != -1);
            SkASSERT(genericIndex < (int)otherParamType->coercibleTypes().size());
            otherParamType = otherParamType->coercibleTypes()[genericIndex];
        }
        if (!paramType->matches(*otherParamType)) {
            return false;
        }
    }
    return true;
}

static bool find_existing_declaration(const Context& context,
                                      Position pos,
                                      ModifierFlags modifierFlags,
                                      IntrinsicKind intrinsicKind,
                                      std::string_view name,
                                      TArray<std::unique_ptr<Variable>>& parameters,
                                      Position returnTypePos,
                                      const Type* returnType,
                                      FunctionDeclaration** outExistingDecl) {
    auto invalidDeclDescription = [&]() -> std::string {
        TArray<Variable*> paramPtrs;
        paramPtrs.reserve_exact(parameters.size());
        for (std::unique_ptr<Variable>& param : parameters) {
            paramPtrs.push_back(param.get());
        }
        return FunctionDeclaration(context, pos, modifierFlags, name, std::move(paramPtrs),
                                   returnType, intrinsicKind)
                .description();
    };

    ErrorReporter& errors = *context.fErrors;
    Symbol* entry = context.fSymbolTable->findMutable(name);
    *outExistingDecl = nullptr;
    if (entry) {
        if (!entry->is<FunctionDeclaration>()) {
            errors.error(pos, take_string(skia_rs_sksl_expr_format_fn_decl_error(
                                      0, to_view(name), to_view(""), 0)));
            return false;
        }
        for (FunctionDeclaration* other = &entry->as<FunctionDeclaration>(); other;
             other = other->mutableNextOverload()) {
            SkASSERT(name == other->name());
            if (!parameters_match(parameters, other->parameters())) {
                continue;
            }
            if (!type_generically_matches(*returnType, other->returnType())) {
                std::string d1 = invalidDeclDescription();
                std::string d2 = other->description();
                errors.error(returnTypePos, take_string(skia_rs_sksl_expr_format_fn_decl_error(
                                                    1, to_view(d1), to_view(d2), 0)));
                return false;
            }
            for (int i = 0; i < parameters.size(); i++) {
                if (parameters[i]->modifierFlags() != other->parameters()[i]->modifierFlags() ||
                    parameters[i]->layout() != other->parameters()[i]->layout()) {
                    errors.error(parameters[i]->fPosition,
                                 take_string(skia_rs_sksl_expr_format_fn_decl_error(
                                         2, to_view(""), to_view(""), static_cast<size_t>(i))));
                    return false;
                }
            }
            if (other->isIntrinsic()) {
                errors.error(pos, take_string(skia_rs_sksl_expr_format_fn_decl_error(
                                          3, to_view(name), to_view(""), 0)));
                return false;
            }
            if (modifierFlags != other->modifierFlags()) {
                std::string d1 = invalidDeclDescription();
                std::string d2 = other->description();
                errors.error(pos, take_string(skia_rs_sksl_expr_format_fn_decl_error(
                                          4, to_view(d1), to_view(d2), 0)));
                return false;
            }
            *outExistingDecl = other;
            break;
        }
        if (!*outExistingDecl && entry->as<FunctionDeclaration>().isMain()) {
            errors.error(pos, take_string(skia_rs_sksl_expr_format_fn_decl_error(
                                      5, to_view(""), to_view(""), 0)));
            return false;
        }
    }
    return true;
}

FunctionDeclaration::FunctionDeclaration(const Context& context,
                                         Position pos,
                                         ModifierFlags modifierFlags,
                                         std::string_view name,
                                         TArray<Variable*> parameters,
                                         const Type* returnType,
                                         IntrinsicKind intrinsicKind)
        : INHERITED(pos, kIRNodeKind, name, /*type=*/nullptr)
        , fDefinition(nullptr)
        , fParameters(std::move(parameters))
        , fReturnType(returnType)
        , fModifierFlags(modifierFlags)
        , fIntrinsicKind(intrinsicKind)
        , fModuleType(context.fConfig->fModuleType)
        , fIsMain(name == "main") {
    std::vector<SkiaRsMainParamDesc> paramDescs;
    paramDescs.reserve(fParameters.size());
    for (const Variable* param : fParameters) {
        SkASSERT(param);
        if (fIsMain) {
            paramDescs.push_back(make_main_param_desc(*param));
        }
    }
    if (fIsMain) {
        SkiaRsMainParamFlags flags = skia_rs_sksl_expr_compute_main_param_flags(
                fIsMain,
                static_cast<int8_t>(context.fConfig->fKind),
                paramDescs.data(),
                paramDescs.size());
        fHasMainCoordsParameter = flags.has_coords;
        fHasMainInputColorParameter = flags.has_input_color;
        fHasMainDestColorParameter = flags.has_dest_color;
    }
}

FunctionDeclaration* FunctionDeclaration::Convert(const Context& context,
                                                  Position pos,
                                                  const Modifiers& modifiers,
                                                  std::string_view name,
                                                  TArray<std::unique_ptr<Variable>> parameters,
                                                  Position returnTypePos,
                                                  const Type* returnType) {
    modifiers.fLayout.checkPermittedLayout(context, pos, LayoutFlag::kNone);

    ModifierFlags modifierFlags = static_cast<ModifierFlag>(skia_rs_sksl_expr_apply_force_no_inline(
            modifiers.fFlags.value(), context.fConfig->fSettings.fForceNoInline));

    bool isMain = (name == "main");
    IntrinsicKind intrinsicKind =
            context.fConfig->isBuiltinCode() ? FindIntrinsicKind(name) : kNotIntrinsic;
    FunctionDeclaration* decl = nullptr;
    if (!check_modifiers(context, modifiers.fPosition, modifierFlags) ||
        !check_return_type(context, returnTypePos, *returnType) ||
        !check_parameters(context, parameters, modifierFlags, intrinsicKind) ||
        (isMain && !check_main_signature(context, pos, *returnType, parameters)) ||
        !find_existing_declaration(context, pos, modifierFlags, intrinsicKind, name, parameters,
                                   returnTypePos, returnType, &decl)) {
        return nullptr;
    }
    TArray<Variable*> finalParameters;
    finalParameters.reserve_exact(parameters.size());
    for (std::unique_ptr<Variable>& param : parameters) {
        finalParameters.push_back(context.fSymbolTable->takeOwnershipOfSymbol(std::move(param)));
    }
    if (decl) {
        return decl;
    }
    return context.fSymbolTable->add(
            context,
            std::make_unique<FunctionDeclaration>(context, pos, modifierFlags, name,
                                                  std::move(finalParameters), returnType,
                                                  intrinsicKind));
}

std::string FunctionDeclaration::mangledName() const {
    const char* retAbbrev = this->returnType().abbreviatedName();
    std::vector<SkiaRsSkSLExprStrView> paramAbbrevs;
    paramAbbrevs.reserve(this->parameters().size());
    for (const Variable* p : this->parameters()) {
        paramAbbrevs.push_back(to_view(p->type().abbreviatedName()));
    }
    return take_string(skia_rs_sksl_expr_format_fn_mangled_name(
            to_view(this->name()),
            this->isBuiltin(),
            this->definition() != nullptr,
            this->isMain(),
            to_view(retAbbrev),
            paramAbbrevs.data(),
            paramAbbrevs.size()));
}

std::string FunctionDeclaration::description() const {
    std::string modDesc = fModifierFlags ? fModifierFlags.description() : std::string();
    std::string retDisplay = this->returnType().displayName();
    std::vector<std::string> paramStrs;
    paramStrs.reserve(this->parameters().size());
    std::vector<SkiaRsSkSLExprStrView> paramViews;
    paramViews.reserve(this->parameters().size());
    for (const Variable* p : this->parameters()) {
        paramStrs.push_back(p->description());
    }
    for (const std::string& s : paramStrs) {
        paramViews.push_back(to_view(s));
    }
    return take_string(skia_rs_sksl_expr_format_fn_decl_description(
            to_view(modDesc),
            to_view(retDisplay),
            to_view(this->name()),
            paramViews.data(),
            paramViews.size()));
}

bool FunctionDeclaration::matches(const FunctionDeclaration& f) const {
    if (this->name() != f.name()) {
        return false;
    }
    SkSpan<Variable* const> parameters = this->parameters();
    SkSpan<Variable* const> otherParameters = f.parameters();
    if (parameters.size() != otherParameters.size()) {
        return false;
    }
    for (size_t i = 0; i < parameters.size(); i++) {
        if (!parameters[i]->type().matches(otherParameters[i]->type())) {
            return false;
        }
    }
    return true;
}

bool FunctionDeclaration::determineFinalTypes(const ExpressionArray& arguments,
                                              ParamTypes* outParameterTypes,
                                              const Type** outReturnType) const {
    SkSpan<Variable* const> parameters = this->parameters();
    SkASSERT(SkToSizeT(arguments.size()) == parameters.size());

    outParameterTypes->reserve_exact(arguments.size());
    int genericIndex = -1;
    for (int i = 0; i < arguments.size(); i++) {
        const Type& parameterType = parameters[i]->type();
        if (!parameterType.isGeneric()) {
            outParameterTypes->push_back(&parameterType);
            continue;
        }
        if (genericIndex == -1) {
            genericIndex =
                    find_generic_index(arguments[i]->type(), parameterType, /*allowNarrowing=*/true);
            if (genericIndex == -1) {
                return false;
            }
        }
        outParameterTypes->push_back(parameterType.coercibleTypes()[genericIndex]);
    }
    const Type& returnType = this->returnType();
    if (returnType.isGeneric()) {
        if (genericIndex == -1) {
            return false;
        }
        *outReturnType = returnType.coercibleTypes()[genericIndex];
    } else {
        *outReturnType = &returnType;
    }
    return true;
}

// ============================================================================
// SkSLFunctionDefinition.cpp
// ============================================================================

static void append_rtadjust_fixup_to_vertex_main(const Context& context,
                                                 const FunctionDeclaration& /*decl*/,
                                                 Block& body) {
    if (const SkSL::Symbol* rtAdjust = context.fSymbolTable->find(Compiler::RTADJUST_NAME)) {
        struct AppendRTAdjustFixupHelper : public IRHelpers {
            AppendRTAdjustFixupHelper(const Context& ctx, const SkSL::Symbol* rtAdjust)
                    : IRHelpers(ctx)
                    , fRTAdjust(rtAdjust) {
                fSkPositionField = &fContext.fSymbolTable->find(Compiler::POSITION_NAME)
                                                         ->as<FieldSymbol>();
            }

            std::unique_ptr<Expression> Pos() const {
                return Field(&fSkPositionField->owner(), fSkPositionField->fieldIndex());
            }

            std::unique_ptr<Expression> Adjust() const {
                return fRTAdjust->instantiate(fContext, Position());
            }

            std::unique_ptr<Statement> makeFixupStmt() const {
                return Assign(
                        Pos(),
                        CtorXYZW(Add(Mul(Swizzle(Pos(), {SwizzleComponent::X, SwizzleComponent::Y}),
                                         Swizzle(Adjust(),
                                                 {SwizzleComponent::X, SwizzleComponent::Z})),
                                     Mul(Swizzle(Pos(), {SwizzleComponent::W, SwizzleComponent::W}),
                                         Swizzle(Adjust(),
                                                 {SwizzleComponent::Y, SwizzleComponent::W}))),
                                 Float(0.0),
                                 Swizzle(Pos(), {SwizzleComponent::W})));
            }

            const FieldSymbol* fSkPositionField;
            const SkSL::Symbol* fRTAdjust;
        };

        AppendRTAdjustFixupHelper helper(context, rtAdjust);
        body.children().push_back(helper.makeFixupStmt());
    }
}

std::unique_ptr<FunctionDefinition> FunctionDefinition::Convert(const Context& context,
                                                                Position pos,
                                                                const FunctionDeclaration& function,
                                                                std::unique_ptr<Statement> body) {
    class Finalizer : public ProgramWriter {
    public:
        Finalizer(const Context& context, const FunctionDeclaration& function, Position pos)
                : fContext(context)
                , fFunction(function)
                , fState(skia_rs_sksl_expr_finalizer_create(
                          ProgramConfig::IsVertex(context.fConfig->fKind) && function.isMain(),
                          !function.returnType().isVoid())) {
            for (const Variable* var : function.parameters()) {
                this->addLocalVariable(var, pos);
            }
        }

        ~Finalizer() override {
            skia_rs_sksl_expr_finalizer_destroy(fState);
        }

        void addLocalVariable(const Variable* var, Position pos) {
            bool isUnsized = var->type().isOrContainsUnsizedArray();
            size_t slots = isUnsized ? 0 : var->type().slotCount();
            SkiaRsSkSLExprString err{};
            if (!skia_rs_sksl_expr_finalizer_add_local(
                        fState,
                        isUnsized,
                        static_cast<int8_t>(var->storage()),
                        slots,
                        to_view(var->name()),
                        &err)) {
                fContext.fErrors->error(pos, take_string(err));
            } else {
                skia_rs_sksl_expr_free_string(err);
            }
        }

        void fuseVariableDeclarationsWithInitialization(std::unique_ptr<Statement>& stmt) {
            switch (stmt->kind()) {
                case Statement::Kind::kNop:
                case Statement::Kind::kBlock:
                    break;
                case Statement::Kind::kVarDeclaration:
                    if (VarDeclaration& decl = stmt->as<VarDeclaration>(); !decl.value()) {
                        fUninitializedVarDecl = &decl;
                        break;
                    }
                    [[fallthrough]];
                default:
                    fUninitializedVarDecl = nullptr;
                    break;
                case Statement::Kind::kExpression: {
                    if (fUninitializedVarDecl) {
                        VarDeclaration* vardecl = fUninitializedVarDecl;
                        fUninitializedVarDecl = nullptr;

                        std::unique_ptr<Expression>& nextExpr =
                                stmt->as<ExpressionStatement>().expression();
                        if (!nextExpr->is<BinaryExpression>()) {
                            break;
                        }
                        BinaryExpression& binaryExpr = nextExpr->as<BinaryExpression>();
                        if (binaryExpr.getOperator().kind() != OperatorKind::EQ) {
                            break;
                        }
                        Expression& leftExpr = *binaryExpr.left();
                        if (!leftExpr.is<VariableReference>()) {
                            break;
                        }
                        VariableReference& varRef = leftExpr.as<VariableReference>();
                        if (varRef.variable() != vardecl->var()) {
                            break;
                        }
                        if (Analysis::ContainsVariable(*binaryExpr.right(), *varRef.variable())) {
                            break;
                        }
                        vardecl->value() = std::move(binaryExpr.right());
                        stmt = Nop::Make();
                    }
                    break;
                }
            }
        }

        bool visitExpressionPtr(std::unique_ptr<Expression>&) override {
            return false;
        }

        bool visitStatementPtr(std::unique_ptr<Statement>& stmt) override {
            if (fContext.fConfig->fSettings.fOptimize) {
                this->fuseVariableDeclarationsWithInitialization(stmt);
            }

            switch (stmt->kind()) {
                case Statement::Kind::kVarDeclaration:
                    this->addLocalVariable(stmt->as<VarDeclaration>().var(), stmt->fPosition);
                    break;

                case Statement::Kind::kReturn: {
                    ReturnStatement& returnStmt = stmt->as<ReturnStatement>();
                    std::string retDisplay = fFunction.returnType().displayName();
                    SkiaRsSkSLExprString earlyErr{};
                    SkiaRsSkSLExprString valErr{};
                    int32_t action = skia_rs_sksl_expr_finalizer_check_return(
                            fState,
                            returnStmt.expression() != nullptr,
                            to_view(retDisplay),
                            &earlyErr,
                            &valErr);
                    if (earlyErr.len > 0) {
                        fContext.fErrors->error(stmt->fPosition, take_string(earlyErr));
                    } else {
                        skia_rs_sksl_expr_free_string(earlyErr);
                    }
                    if (action == 1) {  // CoerceExpression
                        skia_rs_sksl_expr_free_string(valErr);
                        returnStmt.setExpression(fFunction.returnType().coerceExpression(
                                std::move(returnStmt.expression()), fContext));
                    } else if (action == 2) {  // ClearExpressionErrorAtExpr
                        fContext.fErrors->error(returnStmt.expression()->fPosition,
                                                take_string(valErr));
                        returnStmt.setExpression(nullptr);
                    } else if (action == 3) {  // ErrorAtStmt
                        fContext.fErrors->error(returnStmt.fPosition, take_string(valErr));
                    } else {
                        skia_rs_sksl_expr_free_string(valErr);
                    }
                    break;
                }

                case Statement::Kind::kDo:
                case Statement::Kind::kFor: {
                    skia_rs_sksl_expr_finalizer_enter_loop(fState);
                    bool result = INHERITED::visitStatementPtr(stmt);
                    skia_rs_sksl_expr_finalizer_leave_loop(fState);
                    return result;
                }

                case Statement::Kind::kSwitch: {
                    skia_rs_sksl_expr_finalizer_enter_switch(fState);
                    bool result = INHERITED::visitStatementPtr(stmt);
                    skia_rs_sksl_expr_finalizer_leave_switch(fState);
                    return result;
                }

                case Statement::Kind::kBreak: {
                    SkiaRsSkSLExprString err{};
                    if (!skia_rs_sksl_expr_finalizer_check_break(fState, &err)) {
                        fContext.fErrors->error(stmt->fPosition, take_string(err));
                    } else {
                        skia_rs_sksl_expr_free_string(err);
                    }
                    break;
                }

                case Statement::Kind::kContinue: {
                    SkiaRsSkSLExprString err{};
                    if (!skia_rs_sksl_expr_finalizer_check_continue(fState, &err)) {
                        fContext.fErrors->error(stmt->fPosition, take_string(err));
                    } else {
                        skia_rs_sksl_expr_free_string(err);
                    }
                    break;
                }

                default:
                    break;
            }
            return INHERITED::visitStatementPtr(stmt);
        }

    private:
        const Context& fContext;
        const FunctionDeclaration& fFunction;
        SkiaRsFinalizerState* fState;
        VarDeclaration* fUninitializedVarDecl = nullptr;

        using INHERITED = ProgramWriter;
    };

    std::string fnDesc = function.description();
    bool isBracedBlock = body && body->is<Block>() && body->as<Block>().isScope();
    SkiaRsSkSLExprString err{};
    if (!skia_rs_sksl_expr_validate_fn_def_convert(
                function.isIntrinsic(),
                isBracedBlock,
                function.definition() != nullptr,
                to_view(function.name()),
                to_view(fnDesc),
                &err)) {
        context.fErrors->error(pos, take_string(err));
        return nullptr;
    }
    skia_rs_sksl_expr_free_string(err);

    Finalizer(context, function, pos).visitStatementPtr(body);
    if (function.isMain() && ProgramConfig::IsVertex(context.fConfig->fKind)) {
        append_rtadjust_fixup_to_vertex_main(context, function, body->as<Block>());
    }

    if (Analysis::CanExitWithoutReturningValue(function, *body)) {
        context.fErrors->error(
                body->fPosition,
                take_string(skia_rs_sksl_expr_format_can_exit_without_returning(
                        to_view(function.name()))));
    }

    return FunctionDefinition::Make(context, pos, function, std::move(body));
}

std::unique_ptr<FunctionDefinition> FunctionDefinition::Make(const Context& context,
                                                             Position pos,
                                                             const FunctionDeclaration& function,
                                                             std::unique_ptr<Statement> body) {
    SkASSERT(!function.isIntrinsic());
    SkASSERT(body && body->as<Block>().isScope());
    SkASSERT(!function.definition());

    return std::make_unique<FunctionDefinition>(pos, &function, std::move(body));
}

}  // namespace SkSL
