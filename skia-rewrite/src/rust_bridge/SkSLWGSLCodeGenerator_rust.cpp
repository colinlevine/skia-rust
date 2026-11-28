/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 3 Module P3.11 C++/Rust FFI bridge (`gpu_shared`):
// Replaces:
//   src/sksl/codegen/SkSLWGSLCodeGenerator.cpp
//
// All WebGPU Shading Language (WGSL) code generation logic (header/enable
// directives, VSIn/VSOut/FSIn/FSOut/CSIn structs, @location/@builtin/@group/
// @binding/@interpolate/@blend_src/@size attributes, reserved-word escaping,
// std140 uniform matrix/array polyfills, ptr<function, T> out/inout parameters
// & LValue scratch-variable hoisting, matrix/intrinsic polyfills, const-eval
// workarounds, statement lowering, synthetic main wrapper, and diagnostics)
// lives in `#![forbid(unsafe_code)]` Rust crate `skia-rs-sksl-wgsl`.

#include "src/sksl/codegen/SkSLWGSLCodeGenerator.h"

#include "include/core/SkSpan.h"
#include "include/core/SkTypes.h"
#include "include/private/SkEnumBitMask.h"
#include "src/core/SkTHash.h"
#include "src/core/SkTraceEvent.h"
#include "src/sksl/SkSLBuiltinTypes.h"
#include "src/sksl/SkSLCompiler.h"
#include "src/sksl/SkSLConstantFolder.h"
#include "src/sksl/SkSLContext.h"
#include "src/sksl/SkSLDefines.h"
#include "src/sksl/SkSLErrorReporter.h"
#include "src/sksl/SkSLIntrinsicList.h"
#include "src/sksl/SkSLMemoryLayout.h"
#include "src/sksl/SkSLOperator.h"
#include "src/sksl/SkSLOutputStream.h"
#include "src/sksl/SkSLPosition.h"
#include "src/sksl/SkSLProgramKind.h"
#include "src/sksl/SkSLProgramSettings.h"
#include "src/sksl/SkSLStringStream.h"
#include "src/sksl/SkSLUtil.h"
#include "src/sksl/analysis/SkSLProgramUsage.h"
#include "src/sksl/codegen/SkSLCodeGenTypes.h"
#include "src/sksl/codegen/SkSLNativeShader.h"
#include "src/sksl/ir/SkSLBinaryExpression.h"
#include "src/sksl/ir/SkSLBlock.h"
#include "src/sksl/ir/SkSLConstructor.h"
#include "src/sksl/ir/SkSLConstructorArrayCast.h"
#include "src/sksl/ir/SkSLConstructorCompound.h"
#include "src/sksl/ir/SkSLConstructorDiagonalMatrix.h"
#include "src/sksl/ir/SkSLConstructorMatrixResize.h"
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

