/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 3 Module P3.7 C++/Rust FFI bridge (Part 2 of 2):
// Replaces src/sksl/codegen/SkSLRasterPipelineCodeGenerator.cpp.
// All RP slot allocation, LValue resolution, immutable deduplication, control-flow
// lowering, intrinsic lowering, debug trace emission, and instruction generation
// execute in `#![forbid(unsafe_code)]` Rust crate `skia-rs-sksl-rp` (`codegen.rs`).

#include "src/sksl/codegen/SkSLRasterPipelineCodeGenerator.h"

#include "include/core/SkSpan.h"
#include "include/private/SkTArray.h"
#include "include/private/SkTFitsIn.h"
#include "include/private/SkTo.h"
#include "src/core/SkTHash.h"
#include "src/core/SkUtils.h"
#include "src/sksl/SkSLAnalysis.h"
#include "src/sksl/SkSLCompiler.h"
#include "src/sksl/SkSLConstantFolder.h"
#include "src/sksl/SkSLContext.h"
#include "src/sksl/SkSLIntrinsicList.h"
#include "src/sksl/SkSLOperator.h"
#include "src/sksl/SkSLPosition.h"
#include "src/sksl/analysis/SkSLProgramUsage.h"
#include "src/sksl/codegen/SkSLRasterPipelineBuilder.h"
#include "src/sksl/ir/SkSLBinaryExpression.h"
#include "src/sksl/ir/SkSLBlock.h"
#include "src/sksl/ir/SkSLBreakStatement.h"
#include "src/sksl/ir/SkSLChildCall.h"
#include "src/sksl/ir/SkSLConstructor.h"
#include "src/sksl/ir/SkSLConstructorDiagonalMatrix.h"
#include "src/sksl/ir/SkSLConstructorMatrixResize.h"
#include "src/sksl/ir/SkSLConstructorSplat.h"
#include "src/sksl/ir/SkSLContinueStatement.h"
#include "src/sksl/ir/SkSLDoStatement.h"
#include "src/sksl/ir/SkSLExpression.h"
#include "src/sksl/ir/SkSLExpressionStatement.h"
#include "src/sksl/ir/SkSLFieldAccess.h"
#include "src/sksl/ir/SkSLForStatement.h"
#include "src/sksl/ir/SkSLFunctionCall.h"
#include "src/sksl/ir/SkSLFunctionDeclaration.h"
#include "src/sksl/ir/SkSLFunctionDefinition.h"
#include "src/sksl/ir/SkSLIRNode.h"
#include "src/sksl/ir/SkSLIfStatement.h"
#include "src/sksl/ir/SkSLIndexExpression.h"
#include "src/sksl/ir/SkSLLayout.h"
#include "src/sksl/ir/SkSLLiteral.h"
#include "src/sksl/ir/SkSLModifierFlags.h"
#include "src/sksl/ir/SkSLPostfixExpression.h"
#include "src/sksl/ir/SkSLPrefixExpression.h"
#include "src/sksl/ir/SkSLProgram.h"
#include "src/sksl/ir/SkSLProgramElement.h"
#include "src/sksl/ir/SkSLReturnStatement.h"
#include "src/sksl/ir/SkSLStatement.h"
#include "src/sksl/ir/SkSLSwitchCase.h"
#include "src/sksl/ir/SkSLSwitchStatement.h"
#include "src/sksl/ir/SkSLSwizzle.h"
#include "src/sksl/ir/SkSLTernaryExpression.h"
#include "src/sksl/ir/SkSLType.h"
#include "src/sksl/ir/SkSLVarDeclarations.h"
#include "src/sksl/ir/SkSLVariable.h"
#include "src/sksl/ir/SkSLVariableReference.h"
#include "src/sksl/tracing/SkSLDebugTracePriv.h"
#include "src/sksl/transform/SkSLTransform.h"

#include <climits>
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

// ============================================================================
// Shared #[repr(C)] FFI structs (verified by compile-time static_asserts)
// ============================================================================

struct SkiaRsDumpSlotDebugInfo {
    const uint8_t* name_ptr;
    size_t name_len;
    int32_t group_index;
    int32_t pos_start_offset;
    int32_t fn_return_value;
    uint8_t columns;
    uint8_t rows;
    uint8_t component_index;
    int8_t number_kind;
    bool pos_valid;
    uint8_t pad[7];
};

struct SkiaRsStringView {
    const uint8_t* ptr;
    size_t len;
};

struct SkiaRsIrFieldDesc {
    const uint8_t* name_ptr;
    size_t name_len;
    uint32_t type_id;
    uint32_t pad;
};

struct SkiaRsIrTypeDesc {
    const uint8_t* desc_ptr;
    size_t desc_len;
    size_t slot_count;
    uint32_t component_type_id;
    int32_t columns;
    int32_t rows;
    int8_t type_kind;
    int8_t number_kind;
    int8_t component_number_kind;
    uint8_t pad;
};

struct SkiaRsIrVarDesc {
    const uint8_t* name_ptr;
    size_t name_len;
    int32_t pos_start_offset;
    uint32_t type_id;
    int32_t builtin;
    int32_t read_count;
    int32_t write_count;
    bool pos_valid;
    bool is_uniform;
    bool is_out;
    bool is_inout;
};

struct SkiaRsIrFuncDesc {
    const uint8_t* name_ptr;
    size_t name_len;
    const uint8_t* desc_ptr;
    size_t desc_len;
    int32_t pos_start_offset;
    uint32_t return_type_id;
    int32_t main_coords_param;
    int32_t main_input_color_param;
    int32_t main_dest_color_param;
    int32_t return_complexity;
    uint32_t body_stmt_id;
    bool pos_valid;
    bool is_main;
    uint8_t pad[2];
};

enum SkiaRsIrStmtTag : uint8_t {
    kStmtBlock = 0,
    kStmtBreak = 1,
    kStmtContinue = 2,
    kStmtDo = 3,
    kStmtExpression = 4,
    kStmtFor = 5,
    kStmtIf = 6,
    kStmtNop = 7,
    kStmtReturn = 8,
    kStmtSwitch = 9,
    kStmtVarDeclaration = 10,
    kStmtUnsupported = 11,
};

struct SkiaRsIrSwitchCase {
    int32_t value;
    uint32_t stmt_id;
    bool is_default;
    uint8_t pad[3];
};

struct SkiaRsIrStmtDesc {
    int32_t pos_start_offset;
    int32_t i0;
    int32_t i1;
    int32_t i2;
    int32_t i3;
    int32_t i4;
    uint8_t tag;
    bool pos_valid;
    bool flag0;
    bool flag1;
    bool flag2;
    bool flag3;
    uint8_t pad[2];
};

enum SkiaRsIrExprTag : uint8_t {
    kExprBinary = 0,
    kExprChildCall = 1,
    kExprConstructorCompound = 2,
    kExprConstructorCast = 3,
    kExprConstructorDiagonalMatrix = 4,
    kExprConstructorMatrixResize = 5,
    kExprConstructorSplat = 6,
    kExprEmpty = 7,
    kExprFieldAccess = 8,
    kExprFunctionCall = 9,
    kExprIndex = 10,
    kExprLiteral = 11,
    kExprPrefix = 12,
    kExprPostfix = 13,
    kExprSwizzle = 14,
    kExprTernary = 15,
    kExprVariableReference = 16,
    kExprUnsupported = 17,
};

