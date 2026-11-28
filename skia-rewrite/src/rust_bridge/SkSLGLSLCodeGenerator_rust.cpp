/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 3 Module P3.8 C++/Rust FFI bridge (Part 1 of 2 — `skia_sksl_codegen_sources`):
// Replaces:
//   src/sksl/codegen/SkSLGLSLCodeGenerator.cpp
//
// All GLSL code generation logic (headers, extensions, precision qualifiers,
// identifier escaping, layout/modifier formatting, operator precedence, all
// ShaderCaps workarounds and polyfills, builtin mapping, indentation) lives in
// `#![forbid(unsafe_code)]` Rust crate `skia-rs-sksl-glsl`.

#include "src/sksl/codegen/SkSLGLSLCodeGenerator.h"

#include "include/core/SkSpan.h"
#include "include/core/SkTypes.h"
#include "include/private/SkEnumBitMask.h"
#include "src/core/SkTHash.h"
#include "src/core/SkTraceEvent.h"
#include "src/sksl/SkSLAnalysis.h"
#include "src/sksl/SkSLBuiltinTypes.h"
#include "src/sksl/SkSLCompiler.h"
#include "src/sksl/SkSLContext.h"
#include "src/sksl/SkSLDefines.h"
#include "src/sksl/SkSLErrorReporter.h"
#include "src/sksl/SkSLGLSL.h"
#include "src/sksl/SkSLIntrinsicList.h"
#include "src/sksl/SkSLModule.h"
#include "src/sksl/SkSLOperator.h"
#include "src/sksl/SkSLOutputStream.h"
#include "src/sksl/SkSLPosition.h"
#include "src/sksl/SkSLProgramKind.h"
#include "src/sksl/SkSLProgramSettings.h"
#include "src/sksl/SkSLStringStream.h"
#include "src/sksl/SkSLUtil.h"
#include "src/sksl/codegen/SkSLCodeGenTypes.h"
#include "src/sksl/codegen/SkSLNativeShader.h"
#include "src/sksl/ir/SkSLBinaryExpression.h"
#include "src/sksl/ir/SkSLBlock.h"
#include "src/sksl/ir/SkSLConstructor.h"
#include "src/sksl/ir/SkSLConstructorArrayCast.h"
#include "src/sksl/ir/SkSLConstructorCompound.h"
#include "src/sksl/ir/SkSLConstructorDiagonalMatrix.h"
#include "src/sksl/ir/SkSLDoStatement.h"
#include "src/sksl/ir/SkSLExpression.h"
#include "src/sksl/ir/SkSLExpressionStatement.h"
#include "src/sksl/ir/SkSLExtension.h"
#include "src/sksl/ir/SkSLFieldAccess.h"
#include "src/sksl/ir/SkSLForStatement.h"
#include "src/sksl/ir/SkSLFunctionCall.h"
#include "src/sksl/ir/SkSLFunctionDeclaration.h"
#include "src/sksl/ir/SkSLFunctionDefinition.h"
#include "src/sksl/ir/SkSLFunctionPrototype.h"
#include "src/sksl/ir/SkSLIRNode.h"
#include "src/sksl/ir/SkSLIfStatement.h"
#include "src/sksl/ir/SkSLIndexExpression.h"
#include "src/sksl/ir/SkSLInterfaceBlock.h"
#include "src/sksl/ir/SkSLLayout.h"
#include "src/sksl/ir/SkSLLiteral.h"
#include "src/sksl/ir/SkSLModifierFlags.h"
#include "src/sksl/ir/SkSLModifiersDeclaration.h"
#include "src/sksl/ir/SkSLPostfixExpression.h"
#include "src/sksl/ir/SkSLPrefixExpression.h"
#include "src/sksl/ir/SkSLProgram.h"
#include "src/sksl/ir/SkSLProgramElement.h"
#include "src/sksl/ir/SkSLReturnStatement.h"
#include "src/sksl/ir/SkSLSetting.h"
#include "src/sksl/ir/SkSLStatement.h"
#include "src/sksl/ir/SkSLStructDefinition.h"
#include "src/sksl/ir/SkSLSwitchCase.h"
#include "src/sksl/ir/SkSLSwitchStatement.h"
#include "src/sksl/ir/SkSLSwizzle.h"
#include "src/sksl/ir/SkSLTernaryExpression.h"
#include "src/sksl/ir/SkSLType.h"
#include "src/sksl/ir/SkSLVarDeclarations.h"
#include "src/sksl/ir/SkSLVariable.h"
#include "src/sksl/ir/SkSLVariableReference.h"
#include "src/sksl/spirv.h"

#include <cstddef>
#include <cstdint>
#include <cstring>
#include <limits>
#include <string>
#include <string_view>
#include <vector>