struct SkiaRsWgslLayout {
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

struct SkiaRsWgslPosition {
    int32_t start_offset;
    int32_t end_offset;
};

struct SkiaRsWgslShaderCaps {
    bool subgroup_support;
    bool subgroup_maximal_reconvergence;
    bool must_do_op_between_floor_and_abs;
    bool must_guard_division_even_after_explicit_zero_check;
    bool atan2_implemented_as_atan_y_over_x;
    bool float_is_32_bits;
    bool integer_support;
    bool builtin_determinant_support;
    bool rewrite_matrix_vector_multiply;
    bool perlin_noise_rounding_fix;
};

struct SkiaRsWgslSettings {
    int32_t default_uniform_binding;
    int32_t default_uniform_set;
    int8_t kind;
    bool force_high_precision;
    bool sharpen_textures;
    bool optimize;
    bool use_last_frag_color;
    bool output_secondary_color;
    bool use_subgroups;
    uint8_t pretty_print;
    uint8_t include_synthetic_code;
    bool emit_debug_comments;
    uint8_t _pad[2];
};

struct SkiaRsWgslFieldDesc {
    const uint8_t* name_ptr;
    size_t name_len;
    SkiaRsWgslPosition pos;
    SkiaRsWgslLayout layout;
    int32_t modifier_flags;
    uint32_t type_id;
    uint32_t _pad;
};

struct SkiaRsWgslTypeDesc {
    const uint8_t* name_ptr;
    size_t name_len;
    const uint8_t* display_name_ptr;
    size_t display_name_len;
    const uint8_t* abbreviated_name_ptr;
    size_t abbreviated_name_len;
    size_t slot_count;
    SkiaRsWgslPosition pos;
    uint32_t resolved_type;
    uint32_t component_type;
    uint32_t column_type;
    int32_t columns;
    int32_t rows;
    int32_t dimensions;
    int8_t type_kind;
    int8_t number_kind;
    int8_t texture_access;
    uint8_t builtin_tag;
    bool high_precision;
    bool is_interface_block;
    uint8_t _pad[2];
};

struct SkiaRsWgslVarDesc {
    const uint8_t* name_ptr;
    size_t name_len;
    const uint8_t* mangled_name_ptr;
    size_t mangled_name_len;
    SkiaRsWgslPosition pos;
    SkiaRsWgslPosition var_decl_pos;
    SkiaRsWgslLayout layout;
    uint32_t type_id;
    uint32_t interface_block_type;
    int32_t modifier_flags;
    int32_t write_count;
    int8_t storage;
    bool is_builtin;
    uint8_t _pad[2];
};

struct SkiaRsWgslFuncDeclDesc {
    const uint8_t* name_ptr;
    size_t name_len;
    const uint8_t* mangled_name_ptr;
    size_t mangled_name_len;
    uint32_t return_type;
    int32_t modifier_flags;
    uint32_t main_coords_param;
    int8_t intrinsic_kind;
    bool is_main;
    uint8_t _pad[2];
};

enum class FfiWgslBuiltinTypeTag : uint8_t {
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
    Half4 = 10,
    Float2 = 11,
    AtomicUInt = 12,
    WriteOnlyTexture2D = 13,
    ReadOnlyTexture2D = 14,
};

enum class FfiWgslExprKind : uint8_t {
    Binary = 0,
    ConstructorArray = 1,
    ConstructorStruct = 2,
    ConstructorArrayCast = 3,
    ConstructorCompound = 4,
    ConstructorDiagonalMatrix = 5,
    ConstructorSplat = 6,
    ConstructorMatrixResize = 7,
    ConstructorScalarCast = 8,
    ConstructorCompoundCast = 9,
    Empty = 10,
    FieldAccess = 11,
    FunctionCall = 12,
    Index = 13,
    LiteralBool = 14,
    LiteralInt = 15,
    LiteralFloat = 16,
    Postfix = 17,
    Prefix = 18,
    Setting = 19,
    Swizzle = 20,
    Ternary = 21,
    VariableReference = 22,
};

struct SkiaRsWgslExprDesc {
    const uint8_t* text_ptr;
    size_t text_len;
    int64_t int_val;
    float float_val;
    uint32_t expr_type;
    uint32_t aux_type_or_func;
    uint32_t a;
    uint32_t b;
    uint32_t c;
    SkiaRsWgslPosition pos;
    uint8_t kind;
    uint8_t op;
    int8_t owner_kind;
    int8_t ref_kind;
    bool has_const_int;
    uint8_t _pad[3];
};

struct SkiaRsWgslSwitchCaseDesc {
    int64_t value;
    uint32_t stmt;
    bool is_default;
    uint8_t _pad[3];
};

enum class FfiWgslStmtKind : uint8_t {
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

struct SkiaRsWgslStmtDesc {
    uint32_t a;
    uint32_t b;
    uint32_t c;
    uint32_t d;
    int32_t array_size;
    int32_t unroll_count;
    SkiaRsWgslPosition pos;
    uint8_t kind;
    bool is_empty;
    bool flag;
    bool has_unroll_info;
};

enum class FfiWgslElementKind : uint8_t {
    Extension = 0,
    Function = 1,
    FunctionPrototype = 2,
    GlobalVar = 3,
    InterfaceBlock = 4,
    Modifiers = 5,
    StructDefinition = 6,
};

struct SkiaRsWgslElementDesc {
    const uint8_t* name_ptr;
    size_t name_len;
    const uint8_t* instance_ptr;
    size_t instance_len;
    SkiaRsWgslPosition pos;
    SkiaRsWgslLayout layout;
    uint32_t a;
    uint32_t b;
    int32_t array_size;
    uint8_t kind;
    uint8_t _pad[7];
};

// ============================================================================
// MANDATORY Compile-Time static_asserts (Enum Discriminants & FFI ABI Layout)
// ============================================================================

// PrettyPrint & IncludeSyntheticCode
static_assert(sizeof(SkSL::PrettyPrint) == 1);
static_assert(static_cast<uint8_t>(SkSL::PrettyPrint::kNo) == 0);
static_assert(static_cast<uint8_t>(SkSL::PrettyPrint::kYes) == 1);

static_assert(sizeof(SkSL::IncludeSyntheticCode) == 1);
static_assert(static_cast<uint8_t>(SkSL::IncludeSyntheticCode::kNo) == 0);
static_assert(static_cast<uint8_t>(SkSL::IncludeSyntheticCode::kYes) == 1);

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
static_assert(static_cast<int8_t>(SkSL::k_atomicAdd_IntrinsicKind) == 9);
static_assert(static_cast<int8_t>(SkSL::k_bitCount_IntrinsicKind) == 14);
static_assert(static_cast<int8_t>(SkSL::k_dFdx_IntrinsicKind) == 22);
static_assert(static_cast<int8_t>(SkSL::k_dFdy_IntrinsicKind) == 23);
static_assert(static_cast<int8_t>(SkSL::k_dot_IntrinsicKind) == 25);
static_assert(static_cast<int8_t>(SkSL::k_equal_IntrinsicKind) == 26);
static_assert(static_cast<int8_t>(SkSL::k_faceforward_IntrinsicKind) == 30);
static_assert(static_cast<int8_t>(SkSL::k_findLSB_IntrinsicKind) == 31);
static_assert(static_cast<int8_t>(SkSL::k_findMSB_IntrinsicKind) == 32);
static_assert(static_cast<int8_t>(SkSL::k_floatBitsToInt_IntrinsicKind) == 33);
static_assert(static_cast<int8_t>(SkSL::k_floatBitsToUint_IntrinsicKind) == 34);
static_assert(static_cast<int8_t>(SkSL::k_frexp_IntrinsicKind) == 38);
static_assert(static_cast<int8_t>(SkSL::k_greaterThanEqual_IntrinsicKind) == 41);
static_assert(static_cast<int8_t>(SkSL::k_greaterThan_IntrinsicKind) == 42);
static_assert(static_cast<int8_t>(SkSL::k_intBitsToFloat_IntrinsicKind) == 43);
static_assert(static_cast<int8_t>(SkSL::k_inversesqrt_IntrinsicKind) == 44);
static_assert(static_cast<int8_t>(SkSL::k_inverse_IntrinsicKind) == 45);
static_assert(static_cast<int8_t>(SkSL::k_lessThanEqual_IntrinsicKind) == 50);
static_assert(static_cast<int8_t>(SkSL::k_lessThan_IntrinsicKind) == 51);
static_assert(static_cast<int8_t>(SkSL::k_matrixCompMult_IntrinsicKind) == 54);
static_assert(static_cast<int8_t>(SkSL::k_mix_IntrinsicKind) == 58);
static_assert(static_cast<int8_t>(SkSL::k_modf_IntrinsicKind) == 59);
static_assert(static_cast<int8_t>(SkSL::k_mod_IntrinsicKind) == 60);
static_assert(static_cast<int8_t>(SkSL::k_normalize_IntrinsicKind) == 61);
static_assert(static_cast<int8_t>(SkSL::k_notEqual_IntrinsicKind) == 62);
static_assert(static_cast<int8_t>(SkSL::k_not_IntrinsicKind) == 63);
static_assert(static_cast<int8_t>(SkSL::k_outerProduct_IntrinsicKind) == 64);
static_assert(static_cast<int8_t>(SkSL::k_packHalf2x16_IntrinsicKind) == 65);
static_assert(static_cast<int8_t>(SkSL::k_packSnorm2x16_IntrinsicKind) == 66);
static_assert(static_cast<int8_t>(SkSL::k_packSnorm4x8_IntrinsicKind) == 67);
static_assert(static_cast<int8_t>(SkSL::k_packUnorm2x16_IntrinsicKind) == 68);
static_assert(static_cast<int8_t>(SkSL::k_packUnorm4x8_IntrinsicKind) == 69);
static_assert(static_cast<int8_t>(SkSL::k_reflect_IntrinsicKind) == 72);
static_assert(static_cast<int8_t>(SkSL::k_refract_IntrinsicKind) == 73);
static_assert(static_cast<int8_t>(SkSL::k_roundEven_IntrinsicKind) == 74);
static_assert(static_cast<int8_t>(SkSL::k_round_IntrinsicKind) == 75);
static_assert(static_cast<int8_t>(SkSL::k_sample_IntrinsicKind) == 76);
static_assert(static_cast<int8_t>(SkSL::k_sampleGrad_IntrinsicKind) == 77);
static_assert(static_cast<int8_t>(SkSL::k_sampleLod_IntrinsicKind) == 78);
static_assert(static_cast<int8_t>(SkSL::k_subgroupAdd_IntrinsicKind) == 87);
static_assert(static_cast<int8_t>(SkSL::k_subgroupBroadcast_IntrinsicKind) == 91);
static_assert(static_cast<int8_t>(SkSL::k_subgroupShuffle_IntrinsicKind) == 97);
static_assert(static_cast<int8_t>(SkSL::k_textureHeight_IntrinsicKind) == 101);
static_assert(static_cast<int8_t>(SkSL::k_textureRead_IntrinsicKind) == 102);
static_assert(static_cast<int8_t>(SkSL::k_textureSize_IntrinsicKind) == 103);
static_assert(static_cast<int8_t>(SkSL::k_textureWidth_IntrinsicKind) == 104);
static_assert(static_cast<int8_t>(SkSL::k_textureWrite_IntrinsicKind) == 105);
static_assert(static_cast<int8_t>(SkSL::k_uintBitsToFloat_IntrinsicKind) == 109);
static_assert(static_cast<int8_t>(SkSL::k_unpackHalf2x16_IntrinsicKind) == 110);
static_assert(static_cast<int8_t>(SkSL::k_unpackSnorm2x16_IntrinsicKind) == 111);
static_assert(static_cast<int8_t>(SkSL::k_unpackSnorm4x8_IntrinsicKind) == 112);
static_assert(static_cast<int8_t>(SkSL::k_unpackUnorm2x16_IntrinsicKind) == 113);
static_assert(static_cast<int8_t>(SkSL::k_unpackUnorm4x8_IntrinsicKind) == 114);
static_assert(static_cast<int8_t>(SkSL::k_workgroupBarrier_IntrinsicKind) == 115);
static_assert(static_cast<int8_t>(SkSL::k_workgroupUniformLoad_IntrinsicKind) == 116);

// Type::TypeKind, NumberKind, TextureAccess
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

static_assert(sizeof(SkSL::Type::NumberKind) == 1);
static_assert(static_cast<int8_t>(SkSL::Type::NumberKind::kFloat) == 0);
static_assert(static_cast<int8_t>(SkSL::Type::NumberKind::kSigned) == 1);
static_assert(static_cast<int8_t>(SkSL::Type::NumberKind::kUnsigned) == 2);
static_assert(static_cast<int8_t>(SkSL::Type::NumberKind::kBoolean) == 3);
static_assert(static_cast<int8_t>(SkSL::Type::NumberKind::kNonnumeric) == 4);

static_assert(sizeof(SkSL::Type::TextureAccess) == 1);
static_assert(static_cast<int8_t>(SkSL::Type::TextureAccess::kSample) == 0);
static_assert(static_cast<int8_t>(SkSL::Type::TextureAccess::kRead) == 1);
static_assert(static_cast<int8_t>(SkSL::Type::TextureAccess::kWrite) == 2);
static_assert(static_cast<int8_t>(SkSL::Type::TextureAccess::kReadWrite) == 3);

// VariableStorage & VariableRefKind
static_assert(sizeof(SkSL::VariableStorage) == 1);
static_assert(static_cast<int8_t>(SkSL::VariableStorage::kGlobal) == 0);
static_assert(static_cast<int8_t>(SkSL::VariableStorage::kInterfaceBlock) == 1);
static_assert(static_cast<int8_t>(SkSL::VariableStorage::kLocal) == 2);
static_assert(static_cast<int8_t>(SkSL::VariableStorage::kParameter) == 3);

static_assert(sizeof(SkSL::VariableRefKind) == 1);
static_assert(static_cast<int8_t>(SkSL::VariableRefKind::kRead) == 0);
static_assert(static_cast<int8_t>(SkSL::VariableRefKind::kWrite) == 1);
static_assert(static_cast<int8_t>(SkSL::VariableRefKind::kReadWrite) == 2);
static_assert(static_cast<int8_t>(SkSL::VariableRefKind::kPointer) == 3);

// FieldAccessOwnerKind & SwizzleComponent::Type
static_assert(sizeof(SkSL::FieldAccessOwnerKind) == 1);
static_assert(static_cast<int8_t>(SkSL::FieldAccessOwnerKind::kDefault) == 0);
static_assert(static_cast<int8_t>(SkSL::FieldAccessOwnerKind::kAnonymousInterfaceBlock) == 1);

static_assert(sizeof(SkSL::SwizzleComponent::Type) == 1);
static_assert(static_cast<int8_t>(SkSL::SwizzleComponent::X) == 0);
static_assert(static_cast<int8_t>(SkSL::SwizzleComponent::Y) == 1);
static_assert(static_cast<int8_t>(SkSL::SwizzleComponent::Z) == 2);
static_assert(static_cast<int8_t>(SkSL::SwizzleComponent::W) == 3);
static_assert(static_cast<int8_t>(SkSL::SwizzleComponent::ZERO) == 16);
static_assert(static_cast<int8_t>(SkSL::SwizzleComponent::ONE) == 17);

// SpvDim
static_assert(static_cast<int32_t>(SpvDim1D) == 0);
static_assert(static_cast<int32_t>(SpvDim2D) == 1);
static_assert(static_cast<int32_t>(SpvDim3D) == 2);
static_assert(static_cast<int32_t>(SpvDimCube) == 3);
static_assert(static_cast<int32_t>(SpvDimRect) == 4);
static_assert(static_cast<int32_t>(SpvDimBuffer) == 5);
static_assert(static_cast<int32_t>(SpvDimSubpassData) == 6);
static_assert(static_cast<int32_t>(SpvDimMax) == 0x7fffffff);

// ModifierFlag
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kNone) == 0);
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kFlat) == (1 << 0));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kNoPerspective) == (1 << 1));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kConst) == (1 << 2));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kUniform) == (1 << 3));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kIn) == (1 << 4));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kOut) == (1 << 5));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kHighp) == (1 << 6));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kMediump) == (1 << 7));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kLowp) == (1 << 8));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kReadOnly) == (1 << 9));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kWriteOnly) == (1 << 10));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kBuffer) == (1 << 11));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kPixelLocal) == (1 << 12));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kWorkgroup) == (1 << 13));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kExport) == (1 << 14));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kES3) == (1 << 15));
static_assert(static_cast<int32_t>(SkSL::ModifierFlag::kPure) == (1 << 16));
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
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kAllPixelFormats) ==
              ((1 << 17) | (1 << 18) | (1 << 19)));
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kLocalSizeX) == (1 << 20));
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kLocalSizeY) == (1 << 21));
static_assert(static_cast<int32_t>(SkSL::LayoutFlag::kLocalSizeZ) == (1 << 22));