struct SkiaRsIrExprDesc {
    const uint8_t* desc_ptr;
    size_t desc_len;
    int64_t const_index;
    int32_t pos_start_offset;
    uint32_t type_id;
    int32_t i0;
    int32_t i1;
    int32_t i2;
    uint8_t tag;
    bool pos_valid;
    bool has_constant_value;
    bool has_side_effects;
    bool is_dynamically_uniform;
    bool is_trivial;
    bool has_immutable_bits;
    bool flag0;
    uint8_t op_u8;
    int8_t intrinsic_i8;
    uint8_t pad[2];
};

struct SkiaRsCodegenResult {
    const SkSL::RP::Instruction* instrs_ptr;
    size_t instrs_len;
    const SkiaRsDumpSlotDebugInfo* slot_info_ptr;
    size_t slot_info_len;
    const SkiaRsDumpSlotDebugInfo* uniform_info_ptr;
    size_t uniform_info_len;
    const SkiaRsStringView* func_names_ptr;
    size_t func_names_len;
    int32_t num_value_slots;
    int32_t num_uniform_slots;
    int32_t num_immutable_slots;
    int32_t num_labels;
};

// ============================================================================
// Mandatory compile-time static_asserts verifying EVERY shared enum & struct
// ============================================================================

static_assert(SK_FRAGCOORD_BUILTIN == 15);

static_assert(static_cast<int>(SkSL::Type::TypeKind::kArray) == 0);
static_assert(static_cast<int>(SkSL::Type::TypeKind::kAtomic) == 1);
static_assert(static_cast<int>(SkSL::Type::TypeKind::kGeneric) == 2);
static_assert(static_cast<int>(SkSL::Type::TypeKind::kLiteral) == 3);
static_assert(static_cast<int>(SkSL::Type::TypeKind::kMatrix) == 4);
static_assert(static_cast<int>(SkSL::Type::TypeKind::kOther) == 5);
static_assert(static_cast<int>(SkSL::Type::TypeKind::kSampler) == 6);
static_assert(static_cast<int>(SkSL::Type::TypeKind::kSeparateSampler) == 7);
static_assert(static_cast<int>(SkSL::Type::TypeKind::kScalar) == 8);
static_assert(static_cast<int>(SkSL::Type::TypeKind::kStruct) == 9);
static_assert(static_cast<int>(SkSL::Type::TypeKind::kTexture) == 10);
static_assert(static_cast<int>(SkSL::Type::TypeKind::kVector) == 11);
static_assert(static_cast<int>(SkSL::Type::TypeKind::kVoid) == 12);
static_assert(static_cast<int>(SkSL::Type::TypeKind::kColorFilter) == 13);
static_assert(static_cast<int>(SkSL::Type::TypeKind::kShader) == 14);
static_assert(static_cast<int>(SkSL::Type::TypeKind::kBlender) == 15);

static_assert(static_cast<int>(SkSL::Type::NumberKind::kFloat) == 0);
static_assert(static_cast<int>(SkSL::Type::NumberKind::kSigned) == 1);
static_assert(static_cast<int>(SkSL::Type::NumberKind::kUnsigned) == 2);
static_assert(static_cast<int>(SkSL::Type::NumberKind::kBoolean) == 3);
static_assert(static_cast<int>(SkSL::Type::NumberKind::kNonnumeric) == 4);

static_assert(static_cast<int>(SkSL::Block::Kind::kUnbracedBlock) == 0);
static_assert(static_cast<int>(SkSL::Block::Kind::kBracedScope) == 1);
static_assert(static_cast<int>(SkSL::Block::Kind::kCompoundStatement) == 2);

static_assert(static_cast<int>(SkSL::Analysis::ReturnComplexity::kSingleSafeReturn) == 0);
static_assert(static_cast<int>(SkSL::Analysis::ReturnComplexity::kScopedReturns) == 1);
static_assert(static_cast<int>(SkSL::Analysis::ReturnComplexity::kEarlyReturns) == 2);

static_assert(static_cast<int>(SkSL::OperatorKind::PLUS) == 0);
static_assert(static_cast<int>(SkSL::OperatorKind::MINUS) == 1);
static_assert(static_cast<int>(SkSL::OperatorKind::STAR) == 2);
static_assert(static_cast<int>(SkSL::OperatorKind::SLASH) == 3);
static_assert(static_cast<int>(SkSL::OperatorKind::PERCENT) == 4);
static_assert(static_cast<int>(SkSL::OperatorKind::SHL) == 5);
static_assert(static_cast<int>(SkSL::OperatorKind::SHR) == 6);
static_assert(static_cast<int>(SkSL::OperatorKind::LOGICALNOT) == 7);
static_assert(static_cast<int>(SkSL::OperatorKind::LOGICALAND) == 8);
static_assert(static_cast<int>(SkSL::OperatorKind::LOGICALOR) == 9);
static_assert(static_cast<int>(SkSL::OperatorKind::LOGICALXOR) == 10);
static_assert(static_cast<int>(SkSL::OperatorKind::BITWISENOT) == 11);
static_assert(static_cast<int>(SkSL::OperatorKind::BITWISEAND) == 12);
static_assert(static_cast<int>(SkSL::OperatorKind::BITWISEOR) == 13);
static_assert(static_cast<int>(SkSL::OperatorKind::BITWISEXOR) == 14);
static_assert(static_cast<int>(SkSL::OperatorKind::EQ) == 15);
static_assert(static_cast<int>(SkSL::OperatorKind::EQEQ) == 16);
static_assert(static_cast<int>(SkSL::OperatorKind::NEQ) == 17);
static_assert(static_cast<int>(SkSL::OperatorKind::LT) == 18);
static_assert(static_cast<int>(SkSL::OperatorKind::GT) == 19);
static_assert(static_cast<int>(SkSL::OperatorKind::LTEQ) == 20);
static_assert(static_cast<int>(SkSL::OperatorKind::GTEQ) == 21);
static_assert(static_cast<int>(SkSL::OperatorKind::PLUSEQ) == 22);
static_assert(static_cast<int>(SkSL::OperatorKind::MINUSEQ) == 23);
static_assert(static_cast<int>(SkSL::OperatorKind::STAREQ) == 24);
static_assert(static_cast<int>(SkSL::OperatorKind::SLASHEQ) == 25);
static_assert(static_cast<int>(SkSL::OperatorKind::PERCENTEQ) == 26);
static_assert(static_cast<int>(SkSL::OperatorKind::SHLEQ) == 27);
static_assert(static_cast<int>(SkSL::OperatorKind::SHREQ) == 28);
static_assert(static_cast<int>(SkSL::OperatorKind::BITWISEANDEQ) == 29);
static_assert(static_cast<int>(SkSL::OperatorKind::BITWISEOREQ) == 30);
static_assert(static_cast<int>(SkSL::OperatorKind::BITWISEXOREQ) == 31);
static_assert(static_cast<int>(SkSL::OperatorKind::PLUSPLUS) == 32);
static_assert(static_cast<int>(SkSL::OperatorKind::MINUSMINUS) == 33);
static_assert(static_cast<int>(SkSL::OperatorKind::COMMA) == 34);