namespace {

constexpr uint32_t kInvalidId = std::numeric_limits<uint32_t>::max();

// ============================================================================
// Shared #[repr(C)] FFI Structs (verified below with compile-time static_asserts)
// ============================================================================

struct SkiaRsLayout {
    int32_t flags;
    int32_t location;
    int32_t offset;
    int32_t binding;
    int32_t texture;
    int32_t sampler;
    int32_t index;
    int32_t set;
    int32_t builtin;
    int32_t input_attachment_index;
    int32_t local_size_x;
    int32_t local_size_y;
    int32_t local_size_z;
};

struct SkiaRsPosition {
    int32_t start_offset;
    int32_t end_offset;
};

struct SkiaRsGlslSettings {
    int8_t kind;
    bool frag_color_is_in_out;
    bool force_high_precision;
    bool sharpen_textures;
    bool force_no_rt_flip;
    bool optimize;
    uint8_t rt_flip_uniform;
    uint8_t pretty_print;
};

struct SkiaRsFieldDesc {
    const uint8_t* name_ptr;
    size_t name_len;
    SkiaRsLayout layout;
    int32_t modifier_flags;
    uint32_t type_id;
    uint32_t _pad;
};

struct SkiaRsTypeDesc {
    const uint8_t* name_ptr;
    size_t name_len;
    const uint8_t* display_name_ptr;
    size_t display_name_len;
    uint32_t resolved_type;
    uint32_t component_type;
    int32_t columns;
    int32_t rows;
    int32_t dimensions;
    int8_t type_kind;
    int8_t number_kind;
    uint8_t builtin_tag;
    bool is_effect_child;
    bool is_opaque;
    uint8_t _pad[7];
};

struct SkiaRsVarDesc {
    const uint8_t* name_ptr;
    size_t name_len;
    const uint8_t* mangled_name_ptr;
    size_t mangled_name_len;
    SkiaRsLayout layout;
    uint32_t type_id;
    int32_t modifier_flags;
    bool is_builtin;
    uint8_t _pad[3];
};

struct SkiaRsFuncDeclDesc {
    const uint8_t* name_ptr;
    size_t name_len;
    const uint8_t* mangled_name_ptr;
    size_t mangled_name_len;
    uint32_t return_type;
    int32_t modifier_flags;
    uint32_t main_coords_param;
    uint32_t main_input_color_param;
    uint32_t main_dest_color_param;
    int8_t module_type;
    int8_t intrinsic_kind;
    bool is_main;
    uint8_t _pad;
};

struct SkiaRsExprDesc {
    const uint8_t* text_ptr;
    size_t text_len;
    int64_t int_val;
    float float_val;
    uint32_t expr_type;
    uint32_t aux_type_or_func;
    uint32_t a;
    uint32_t b;
    uint32_t c;
    SkiaRsPosition pos;
    uint8_t kind;
    uint8_t op;
    int8_t owner_kind;
    bool flag;
    uint8_t _pad[4];
};

struct SkiaRsSwitchCaseDesc {
    int64_t value;
    uint32_t stmt;
    bool is_default;
    uint8_t _pad[3];
};

struct SkiaRsStmtDesc {
    size_t opaque_decl_ptr;
    uint32_t a;
    uint32_t b;
    uint32_t c;
    uint32_t d;
    int32_t array_size;
    SkiaRsPosition pos;
    uint8_t kind;
    bool is_empty;
    bool flag;
    uint8_t _pad;
};

struct SkiaRsElementDesc {
    const uint8_t* name_ptr;
    size_t name_len;
    const uint8_t* instance_ptr;
    size_t instance_len;
    SkiaRsLayout layout;
    uint32_t a;
    uint32_t b;
    int32_t modifier_flags;
    int32_t array_size;
    uint8_t kind;
    uint8_t _pad[3];
};

struct SkiaRsShaderCaps {
    const uint8_t* version_decl_ptr;
    size_t version_decl_len;
    const uint8_t* shader_derivative_ext_ptr;
    size_t shader_derivative_ext_len;
    const uint8_t* external_texture_ext_ptr;
    size_t external_texture_ext_len;
    const uint8_t* second_external_texture_ext_ptr;
    size_t second_external_texture_ext_len;
    const uint8_t* fb_fetch_color_name_ptr;
    size_t fb_fetch_color_name_len;
    int32_t glsl_generation;
    bool uses_precision_modifiers;
    bool dual_source_blending_support;
    bool shader_derivative_support;
    bool external_texture_support;
    bool builtin_fma_support;
    bool builtin_determinant_support;
    bool can_use_void_in_sequence_expressions;
    bool can_use_min_and_abs_together;
    bool can_use_fract_for_negative_values;
    bool must_force_negated_atan_param_to_float;
    bool must_force_negated_ldexp_param_to_multiply;
    bool can_use_frag_coord;
    bool rewrite_switch_statements;
    bool no_default_precision_for_external_samplers;
    bool rewrite_matrix_comparisons;
    bool remove_const_from_function_parameters;
    bool float_is_32_bits;
    bool integer_support;
    bool atan2_implemented_as_atan_y_over_x;
    bool must_do_op_between_floor_and_abs;
    bool must_guard_division_even_after_explicit_zero_check;
    bool rewrite_matrix_vector_multiply;
    bool perlin_noise_rounding_fix;
    uint8_t _pad[5];
};

enum class FfiExprKind : uint8_t {
    Binary = 0,
    ChildCall = 1,
    ConstructorArrayCast = 2,
    ConstructorCompound = 3,
    ConstructorDiagonalMatrix = 4,
    ConstructorAny = 5,
    ConstructorCast = 6,
    Empty = 7,
    FieldAccess = 8,
    FunctionCall = 9,
    Index = 10,
    LiteralBool = 11,
    LiteralInt = 12,
    LiteralFloat = 13,
    Postfix = 14,
    Prefix = 15,
    Setting = 16,
    Swizzle = 17,
    Ternary = 18,
    VariableReference = 19,
};

enum class FfiStmtKind : uint8_t {
    Block = 0,
    Break = 1,
    Continue = 2,
    Discard = 3,
    Do = 4,
    Expression = 5,
    For = 6,
    If = 7,
    Nop = 8,
    Return = 9,
    Switch = 10,
    VarDeclaration = 11,
};

enum class FfiElementKind : uint8_t {
    Extension = 0,
    Function = 1,
    FunctionPrototype = 2,
    GlobalVar = 3,
    InterfaceBlock = 4,
    Modifiers = 5,
    StructDefinition = 6,
};

enum class FfiBuiltinTypeTag : uint8_t {
    None = 0,
    Float = 1,
    Half = 2,
    Int = 3,
    Short = 4,
    UInt = 5,
    UShort = 6,
    Bool = 7,
    FloatLiteral = 8,
    IntLiteral = 9,
    SamplerExternalOES = 10,
    Sampler2DRect = 11,
};

// ============================================================================
// Mandatory Compile-Time static_asserts Verifying Every Shared Enum & Struct
// ============================================================================

// GLSLGeneration
static_assert(static_cast<int32_t>(SkSL::GLSLGeneration::k110) == 0);
static_assert(static_cast<int32_t>(SkSL::GLSLGeneration::k100es) == 0);
static_assert(static_cast<int32_t>(SkSL::GLSLGeneration::k130) == 1);
static_assert(static_cast<int32_t>(SkSL::GLSLGeneration::k140) == 2);
static_assert(static_cast<int32_t>(SkSL::GLSLGeneration::k150) == 3);
static_assert(static_cast<int32_t>(SkSL::GLSLGeneration::k330) == 4);
static_assert(static_cast<int32_t>(SkSL::GLSLGeneration::k300es) == 4);
static_assert(static_cast<int32_t>(SkSL::GLSLGeneration::k400) == 5);
static_assert(static_cast<int32_t>(SkSL::GLSLGeneration::k420) == 6);
static_assert(static_cast<int32_t>(SkSL::GLSLGeneration::k310es) == 7);
static_assert(static_cast<int32_t>(SkSL::GLSLGeneration::k320es) == 8);

// PrettyPrint
static_assert(sizeof(SkSL::PrettyPrint) == 1);
static_assert(static_cast<uint8_t>(SkSL::PrettyPrint::kNo) == 0);
static_assert(static_cast<uint8_t>(SkSL::PrettyPrint::kYes) == 1);

// ProgramKind
static_assert(sizeof(SkSL::ProgramKind) == 1);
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

// ModuleType
static_assert(sizeof(SkSL::ModuleType) == 1);
static_assert(static_cast<int8_t>(SkSL::ModuleType::program) == 0);
static_assert(static_cast<int8_t>(SkSL::ModuleType::unknown) == 1);
static_assert(static_cast<int8_t>(SkSL::ModuleType::sksl_shared) == 2);
static_assert(static_cast<int8_t>(SkSL::ModuleType::sksl_graphite_vert) == 10);

// OperatorKind
static_assert(sizeof(SkSL::OperatorKind) == 1);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::PLUS) == 0);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::MINUS) == 1);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::STAR) == 2);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::SLASH) == 3);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::PERCENT) == 4);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::SHL) == 5);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::SHR) == 6);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::LOGICALNOT) == 7);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::LOGICALAND) == 8);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::LOGICALOR) == 9);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::LOGICALXOR) == 10);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::BITWISENOT) == 11);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::BITWISEAND) == 12);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::BITWISEOR) == 13);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::BITWISEXOR) == 14);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::EQ) == 15);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::EQEQ) == 16);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::NEQ) == 17);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::LT) == 18);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::GT) == 19);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::LTEQ) == 20);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::GTEQ) == 21);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::PLUSEQ) == 22);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::MINUSEQ) == 23);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::STAREQ) == 24);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::SLASHEQ) == 25);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::PERCENTEQ) == 26);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::SHLEQ) == 27);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::SHREQ) == 28);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::BITWISEANDEQ) == 29);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::BITWISEOREQ) == 30);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::BITWISEXOREQ) == 31);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::PLUSPLUS) == 32);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::MINUSMINUS) == 33);
static_assert(static_cast<uint8_t>(SkSL::OperatorKind::COMMA) == 34);

// OperatorPrecedence
static_assert(sizeof(SkSL::OperatorPrecedence) == 1);
static_assert(static_cast<uint8_t>(SkSL::OperatorPrecedence::kParentheses) == 1);
static_assert(static_cast<uint8_t>(SkSL::OperatorPrecedence::kPostfix) == 2);
static_assert(static_cast<uint8_t>(SkSL::OperatorPrecedence::kPrefix) == 3);
static_assert(static_cast<uint8_t>(SkSL::OperatorPrecedence::kMultiplicative) == 4);
static_assert(static_cast<uint8_t>(SkSL::OperatorPrecedence::kAdditive) == 5);
static_assert(static_cast<uint8_t>(SkSL::OperatorPrecedence::kShift) == 6);
static_assert(static_cast<uint8_t>(SkSL::OperatorPrecedence::kRelational) == 7);
static_assert(static_cast<uint8_t>(SkSL::OperatorPrecedence::kEquality) == 8);
static_assert(static_cast<uint8_t>(SkSL::OperatorPrecedence::kBitwiseAnd) == 9);
static_assert(static_cast<uint8_t>(SkSL::OperatorPrecedence::kBitwiseXor) == 10);
static_assert(static_cast<uint8_t>(SkSL::OperatorPrecedence::kBitwiseOr) == 11);
static_assert(static_cast<uint8_t>(SkSL::OperatorPrecedence::kLogicalAnd) == 12);
static_assert(static_cast<uint8_t>(SkSL::OperatorPrecedence::kLogicalXor) == 13);
static_assert(static_cast<uint8_t>(SkSL::OperatorPrecedence::kLogicalOr) == 14);
static_assert(static_cast<uint8_t>(SkSL::OperatorPrecedence::kTernary) == 15);
static_assert(static_cast<uint8_t>(SkSL::OperatorPrecedence::kAssignment) == 16);
static_assert(static_cast<uint8_t>(SkSL::OperatorPrecedence::kSequence) == 17);
static_assert(static_cast<uint8_t>(SkSL::OperatorPrecedence::kExpression) == 17);
static_assert(static_cast<uint8_t>(SkSL::OperatorPrecedence::kStatement) == 18);