// MemoryLayout::Standard
static_assert(static_cast<int32_t>(SkSL::MemoryLayout::Standard::k140) == 0);
static_assert(static_cast<int32_t>(SkSL::MemoryLayout::Standard::k430) == 1);
static_assert(static_cast<int32_t>(SkSL::MemoryLayout::Standard::kMetal) == 2);
static_assert(static_cast<int32_t>(SkSL::MemoryLayout::Standard::kWGSLUniform_Base) == 3);
static_assert(static_cast<int32_t>(SkSL::MemoryLayout::Standard::kWGSLUniform_EnableF16) == 4);
static_assert(static_cast<int32_t>(SkSL::MemoryLayout::Standard::kWGSLStorage_Base) == 5);
static_assert(static_cast<int32_t>(SkSL::MemoryLayout::Standard::kWGSLStorage_EnableF16) == 6);

// SK_*_BUILTIN constants
static_assert(SK_POSITION_BUILTIN == 0);
static_assert(SK_POINTSIZE_BUILTIN == 1);
static_assert(SK_FRAGCOORD_BUILTIN == 15);
static_assert(SK_CLOCKWISE_BUILTIN == 17);
static_assert(SK_SAMPLEMASKIN_BUILTIN == 20);
static_assert(SK_NUMWORKGROUPS_BUILTIN == 24);
static_assert(SK_WORKGROUPID_BUILTIN == 26);
static_assert(SK_LOCALINVOCATIONID_BUILTIN == 27);
static_assert(SK_GLOBALINVOCATIONID_BUILTIN == 28);
static_assert(SK_LOCALINVOCATIONINDEX_BUILTIN == 29);
static_assert(SK_SUBGROUPSIZE_BUILTIN == 36);
static_assert(SK_SUBGROUPID_BUILTIN == 40);
static_assert(SK_SUBGROUPINVOCATIONID_BUILTIN == 41);
static_assert(SK_VERTEXID_BUILTIN == 42);
static_assert(SK_INSTANCEID_BUILTIN == 43);
static_assert(SK_FRAGCOLOR_BUILTIN == 10001);
static_assert(SK_LASTFRAGCOLOR_BUILTIN == 10008);
static_assert(SK_SECONDARYFRAGCOLOR_BUILTIN == 10012);
static_assert(SK_SAMPLEMASK_BUILTIN == 10020);

// FFI struct sizeof & offsetof checks (64-bit LP64 ABI)
static_assert(sizeof(SkiaRsWgslLayout) == 52);
static_assert(offsetof(SkiaRsWgslLayout, flags) == 0);
static_assert(offsetof(SkiaRsWgslLayout, location) == 4);
static_assert(offsetof(SkiaRsWgslLayout, offset) == 8);
static_assert(offsetof(SkiaRsWgslLayout, binding) == 12);
static_assert(offsetof(SkiaRsWgslLayout, texture) == 16);
static_assert(offsetof(SkiaRsWgslLayout, sampler) == 20);
static_assert(offsetof(SkiaRsWgslLayout, index) == 24);
static_assert(offsetof(SkiaRsWgslLayout, set) == 28);
static_assert(offsetof(SkiaRsWgslLayout, builtin) == 32);
static_assert(offsetof(SkiaRsWgslLayout, input_attachment_index) == 36);
static_assert(offsetof(SkiaRsWgslLayout, local_size_x) == 40);
static_assert(offsetof(SkiaRsWgslLayout, local_size_y) == 44);
static_assert(offsetof(SkiaRsWgslLayout, local_size_z) == 48);

static_assert(sizeof(SkiaRsWgslPosition) == 8);
static_assert(offsetof(SkiaRsWgslPosition, start_offset) == 0);
static_assert(offsetof(SkiaRsWgslPosition, end_offset) == 4);

static_assert(sizeof(SkiaRsWgslShaderCaps) == 10);
static_assert(offsetof(SkiaRsWgslShaderCaps, subgroup_support) == 0);
static_assert(offsetof(SkiaRsWgslShaderCaps, subgroup_maximal_reconvergence) == 1);
static_assert(offsetof(SkiaRsWgslShaderCaps, must_do_op_between_floor_and_abs) == 2);
static_assert(offsetof(SkiaRsWgslShaderCaps, must_guard_division_even_after_explicit_zero_check) == 3);
static_assert(offsetof(SkiaRsWgslShaderCaps, atan2_implemented_as_atan_y_over_x) == 4);
static_assert(offsetof(SkiaRsWgslShaderCaps, float_is_32_bits) == 5);
static_assert(offsetof(SkiaRsWgslShaderCaps, integer_support) == 6);
static_assert(offsetof(SkiaRsWgslShaderCaps, builtin_determinant_support) == 7);
static_assert(offsetof(SkiaRsWgslShaderCaps, rewrite_matrix_vector_multiply) == 8);
static_assert(offsetof(SkiaRsWgslShaderCaps, perlin_noise_rounding_fix) == 9);