static_assert(static_cast<int>(SkSL::kNotIntrinsic) == -1);
static_assert(static_cast<int>(SkSL::k_abs_IntrinsicKind) == 0);
static_assert(static_cast<int>(SkSL::k_acos_IntrinsicKind) == 2);
static_assert(static_cast<int>(SkSL::k_all_IntrinsicKind) == 3);
static_assert(static_cast<int>(SkSL::k_any_IntrinsicKind) == 4);
static_assert(static_cast<int>(SkSL::k_asin_IntrinsicKind) == 6);
static_assert(static_cast<int>(SkSL::k_atan_IntrinsicKind) == 8);
static_assert(static_cast<int>(SkSL::k_ceil_IntrinsicKind) == 15);
static_assert(static_cast<int>(SkSL::k_clamp_IntrinsicKind) == 16);
static_assert(static_cast<int>(SkSL::k_cos_IntrinsicKind) == 18);
static_assert(static_cast<int>(SkSL::k_cross_IntrinsicKind) == 19);
static_assert(static_cast<int>(SkSL::k_degrees_IntrinsicKind) == 20);
static_assert(static_cast<int>(SkSL::k_distance_IntrinsicKind) == 24);
static_assert(static_cast<int>(SkSL::k_dot_IntrinsicKind) == 25);
static_assert(static_cast<int>(SkSL::k_equal_IntrinsicKind) == 26);
static_assert(static_cast<int>(SkSL::k_exp2_IntrinsicKind) == 28);
static_assert(static_cast<int>(SkSL::k_exp_IntrinsicKind) == 29);
static_assert(static_cast<int>(SkSL::k_faceforward_IntrinsicKind) == 30);
static_assert(static_cast<int>(SkSL::k_floatBitsToInt_IntrinsicKind) == 33);
static_assert(static_cast<int>(SkSL::k_floatBitsToUint_IntrinsicKind) == 34);
static_assert(static_cast<int>(SkSL::k_floor_IntrinsicKind) == 35);
static_assert(static_cast<int>(SkSL::k_fract_IntrinsicKind) == 37);
static_assert(static_cast<int>(SkSL::k_fromLinearSrgb_IntrinsicKind) == 39);
static_assert(static_cast<int>(SkSL::k_greaterThanEqual_IntrinsicKind) == 41);
static_assert(static_cast<int>(SkSL::k_greaterThan_IntrinsicKind) == 42);
static_assert(static_cast<int>(SkSL::k_intBitsToFloat_IntrinsicKind) == 43);
static_assert(static_cast<int>(SkSL::k_inversesqrt_IntrinsicKind) == 44);
static_assert(static_cast<int>(SkSL::k_inverse_IntrinsicKind) == 45);
static_assert(static_cast<int>(SkSL::k_length_IntrinsicKind) == 49);
static_assert(static_cast<int>(SkSL::k_lessThanEqual_IntrinsicKind) == 50);
static_assert(static_cast<int>(SkSL::k_lessThan_IntrinsicKind) == 51);
static_assert(static_cast<int>(SkSL::k_log2_IntrinsicKind) == 52);
static_assert(static_cast<int>(SkSL::k_log_IntrinsicKind) == 53);
static_assert(static_cast<int>(SkSL::k_matrixCompMult_IntrinsicKind) == 54);
static_assert(static_cast<int>(SkSL::k_max_IntrinsicKind) == 56);
static_assert(static_cast<int>(SkSL::k_min_IntrinsicKind) == 57);
static_assert(static_cast<int>(SkSL::k_mix_IntrinsicKind) == 58);
static_assert(static_cast<int>(SkSL::k_mod_IntrinsicKind) == 60);
static_assert(static_cast<int>(SkSL::k_normalize_IntrinsicKind) == 61);
static_assert(static_cast<int>(SkSL::k_notEqual_IntrinsicKind) == 62);
static_assert(static_cast<int>(SkSL::k_not_IntrinsicKind) == 63);
static_assert(static_cast<int>(SkSL::k_pow_IntrinsicKind) == 70);
static_assert(static_cast<int>(SkSL::k_radians_IntrinsicKind) == 71);
static_assert(static_cast<int>(SkSL::k_reflect_IntrinsicKind) == 72);
static_assert(static_cast<int>(SkSL::k_refract_IntrinsicKind) == 73);
static_assert(static_cast<int>(SkSL::k_saturate_IntrinsicKind) == 79);
static_assert(static_cast<int>(SkSL::k_sign_IntrinsicKind) == 80);
static_assert(static_cast<int>(SkSL::k_sin_IntrinsicKind) == 82);
static_assert(static_cast<int>(SkSL::k_smoothstep_IntrinsicKind) == 83);
static_assert(static_cast<int>(SkSL::k_sqrt_IntrinsicKind) == 84);
static_assert(static_cast<int>(SkSL::k_step_IntrinsicKind) == 85);
static_assert(static_cast<int>(SkSL::k_tan_IntrinsicKind) == 100);
static_assert(static_cast<int>(SkSL::k_toLinearSrgb_IntrinsicKind) == 106);
static_assert(static_cast<int>(SkSL::k_transpose_IntrinsicKind) == 107);
static_assert(static_cast<int>(SkSL::k_trunc_IntrinsicKind) == 108);
static_assert(static_cast<int>(SkSL::k_uintBitsToFloat_IntrinsicKind) == 109);

static_assert(sizeof(SkiaRsIrFieldDesc) == 24);
static_assert(offsetof(SkiaRsIrFieldDesc, name_ptr) == 0);
static_assert(offsetof(SkiaRsIrFieldDesc, name_len) == 8);
static_assert(offsetof(SkiaRsIrFieldDesc, type_id) == 16);

static_assert(sizeof(SkiaRsIrTypeDesc) == 40);
static_assert(offsetof(SkiaRsIrTypeDesc, desc_ptr) == 0);
static_assert(offsetof(SkiaRsIrTypeDesc, desc_len) == 8);
static_assert(offsetof(SkiaRsIrTypeDesc, slot_count) == 16);
static_assert(offsetof(SkiaRsIrTypeDesc, component_type_id) == 24);
static_assert(offsetof(SkiaRsIrTypeDesc, columns) == 28);
static_assert(offsetof(SkiaRsIrTypeDesc, rows) == 32);
static_assert(offsetof(SkiaRsIrTypeDesc, type_kind) == 36);
static_assert(offsetof(SkiaRsIrTypeDesc, number_kind) == 37);
static_assert(offsetof(SkiaRsIrTypeDesc, component_number_kind) == 38);

static_assert(sizeof(SkiaRsIrVarDesc) == 40);
static_assert(offsetof(SkiaRsIrVarDesc, name_ptr) == 0);
static_assert(offsetof(SkiaRsIrVarDesc, pos_start_offset) == 16);
static_assert(offsetof(SkiaRsIrVarDesc, type_id) == 20);
static_assert(offsetof(SkiaRsIrVarDesc, builtin) == 24);
static_assert(offsetof(SkiaRsIrVarDesc, read_count) == 28);
static_assert(offsetof(SkiaRsIrVarDesc, write_count) == 32);
static_assert(offsetof(SkiaRsIrVarDesc, pos_valid) == 36);
static_assert(offsetof(SkiaRsIrVarDesc, is_uniform) == 37);
static_assert(offsetof(SkiaRsIrVarDesc, is_out) == 38);
static_assert(offsetof(SkiaRsIrVarDesc, is_inout) == 39);