// IntrinsicKind
static_assert(sizeof(SkSL::IntrinsicKind) == 1);
static_assert(static_cast<int8_t>(SkSL::kNotIntrinsic) == -1);
static_assert(static_cast<int8_t>(SkSL::k_abs_IntrinsicKind) == 0);
static_assert(static_cast<int8_t>(SkSL::k_atan_IntrinsicKind) == 8);
static_assert(static_cast<int8_t>(SkSL::k_determinant_IntrinsicKind) == 21);
static_assert(static_cast<int8_t>(SkSL::k_dFdx_IntrinsicKind) == 22);
static_assert(static_cast<int8_t>(SkSL::k_dFdy_IntrinsicKind) == 23);
static_assert(static_cast<int8_t>(SkSL::k_fma_IntrinsicKind) == 36);
static_assert(static_cast<int8_t>(SkSL::k_fract_IntrinsicKind) == 37);
static_assert(static_cast<int8_t>(SkSL::k_fromLinearSrgb_IntrinsicKind) == 39);
static_assert(static_cast<int8_t>(SkSL::k_fwidth_IntrinsicKind) == 40);
static_assert(static_cast<int8_t>(SkSL::k_inversesqrt_IntrinsicKind) == 44);
static_assert(static_cast<int8_t>(SkSL::k_inverse_IntrinsicKind) == 45);
static_assert(static_cast<int8_t>(SkSL::k_ldexp_IntrinsicKind) == 48);
static_assert(static_cast<int8_t>(SkSL::k_min_IntrinsicKind) == 57);
static_assert(static_cast<int8_t>(SkSL::k_sample_IntrinsicKind) == 76);
static_assert(static_cast<int8_t>(SkSL::k_sampleGrad_IntrinsicKind) == 77);
static_assert(static_cast<int8_t>(SkSL::k_sampleLod_IntrinsicKind) == 78);
static_assert(static_cast<int8_t>(SkSL::k_saturate_IntrinsicKind) == 79);
static_assert(static_cast<int8_t>(SkSL::k_toLinearSrgb_IntrinsicKind) == 106);
static_assert(static_cast<int8_t>(SkSL::k_transpose_IntrinsicKind) == 107);
static_assert(static_cast<int8_t>(SkSL::k_workgroupUniformLoad_IntrinsicKind) == 116);

// Type::TypeKind
static_assert(sizeof(SkSL::Type::TypeKind) == 1);
static_assert(static_cast<int8_t>(SkSL::Type::TypeKind::kArray) == 0);
static_assert(static_cast<int8_t>(SkSL::Type::TypeKind::kAtomic) == 1);
static_assert(static_cast<int8_t>(SkSL::Type::TypeKind::kGeneric) == 2);
static_assert(static_cast<int8_t>(SkSL::Type::TypeKind::kLiteral) == 3);
static_assert(static_cast<int8_t>(SkSL::Type::TypeKind::kMatrix) == 4);
static_assert(static_cast<int8_t>(SkSL::Type::TypeKind::kOther) == 5);
static_assert(static_cast<int8_t>(SkSL::Type::TypeKind::kSampler) == 6);
static_assert(static_cast<int8_t>(SkSL::Type::TypeKind::kSeparateSampler) == 7);
static_assert(static_cast<int8_t>(SkSL::Type::TypeKind::kScalar) == 8);
static_assert(static_cast<int8_t>(SkSL::Type::TypeKind::kStruct) == 9);
static_assert(static_cast<int8_t>(SkSL::Type::TypeKind::kTexture) == 10);
static_assert(static_cast<int8_t>(SkSL::Type::TypeKind::kVector) == 11);
static_assert(static_cast<int8_t>(SkSL::Type::TypeKind::kVoid) == 12);
static_assert(static_cast<int8_t>(SkSL::Type::TypeKind::kColorFilter) == 13);
static_assert(static_cast<int8_t>(SkSL::Type::TypeKind::kShader) == 14);
static_assert(static_cast<int8_t>(SkSL::Type::TypeKind::kBlender) == 15);
static_assert(SkSL::Type::kUnsizedArray == -1);

// Type::NumberKind
static_assert(sizeof(SkSL::Type::NumberKind) == 1);
static_assert(static_cast<int8_t>(SkSL::Type::NumberKind::kFloat) == 0);
static_assert(static_cast<int8_t>(SkSL::Type::NumberKind::kSigned) == 1);
static_assert(static_cast<int8_t>(SkSL::Type::NumberKind::kUnsigned) == 2);
static_assert(static_cast<int8_t>(SkSL::Type::NumberKind::kBoolean) == 3);
static_assert(static_cast<int8_t>(SkSL::Type::NumberKind::kNonnumeric) == 4);

// SpvDim
static_assert(static_cast<int32_t>(SpvDim1D) == 0);
static_assert(static_cast<int32_t>(SpvDim2D) == 1);
static_assert(static_cast<int32_t>(SpvDim3D) == 2);
static_assert(static_cast<int32_t>(SpvDimCube) == 3);
static_assert(static_cast<int32_t>(SpvDimRect) == 4);
static_assert(static_cast<int32_t>(SpvDimBuffer) == 5);
static_assert(static_cast<int32_t>(SpvDimSubpassData) == 6);
static_assert(static_cast<int32_t>(SpvDimTileImageDataEXT) == 4173);
static_assert(static_cast<int32_t>(SpvDimMax) == 0x7fffffff);

// FieldAccess::OwnerKind
static_assert(sizeof(SkSL::FieldAccess::OwnerKind) == 1);
static_assert(static_cast<int8_t>(SkSL::FieldAccess::OwnerKind::kDefault) == 0);
static_assert(static_cast<int8_t>(SkSL::FieldAccess::OwnerKind::kAnonymousInterfaceBlock) == 1);

// SwizzleComponent
static_assert(static_cast<int8_t>(SkSL::SwizzleComponent::X) == 0);
static_assert(static_cast<int8_t>(SkSL::SwizzleComponent::W) == 3);
static_assert(static_cast<int8_t>(SkSL::SwizzleComponent::R) == 4);
static_assert(static_cast<int8_t>(SkSL::SwizzleComponent::S) == 8);
static_assert(static_cast<int8_t>(SkSL::SwizzleComponent::UL) == 12);
static_assert(static_cast<int8_t>(SkSL::SwizzleComponent::ZERO) == 16);
static_assert(static_cast<int8_t>(SkSL::SwizzleComponent::ONE) == 17);

// ModifierFlag
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kNone) == 0);
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kFlat) == (1 << 0));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kNoPerspective) == (1 << 1));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kConst) == (1 << 2));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kUniform) == (1 << 3));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kIn) == (1 << 4));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kOut) == (1 << 5));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kReadOnly) == (1 << 9));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kWriteOnly) == (1 << 10));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kBuffer) == (1 << 11));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kInline) == (1 << 17));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kNoInline) == (1 << 18));

// LayoutFlag
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kNone) == 0);
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kOriginUpperLeft) == (1 << 0));
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kPushConstant) == (1 << 1));
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kBlendSupportAllEquations) == (1 << 2));
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kColor) == (1 << 3));
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kLocation) == (1 << 4));
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kOffset) == (1 << 5));
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kBinding) == (1 << 6));
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kTexture) == (1 << 7));
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kSampler) == (1 << 8));
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kIndex) == (1 << 9));
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kSet) == (1 << 10));
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kBuiltin) == (1 << 11));
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kInputAttachmentIndex) == (1 << 12));
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kVulkan) == (1 << 13));
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kMetal) == (1 << 14));
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kWebGPU) == (1 << 15));
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kDirect3D) == (1 << 16));
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kRGBA8) == (1 << 17));
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kRGBA32F) == (1 << 18));
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kR32F) == (1 << 19));
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kLocalSizeX) == (1 << 20));
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kLocalSizeY) == (1 << 21));
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kLocalSizeZ) == (1 << 22));