static_assert(sizeof(SkiaRsWgslSettings) == 20);
static_assert(offsetof(SkiaRsWgslSettings, default_uniform_binding) == 0);
static_assert(offsetof(SkiaRsWgslSettings, default_uniform_set) == 4);
static_assert(offsetof(SkiaRsWgslSettings, kind) == 8);
static_assert(offsetof(SkiaRsWgslSettings, force_high_precision) == 9);
static_assert(offsetof(SkiaRsWgslSettings, sharpen_textures) == 10);
static_assert(offsetof(SkiaRsWgslSettings, optimize) == 11);
static_assert(offsetof(SkiaRsWgslSettings, use_last_frag_color) == 12);
static_assert(offsetof(SkiaRsWgslSettings, output_secondary_color) == 13);
static_assert(offsetof(SkiaRsWgslSettings, use_subgroups) == 14);
static_assert(offsetof(SkiaRsWgslSettings, pretty_print) == 15);
static_assert(offsetof(SkiaRsWgslSettings, include_synthetic_code) == 16);
static_assert(offsetof(SkiaRsWgslSettings, emit_debug_comments) == 17);

static_assert(sizeof(SkiaRsWgslFieldDesc) == 88);
static_assert(offsetof(SkiaRsWgslFieldDesc, name_ptr) == 0);
static_assert(offsetof(SkiaRsWgslFieldDesc, name_len) == 8);
static_assert(offsetof(SkiaRsWgslFieldDesc, pos) == 16);
static_assert(offsetof(SkiaRsWgslFieldDesc, layout) == 24);
static_assert(offsetof(SkiaRsWgslFieldDesc, modifier_flags) == 76);
static_assert(offsetof(SkiaRsWgslFieldDesc, type_id) == 80);

static_assert(sizeof(SkiaRsWgslTypeDesc) == 96);
static_assert(offsetof(SkiaRsWgslTypeDesc, name_ptr) == 0);
static_assert(offsetof(SkiaRsWgslTypeDesc, name_len) == 8);
static_assert(offsetof(SkiaRsWgslTypeDesc, display_name_ptr) == 16);
static_assert(offsetof(SkiaRsWgslTypeDesc, display_name_len) == 24);
static_assert(offsetof(SkiaRsWgslTypeDesc, abbreviated_name_ptr) == 32);
static_assert(offsetof(SkiaRsWgslTypeDesc, abbreviated_name_len) == 40);
static_assert(offsetof(SkiaRsWgslTypeDesc, slot_count) == 48);
static_assert(offsetof(SkiaRsWgslTypeDesc, pos) == 56);
static_assert(offsetof(SkiaRsWgslTypeDesc, resolved_type) == 64);
static_assert(offsetof(SkiaRsWgslTypeDesc, component_type) == 68);
static_assert(offsetof(SkiaRsWgslTypeDesc, column_type) == 72);
static_assert(offsetof(SkiaRsWgslTypeDesc, columns) == 76);
static_assert(offsetof(SkiaRsWgslTypeDesc, rows) == 80);
static_assert(offsetof(SkiaRsWgslTypeDesc, dimensions) == 84);
static_assert(offsetof(SkiaRsWgslTypeDesc, type_kind) == 88);
static_assert(offsetof(SkiaRsWgslTypeDesc, number_kind) == 89);
static_assert(offsetof(SkiaRsWgslTypeDesc, texture_access) == 90);
static_assert(offsetof(SkiaRsWgslTypeDesc, builtin_tag) == 91);
static_assert(offsetof(SkiaRsWgslTypeDesc, high_precision) == 92);
static_assert(offsetof(SkiaRsWgslTypeDesc, is_interface_block) == 93);

static_assert(sizeof(SkiaRsWgslVarDesc) == 120);
static_assert(offsetof(SkiaRsWgslVarDesc, name_ptr) == 0);
static_assert(offsetof(SkiaRsWgslVarDesc, name_len) == 8);
static_assert(offsetof(SkiaRsWgslVarDesc, mangled_name_ptr) == 16);
static_assert(offsetof(SkiaRsWgslVarDesc, mangled_name_len) == 24);
static_assert(offsetof(SkiaRsWgslVarDesc, pos) == 32);
static_assert(offsetof(SkiaRsWgslVarDesc, var_decl_pos) == 40);
static_assert(offsetof(SkiaRsWgslVarDesc, layout) == 48);
static_assert(offsetof(SkiaRsWgslVarDesc, type_id) == 100);
static_assert(offsetof(SkiaRsWgslVarDesc, interface_block_type) == 104);
static_assert(offsetof(SkiaRsWgslVarDesc, modifier_flags) == 108);
static_assert(offsetof(SkiaRsWgslVarDesc, write_count) == 112);
static_assert(offsetof(SkiaRsWgslVarDesc, storage) == 116);
static_assert(offsetof(SkiaRsWgslVarDesc, is_builtin) == 117);

static_assert(sizeof(SkiaRsWgslFuncDeclDesc) == 48);
static_assert(offsetof(SkiaRsWgslFuncDeclDesc, name_ptr) == 0);
static_assert(offsetof(SkiaRsWgslFuncDeclDesc, name_len) == 8);
static_assert(offsetof(SkiaRsWgslFuncDeclDesc, mangled_name_ptr) == 16);
static_assert(offsetof(SkiaRsWgslFuncDeclDesc, mangled_name_len) == 24);
static_assert(offsetof(SkiaRsWgslFuncDeclDesc, return_type) == 32);
static_assert(offsetof(SkiaRsWgslFuncDeclDesc, modifier_flags) == 36);
static_assert(offsetof(SkiaRsWgslFuncDeclDesc, main_coords_param) == 40);
static_assert(offsetof(SkiaRsWgslFuncDeclDesc, intrinsic_kind) == 44);
static_assert(offsetof(SkiaRsWgslFuncDeclDesc, is_main) == 45);

static_assert(sizeof(SkiaRsWgslExprDesc) == 64);
static_assert(offsetof(SkiaRsWgslExprDesc, text_ptr) == 0);
static_assert(offsetof(SkiaRsWgslExprDesc, text_len) == 8);
static_assert(offsetof(SkiaRsWgslExprDesc, int_val) == 16);
static_assert(offsetof(SkiaRsWgslExprDesc, float_val) == 24);
static_assert(offsetof(SkiaRsWgslExprDesc, expr_type) == 28);
static_assert(offsetof(SkiaRsWgslExprDesc, aux_type_or_func) == 32);
static_assert(offsetof(SkiaRsWgslExprDesc, a) == 36);
static_assert(offsetof(SkiaRsWgslExprDesc, b) == 40);
static_assert(offsetof(SkiaRsWgslExprDesc, c) == 44);
static_assert(offsetof(SkiaRsWgslExprDesc, pos) == 48);
static_assert(offsetof(SkiaRsWgslExprDesc, kind) == 56);
static_assert(offsetof(SkiaRsWgslExprDesc, op) == 57);
static_assert(offsetof(SkiaRsWgslExprDesc, owner_kind) == 58);
static_assert(offsetof(SkiaRsWgslExprDesc, ref_kind) == 59);
static_assert(offsetof(SkiaRsWgslExprDesc, has_const_int) == 60);

static_assert(sizeof(SkiaRsWgslSwitchCaseDesc) == 16);
static_assert(offsetof(SkiaRsWgslSwitchCaseDesc, value) == 0);
static_assert(offsetof(SkiaRsWgslSwitchCaseDesc, stmt) == 8);
static_assert(offsetof(SkiaRsWgslSwitchCaseDesc, is_default) == 12);

static_assert(sizeof(SkiaRsWgslStmtDesc) == 36);
static_assert(offsetof(SkiaRsWgslStmtDesc, a) == 0);
static_assert(offsetof(SkiaRsWgslStmtDesc, b) == 4);
static_assert(offsetof(SkiaRsWgslStmtDesc, c) == 8);
static_assert(offsetof(SkiaRsWgslStmtDesc, d) == 12);
static_assert(offsetof(SkiaRsWgslStmtDesc, array_size) == 16);
static_assert(offsetof(SkiaRsWgslStmtDesc, unroll_count) == 20);
static_assert(offsetof(SkiaRsWgslStmtDesc, pos) == 24);
static_assert(offsetof(SkiaRsWgslStmtDesc, kind) == 32);
static_assert(offsetof(SkiaRsWgslStmtDesc, is_empty) == 33);
static_assert(offsetof(SkiaRsWgslStmtDesc, flag) == 34);
static_assert(offsetof(SkiaRsWgslStmtDesc, has_unroll_info) == 35);