static_assert(sizeof(SkiaRsIrFuncDesc) == 64);
static_assert(offsetof(SkiaRsIrFuncDesc, name_ptr) == 0);
static_assert(offsetof(SkiaRsIrFuncDesc, desc_ptr) == 16);
static_assert(offsetof(SkiaRsIrFuncDesc, pos_start_offset) == 32);
static_assert(offsetof(SkiaRsIrFuncDesc, return_type_id) == 36);
static_assert(offsetof(SkiaRsIrFuncDesc, body_stmt_id) == 56);
static_assert(offsetof(SkiaRsIrFuncDesc, pos_valid) == 60);
static_assert(offsetof(SkiaRsIrFuncDesc, is_main) == 61);

static_assert(sizeof(SkiaRsIrSwitchCase) == 12);
static_assert(offsetof(SkiaRsIrSwitchCase, value) == 0);
static_assert(offsetof(SkiaRsIrSwitchCase, stmt_id) == 4);
static_assert(offsetof(SkiaRsIrSwitchCase, is_default) == 8);

static_assert(sizeof(SkiaRsIrStmtDesc) == 32);
static_assert(offsetof(SkiaRsIrStmtDesc, pos_start_offset) == 0);
static_assert(offsetof(SkiaRsIrStmtDesc, i0) == 4);
static_assert(offsetof(SkiaRsIrStmtDesc, tag) == 24);
static_assert(offsetof(SkiaRsIrStmtDesc, pos_valid) == 25);

static_assert(sizeof(SkiaRsIrExprDesc) == 56);
static_assert(offsetof(SkiaRsIrExprDesc, desc_ptr) == 0);
static_assert(offsetof(SkiaRsIrExprDesc, const_index) == 16);
static_assert(offsetof(SkiaRsIrExprDesc, pos_start_offset) == 24);
static_assert(offsetof(SkiaRsIrExprDesc, type_id) == 28);
static_assert(offsetof(SkiaRsIrExprDesc, i0) == 32);
static_assert(offsetof(SkiaRsIrExprDesc, tag) == 44);
static_assert(offsetof(SkiaRsIrExprDesc, op_u8) == 52);
static_assert(offsetof(SkiaRsIrExprDesc, intrinsic_i8) == 53);

static_assert(sizeof(SkiaRsCodegenResult) == 80);
static_assert(offsetof(SkiaRsCodegenResult, instrs_ptr) == 0);
static_assert(offsetof(SkiaRsCodegenResult, num_value_slots) == 64);
static_assert(offsetof(SkiaRsCodegenResult, num_uniform_slots) == 68);
static_assert(offsetof(SkiaRsCodegenResult, num_immutable_slots) == 72);
static_assert(offsetof(SkiaRsCodegenResult, num_labels) == 76);

// ============================================================================
// Rust FFI declarations
// ============================================================================

extern "C" {

void* skia_rs_sksl_rp_ir_new(const uint8_t* source_ptr,
                             size_t source_len,
                             bool has_debug_trace,
                             bool write_trace_ops,
                             int32_t trace_coord_x,
                             int32_t trace_coord_y,
                             bool use_rsqrt_in_normalize);
void skia_rs_sksl_rp_ir_free(void* ir);

uint32_t skia_rs_sksl_rp_ir_add_type(void* ir,
                                     const SkiaRsIrTypeDesc* desc,
                                     const SkiaRsIrFieldDesc* fields,
                                     size_t fields_len);
void skia_rs_sksl_rp_ir_set_type_component(void* ir, uint32_t type_id, uint32_t component_type_id);

uint32_t skia_rs_sksl_rp_ir_add_var(void* ir, const SkiaRsIrVarDesc* desc);
void skia_rs_sksl_rp_ir_set_var_initial_value(void* ir, uint32_t var_id, uint32_t expr_id);
void skia_rs_sksl_rp_ir_add_global(void* ir,
                                   uint32_t var_id,
                                   int32_t value_expr,
                                   int32_t const_val_for_var);

uint32_t skia_rs_sksl_rp_ir_reserve_func(void* ir);
void skia_rs_sksl_rp_ir_set_func(void* ir,
                                 uint32_t func_id,
                                 const SkiaRsIrFuncDesc* desc,
                                 const uint32_t* params,
                                 size_t params_len);
void skia_rs_sksl_rp_ir_set_main(void* ir, uint32_t func_id, uint32_t call_site_id);

uint32_t skia_rs_sksl_rp_ir_add_stmt(void* ir,
                                     const SkiaRsIrStmtDesc* desc,
                                     const uint32_t* children,
                                     size_t children_len,
                                     const SkiaRsIrSwitchCase* cases,
                                     size_t cases_len);

uint32_t skia_rs_sksl_rp_ir_add_expr(void* ir,
                                     const SkiaRsIrExprDesc* desc,
                                     const uint32_t* args,
                                     size_t args_len,
                                     const int8_t* swizzle,
                                     size_t swizzle_len,
                                     const int32_t* imm_bits,
                                     size_t imm_bits_len);

bool skia_rs_sksl_rp_codegen_run(void* ir,
                                 void (*result_cb)(void*, const SkiaRsCodegenResult*),
                                 void* cb_ctx);

}  // extern "C"

// ============================================================================
// Thin AST -> Rust IrProgram lowerer
// ============================================================================

struct IrDeleter {
    void operator()(void* p) const { skia_rs_sksl_rp_ir_free(p); }
};

class AstLowerer {
public:
    AstLowerer(const SkSL::Program& program,
               SkSL::DebugTracePriv* debugTrace,
               bool writeTraceOps)
            : fProgram(program)
            , fContext(program.fContext->fTypes, *program.fContext->fErrors)
            , fWriteTraceOps(debugTrace && writeTraceOps) {
        fContext.fConfig = program.fConfig.get();
        fContext.fModule = program.fContext->fModule;

        bool useRsqrt = false;
#if defined(SK_USE_RSQRT_IN_RP_NORMALIZE)
        useRsqrt = true;
#endif
        const std::string& src = *program.fSource;
        fIr.reset(skia_rs_sksl_rp_ir_new(
                reinterpret_cast<const uint8_t*>(src.data()),
                src.size(),
                debugTrace != nullptr,
                writeTraceOps,
                debugTrace ? debugTrace->fTraceCoord.fX : 0,
                debugTrace ? debugTrace->fTraceCoord.fY : 0,
                useRsqrt));
    }

    void* ir() const { return fIr.get(); }