// ProgramInterface::RTFlip & Builtin IDs
static_assert(SkSL::Program::Interface::kRTFlip_None == 0);
static_assert(SkSL::Program::Interface::kRTFlip_FragCoord == 1);
static_assert(SkSL::Program::Interface::kRTFlip_Clockwise == 2);
static_assert(SkSL::Program::Interface::kRTFlip_Derivative == 4);
static_assert(SK_POSITION_BUILTIN == 0);
static_assert(SK_POINTSIZE_BUILTIN == 1);
static_assert(SK_FRAGCOORD_BUILTIN == 15);
static_assert(SK_CLOCKWISE_BUILTIN == 17);
static_assert(SK_SAMPLEMASKIN_BUILTIN == 20);
static_assert(SK_VERTEXID_BUILTIN == 42);
static_assert(SK_INSTANCEID_BUILTIN == 43);
static_assert(SK_FRAGCOLOR_BUILTIN == 10001);
static_assert(SK_LASTFRAGCOLOR_BUILTIN == 10008);
static_assert(SK_SECONDARYFRAGCOLOR_BUILTIN == 10012);
static_assert(SK_SAMPLEMASK_BUILTIN == 10020);

// Struct size and field offset static_asserts (matching Rust #[repr(C)])
static_assert(sizeof(SkiaRsLayout) == 52);
static_assert(offsetof(SkiaRsLayout, flags) == 0);
static_assert(offsetof(SkiaRsLayout, location) == 4);
static_assert(offsetof(SkiaRsLayout, offset) == 8);
static_assert(offsetof(SkiaRsLayout, binding) == 12);
static_assert(offsetof(SkiaRsLayout, texture) == 16);
static_assert(offsetof(SkiaRsLayout, sampler) == 20);
static_assert(offsetof(SkiaRsLayout, index) == 24);
static_assert(offsetof(SkiaRsLayout, set) == 28);
static_assert(offsetof(SkiaRsLayout, builtin) == 32);
static_assert(offsetof(SkiaRsLayout, input_attachment_index) == 36);
static_assert(offsetof(SkiaRsLayout, local_size_x) == 40);
static_assert(offsetof(SkiaRsLayout, local_size_y) == 44);
static_assert(offsetof(SkiaRsLayout, local_size_z) == 48);

static_assert(sizeof(SkiaRsPosition) == 8);
static_assert(offsetof(SkiaRsPosition, start_offset) == 0);
static_assert(offsetof(SkiaRsPosition, end_offset) == 4);

static_assert(sizeof(SkiaRsGlslSettings) == 8);
static_assert(offsetof(SkiaRsGlslSettings, kind) == 0);
static_assert(offsetof(SkiaRsGlslSettings, frag_color_is_in_out) == 1);
static_assert(offsetof(SkiaRsGlslSettings, force_high_precision) == 2);
static_assert(offsetof(SkiaRsGlslSettings, sharpen_textures) == 3);
static_assert(offsetof(SkiaRsGlslSettings, force_no_rt_flip) == 4);
static_assert(offsetof(SkiaRsGlslSettings, optimize) == 5);
static_assert(offsetof(SkiaRsGlslSettings, rt_flip_uniform) == 6);
static_assert(offsetof(SkiaRsGlslSettings, pretty_print) == 7);

static_assert(sizeof(SkiaRsFieldDesc) == 80);
static_assert(offsetof(SkiaRsFieldDesc, name_ptr) == 0);
static_assert(offsetof(SkiaRsFieldDesc, name_len) == 8);
static_assert(offsetof(SkiaRsFieldDesc, layout) == 16);
static_assert(offsetof(SkiaRsFieldDesc, modifier_flags) == 68);
static_assert(offsetof(SkiaRsFieldDesc, type_id) == 72);

static_assert(sizeof(SkiaRsTypeDesc) == 64);
static_assert(offsetof(SkiaRsTypeDesc, name_ptr) == 0);
static_assert(offsetof(SkiaRsTypeDesc, display_name_ptr) == 16);
static_assert(offsetof(SkiaRsTypeDesc, resolved_type) == 32);
static_assert(offsetof(SkiaRsTypeDesc, component_type) == 36);
static_assert(offsetof(SkiaRsTypeDesc, columns) == 40);
static_assert(offsetof(SkiaRsTypeDesc, rows) == 44);
static_assert(offsetof(SkiaRsTypeDesc, dimensions) == 48);
static_assert(offsetof(SkiaRsTypeDesc, type_kind) == 52);
static_assert(offsetof(SkiaRsTypeDesc, number_kind) == 53);
static_assert(offsetof(SkiaRsTypeDesc, builtin_tag) == 54);
static_assert(offsetof(SkiaRsTypeDesc, is_effect_child) == 55);
static_assert(offsetof(SkiaRsTypeDesc, is_opaque) == 56);

static_assert(sizeof(SkiaRsVarDesc) == 96);
static_assert(offsetof(SkiaRsVarDesc, name_ptr) == 0);
static_assert(offsetof(SkiaRsVarDesc, mangled_name_ptr) == 16);
static_assert(offsetof(SkiaRsVarDesc, layout) == 32);
static_assert(offsetof(SkiaRsVarDesc, type_id) == 84);
static_assert(offsetof(SkiaRsVarDesc, modifier_flags) == 88);
static_assert(offsetof(SkiaRsVarDesc, is_builtin) == 92);

static_assert(sizeof(SkiaRsFuncDeclDesc) == 56);
static_assert(offsetof(SkiaRsFuncDeclDesc, name_ptr) == 0);
static_assert(offsetof(SkiaRsFuncDeclDesc, mangled_name_ptr) == 16);
static_assert(offsetof(SkiaRsFuncDeclDesc, return_type) == 32);
static_assert(offsetof(SkiaRsFuncDeclDesc, modifier_flags) == 36);
static_assert(offsetof(SkiaRsFuncDeclDesc, main_coords_param) == 40);
static_assert(offsetof(SkiaRsFuncDeclDesc, main_input_color_param) == 44);
static_assert(offsetof(SkiaRsFuncDeclDesc, main_dest_color_param) == 48);
static_assert(offsetof(SkiaRsFuncDeclDesc, module_type) == 52);
static_assert(offsetof(SkiaRsFuncDeclDesc, intrinsic_kind) == 53);
static_assert(offsetof(SkiaRsFuncDeclDesc, is_main) == 54);

static_assert(sizeof(SkiaRsExprDesc) == 64);
static_assert(offsetof(SkiaRsExprDesc, text_ptr) == 0);
static_assert(offsetof(SkiaRsExprDesc, int_val) == 16);
static_assert(offsetof(SkiaRsExprDesc, float_val) == 24);
static_assert(offsetof(SkiaRsExprDesc, expr_type) == 28);
static_assert(offsetof(SkiaRsExprDesc, aux_type_or_func) == 32);
static_assert(offsetof(SkiaRsExprDesc, a) == 36);
static_assert(offsetof(SkiaRsExprDesc, b) == 40);
static_assert(offsetof(SkiaRsExprDesc, c) == 44);
static_assert(offsetof(SkiaRsExprDesc, pos) == 48);
static_assert(offsetof(SkiaRsExprDesc, kind) == 56);
static_assert(offsetof(SkiaRsExprDesc, op) == 57);
static_assert(offsetof(SkiaRsExprDesc, owner_kind) == 58);
static_assert(offsetof(SkiaRsExprDesc, flag) == 59);

static_assert(sizeof(SkiaRsSwitchCaseDesc) == 16);
static_assert(offsetof(SkiaRsSwitchCaseDesc, value) == 0);
static_assert(offsetof(SkiaRsSwitchCaseDesc, stmt) == 8);
static_assert(offsetof(SkiaRsSwitchCaseDesc, is_default) == 12);

static_assert(sizeof(SkiaRsStmtDesc) == 40);
static_assert(offsetof(SkiaRsStmtDesc, opaque_decl_ptr) == 0);
static_assert(offsetof(SkiaRsStmtDesc, a) == 8);
static_assert(offsetof(SkiaRsStmtDesc, b) == 12);
static_assert(offsetof(SkiaRsStmtDesc, c) == 16);
static_assert(offsetof(SkiaRsStmtDesc, d) == 20);
static_assert(offsetof(SkiaRsStmtDesc, array_size) == 24);
static_assert(offsetof(SkiaRsStmtDesc, pos) == 28);
static_assert(offsetof(SkiaRsStmtDesc, kind) == 36);
static_assert(offsetof(SkiaRsStmtDesc, is_empty) == 37);
static_assert(offsetof(SkiaRsStmtDesc, flag) == 38);