static_assert(sizeof(SkiaRsWgslElementDesc) == 112);
static_assert(offsetof(SkiaRsWgslElementDesc, name_ptr) == 0);
static_assert(offsetof(SkiaRsWgslElementDesc, name_len) == 8);
static_assert(offsetof(SkiaRsWgslElementDesc, instance_ptr) == 16);
static_assert(offsetof(SkiaRsWgslElementDesc, instance_len) == 24);
static_assert(offsetof(SkiaRsWgslElementDesc, pos) == 32);
static_assert(offsetof(SkiaRsWgslElementDesc, layout) == 40);
static_assert(offsetof(SkiaRsWgslElementDesc, a) == 92);
static_assert(offsetof(SkiaRsWgslElementDesc, b) == 96);
static_assert(offsetof(SkiaRsWgslElementDesc, array_size) == 100);
static_assert(offsetof(SkiaRsWgslElementDesc, kind) == 104);

// ============================================================================
// Rust FFI Declarations (`skia-rs-ffi/src/sksl_wgsl.rs`)
// ============================================================================

using SkiaRsWgslStringCallback = void (*)(void* ctx, const uint8_t* ptr, size_t len);
using SkiaRsWgslErrorCallback = void (*)(void* ctx,
                                         int32_t start_offset,
                                         int32_t end_offset,
                                         const uint8_t* msg_ptr,
                                         size_t msg_len);

extern "C" {
void* skia_rs_sksl_wgsl_program_new();
void skia_rs_sksl_wgsl_program_free(void* prog);
uint32_t skia_rs_sksl_wgsl_add_type(void* prog,
                                    const SkiaRsWgslTypeDesc* desc,
                                    const SkiaRsWgslFieldDesc* fields,
                                    size_t field_count);
uint32_t skia_rs_sksl_wgsl_add_var(void* prog, const SkiaRsWgslVarDesc* desc);
void skia_rs_sksl_wgsl_set_var_initial_value(void* prog, uint32_t var_id, uint32_t init_expr);
uint32_t skia_rs_sksl_wgsl_add_func(void* prog,
                                    const SkiaRsWgslFuncDeclDesc* desc,
                                    const uint32_t* params,
                                    size_t param_count);
uint32_t skia_rs_sksl_wgsl_add_expr(void* prog,
                                    const SkiaRsWgslExprDesc* desc,
                                    const uint32_t* children,
                                    size_t child_count,
                                    const int8_t* swizzle,
                                    size_t swizzle_count);
uint32_t skia_rs_sksl_wgsl_add_stmt(void* prog,
                                    const SkiaRsWgslStmtDesc* desc,
                                    const uint32_t* children,
                                    size_t child_count,
                                    const SkiaRsWgslSwitchCaseDesc* cases,
                                    size_t case_count);
uint32_t skia_rs_sksl_wgsl_add_element(void* prog,
                                       const SkiaRsWgslElementDesc* desc,
                                       bool is_shared);
bool skia_rs_sksl_wgsl_generate(const void* prog,
                                const SkiaRsWgslShaderCaps* caps,
                                const SkiaRsWgslSettings* settings,
                                void* ctx,
                                SkiaRsWgslStringCallback on_output,
                                SkiaRsWgslErrorCallback on_error);
}

// ============================================================================
// C++ IR -> Rust IR Lowering
// ============================================================================