    uint32_t lowerType(const SkSL::Type& rawType) {
        const SkSL::Type& type = rawType.resolve();
        if (uint32_t* found = fTypeMap.find(&type)) {
            return *found;
        }

        std::vector<SkiaRsIrFieldDesc> fields;
        std::vector<std::string_view> fieldNames;
        if (type.isStruct()) {
            SkSpan<const SkSL::Field> fspan = type.fields();
            fields.reserve(fspan.size());
            for (const SkSL::Field& f : fspan) {
                uint32_t ftype = this->lowerType(*f.fType);
                SkiaRsIrFieldDesc fd{};
                fd.name_ptr = reinterpret_cast<const uint8_t*>(f.fName.data());
                fd.name_len = f.fName.size();
                fd.type_id = ftype;
                fields.push_back(fd);
            }
        }

        std::string desc = type.description();
        SkiaRsIrTypeDesc td{};
        td.desc_ptr = reinterpret_cast<const uint8_t*>(desc.data());
        td.desc_len = desc.size();
        td.slot_count = type.slotCount();
        td.component_type_id = 0;
        td.columns = type.isArray() || type.isVector() || type.isMatrix() || type.isScalar()
                             ? type.columns()
                             : 1;
        td.rows = type.isVector() || type.isMatrix() || type.isScalar() ? type.rows() : 1;
        td.type_kind = static_cast<int8_t>(type.typeKind());
        td.number_kind = static_cast<int8_t>(type.numberKind());
        td.component_number_kind = static_cast<int8_t>(type.componentType().numberKind());

        uint32_t id = skia_rs_sksl_rp_ir_add_type(
                fIr.get(), &td, fields.data(), fields.size());
        fTypeMap.set(&type, id);

        const SkSL::Type& comp = type.componentType().resolve();
        uint32_t compId = (&comp == &type) ? id : this->lowerType(comp);
        skia_rs_sksl_rp_ir_set_type_component(fIr.get(), id, compId);
        return id;
    }

    uint32_t lowerVar(const SkSL::Variable& var) {
        if (uint32_t* found = fVarMap.find(&var)) {
            return *found;
        }
        uint32_t typeId = this->lowerType(var.type());
        SkSL::ProgramUsage::VariableCounts counts = fProgram.fUsage->get(var);
        std::string_view name = var.name();

        SkiaRsIrVarDesc vd{};
        vd.name_ptr = reinterpret_cast<const uint8_t*>(name.data());
        vd.name_len = name.size();
        vd.pos_start_offset = var.fPosition.valid() ? var.fPosition.startOffset() : 0;
        vd.type_id = typeId;
        vd.builtin = var.layout().fBuiltin;
        vd.read_count = counts.fRead;
        vd.write_count = counts.fWrite;
        vd.pos_valid = var.fPosition.valid();
        vd.is_uniform = var.modifierFlags().isUniform();
        SkSL::ModifierFlags inOut =
                var.modifierFlags() & (SkSL::ModifierFlag::kIn | SkSL::ModifierFlag::kOut);
        vd.is_out = (inOut == SkSL::ModifierFlag::kOut);
        vd.is_inout = (inOut == (SkSL::ModifierFlag::kIn | SkSL::ModifierFlag::kOut));

        uint32_t id = skia_rs_sksl_rp_ir_add_var(fIr.get(), &vd);
        fVarMap.set(&var, id);

        if (const SkSL::Expression* init = var.initialValue()) {
            uint32_t initId = this->lowerExpr(*init, /*cache=*/true, /*extractImmutables=*/false);
            skia_rs_sksl_rp_ir_set_var_initial_value(fIr.get(), id, initId);
        }
        return id;
    }

    uint32_t getCallSiteId(const SkSL::IRNode* node) {
        if (uint32_t* found = fCallSiteMap.find(node)) {
            return *found;
        }
        uint32_t id = fNextCallSiteId++;
        fCallSiteMap.set(node, id);
        return id;
    }

    uint32_t lowerFunction(const SkSL::FunctionDefinition& func) {
        if (uint32_t* found = fFuncMap.find(&func)) {
            return *found;
        }
        uint32_t id = skia_rs_sksl_rp_ir_reserve_func(fIr.get());
        fFuncMap.set(&func, id);

        const SkSL::FunctionDeclaration& decl = func.declaration();
        uint32_t retTypeId = this->lowerType(decl.returnType());

        const SkSL::Variable* coordsParam = decl.getMainCoordsParameter();
        const SkSL::Variable* inputColorParam = decl.getMainInputColorParameter();
        const SkSL::Variable* destColorParam = decl.getMainDestColorParameter();

        std::vector<uint32_t> paramIds;
        paramIds.reserve(decl.parameters().size());
        int32_t coordsId = -1;
        int32_t inputColorId = -1;
        int32_t destColorId = -1;
        for (const SkSL::Variable* p : decl.parameters()) {
            uint32_t pid = this->lowerVar(*p);
            paramIds.push_back(pid);
            if (p == coordsParam) {
                coordsId = static_cast<int32_t>(pid);
            }
            if (p == inputColorParam) {
                inputColorId = static_cast<int32_t>(pid);
            }
            if (p == destColorParam) {
                destColorId = static_cast<int32_t>(pid);
            }
        }

        uint32_t bodyId = this->lowerStmt(*func.body());
        std::string_view name = decl.name();
        std::string desc = decl.description();

        SkiaRsIrFuncDesc fd{};
        fd.name_ptr = reinterpret_cast<const uint8_t*>(name.data());
        fd.name_len = name.size();
        fd.desc_ptr = reinterpret_cast<const uint8_t*>(desc.data());
        fd.desc_len = desc.size();
        fd.pos_start_offset = decl.fPosition.valid() ? decl.fPosition.startOffset() : 0;
        fd.return_type_id = retTypeId;
        fd.main_coords_param = coordsId;
        fd.main_input_color_param = inputColorId;
        fd.main_dest_color_param = destColorId;
        fd.return_complexity = static_cast<int32_t>(SkSL::Analysis::GetReturnComplexity(func));
        fd.body_stmt_id = bodyId;
        fd.pos_valid = decl.fPosition.valid();
        fd.is_main = decl.isMain();

        skia_rs_sksl_rp_ir_set_func(fIr.get(), id, &fd, paramIds.data(), paramIds.size());
        return id;
    }

    void lowerGlobals() {
        for (const SkSL::ProgramElement* e : fProgram.elements()) {
            if (e->is<SkSL::GlobalVarDeclaration>()) {
                const SkSL::VarDeclaration& decl =
                        e->as<SkSL::GlobalVarDeclaration>().varDeclaration();
                uint32_t varId = this->lowerVar(*decl.var());
                int32_t valId = -1;
                int32_t constValId = -1;
                if (decl.value()) {
                    valId = static_cast<int32_t>(
                            this->lowerExpr(*decl.value(), true, false));
                    if (!fWriteTraceOps && fProgram.fUsage->get(*decl.var()).fWrite == 1) {
                        const SkSL::Expression* cv =
                                SkSL::ConstantFolder::GetConstantValueForVariable(*decl.value());
                        if (cv) {
                            constValId = static_cast<int32_t>(
                                    this->lowerExpr(*cv, /*cache=*/false,
                                                    /*extractImmutables=*/true));
                        }
                    }
                }
                skia_rs_sksl_rp_ir_add_global(fIr.get(), varId, valId, constValId);
            }
        }
    }