static_assert(sizeof(SkiaRsElementDesc) == 104);
static_assert(offsetof(SkiaRsElementDesc, name_ptr) == 0);
static_assert(offsetof(SkiaRsElementDesc, instance_ptr) == 16);
static_assert(offsetof(SkiaRsElementDesc, layout) == 32);
static_assert(offsetof(SkiaRsElementDesc, a) == 84);
static_assert(offsetof(SkiaRsElementDesc, b) == 88);
static_assert(offsetof(SkiaRsElementDesc, modifier_flags) == 92);
static_assert(offsetof(SkiaRsElementDesc, array_size) == 96);
static_assert(offsetof(SkiaRsElementDesc, kind) == 100);

static_assert(sizeof(SkiaRsShaderCaps) == 112);
static_assert(offsetof(SkiaRsShaderCaps, version_decl_ptr) == 0);
static_assert(offsetof(SkiaRsShaderCaps, shader_derivative_ext_ptr) == 16);
static_assert(offsetof(SkiaRsShaderCaps, external_texture_ext_ptr) == 32);
static_assert(offsetof(SkiaRsShaderCaps, second_external_texture_ext_ptr) == 48);
static_assert(offsetof(SkiaRsShaderCaps, fb_fetch_color_name_ptr) == 64);
static_assert(offsetof(SkiaRsShaderCaps, glsl_generation) == 80);
static_assert(offsetof(SkiaRsShaderCaps, uses_precision_modifiers) == 84);
static_assert(offsetof(SkiaRsShaderCaps, perlin_noise_rounding_fix) == 106);

// ============================================================================
// Extern "C" Declarations (implemented in skia-rs-ffi/src/sksl_glsl.rs)
// ============================================================================

using FfiStringCallback = void (*)(void* ctx, const uint8_t* ptr, size_t len);
using FfiErrorCallback = void (*)(void* ctx,
                                  int32_t start_offset,
                                  int32_t end_offset,
                                  const uint8_t* msg_ptr,
                                  size_t msg_len);

extern "C" {
void* skia_rs_sksl_glsl_program_new();
void skia_rs_sksl_glsl_program_free(void* prog);
uint32_t skia_rs_sksl_glsl_add_type(void* prog,
                                    const SkiaRsTypeDesc* desc,
                                    const SkiaRsFieldDesc* fields,
                                    size_t field_count);
uint32_t skia_rs_sksl_glsl_add_var(void* prog, const SkiaRsVarDesc* desc);
uint32_t skia_rs_sksl_glsl_add_func(void* prog,
                                    const SkiaRsFuncDeclDesc* desc,
                                    const uint32_t* params,
                                    size_t param_count);
uint32_t skia_rs_sksl_glsl_add_expr(void* prog,
                                    const SkiaRsExprDesc* desc,
                                    const uint32_t* children,
                                    size_t child_count,
                                    const int8_t* swizzle,
                                    size_t swizzle_count);
uint32_t skia_rs_sksl_glsl_add_stmt(void* prog,
                                    const SkiaRsStmtDesc* desc,
                                    const uint32_t* children,
                                    size_t child_count,
                                    const SkiaRsSwitchCaseDesc* cases,
                                    size_t case_count);
uint32_t skia_rs_sksl_glsl_add_element(void* prog,
                                       const SkiaRsElementDesc* desc,
                                       const uint32_t* body_children,
                                       size_t body_count,
                                       bool is_shared);
bool skia_rs_sksl_glsl_generate(const void* prog,
                                const SkiaRsShaderCaps* caps,
                                const SkiaRsGlslSettings* settings,
                                void* ctx,
                                FfiStringCallback on_output,
                                FfiErrorCallback on_error);
}

// ============================================================================
// Thin AST Lowering Helper (no codegen logic — pure IR serialization to Rust)
// ============================================================================

inline SkiaRsLayout pack_layout(const SkSL::Layout& l) {
    SkiaRsLayout out{};
    out.flags = l.fFlags.value();
    out.location = l.fLocation;
    out.offset = l.fOffset;
    out.binding = l.fBinding;
    out.texture = l.fTexture;
    out.sampler = l.fSampler;
    out.index = l.fIndex;
    out.set = l.fSet;
    out.builtin = l.fBuiltin;
    out.input_attachment_index = l.fInputAttachmentIndex;
    out.local_size_x = l.fLocalSizeX;
    out.local_size_y = l.fLocalSizeY;
    out.local_size_z = l.fLocalSizeZ;
    return out;
}

inline SkiaRsPosition pack_pos(SkSL::Position p) {
    if (!p.valid()) {
        return {-1, 0};
    }
    return {p.startOffset(), p.endOffset()};
}

inline void pack_cstr(const char* s, const uint8_t*& ptr, size_t& len) {
    if (s == nullptr) {
        ptr = nullptr;
        len = 0;
    } else {
        ptr = reinterpret_cast<const uint8_t*>(s);
        len = std::strlen(s);
    }
}

class GlslProgramLowerer {
public:
    GlslProgramLowerer(const SkSL::Program& program, const SkSL::ShaderCaps* caps, void* rustProg)
            : fProgram(program)
            , fTypes(program.fContext->fTypes)
            , fCaps(caps)
            , fRustProg(rustProg) {}

    void lowerAll() {
        for (const SkSL::ProgramElement* e : fProgram.fSharedElements) {
            this->lowerElement(*e, /*isShared=*/true);
        }
        for (const std::unique_ptr<SkSL::ProgramElement>& e : fProgram.fOwnedElements) {
            this->lowerElement(*e, /*isShared=*/false);
        }
    }

private:
    FfiBuiltinTypeTag classifyBuiltinType(const SkSL::Type& t) const {
        if (t.matches(*fTypes.fFloat)) return FfiBuiltinTypeTag::Float;
        if (t.matches(*fTypes.fHalf)) return FfiBuiltinTypeTag::Half;
        if (t.matches(*fTypes.fInt)) return FfiBuiltinTypeTag::Int;
        if (t.matches(*fTypes.fShort)) return FfiBuiltinTypeTag::Short;
        if (t.matches(*fTypes.fUInt)) return FfiBuiltinTypeTag::UInt;
        if (t.matches(*fTypes.fUShort)) return FfiBuiltinTypeTag::UShort;
        if (t.matches(*fTypes.fBool)) return FfiBuiltinTypeTag::Bool;
        if (t.matches(*fTypes.fFloatLiteral)) return FfiBuiltinTypeTag::FloatLiteral;
        if (t.matches(*fTypes.fIntLiteral)) return FfiBuiltinTypeTag::IntLiteral;
        if (t.matches(*fTypes.fSamplerExternalOES)) return FfiBuiltinTypeTag::SamplerExternalOES;
        if (t.matches(*fTypes.fSampler2DRect)) return FfiBuiltinTypeTag::Sampler2DRect;
        return FfiBuiltinTypeTag::None;
    }