static SkiaRsWgslLayout pack_layout(const SkSL::Layout& l) {
    SkiaRsWgslLayout out{};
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

static SkiaRsWgslPosition pack_pos(SkSL::Position pos) {
    if (!pos.valid()) {
        return {-1, -1};
    }
    return {pos.startOffset(), pos.endOffset()};
}

class WgslProgramLowerer {
public:
    WgslProgramLowerer(const SkSL::Program& program, void* rustProg)
            : fProgram(program)
            , fContext(*program.fContext)
            , fTypes(program.fContext->fTypes)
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
    FfiWgslBuiltinTypeTag classifyBuiltinType(const SkSL::Type& t) const {
        if (t.matches(*fTypes.fFloat)) return FfiWgslBuiltinTypeTag::Float;
        if (t.matches(*fTypes.fHalf)) return FfiWgslBuiltinTypeTag::Half;
        if (t.matches(*fTypes.fInt)) return FfiWgslBuiltinTypeTag::Int;
        if (t.matches(*fTypes.fShort)) return FfiWgslBuiltinTypeTag::Short;
        if (t.matches(*fTypes.fUInt)) return FfiWgslBuiltinTypeTag::UInt;
        if (t.matches(*fTypes.fUShort)) return FfiWgslBuiltinTypeTag::UShort;
        if (t.matches(*fTypes.fBool)) return FfiWgslBuiltinTypeTag::Bool;
        if (t.matches(*fTypes.fFloatLiteral)) return FfiWgslBuiltinTypeTag::FloatLiteral;
        if (t.matches(*fTypes.fIntLiteral)) return FfiWgslBuiltinTypeTag::IntLiteral;
        if (t.matches(*fTypes.fHalf4)) return FfiWgslBuiltinTypeTag::Half4;
        if (t.matches(*fTypes.fFloat2)) return FfiWgslBuiltinTypeTag::Float2;
        if (t.matches(*fTypes.fAtomicUInt)) return FfiWgslBuiltinTypeTag::AtomicUInt;
        if (t.matches(*fTypes.fWriteOnlyTexture2D)) {
            return FfiWgslBuiltinTypeTag::WriteOnlyTexture2D;
        }
        if (t.matches(*fTypes.fReadOnlyTexture2D)) {
            return FfiWgslBuiltinTypeTag::ReadOnlyTexture2D;
        }
        return FfiWgslBuiltinTypeTag::None;
    }

    uint32_t lowerType(const SkSL::Type* type) {
        if (const uint32_t* existing = fTypeMap.find(type)) {
            return *existing;
        }

        const SkSL::Type& resolved = type->resolve().scalarTypeForLiteral();
        uint32_t resolvedId = (&resolved != type) ? this->lowerType(&resolved) : kInvalidId;

        const SkSL::Type& comp = type->componentType();
        uint32_t compId = (&comp != type) ? this->lowerType(&comp) : kInvalidId;

        uint32_t colTypeId = kInvalidId;
        if (type->isMatrix()) {
            const SkSL::Type& colType = type->columnType(fContext);
            colTypeId = this->lowerType(&colType);
        }

        std::vector<SkiaRsWgslFieldDesc> fieldDescs;
        if (type->isStruct()) {
            const SkSpan<const SkSL::Field> fields = type->fields();
            fieldDescs.reserve(fields.size());
            for (const SkSL::Field& f : fields) {
                uint32_t fTypeId = this->lowerType(f.fType);
                SkiaRsWgslFieldDesc fd{};
                fd.name_ptr = reinterpret_cast<const uint8_t*>(f.fName.data());
                fd.name_len = f.fName.size();
                fd.pos = pack_pos(f.fPosition);
                fd.layout = pack_layout(f.fLayout);
                fd.modifier_flags = f.fModifierFlags.value();
                fd.type_id = fTypeId;
                fieldDescs.push_back(fd);
            }
        }

        std::string_view name = type->name();
        std::string displayName = type->displayName();
        const char* abbrev = type->abbreviatedName();
        size_t abbrevLen = abbrev ? std::strlen(abbrev) : 0;

        SkiaRsWgslTypeDesc desc{};
        desc.name_ptr = reinterpret_cast<const uint8_t*>(name.data());
        desc.name_len = name.size();
        desc.display_name_ptr = reinterpret_cast<const uint8_t*>(displayName.data());
        desc.display_name_len = displayName.size();
        desc.abbreviated_name_ptr = reinterpret_cast<const uint8_t*>(abbrev);
        desc.abbreviated_name_len = abbrevLen;
        desc.slot_count = type->slotCount();
        desc.pos = pack_pos(type->fPosition);
        desc.resolved_type = resolvedId;
        desc.component_type = compId;
        desc.column_type = colTypeId;
        desc.columns = (type->isScalar() || type->isVector() || type->isMatrix() || type->isArray())
                               ? type->columns()
                               : 1;
        desc.rows = (type->isScalar() || type->isVector() || type->isMatrix()) ? type->rows() : 1;
        desc.dimensions = (type->isSampler() || type->typeKind() == SkSL::Type::TypeKind::kTexture)
                                  ? static_cast<int32_t>(type->dimensions())
                                  : static_cast<int32_t>(SpvDimMax);
        desc.type_kind = static_cast<int8_t>(type->typeKind());
        desc.number_kind = static_cast<int8_t>(type->numberKind());
        desc.texture_access = (type->typeKind() == SkSL::Type::TypeKind::kTexture)
                                      ? static_cast<int8_t>(type->textureAccess())
                                      : static_cast<int8_t>(SkSL::Type::TextureAccess::kSample);
        desc.builtin_tag = static_cast<uint8_t>(this->classifyBuiltinType(*type));
        desc.high_precision = type->highPrecision();
        desc.is_interface_block = type->isInterfaceBlock();

        uint32_t id = skia_rs_sksl_wgsl_add_type(
                fRustProg, &desc, fieldDescs.data(), fieldDescs.size());
        fTypeMap.set(type, id);
        return id;
    }

    uint32_t lowerVar(const SkSL::Variable* var) {
        if (const uint32_t* existing = fVarMap.find(var)) {
            return *existing;
        }
        uint32_t typeId = this->lowerType(&var->type());
        uint32_t ibTypeId = kInvalidId;
        if (const SkSL::InterfaceBlock* ib = var->interfaceBlock()) {
            ibTypeId = this->lowerType(&ib->var()->type().componentType());
        }

        std::string_view name = var->name();
        std::string mangled = std::string(var->mangledName());
        SkiaRsWgslVarDesc desc{};
        desc.name_ptr = reinterpret_cast<const uint8_t*>(name.data());
        desc.name_len = name.size();
        desc.mangled_name_ptr = reinterpret_cast<const uint8_t*>(mangled.data());
        desc.mangled_name_len = mangled.size();
        desc.pos = pack_pos(var->fPosition);
        desc.var_decl_pos = var->varDeclaration() ? pack_pos(var->varDeclaration()->position())
                                                  : pack_pos(var->fPosition);
        desc.layout = pack_layout(var->layout());
        desc.type_id = typeId;
        desc.interface_block_type = ibTypeId;
        desc.modifier_flags = var->modifierFlags().value();
        desc.write_count = -1;
        if (fProgram.fUsage) {
            if (const auto* counts = fProgram.fUsage->fVariableCounts.find(var)) {
                desc.write_count = counts->fWrite;
            } else {
                desc.write_count = 0;
            }
        }
        desc.storage = static_cast<int8_t>(var->storage());
        desc.is_builtin = var->isBuiltin();

        uint32_t id = skia_rs_sksl_wgsl_add_var(fRustProg, &desc);
        fVarMap.set(var, id);

        if (var->modifierFlags().isConst()) {
            if (const SkSL::Expression* init = var->initialValue()) {
                uint32_t initId = this->lowerExpr(*init);
                skia_rs_sksl_wgsl_set_var_initial_value(fRustProg, id, initId);
            }
        }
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
        std::string_view name = decl->name();
        std::string mangled = decl->mangledName();
        SkiaRsWgslFuncDeclDesc desc{};
        desc.name_ptr = reinterpret_cast<const uint8_t*>(name.data());
        desc.name_len = name.size();
        desc.mangled_name_ptr = reinterpret_cast<const uint8_t*>(mangled.data());
        desc.mangled_name_len = mangled.size();
        desc.return_type = retTypeId;
        desc.modifier_flags = decl->modifierFlags().value();
        desc.main_coords_param = coordsParam ? this->lowerVar(coordsParam) : kInvalidId;
        desc.intrinsic_kind = static_cast<int8_t>(decl->intrinsicKind());
        desc.is_main = decl->isMain();

        uint32_t id = skia_rs_sksl_wgsl_add_func(
                fRustProg, &desc, paramIds.data(), paramIds.size());
        fFuncMap.set(decl, id);
        return id;
    }

    uint32_t lowerExpr(const SkSL::Expression& expr) {
        uint32_t exprTypeId = this->lowerType(&expr.type());
        SkiaRsWgslExprDesc desc{};
        desc.expr_type = exprTypeId;
        desc.pos = pack_pos(expr.position());

        std::vector<uint32_t> children;
        std::vector<int8_t> swizzleComps;

        switch (expr.kind()) {
            case SkSL::Expression::Kind::kBinary: {
                const auto& b = expr.as<SkSL::BinaryExpression>();
                desc.kind = static_cast<uint8_t>(FfiWgslExprKind::Binary);
                desc.op = static_cast<uint8_t>(b.getOperator().kind());
                desc.a = this->lowerExpr(*b.left());
                desc.b = this->lowerExpr(*b.right());
                break;
            }
            case SkSL::Expression::Kind::kConstructorArray: {
                const auto& c = expr.asAnyConstructor();
                desc.kind = static_cast<uint8_t>(FfiWgslExprKind::ConstructorArray);
                desc.aux_type_or_func = this->lowerType(&c.type());
                auto span = c.argumentSpan();
                children.reserve(span.size());
                for (const auto& arg : span) {
                    children.push_back(this->lowerExpr(*arg));
                }
                break;
            }
            case SkSL::Expression::Kind::kConstructorStruct: {
                const auto& c = expr.asAnyConstructor();
                desc.kind = static_cast<uint8_t>(FfiWgslExprKind::ConstructorStruct);
                desc.aux_type_or_func = this->lowerType(&c.type());
                auto span = c.argumentSpan();
                children.reserve(span.size());
                for (const auto& arg : span) {
                    children.push_back(this->lowerExpr(*arg));
                }
                break;
            }
            case SkSL::Expression::Kind::kConstructorArrayCast: {
                const auto& c = expr.as<SkSL::ConstructorArrayCast>();
                desc.kind = static_cast<uint8_t>(FfiWgslExprKind::ConstructorArrayCast);
                desc.aux_type_or_func = this->lowerType(&c.type());
                desc.a = this->lowerExpr(*c.argument());
                break;
            }
            case SkSL::Expression::Kind::kConstructorCompound: {
                const auto& c = expr.as<SkSL::ConstructorCompound>();
                desc.kind = static_cast<uint8_t>(FfiWgslExprKind::ConstructorCompound);
                desc.aux_type_or_func = this->lowerType(&c.type());
                children.reserve(c.arguments().size());
                for (const auto& arg : c.arguments()) {
                    children.push_back(this->lowerExpr(*arg));
                }
                break;
            }
            case SkSL::Expression::Kind::kConstructorDiagonalMatrix: {
                const auto& c = expr.as<SkSL::ConstructorDiagonalMatrix>();
                desc.kind = static_cast<uint8_t>(FfiWgslExprKind::ConstructorDiagonalMatrix);
                desc.aux_type_or_func = this->lowerType(&c.type());
                desc.a = this->lowerExpr(*c.argument());
                break;
            }
            case SkSL::Expression::Kind::kConstructorSplat: {
                const auto& c = expr.asAnyConstructor();
                desc.kind = static_cast<uint8_t>(FfiWgslExprKind::ConstructorSplat);
                desc.aux_type_or_func = this->lowerType(&c.type());
                desc.a = this->lowerExpr(*c.argumentSpan().front());
                break;
            }
            case SkSL::Expression::Kind::kConstructorMatrixResize: {
                const auto& c = expr.as<SkSL::ConstructorMatrixResize>();
                desc.kind = static_cast<uint8_t>(FfiWgslExprKind::ConstructorMatrixResize);
                desc.aux_type_or_func = this->lowerType(&c.type());
                desc.a = this->lowerExpr(*c.argument());
                break;
            }
            case SkSL::Expression::Kind::kConstructorScalarCast: {
                const auto& c = expr.asAnyConstructor();
                desc.kind = static_cast<uint8_t>(FfiWgslExprKind::ConstructorScalarCast);
                desc.aux_type_or_func = this->lowerType(&c.type());
                desc.a = this->lowerExpr(*c.argumentSpan().front());
                break;
            }
            case SkSL::Expression::Kind::kConstructorCompoundCast: {
                const auto& c = expr.asAnyConstructor();
                desc.kind = static_cast<uint8_t>(FfiWgslExprKind::ConstructorCompoundCast);
                desc.aux_type_or_func = this->lowerType(&c.type());
                desc.a = this->lowerExpr(*c.argumentSpan().front());
                break;
            }
            case SkSL::Expression::Kind::kEmpty: {
                desc.kind = static_cast<uint8_t>(FfiWgslExprKind::Empty);
                break;
            }
            case SkSL::Expression::Kind::kFieldAccess: {
                const auto& f = expr.as<SkSL::FieldAccess>();
                desc.kind = static_cast<uint8_t>(FfiWgslExprKind::FieldAccess);
                desc.a = this->lowerExpr(*f.base());
                desc.b = static_cast<uint32_t>(f.fieldIndex());
                desc.owner_kind = static_cast<int8_t>(f.ownerKind());
                break;
            }
            case SkSL::Expression::Kind::kFunctionCall: {
                const auto& c = expr.as<SkSL::FunctionCall>();
                desc.kind = static_cast<uint8_t>(FfiWgslExprKind::FunctionCall);
                desc.aux_type_or_func = this->lowerFuncDecl(&c.function());
                if (c.function().intrinsicKind() == SkSL::k_subgroupBroadcast_IntrinsicKind &&
                    c.arguments().size() >= 2) {
                    SKSL_INT id = 0;
                    if (SkSL::ConstantFolder::GetConstantInt(*c.arguments()[1], &id)) {
                        desc.has_const_int = true;
                        desc.int_val = id;
                    }
                }
                children.reserve(c.arguments().size());
                for (const auto& arg : c.arguments()) {
                    children.push_back(this->lowerExpr(*arg));
                }
                break;
            }
            case SkSL::Expression::Kind::kIndex: {
                const auto& idx = expr.as<SkSL::IndexExpression>();
                desc.kind = static_cast<uint8_t>(FfiWgslExprKind::Index);
                desc.a = this->lowerExpr(*idx.base());
                desc.b = this->lowerExpr(*idx.index());
                break;
            }
            case SkSL::Expression::Kind::kLiteral: {
                const auto& l = expr.as<SkSL::Literal>();
                if (l.type().isBoolean()) {
                    desc.kind = static_cast<uint8_t>(FfiWgslExprKind::LiteralBool);
                    desc.int_val = l.boolValue() ? 1 : 0;
                } else if (l.type().isInteger()) {
                    desc.kind = static_cast<uint8_t>(FfiWgslExprKind::LiteralInt);
                    desc.int_val = l.intValue();
                } else {
                    desc.kind = static_cast<uint8_t>(FfiWgslExprKind::LiteralFloat);
                    desc.float_val = l.floatValue();
                }
                break;
            }
            case SkSL::Expression::Kind::kPrefix: {
                const auto& p = expr.as<SkSL::PrefixExpression>();
                desc.kind = static_cast<uint8_t>(FfiWgslExprKind::Prefix);
                desc.op = static_cast<uint8_t>(p.getOperator().kind());
                desc.a = this->lowerExpr(*p.operand());
                break;
            }
            case SkSL::Expression::Kind::kPostfix: {
                const auto& p = expr.as<SkSL::PostfixExpression>();
                desc.kind = static_cast<uint8_t>(FfiWgslExprKind::Postfix);
                desc.op = static_cast<uint8_t>(p.getOperator().kind());
                desc.a = this->lowerExpr(*p.operand());
                break;
            }
            case SkSL::Expression::Kind::kSetting: {
                const auto& s = expr.as<SkSL::Setting>();
                std::string_view name = s.name();
                desc.kind = static_cast<uint8_t>(FfiWgslExprKind::Setting);
                desc.text_ptr = reinterpret_cast<const uint8_t*>(name.data());
                desc.text_len = name.size();
                break;
            }
            case SkSL::Expression::Kind::kSwizzle: {
                const auto& sw = expr.as<SkSL::Swizzle>();
                desc.kind = static_cast<uint8_t>(FfiWgslExprKind::Swizzle);
                desc.a = this->lowerExpr(*sw.base());
                swizzleComps.reserve(sw.components().size());
                for (int8_t comp : sw.components()) {
                    swizzleComps.push_back(comp);
                }
                break;
            }
            case SkSL::Expression::Kind::kTernary: {
                const auto& t = expr.as<SkSL::TernaryExpression>();
                desc.kind = static_cast<uint8_t>(FfiWgslExprKind::Ternary);
                desc.a = this->lowerExpr(*t.test());
                desc.b = this->lowerExpr(*t.ifTrue());
                desc.c = this->lowerExpr(*t.ifFalse());
                break;
            }
            case SkSL::Expression::Kind::kVariableReference: {
                const auto& ref = expr.as<SkSL::VariableReference>();
                desc.kind = static_cast<uint8_t>(FfiWgslExprKind::VariableReference);
                desc.aux_type_or_func = this->lowerVar(ref.variable());
                desc.ref_kind = static_cast<int8_t>(ref.refKind());
                break;
            }
            default:
                SkDEBUGFAILF("unsupported expression: %s", expr.description().c_str());
                desc.kind = static_cast<uint8_t>(FfiWgslExprKind::Empty);
                break;
        }

        return skia_rs_sksl_wgsl_add_expr(fRustProg,
                                          &desc,
                                          children.data(),
                                          children.size(),
                                          swizzleComps.data(),
                                          swizzleComps.size());
    }

    uint32_t lowerStmt(const SkSL::Statement& s) {
        SkiaRsWgslStmtDesc desc{};
        desc.is_empty = s.isEmpty();
        desc.pos = pack_pos(s.position());

        std::vector<uint32_t> children;
        std::vector<SkiaRsWgslSwitchCaseDesc> cases;

        switch (s.kind()) {
            case SkSL::Statement::Kind::kBlock: {
                const auto& b = s.as<SkSL::Block>();
                desc.kind = static_cast<uint8_t>(FfiWgslStmtKind::Block);
                desc.flag = b.isScope();
                children.reserve(b.children().size());
                for (const auto& child : b.children()) {
                    children.push_back(this->lowerStmt(*child));
                }
                break;
            }
            case SkSL::Statement::Kind::kBreak:
                desc.kind = static_cast<uint8_t>(FfiWgslStmtKind::Break);
                break;
            case SkSL::Statement::Kind::kContinue:
                desc.kind = static_cast<uint8_t>(FfiWgslStmtKind::Continue);
                break;
            case SkSL::Statement::Kind::kDiscard:
                desc.kind = static_cast<uint8_t>(FfiWgslStmtKind::Discard);
                break;
            case SkSL::Statement::Kind::kDo: {
                const auto& d = s.as<SkSL::DoStatement>();
                desc.kind = static_cast<uint8_t>(FfiWgslStmtKind::Do);
                desc.a = this->lowerStmt(*d.statement());
                desc.b = this->lowerExpr(*d.test());
                break;
            }
            case SkSL::Statement::Kind::kExpression: {
                const auto& e = s.as<SkSL::ExpressionStatement>();
                desc.kind = static_cast<uint8_t>(FfiWgslStmtKind::Expression);
                desc.a = this->lowerExpr(*e.expression());
                break;
            }
            case SkSL::Statement::Kind::kFor: {
                const auto& f = s.as<SkSL::ForStatement>();
                desc.kind = static_cast<uint8_t>(FfiWgslStmtKind::For);
                desc.a = f.initializer() ? this->lowerStmt(*f.initializer()) : kInvalidId;
                desc.b = f.test() ? this->lowerExpr(*f.test()) : kInvalidId;
                desc.c = f.next() ? this->lowerExpr(*f.next()) : kInvalidId;
                desc.d = this->lowerStmt(*f.statement());
                if (const SkSL::LoopUnrollInfo* ui = f.unrollInfo()) {
                    desc.has_unroll_info = true;
                    desc.unroll_count = ui->fCount;
                }
                break;
            }
            case SkSL::Statement::Kind::kIf: {
                const auto& stmt = s.as<SkSL::IfStatement>();
                desc.kind = static_cast<uint8_t>(FfiWgslStmtKind::If);
                desc.a = this->lowerExpr(*stmt.test());
                desc.b = this->lowerStmt(*stmt.ifTrue());
                desc.c = stmt.ifFalse() ? this->lowerStmt(*stmt.ifFalse()) : kInvalidId;
                break;
            }
            case SkSL::Statement::Kind::kNop:
                desc.kind = static_cast<uint8_t>(FfiWgslStmtKind::Nop);
                break;
            case SkSL::Statement::Kind::kReturn: {
                const auto& r = s.as<SkSL::ReturnStatement>();
                desc.kind = static_cast<uint8_t>(FfiWgslStmtKind::Return);
                desc.a = r.expression() ? this->lowerExpr(*r.expression()) : kInvalidId;
                break;
            }
            case SkSL::Statement::Kind::kSwitch: {
                const auto& sw = s.as<SkSL::SwitchStatement>();
                desc.kind = static_cast<uint8_t>(FfiWgslStmtKind::Switch);
                desc.a = this->lowerExpr(*sw.value());
                cases.reserve(sw.cases().size());
                for (const auto& stmt : sw.cases()) {
                    const auto& c = stmt->as<SkSL::SwitchCase>();
                    SkiaRsWgslSwitchCaseDesc cd{};
                    cd.is_default = c.isDefault();
                    cd.value = c.isDefault() ? 0 : c.value();
                    cd.stmt = this->lowerStmt(*c.statement());
                    cases.push_back(cd);
                }
                break;
            }
            case SkSL::Statement::Kind::kVarDeclaration: {
                const auto& vd = s.as<SkSL::VarDeclaration>();
                desc.kind = static_cast<uint8_t>(FfiWgslStmtKind::VarDeclaration);
                desc.a = this->lowerVar(vd.var());
                desc.b = this->lowerType(&vd.baseType());
                desc.array_size = vd.arraySize();
                desc.c = vd.value() ? this->lowerExpr(*vd.value()) : kInvalidId;
                break;
            }
            default:
                SkDEBUGFAILF("unsupported statement: %s", s.description().c_str());
                desc.kind = static_cast<uint8_t>(FfiWgslStmtKind::Nop);
                break;
        }

        return skia_rs_sksl_wgsl_add_stmt(fRustProg,
                                          &desc,
                                          children.data(),
                                          children.size(),
                                          cases.data(),
                                          cases.size());
    }

    void lowerElement(const SkSL::ProgramElement& e, bool isShared) {
        SkiaRsWgslElementDesc desc{};
        desc.pos = pack_pos(e.fPosition);

        switch (e.kind()) {
            case SkSL::ProgramElement::Kind::kExtension: {
                const auto& ext = e.as<SkSL::Extension>();
                std::string_view name = ext.name();
                desc.kind = static_cast<uint8_t>(FfiWgslElementKind::Extension);
                desc.name_ptr = reinterpret_cast<const uint8_t*>(name.data());
                desc.name_len = name.size();
                break;
            }
            case SkSL::ProgramElement::Kind::kGlobalVar: {
                const auto& gv = e.as<SkSL::GlobalVarDeclaration>();
                desc.kind = static_cast<uint8_t>(FfiWgslElementKind::GlobalVar);
                desc.a = this->lowerStmt(gv.varDeclaration());
                break;
            }
            case SkSL::ProgramElement::Kind::kInterfaceBlock: {
                const auto& intf = e.as<SkSL::InterfaceBlock>();
                std::string_view typeName = intf.typeName();
                std::string_view instName = intf.instanceName();
                const SkSL::Type* structType = &intf.var()->type().componentType();
                desc.kind = static_cast<uint8_t>(FfiWgslElementKind::InterfaceBlock);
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
                desc.kind = static_cast<uint8_t>(FfiWgslElementKind::Function);
                desc.a = this->lowerFuncDecl(&fn.declaration());
                desc.b = this->lowerStmt(*fn.body());
                break;
            }
            case SkSL::ProgramElement::Kind::kFunctionPrototype: {
                const auto& fp = e.as<SkSL::FunctionPrototype>();
                desc.kind = static_cast<uint8_t>(FfiWgslElementKind::FunctionPrototype);
                desc.a = this->lowerFuncDecl(&fp.declaration());
                break;
            }
            case SkSL::ProgramElement::Kind::kModifiers: {
                const auto& mod = e.as<SkSL::ModifiersDeclaration>();
                desc.kind = static_cast<uint8_t>(FfiWgslElementKind::Modifiers);
                desc.pos = pack_pos(mod.position());
                desc.layout = pack_layout(mod.layout());
                break;
            }
            case SkSL::ProgramElement::Kind::kStructDefinition: {
                const auto& sd = e.as<SkSL::StructDefinition>();
                desc.kind = static_cast<uint8_t>(FfiWgslElementKind::StructDefinition);
                desc.a = this->lowerType(&sd.type());
                break;
            }
            default:
                SkDEBUGFAILF("unsupported program element: %s\n", e.description().c_str());
                return;
        }

        skia_rs_sksl_wgsl_add_element(fRustProg, &desc, isShared);
    }

    const SkSL::Program& fProgram;
    const SkSL::Context& fContext;
    const SkSL::BuiltinTypes& fTypes;
    void* fRustProg;

    skia_private::THashMap<const SkSL::Type*, uint32_t> fTypeMap;
    skia_private::THashMap<const SkSL::Variable*, uint32_t> fVarMap;
    skia_private::THashMap<const SkSL::FunctionDeclaration*, uint32_t> fFuncMap;
};

struct WgslCallbackCtx {
    SkSL::OutputStream* out;
    SkSL::ErrorReporter* errors;
};

void wgsl_on_output(void* ctx, const uint8_t* ptr, size_t len) {
    auto* c = static_cast<WgslCallbackCtx*>(ctx);
    if (len > 0) {
        c->out->write(ptr, len);
    }
}

void wgsl_on_error(void* ctx,
                   int32_t start_offset,
                   int32_t end_offset,
                   const uint8_t* msg_ptr,
                   size_t msg_len) {
    auto* c = static_cast<WgslCallbackCtx*>(ctx);
    SkSL::Position pos =
            start_offset < 0 ? SkSL::Position() : SkSL::Position::Range(start_offset, end_offset);
    c->errors->error(pos, std::string_view(reinterpret_cast<const char*>(msg_ptr), msg_len));
}

bool generate_wgsl_into(SkSL::Program& program,
                        const SkSL::ShaderCaps* caps,
                        SkSL::OutputStream& out,
                        SkSL::PrettyPrint pp,
                        SkSL::IncludeSyntheticCode isc) {
    void* rustProg = skia_rs_sksl_wgsl_program_new();
    WgslProgramLowerer lowerer(program, rustProg);
    lowerer.lowerAll();

    SkiaRsWgslShaderCaps ffiCaps{};
    ffiCaps.subgroup_support = caps->fSubgroupSupport;
    ffiCaps.subgroup_maximal_reconvergence = caps->fSubgroupMaximalReconvergence;
    ffiCaps.must_do_op_between_floor_and_abs = caps->fMustDoOpBetweenFloorAndAbs;
    ffiCaps.must_guard_division_even_after_explicit_zero_check =
            caps->fMustGuardDivisionEvenAfterExplicitZeroCheck;
    ffiCaps.atan2_implemented_as_atan_y_over_x = caps->fAtan2ImplementedAsAtanYOverX;
    ffiCaps.float_is_32_bits = caps->fFloatIs32Bits;
    ffiCaps.integer_support = caps->fIntegerSupport;
    ffiCaps.builtin_determinant_support = caps->fBuiltinDeterminantSupport;
    ffiCaps.rewrite_matrix_vector_multiply = caps->fRewriteMatrixVectorMultiply;
    ffiCaps.perlin_noise_rounding_fix = caps->fPerlinNoiseRoundingFix;

    SkiaRsWgslSettings ffiSettings{};
    ffiSettings.default_uniform_binding = program.fConfig->fSettings.fDefaultUniformBinding;
    ffiSettings.default_uniform_set = program.fConfig->fSettings.fDefaultUniformSet;
    ffiSettings.kind = static_cast<int8_t>(program.fConfig->fKind);
    ffiSettings.force_high_precision = program.fConfig->fSettings.fForceHighPrecision;
    ffiSettings.sharpen_textures = program.fConfig->fSettings.fSharpenTextures;
    ffiSettings.optimize = program.fConfig->fSettings.fOptimize;
    ffiSettings.use_last_frag_color = program.fInterface.fUseLastFragColor;
    ffiSettings.output_secondary_color = program.fInterface.fOutputSecondaryColor;
    ffiSettings.use_subgroups = program.fInterface.fUseSubgroups;
    ffiSettings.pretty_print = static_cast<uint8_t>(pp);
    ffiSettings.include_synthetic_code = static_cast<uint8_t>(isc);
#if defined(SK_DEBUG)
    ffiSettings.emit_debug_comments = true;
#else
    ffiSettings.emit_debug_comments = false;
#endif

    WgslCallbackCtx cbCtx{&out, program.fContext->fErrors};
    skia_rs_sksl_wgsl_generate(
            rustProg, &ffiCaps, &ffiSettings, &cbCtx, wgsl_on_output, wgsl_on_error);
    skia_rs_sksl_wgsl_program_free(rustProg);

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