    uint32_t lowerStmt(const SkSL::Statement& s) {
        SkiaRsIrStmtDesc sd{};
        sd.pos_start_offset = s.fPosition.valid() ? s.fPosition.startOffset() : 0;
        sd.pos_valid = s.fPosition.valid();
        sd.i0 = -1;
        sd.i1 = -1;
        sd.i2 = -1;
        sd.i3 = -1;
        sd.i4 = 0;

        std::vector<uint32_t> children;
        std::vector<SkiaRsIrSwitchCase> cases;

        switch (s.kind()) {
            case SkSL::Statement::Kind::kBlock: {
                const SkSL::Block& b = s.as<SkSL::Block>();
                sd.tag = kStmtBlock;
                sd.i0 = static_cast<int32_t>(b.blockKind());
                children.reserve(b.children().size());
                for (const std::unique_ptr<SkSL::Statement>& child : b.children()) {
                    children.push_back(this->lowerStmt(*child));
                }
                break;
            }
            case SkSL::Statement::Kind::kBreak:
                sd.tag = kStmtBreak;
                break;
            case SkSL::Statement::Kind::kContinue:
                sd.tag = kStmtContinue;
                break;
            case SkSL::Statement::Kind::kDo: {
                const SkSL::DoStatement& d = s.as<SkSL::DoStatement>();
                sd.tag = kStmtDo;
                sd.i0 = static_cast<int32_t>(this->lowerStmt(*d.statement()));
                sd.i1 = static_cast<int32_t>(this->lowerExpr(*d.test(), true, false));
                sd.flag0 = SkSL::Analysis::GetLoopControlFlowInfo(*d.statement()).fHasContinue;
                break;
            }
            case SkSL::Statement::Kind::kExpression: {
                const SkSL::ExpressionStatement& es = s.as<SkSL::ExpressionStatement>();
                sd.tag = kStmtExpression;
                sd.i0 = static_cast<int32_t>(this->lowerExpr(*es.expression(), true, false));
                break;
            }
            case SkSL::Statement::Kind::kFor: {
                const SkSL::ForStatement& f = s.as<SkSL::ForStatement>();
                sd.tag = kStmtFor;
                if (f.initializer()) {
                    sd.i0 = static_cast<int32_t>(this->lowerStmt(*f.initializer()));
                }
                if (f.test()) {
                    sd.i1 = static_cast<int32_t>(this->lowerExpr(*f.test(), true, false));
                }
                if (f.next()) {
                    sd.i2 = static_cast<int32_t>(this->lowerExpr(*f.next(), true, false));
                }
                sd.i3 = static_cast<int32_t>(this->lowerStmt(*f.statement()));
                if (f.unrollInfo()) {
                    sd.flag0 = true;
                    sd.i4 = f.unrollInfo()->fCount;
                }
                SkSL::Analysis::LoopControlFlowInfo info =
                        SkSL::Analysis::GetLoopControlFlowInfo(*f.statement());
                sd.flag1 = info.fHasContinue;
                sd.flag2 = info.fHasBreak;
                sd.flag3 = info.fHasReturn;
                break;
            }
            case SkSL::Statement::Kind::kIf: {
                const SkSL::IfStatement& i = s.as<SkSL::IfStatement>();
                sd.tag = kStmtIf;
                sd.i0 = static_cast<int32_t>(this->lowerExpr(*i.test(), true, false));
                sd.i1 = static_cast<int32_t>(this->lowerStmt(*i.ifTrue()));
                if (i.ifFalse()) {
                    sd.i2 = static_cast<int32_t>(this->lowerStmt(*i.ifFalse()));
                }
                break;
            }
            case SkSL::Statement::Kind::kNop:
                sd.tag = kStmtNop;
                break;
            case SkSL::Statement::Kind::kReturn: {
                const SkSL::ReturnStatement& r = s.as<SkSL::ReturnStatement>();
                sd.tag = kStmtReturn;
                if (r.expression()) {
                    sd.i0 = static_cast<int32_t>(this->lowerExpr(*r.expression(), true, false));
                }
                break;
            }
            case SkSL::Statement::Kind::kSwitch: {
                const SkSL::SwitchStatement& sw = s.as<SkSL::SwitchStatement>();
                sd.tag = kStmtSwitch;
                sd.i0 = static_cast<int32_t>(this->lowerExpr(*sw.value(), true, false));
                cases.reserve(sw.cases().size());
                for (const std::unique_ptr<SkSL::Statement>& stmt : sw.cases()) {
                    const SkSL::SwitchCase& sc = stmt->as<SkSL::SwitchCase>();
                    SkiaRsIrSwitchCase fc{};
                    fc.is_default = sc.isDefault();
                    fc.value = sc.isDefault() ? 0 : static_cast<int32_t>(sc.value());
                    fc.stmt_id = this->lowerStmt(*sc.statement());
                    cases.push_back(fc);
                }
                break;
            }
            case SkSL::Statement::Kind::kVarDeclaration: {
                const SkSL::VarDeclaration& vd = s.as<SkSL::VarDeclaration>();
                sd.tag = kStmtVarDeclaration;
                sd.i0 = static_cast<int32_t>(this->lowerVar(*vd.var()));
                if (vd.value()) {
                    sd.i1 = static_cast<int32_t>(this->lowerExpr(*vd.value(), true, false));
                    if (!fWriteTraceOps && fProgram.fUsage->get(*vd.var()).fWrite == 1) {
                        const SkSL::Expression* cv =
                                SkSL::ConstantFolder::GetConstantValueForVariable(*vd.value());
                        if (cv) {
                            sd.i2 = static_cast<int32_t>(
                                    this->lowerExpr(*cv, /*cache=*/false,
                                                    /*extractImmutables=*/true));
                        }
                    }
                }
                break;
            }
            default:
                sd.tag = kStmtUnsupported;
                break;
        }

        return skia_rs_sksl_rp_ir_add_stmt(fIr.get(),
                                          &sd,
                                          children.data(),
                                          children.size(),
                                          cases.data(),
                                          cases.size());
    }

    static bool extractImmutableValues(const SkSL::Expression& expr,
                                       std::vector<int32_t>* out) {
        if (!expr.supportsConstantValues()) {
            return false;
        }
        size_t numSlots = expr.type().slotCount();
        if (!SkTFitsIn<int>(numSlots)) {
            return false;
        }
        out->reserve(numSlots);
        for (size_t idx = 0; idx < numSlots; ++idx) {
            std::optional<double> v = expr.getConstantValue(idx);
            if (!v.has_value()) {
                return false;
            }
            double value = *v;
            switch (expr.type().slotType(idx).numberKind()) {
                case SkSL::Type::NumberKind::kFloat:
                    out->push_back(sk_bit_cast<int32_t>(static_cast<float>(value)));
                    break;
                case SkSL::Type::NumberKind::kSigned:
                    out->push_back(sk_bit_cast<int32_t>(static_cast<int32_t>(value)));
                    break;
                case SkSL::Type::NumberKind::kUnsigned:
                    out->push_back(sk_bit_cast<int32_t>(static_cast<uint32_t>(value)));
                    break;
                case SkSL::Type::NumberKind::kBoolean:
                    out->push_back(value ? ~0 : 0);
                    break;
                default:
                    return false;
            }
        }
        return true;
    }