    uint32_t lowerType(const SkSL::Type* type) {
        if (const uint32_t* existing = fTypeMap.find(type)) {
            return *existing;
        }
        const SkSL::Type& resolved = type->resolve().scalarTypeForLiteral();
        uint32_t resolvedId = (&resolved != type) ? this->lowerType(&resolved) : kInvalidId;

        const SkSL::Type& comp = type->componentType();
        uint32_t compId = (&comp != type) ? this->lowerType(&comp) : kInvalidId;

        std::vector<SkiaRsFieldDesc> fieldDescs;
        if (type->isStruct()) {
            const SkSpan<const SkSL::Field> fields = type->fields();
            fieldDescs.reserve(fields.size());
            for (const SkSL::Field& f : fields) {
                uint32_t fTypeId = this->lowerType(f.fType);
                SkiaRsFieldDesc fd{};
                fd.name_ptr = reinterpret_cast<const uint8_t*>(f.fName.data());
                fd.name_len = f.fName.size();
                fd.layout = pack_layout(f.fLayout);
                fd.modifier_flags = f.fModifierFlags.value();
                fd.type_id = fTypeId;
                fieldDescs.push_back(fd);
            }
        }

        std::string_view name = type->name();
        std::string displayName = type->displayName();
        SkiaRsTypeDesc desc{};
        desc.name_ptr = reinterpret_cast<const uint8_t*>(name.data());
        desc.name_len = name.size();
        desc.display_name_ptr = reinterpret_cast<const uint8_t*>(displayName.data());
        desc.display_name_len = displayName.size();
        desc.resolved_type = resolvedId;
        desc.component_type = compId;
        desc.columns = (type->isScalar() || type->isVector() || type->isMatrix() || type->isArray())
                               ? type->columns()
                               : 1;
        desc.rows = (type->isScalar() || type->isVector() || type->isMatrix()) ? type->rows() : 1;
        desc.dimensions = (type->isSampler() || type->typeKind() == SkSL::Type::TypeKind::kTexture)
                                  ? static_cast<int32_t>(type->dimensions())
                                  : static_cast<int32_t>(SpvDimMax);
        desc.type_kind = static_cast<int8_t>(type->typeKind());
        desc.number_kind = static_cast<int8_t>(type->numberKind());
        desc.builtin_tag = static_cast<uint8_t>(this->classifyBuiltinType(*type));
        desc.is_effect_child = type->isEffectChild();
        desc.is_opaque = type->isOpaque();

        uint32_t id = skia_rs_sksl_glsl_add_type(
                fRustProg, &desc, fieldDescs.data(), fieldDescs.size());
        fTypeMap.set(type, id);
        return id;
    }

    uint32_t lowerVar(const SkSL::Variable* var) {
        if (const uint32_t* existing = fVarMap.find(var)) {
            return *existing;
        }
        uint32_t typeId = this->lowerType(&var->type());
        std::string_view name = var->name();
        std::string mangled = std::string(var->mangledName());
        SkiaRsVarDesc desc{};
        desc.name_ptr = reinterpret_cast<const uint8_t*>(name.data());
        desc.name_len = name.size();
        desc.mangled_name_ptr = reinterpret_cast<const uint8_t*>(mangled.data());
        desc.mangled_name_len = mangled.size();
        desc.layout = pack_layout(var->layout());
        desc.type_id = typeId;
        desc.modifier_flags = var->modifierFlags().value();
        desc.is_builtin = var->isBuiltin();

        uint32_t id = skia_rs_sksl_glsl_add_var(fRustProg, &desc);
        fVarMap.set(var, id);
        return id;
    }

    uint32_t lowerFuncDecl(const SkSL::FunctionDeclaration* decl) {
        if (const uint32_t* existing = fFuncMap.find(decl)) {
            return *existing;
        }
        uint32_t retTypeId = this->lowerType(&decl->returnType());
        std::vector<uint32_t> paramIds;
        paramIds.reserve(decl->parameters().size());
        for (const SkSL::Variable* p : decl->parameters()) {
            paramIds.push_back(this->lowerVar(p));
        }

        const SkSL::Variable* coordsParam = decl->getMainCoordsParameter();
        const SkSL::Variable* inColorParam = decl->getMainInputColorParameter();
        const SkSL::Variable* dstColorParam = decl->getMainDestColorParameter();

        std::string_view name = decl->name();
        std::string mangled = decl->mangledName();
        SkiaRsFuncDeclDesc desc{};
        desc.name_ptr = reinterpret_cast<const uint8_t*>(name.data());
        desc.name_len = name.size();
        desc.mangled_name_ptr = reinterpret_cast<const uint8_t*>(mangled.data());
        desc.mangled_name_len = mangled.size();
        desc.return_type = retTypeId;
        desc.modifier_flags = decl->modifierFlags().value();
        desc.main_coords_param = coordsParam ? this->lowerVar(coordsParam) : kInvalidId;
        desc.main_input_color_param = inColorParam ? this->lowerVar(inColorParam) : kInvalidId;
        desc.main_dest_color_param = dstColorParam ? this->lowerVar(dstColorParam) : kInvalidId;
        desc.module_type = static_cast<int8_t>(decl->moduleType());
        desc.intrinsic_kind = static_cast<int8_t>(decl->intrinsicKind());
        desc.is_main = decl->isMain();

        uint32_t id = skia_rs_sksl_glsl_add_func(
                fRustProg, &desc, paramIds.data(), paramIds.size());
        fFuncMap.set(decl, id);
        return id;
    }