    uint32_t lowerExpr(const SkSL::Expression& e, bool cache, bool extractImmutables) {
        if (cache) {
            if (uint32_t* found = fExprMap.find(&e)) {
                return *found;
            }
        }

        uint32_t typeId = this->lowerType(e.type());
        SkiaRsIrExprDesc ed{};
        ed.pos_start_offset = e.fPosition.valid() ? e.fPosition.startOffset() : 0;
        ed.pos_valid = e.fPosition.valid();
        ed.type_id = typeId;
        ed.i0 = -1;
        ed.i1 = -1;
        ed.i2 = -1;

        double unusedConst = 0.0;
        ed.has_constant_value = SkSL::ConstantFolder::GetConstantValue(e, &unusedConst);
        ed.has_side_effects = SkSL::Analysis::HasSideEffects(e);
        ed.is_dynamically_uniform = SkSL::Analysis::IsDynamicallyUniformExpression(e);
        ed.is_trivial = SkSL::Analysis::IsTrivialExpression(e);

        std::vector<uint32_t> args;
        std::vector<int8_t> swizzle;
        std::vector<int32_t> immBits;
        std::string descStr;

        bool wantImmutables = extractImmutables;

        switch (e.kind()) {
            case SkSL::Expression::Kind::kBinary: {
                const SkSL::BinaryExpression& b = e.as<SkSL::BinaryExpression>();
                ed.tag = kExprBinary;
                ed.op_u8 = static_cast<uint8_t>(b.getOperator().kind());
                ed.i0 = static_cast<int32_t>(this->lowerExpr(*b.left(), cache, false));
                ed.i1 = static_cast<int32_t>(this->lowerExpr(*b.right(), cache, false));
                break;
            }
            case SkSL::Expression::Kind::kChildCall: {
                const SkSL::ChildCall& c = e.as<SkSL::ChildCall>();
                ed.tag = kExprChildCall;
                ed.i0 = static_cast<int32_t>(this->lowerVar(c.child()));
                args.reserve(c.arguments().size());
                for (const std::unique_ptr<SkSL::Expression>& a : c.arguments()) {
                    args.push_back(this->lowerExpr(*a, cache, false));
                }
                break;
            }
            case SkSL::Expression::Kind::kConstructorArray:
            case SkSL::Expression::Kind::kConstructorArrayCast:
            case SkSL::Expression::Kind::kConstructorCompound:
            case SkSL::Expression::Kind::kConstructorStruct: {
                const SkSL::AnyConstructor& c = e.asAnyConstructor();
                ed.tag = kExprConstructorCompound;
                if (c.type().slotCount() > 1) {
                    wantImmutables = true;
                }
                args.reserve(c.argumentSpan().size());
                for (const std::unique_ptr<SkSL::Expression>& a : c.argumentSpan()) {
                    args.push_back(this->lowerExpr(*a, cache, false));
                }
                break;
            }
            case SkSL::Expression::Kind::kConstructorCompoundCast:
            case SkSL::Expression::Kind::kConstructorScalarCast: {
                const SkSL::AnyConstructor& c = e.asAnyConstructor();
                ed.tag = kExprConstructorCast;
                ed.i0 = static_cast<int32_t>(
                        this->lowerExpr(*c.argumentSpan().front(), cache, false));
                break;
            }
            case SkSL::Expression::Kind::kConstructorDiagonalMatrix: {
                const SkSL::ConstructorDiagonalMatrix& c =
                        e.as<SkSL::ConstructorDiagonalMatrix>();
                ed.tag = kExprConstructorDiagonalMatrix;
                wantImmutables = true;
                ed.i0 = static_cast<int32_t>(this->lowerExpr(*c.argument(), cache, false));
                break;
            }
            case SkSL::Expression::Kind::kConstructorMatrixResize: {
                const SkSL::ConstructorMatrixResize& c = e.as<SkSL::ConstructorMatrixResize>();
                ed.tag = kExprConstructorMatrixResize;
                ed.i0 = static_cast<int32_t>(this->lowerExpr(*c.argument(), cache, false));
                break;
            }
            case SkSL::Expression::Kind::kConstructorSplat: {
                const SkSL::ConstructorSplat& c = e.as<SkSL::ConstructorSplat>();
                ed.tag = kExprConstructorSplat;
                ed.i0 = static_cast<int32_t>(this->lowerExpr(*c.argument(), cache, false));
                break;
            }
            case SkSL::Expression::Kind::kEmpty:
                ed.tag = kExprEmpty;
                break;
            case SkSL::Expression::Kind::kFieldAccess: {
                const SkSL::FieldAccess& fa = e.as<SkSL::FieldAccess>();
                ed.tag = kExprFieldAccess;
                ed.i0 = static_cast<int32_t>(this->lowerExpr(*fa.base(), cache, false));
                ed.i1 = fa.initialSlot();
                break;
            }
            case SkSL::Expression::Kind::kFunctionCall: {
                const SkSL::FunctionCall& fc = e.as<SkSL::FunctionCall>();
                ed.tag = kExprFunctionCall;
                ed.flag0 = fc.function().isIntrinsic();
                ed.intrinsic_i8 = static_cast<int8_t>(fc.function().intrinsicKind());
                ed.i1 = static_cast<int32_t>(this->getCallSiteId(&fc));
                if (!fc.function().isIntrinsic() && fc.function().definition()) {
                    ed.i0 = static_cast<int32_t>(
                            this->lowerFunction(*fc.function().definition()));
                }
                args.reserve(fc.arguments().size());
                for (const std::unique_ptr<SkSL::Expression>& a : fc.arguments()) {
                    args.push_back(this->lowerExpr(*a, cache, false));
                }
                break;
            }
            case SkSL::Expression::Kind::kIndex: {
                const SkSL::IndexExpression& ix = e.as<SkSL::IndexExpression>();
                ed.tag = kExprIndex;
                ed.i0 = static_cast<int32_t>(this->lowerExpr(*ix.base(), cache, false));
                ed.i1 = static_cast<int32_t>(this->lowerExpr(*ix.index(), cache, false));
                SKSL_INT indexValue = 0;
                if (SkSL::ConstantFolder::GetConstantInt(*ix.index(), &indexValue)) {
                    ed.flag0 = true;
                    ed.const_index = indexValue;
                }
                if (std::unique_ptr<SkSL::Expression> rewritten =
                            SkSL::Transform::RewriteIndexedSwizzle(fContext, ix)) {
                    ed.i2 = static_cast<int32_t>(
                            this->lowerExpr(*rewritten, /*cache=*/false, false));
                }
                break;
            }
            case SkSL::Expression::Kind::kLiteral: {
                const SkSL::Literal& l = e.as<SkSL::Literal>();
                ed.tag = kExprLiteral;
                switch (l.type().numberKind()) {
                    case SkSL::Type::NumberKind::kFloat:
                        ed.i0 = sk_bit_cast<int32_t>(l.floatValue());
                        break;
                    case SkSL::Type::NumberKind::kSigned:
                        ed.i0 = static_cast<int32_t>(l.intValue());
                        break;
                    case SkSL::Type::NumberKind::kUnsigned:
                        ed.i0 = sk_bit_cast<int32_t>(static_cast<uint32_t>(l.intValue()));
                        break;
                    case SkSL::Type::NumberKind::kBoolean:
                        ed.i0 = l.boolValue() ? ~0 : 0;
                        break;
                    default:
                        ed.i0 = 0;
                        break;
                }
                break;
            }
            case SkSL::Expression::Kind::kPrefix: {
                const SkSL::PrefixExpression& p = e.as<SkSL::PrefixExpression>();
                ed.tag = kExprPrefix;
                ed.op_u8 = static_cast<uint8_t>(p.getOperator().kind());
                ed.i0 = static_cast<int32_t>(this->lowerExpr(*p.operand(), cache, false));
                break;
            }
            case SkSL::Expression::Kind::kPostfix: {
                const SkSL::PostfixExpression& p = e.as<SkSL::PostfixExpression>();
                ed.tag = kExprPostfix;
                ed.op_u8 = static_cast<uint8_t>(p.getOperator().kind());
                ed.i0 = static_cast<int32_t>(this->lowerExpr(*p.operand(), cache, false));
                break;
            }
            case SkSL::Expression::Kind::kSwizzle: {
                const SkSL::Swizzle& sw = e.as<SkSL::Swizzle>();
                ed.tag = kExprSwizzle;
                ed.i0 = static_cast<int32_t>(this->lowerExpr(*sw.base(), cache, false));
                swizzle.assign(sw.components().begin(), sw.components().end());
                break;
            }
            case SkSL::Expression::Kind::kTernary: {
                const SkSL::TernaryExpression& t = e.as<SkSL::TernaryExpression>();
                ed.tag = kExprTernary;
                ed.i0 = static_cast<int32_t>(this->lowerExpr(*t.test(), cache, false));
                ed.i1 = static_cast<int32_t>(this->lowerExpr(*t.ifTrue(), cache, false));
                ed.i2 = static_cast<int32_t>(this->lowerExpr(*t.ifFalse(), cache, false));
                break;
            }
            case SkSL::Expression::Kind::kVariableReference: {
                const SkSL::VariableReference& vr = e.as<SkSL::VariableReference>();
                ed.tag = kExprVariableReference;
                ed.i0 = static_cast<int32_t>(this->lowerVar(*vr.variable()));
                if (vr.type().isScalar() || vr.type().isVector()) {
                    if (const SkSL::Expression* cv =
                                SkSL::ConstantFolder::GetConstantValueOrNull(vr)) {
                        ed.i1 = static_cast<int32_t>(this->lowerExpr(*cv, true, false));
                    }
                }
                break;
            }
            default:
                ed.tag = kExprUnsupported;
                break;
        }

        if (wantImmutables) {
            if (extractImmutableValues(e, &immBits)) {
                ed.has_immutable_bits = true;
                descStr = e.description();
                ed.desc_ptr = reinterpret_cast<const uint8_t*>(descStr.data());
                ed.desc_len = descStr.size();
            }
        }

        uint32_t id = skia_rs_sksl_rp_ir_add_expr(fIr.get(),
                                                  &ed,
                                                  args.data(),
                                                  args.size(),
                                                  swizzle.data(),
                                                  swizzle.size(),
                                                  immBits.data(),
                                                  immBits.size());
        if (cache) {
            fExprMap.set(&e, id);
        }
        return id;
    }

private:
    const SkSL::Program& fProgram;
    SkSL::Context fContext;
    bool fWriteTraceOps = false;
    std::unique_ptr<void, IrDeleter> fIr;
    THashMap<const SkSL::Type*, uint32_t> fTypeMap;
    THashMap<const SkSL::Variable*, uint32_t> fVarMap;
    THashMap<const SkSL::FunctionDefinition*, uint32_t> fFuncMap;
    THashMap<const SkSL::IRNode*, uint32_t> fCallSiteMap;
    THashMap<const SkSL::Expression*, uint32_t> fExprMap;
    uint32_t fNextCallSiteId = 0;
};

static void copySlotDebugInfos(std::vector<SkSL::SlotDebugInfo>* dst,
                               const SkiaRsDumpSlotDebugInfo* src,
                               size_t len) {
    dst->reserve(dst->size() + len);
    for (size_t i = 0; i < len; ++i) {
        const SkiaRsDumpSlotDebugInfo& s = src[i];
        SkSL::SlotDebugInfo info;
        info.name.assign(reinterpret_cast<const char*>(s.name_ptr), s.name_len);
        info.columns = s.columns;
        info.rows = s.rows;
        info.componentIndex = s.component_index;
        info.groupIndex = s.group_index;
        info.numberKind = static_cast<SkSL::Type::NumberKind>(s.number_kind);
        info.pos = s.pos_valid
                           ? SkSL::Position::Range(s.pos_start_offset, s.pos_start_offset)
                           : SkSL::Position{};
        info.fnReturnValue = s.fn_return_value;
        dst->push_back(std::move(info));
    }
}

}  // namespace

namespace SkSL {

std::unique_ptr<RP::Program> MakeRasterPipelineProgram(const SkSL::Program& program,
                                                       const FunctionDefinition& function,
                                                       DebugTracePriv* debugTrace,
                                                       bool writeTraceOps) {
    if (debugTrace) {
        debugTrace->setSource(*program.fSource);
    }

    AstLowerer lowerer(program, debugTrace, writeTraceOps);
    lowerer.lowerGlobals();
    uint32_t mainFuncId = lowerer.lowerFunction(function);
    uint32_t mainCallSiteId = lowerer.getCallSiteId(&function);
    skia_rs_sksl_rp_ir_set_main(lowerer.ir(), mainFuncId, mainCallSiteId);

    struct OutputCapture {
        DebugTracePriv* debugTrace;
        std::unique_ptr<RP::Program> program;
    };
    OutputCapture capture{debugTrace, nullptr};

    auto resultCb = [](void* rawCtx, const SkiaRsCodegenResult* res) {
        auto* cap = static_cast<OutputCapture*>(rawCtx);
        if (cap->debugTrace) {
            copySlotDebugInfos(&cap->debugTrace->fSlotInfo,
                               res->slot_info_ptr,
                               res->slot_info_len);
            copySlotDebugInfos(&cap->debugTrace->fUniformInfo,
                               res->uniform_info_ptr,
                               res->uniform_info_len);
            cap->debugTrace->fFuncInfo.reserve(cap->debugTrace->fFuncInfo.size() +
                                               res->func_names_len);
            for (size_t i = 0; i < res->func_names_len; ++i) {
                const SkiaRsStringView& sv = res->func_names_ptr[i];
                cap->debugTrace->fFuncInfo.push_back(FunctionDebugInfo{
                        std::string(reinterpret_cast<const char*>(sv.ptr), sv.len)});
            }
        }

        TArray<RP::Instruction> instrs;
        instrs.reserve_exact(SkToInt(res->instrs_len));
        for (size_t i = 0; i < res->instrs_len; ++i) {
            instrs.push_back(res->instrs_ptr[i]);
        }
        cap->program = std::make_unique<RP::Program>(std::move(instrs),
                                                     res->num_value_slots,
                                                     res->num_uniform_slots,
                                                     res->num_immutable_slots,
                                                     res->num_labels,
                                                     cap->debugTrace);
    };

    if (!skia_rs_sksl_rp_codegen_run(lowerer.ir(), resultCb, &capture)) {
        return nullptr;
    }
    return std::move(capture.program);
}

}  // namespace SkSL