    uint32_t lowerExpr(const SkSL::Expression& expr) {
        uint32_t exprTypeId = this->lowerType(&expr.type());
        SkiaRsExprDesc desc{};
        desc.expr_type = exprTypeId;
        desc.pos = pack_pos(expr.position());

        std::vector<uint32_t> children;
        std::vector<int8_t> swizzleComps;

        switch (expr.kind()) {
            case SkSL::Expression::Kind::kBinary: {
                const auto& b = expr.as<SkSL::BinaryExpression>();
                desc.kind = static_cast<uint8_t>(FfiExprKind::Binary);
                desc.op = static_cast<uint8_t>(b.getOperator().kind());
                desc.a = this->lowerExpr(*b.left());
                desc.b = this->lowerExpr(*b.right());
                desc.flag = (!fCaps->fCanUseFragCoord &&
                             SkSL::ProgramConfig::IsVertex(fProgram.fConfig->fKind) &&
                             b.getOperator().isAssignment())
                                    ? SkSL::Analysis::ContainsRTAdjust(*b.right())
                                    : false;
                break;
            }
            case SkSL::Expression::Kind::kConstructorDiagonalMatrix: {
                const auto& c = expr.as<SkSL::ConstructorDiagonalMatrix>();
                desc.kind = static_cast<uint8_t>(FfiExprKind::ConstructorDiagonalMatrix);
                desc.aux_type_or_func = this->lowerType(&c.type());
                desc.a = this->lowerExpr(*c.argument());
                break;
            }
            case SkSL::Expression::Kind::kConstructorArrayCast: {
                const auto& c = expr.as<SkSL::ConstructorArrayCast>();
                desc.kind = static_cast<uint8_t>(FfiExprKind::ConstructorArrayCast);
                desc.aux_type_or_func = this->lowerType(&c.type());
                desc.a = this->lowerExpr(*c.argument());
                break;
            }
            case SkSL::Expression::Kind::kConstructorCompound: {
                const auto& c = expr.as<SkSL::ConstructorCompound>();
                desc.kind = static_cast<uint8_t>(FfiExprKind::ConstructorCompound);
                desc.aux_type_or_func = this->lowerType(&c.type());
                children.reserve(c.arguments().size());
                for (const auto& arg : c.arguments()) {
                    children.push_back(this->lowerExpr(*arg));
                }
                if (c.type().isMatrix() && c.arguments().size() == 1) {
                    const SkSL::Expression& first = *c.arguments().front();
                    if (first.type().isVector() && first.type().columns() == 4) {
                        desc.flag = SkSL::Analysis::IsTrivialExpression(first);
                    }
                }
                break;
            }
            case SkSL::Expression::Kind::kConstructorArray:
            case SkSL::Expression::Kind::kConstructorMatrixResize:
            case SkSL::Expression::Kind::kConstructorSplat:
            case SkSL::Expression::Kind::kConstructorStruct: {
                const auto& c = expr.asAnyConstructor();
                desc.kind = static_cast<uint8_t>(FfiExprKind::ConstructorAny);
                desc.aux_type_or_func = this->lowerType(&c.type());
                auto span = c.argumentSpan();
                children.reserve(span.size());
                for (const auto& arg : span) {
                    children.push_back(this->lowerExpr(*arg));
                }
                break;
            }
            case SkSL::Expression::Kind::kConstructorScalarCast:
            case SkSL::Expression::Kind::kConstructorCompoundCast: {
                const auto& c = expr.asAnyConstructor();
                desc.kind = static_cast<uint8_t>(FfiExprKind::ConstructorCast);
                desc.aux_type_or_func = this->lowerType(&c.type());
                desc.a = this->lowerExpr(*c.argumentSpan().front());
                break;
            }
            case SkSL::Expression::Kind::kEmpty: {
                desc.kind = static_cast<uint8_t>(FfiExprKind::Empty);
                break;
            }
            case SkSL::Expression::Kind::kFieldAccess: {
                const auto& f = expr.as<SkSL::FieldAccess>();
                desc.kind = static_cast<uint8_t>(FfiExprKind::FieldAccess);
                desc.a = this->lowerExpr(*f.base());
                desc.b = static_cast<uint32_t>(f.fieldIndex());
                desc.owner_kind = static_cast<int8_t>(f.ownerKind());
                break;
            }
            case SkSL::Expression::Kind::kFunctionCall: {
                const auto& c = expr.as<SkSL::FunctionCall>();
                desc.kind = static_cast<uint8_t>(FfiExprKind::FunctionCall);
                desc.aux_type_or_func = this->lowerFuncDecl(&c.function());
                desc.a = 0;
                children.reserve(c.arguments().size());
                for (const auto& arg : c.arguments()) {
                    children.push_back(this->lowerExpr(*arg));
                }
                break;
            }
            case SkSL::Expression::Kind::kLiteral: {
                const auto& l = expr.as<SkSL::Literal>();
                if (l.type().isBoolean()) {
                    desc.kind = static_cast<uint8_t>(FfiExprKind::LiteralBool);
                    desc.int_val = l.boolValue() ? 1 : 0;
                } else if (l.type().isInteger()) {
                    desc.kind = static_cast<uint8_t>(FfiExprKind::LiteralInt);
                    desc.int_val = l.intValue();
                } else {
                    desc.kind = static_cast<uint8_t>(FfiExprKind::LiteralFloat);
                    desc.float_val = l.floatValue();
                }
                break;
            }
            case SkSL::Expression::Kind::kPrefix: {
                const auto& p = expr.as<SkSL::PrefixExpression>();
                desc.kind = static_cast<uint8_t>(FfiExprKind::Prefix);
                desc.op = static_cast<uint8_t>(p.getOperator().kind());
                desc.a = this->lowerExpr(*p.operand());
                break;
            }
            case SkSL::Expression::Kind::kPostfix: {
                const auto& p = expr.as<SkSL::PostfixExpression>();
                desc.kind = static_cast<uint8_t>(FfiExprKind::Postfix);
                desc.op = static_cast<uint8_t>(p.getOperator().kind());
                desc.a = this->lowerExpr(*p.operand());
                break;
            }
            case SkSL::Expression::Kind::kSetting: {
                const auto& s = expr.as<SkSL::Setting>();
                std::string_view name = s.name();
                desc.kind = static_cast<uint8_t>(FfiExprKind::Setting);
                desc.text_ptr = reinterpret_cast<const uint8_t*>(name.data());
                desc.text_len = name.size();
                break;
            }
            case SkSL::Expression::Kind::kSwizzle: {
                const auto& sw = expr.as<SkSL::Swizzle>();
                desc.kind = static_cast<uint8_t>(FfiExprKind::Swizzle);
                desc.a = this->lowerExpr(*sw.base());
                swizzleComps.reserve(sw.components().size());
                for (int8_t comp : sw.components()) {
                    swizzleComps.push_back(comp);
                }
                break;
            }
            case SkSL::Expression::Kind::kVariableReference: {
                const auto& ref = expr.as<SkSL::VariableReference>();
                desc.kind = static_cast<uint8_t>(FfiExprKind::VariableReference);
                desc.aux_type_or_func = this->lowerVar(ref.variable());
                break;
            }
            case SkSL::Expression::Kind::kTernary: {
                const auto& t = expr.as<SkSL::TernaryExpression>();
                desc.kind = static_cast<uint8_t>(FfiExprKind::Ternary);
                desc.a = this->lowerExpr(*t.test());
                desc.b = this->lowerExpr(*t.ifTrue());
                desc.c = this->lowerExpr(*t.ifFalse());
                break;
            }
            case SkSL::Expression::Kind::kIndex: {
                const auto& idx = expr.as<SkSL::IndexExpression>();
                desc.kind = static_cast<uint8_t>(FfiExprKind::Index);
                desc.a = this->lowerExpr(*idx.base());
                desc.b = this->lowerExpr(*idx.index());
                break;
            }
            default:
                SkDEBUGFAILF("unsupported expression: %s", expr.description().c_str());
                desc.kind = static_cast<uint8_t>(FfiExprKind::Empty);
                break;
        }

        return skia_rs_sksl_glsl_add_expr(fRustProg,
                                          &desc,
                                          children.data(),
                                          children.size(),
                                          swizzleComps.data(),
                                          swizzleComps.size());
    }

    uint32_t lowerStmt(const SkSL::Statement& s) {
        SkiaRsStmtDesc desc{};
        desc.is_empty = s.isEmpty();
        desc.pos = pack_pos(s.position());

        std::vector<uint32_t> children;
        std::vector<SkiaRsSwitchCaseDesc> cases;

        switch (s.kind()) {
            case SkSL::Statement::Kind::kBlock: {
                const auto& b = s.as<SkSL::Block>();
                desc.kind = static_cast<uint8_t>(FfiStmtKind::Block);
                desc.flag = b.isScope();
                children.reserve(b.children().size());
                for (const auto& child : b.children()) {
                    children.push_back(this->lowerStmt(*child));
                }
                break;
            }
            case SkSL::Statement::Kind::kExpression: {
                const auto& e = s.as<SkSL::ExpressionStatement>();
                desc.kind = static_cast<uint8_t>(FfiStmtKind::Expression);
                desc.a = this->lowerExpr(*e.expression());
                desc.flag = fProgram.fConfig->fSettings.fOptimize
                                    ? SkSL::Analysis::HasSideEffects(*e.expression())
                                    : true;
                break;
            }
            case SkSL::Statement::Kind::kReturn: {
                const auto& r = s.as<SkSL::ReturnStatement>();
                desc.kind = static_cast<uint8_t>(FfiStmtKind::Return);
                desc.a = r.expression() ? this->lowerExpr(*r.expression()) : kInvalidId;
                break;
            }
            case SkSL::Statement::Kind::kVarDeclaration: {
                const auto& vd = s.as<SkSL::VarDeclaration>();
                desc.kind = static_cast<uint8_t>(FfiStmtKind::VarDeclaration);
                desc.opaque_decl_ptr = reinterpret_cast<size_t>(&vd);
                desc.a = this->lowerVar(vd.var());
                desc.b = this->lowerType(&vd.baseType());
                desc.array_size = vd.arraySize();
                desc.c = vd.value() ? this->lowerExpr(*vd.value()) : kInvalidId;
                break;
            }
            case SkSL::Statement::Kind::kIf: {
                const auto& stmt = s.as<SkSL::IfStatement>();
                desc.kind = static_cast<uint8_t>(FfiStmtKind::If);
                desc.a = this->lowerExpr(*stmt.test());
                desc.b = this->lowerStmt(*stmt.ifTrue());
                desc.c = stmt.ifFalse() ? this->lowerStmt(*stmt.ifFalse()) : kInvalidId;
                break;
            }
            case SkSL::Statement::Kind::kFor: {
                const auto& f = s.as<SkSL::ForStatement>();
                desc.kind = static_cast<uint8_t>(FfiStmtKind::For);
                desc.a = f.initializer() ? this->lowerStmt(*f.initializer()) : kInvalidId;
                desc.b = f.test() ? this->lowerExpr(*f.test()) : kInvalidId;
                desc.c = f.next() ? this->lowerExpr(*f.next()) : kInvalidId;
                desc.d = this->lowerStmt(*f.statement());
                break;
            }
            case SkSL::Statement::Kind::kDo: {
                const auto& d = s.as<SkSL::DoStatement>();
                desc.kind = static_cast<uint8_t>(FfiStmtKind::Do);
                desc.a = this->lowerStmt(*d.statement());
                desc.b = this->lowerExpr(*d.test());
                break;
            }
            case SkSL::Statement::Kind::kSwitch: {
                const auto& sw = s.as<SkSL::SwitchStatement>();
                desc.kind = static_cast<uint8_t>(FfiStmtKind::Switch);
                desc.a = this->lowerExpr(*sw.value());
                cases.reserve(sw.cases().size());
                for (const auto& stmt : sw.cases()) {
                    const auto& c = stmt->as<SkSL::SwitchCase>();
                    SkiaRsSwitchCaseDesc cd{};
                    cd.is_default = c.isDefault();
                    cd.value = c.isDefault() ? 0 : c.value();
                    cd.stmt = this->lowerStmt(*c.statement());
                    cases.push_back(cd);
                }
                break;
            }
            case SkSL::Statement::Kind::kBreak:
                desc.kind = static_cast<uint8_t>(FfiStmtKind::Break);
                break;
            case SkSL::Statement::Kind::kContinue:
                desc.kind = static_cast<uint8_t>(FfiStmtKind::Continue);
                break;
            case SkSL::Statement::Kind::kDiscard:
                desc.kind = static_cast<uint8_t>(FfiStmtKind::Discard);
                break;
            case SkSL::Statement::Kind::kNop:
                desc.kind = static_cast<uint8_t>(FfiStmtKind::Nop);
                break;
            default:
                SkDEBUGFAILF("unsupported statement: %s", s.description().c_str());
                desc.kind = static_cast<uint8_t>(FfiStmtKind::Nop);
                break;
        }

        return skia_rs_sksl_glsl_add_stmt(fRustProg,
                                          &desc,
                                          children.data(),
                                          children.size(),
                                          cases.data(),
                                          cases.size());
    }

    void lowerElement(const SkSL::ProgramElement& e, bool isShared) {
        SkiaRsElementDesc desc{};
        std::vector<uint32_t> bodyChildren;

        switch (e.kind()) {
            case SkSL::ProgramElement::Kind::kExtension: {
                const auto& ext = e.as<SkSL::Extension>();
                std::string_view name = ext.name();
                desc.kind = static_cast<uint8_t>(FfiElementKind::Extension);
                desc.name_ptr = reinterpret_cast<const uint8_t*>(name.data());
                desc.name_len = name.size();
                break;
            }
            case SkSL::ProgramElement::Kind::kGlobalVar: {
                const auto& gv = e.as<SkSL::GlobalVarDeclaration>();
                desc.kind = static_cast<uint8_t>(FfiElementKind::GlobalVar);
                desc.a = this->lowerStmt(gv.varDeclaration());
                break;
            }
            case SkSL::ProgramElement::Kind::kInterfaceBlock: {
                const auto& intf = e.as<SkSL::InterfaceBlock>();
                std::string_view typeName = intf.typeName();
                std::string_view instName = intf.instanceName();
                const SkSL::Type* structType = &intf.var()->type().componentType();
                desc.kind = static_cast<uint8_t>(FfiElementKind::InterfaceBlock);
                desc.name_ptr = reinterpret_cast<const uint8_t*>(typeName.data());
                desc.name_len = typeName.size();
                desc.instance_ptr = reinterpret_cast<const uint8_t*>(instName.data());
                desc.instance_len = instName.size();
                desc.a = this->lowerVar(intf.var());
                desc.b = this->lowerType(structType);
                desc.array_size = intf.arraySize();
                break;
            }
            case SkSL::ProgramElement::Kind::kFunction: {
                const auto& fn = e.as<SkSL::FunctionDefinition>();
                desc.kind = static_cast<uint8_t>(FfiElementKind::Function);
                desc.a = this->lowerFuncDecl(&fn.declaration());
                const auto& block = fn.body()->as<SkSL::Block>();
                bodyChildren.reserve(block.children().size());
                for (const auto& stmt : block.children()) {
                    bodyChildren.push_back(this->lowerStmt(*stmt));
                }
                break;
            }
            case SkSL::ProgramElement::Kind::kFunctionPrototype: {
                const auto& fp = e.as<SkSL::FunctionPrototype>();
                desc.kind = static_cast<uint8_t>(FfiElementKind::FunctionPrototype);
                desc.a = this->lowerFuncDecl(&fp.declaration());
                break;
            }
            case SkSL::ProgramElement::Kind::kModifiers: {
                const auto& d = e.as<SkSL::ModifiersDeclaration>();
                desc.kind = static_cast<uint8_t>(FfiElementKind::Modifiers);
                desc.layout = pack_layout(d.layout());
                desc.modifier_flags = d.modifierFlags().value();
                break;
            }
            case SkSL::ProgramElement::Kind::kStructDefinition: {
                const auto& sd = e.as<SkSL::StructDefinition>();
                desc.kind = static_cast<uint8_t>(FfiElementKind::StructDefinition);
                desc.a = this->lowerType(&sd.type());
                break;
            }
            default:
                SkDEBUGFAILF("unsupported program element %s\n", e.description().c_str());
                return;
        }

        skia_rs_sksl_glsl_add_element(
                fRustProg, &desc, bodyChildren.data(), bodyChildren.size(), isShared);
    }

    const SkSL::Program& fProgram;
    const SkSL::BuiltinTypes& fTypes;
    const SkSL::ShaderCaps* fCaps;
    void* fRustProg;

    skia_private::THashMap<const SkSL::Type*, uint32_t> fTypeMap;
    skia_private::THashMap<const SkSL::Variable*, uint32_t> fVarMap;
    skia_private::THashMap<const SkSL::FunctionDeclaration*, uint32_t> fFuncMap;
};

struct GlslCallbackCtx {
    SkSL::OutputStream* out;
    SkSL::ErrorReporter* errors;
};

void glsl_on_output(void* ctx, const uint8_t* ptr, size_t len) {
    auto* c = static_cast<GlslCallbackCtx*>(ctx);
    if (len > 0) {
        c->out->write(ptr, len);
    }
}

void glsl_on_error(void* ctx,
                   int32_t start_offset,
                   int32_t end_offset,
                   const uint8_t* msg_ptr,
                   size_t msg_len) {
    auto* c = static_cast<GlslCallbackCtx*>(ctx);
    SkSL::Position pos =
            start_offset < 0 ? SkSL::Position() : SkSL::Position::Range(start_offset, end_offset);
    c->errors->error(pos, std::string_view(reinterpret_cast<const char*>(msg_ptr), msg_len));
}

}  // namespace

namespace SkSL {

bool ToGLSL(Program& program, const ShaderCaps* caps, OutputStream& out, PrettyPrint pp) {
    TRACE_EVENT0("skia.shaders", "SkSL::ToGLSL");
    SkASSERT(caps != nullptr);

    program.fContext->fErrors->setSource(*program.fSource);

    void* rustProg = skia_rs_sksl_glsl_program_new();
    GlslProgramLowerer lowerer(program, caps, rustProg);
    lowerer.lowerAll();

    SkiaRsShaderCaps ffiCaps{};
    pack_cstr(caps->fVersionDeclString, ffiCaps.version_decl_ptr, ffiCaps.version_decl_len);
    pack_cstr(caps->fShaderDerivativeExtensionString,
              ffiCaps.shader_derivative_ext_ptr,
              ffiCaps.shader_derivative_ext_len);
    pack_cstr(caps->fExternalTextureExtensionString,
              ffiCaps.external_texture_ext_ptr,
              ffiCaps.external_texture_ext_len);
    pack_cstr(caps->fSecondExternalTextureExtensionString,
              ffiCaps.second_external_texture_ext_ptr,
              ffiCaps.second_external_texture_ext_len);
    pack_cstr(caps->fFBFetchColorName,
              ffiCaps.fb_fetch_color_name_ptr,
              ffiCaps.fb_fetch_color_name_len);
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

    SkiaRsGlslSettings ffiSettings{};
    ffiSettings.kind = static_cast<int8_t>(program.fConfig->fKind);
    ffiSettings.frag_color_is_in_out = program.fConfig->fSettings.fFragColorIsInOut;
    ffiSettings.force_high_precision = program.fConfig->fSettings.fForceHighPrecision;
    ffiSettings.sharpen_textures = program.fConfig->fSettings.fSharpenTextures;
    ffiSettings.force_no_rt_flip = program.fConfig->fSettings.fForceNoRTFlip;
    ffiSettings.optimize = program.fConfig->fSettings.fOptimize;
    ffiSettings.rt_flip_uniform = program.fInterface.fRTFlipUniform;
    ffiSettings.pretty_print = static_cast<uint8_t>(pp);

    GlslCallbackCtx cbCtx{&out, program.fContext->fErrors};
    skia_rs_sksl_glsl_generate(
            rustProg, &ffiCaps, &ffiSettings, &cbCtx, glsl_on_output, glsl_on_error);
    skia_rs_sksl_glsl_program_free(rustProg);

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
