/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Rust bridge replacing 9 SkSL IR expression files (Phase 3 Module P3.3):
//   SkSLExpression.cpp, SkSLLiteral.cpp, SkSLBinaryExpression.cpp,
//   SkSLPrefixExpression.cpp, SkSLPostfixExpression.cpp, SkSLTernaryExpression.cpp,
//   SkSLFieldAccess.cpp, SkSLIndexExpression.cpp, SkSLSwizzle.cpp

#include "include/core/SkSpan.h"
#include "include/core/SkTypes.h"
#include "include/private/SkTArray.h"
#include "src/sksl/SkSLAnalysis.h"
#include "src/sksl/SkSLBuiltinTypes.h"
#include "src/sksl/SkSLConstantFolder.h"
#include "src/sksl/SkSLContext.h"
#include "src/sksl/SkSLDefines.h"
#include "src/sksl/SkSLErrorReporter.h"
#include "src/sksl/SkSLOperator.h"
#include "src/sksl/SkSLPosition.h"
#include "src/sksl/SkSLProgramSettings.h"
#include "src/sksl/ir/SkSLBinaryExpression.h"
#include "src/sksl/ir/SkSLConstructorArray.h"
#include "src/sksl/ir/SkSLConstructorCompound.h"
#include "src/sksl/ir/SkSLConstructorCompoundCast.h"
#include "src/sksl/ir/SkSLConstructorDiagonalMatrix.h"
#include "src/sksl/ir/SkSLConstructorScalarCast.h"
#include "src/sksl/ir/SkSLConstructorSplat.h"
#include "src/sksl/ir/SkSLConstructorStruct.h"
#include "src/sksl/ir/SkSLExpression.h"
#include "src/sksl/ir/SkSLFieldAccess.h"
#include "src/sksl/ir/SkSLFunctionDeclaration.h"
#include "src/sksl/ir/SkSLIRNode.h"
#include "src/sksl/ir/SkSLIndexExpression.h"
#include "src/sksl/ir/SkSLLiteral.h"
#include "src/sksl/ir/SkSLMethodReference.h"
#include "src/sksl/ir/SkSLPostfixExpression.h"
#include "src/sksl/ir/SkSLPrefixExpression.h"
#include "src/sksl/ir/SkSLSetting.h"
#include "src/sksl/ir/SkSLSwizzle.h"
#include "src/sksl/ir/SkSLSymbol.h"
#include "src/sksl/ir/SkSLSymbolTable.h"
#include "src/sksl/ir/SkSLTernaryExpression.h"
#include "src/sksl/ir/SkSLType.h"
#include "src/sksl/ir/SkSLTypeReference.h"
#include "src/sksl/ir/SkSLVariableReference.h"

#include <algorithm>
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

struct SkiaRsSkSLSwizzleConvertPlan {
    int32_t error_pos_kind;
    size_t error_sub_start;
    size_t error_sub_end;
    int8_t mask_components[4];
    size_t mask_len;
    bool needs_constant_shuffle;
    int8_t const_literals[2];
    size_t const_literals_len;
    int32_t const_ctor_columns;
    int8_t shuffle_components[4];
    size_t shuffle_len;
};

struct SkiaRsSwizzleCtorArgInfo {
    bool is_scalar;
    bool is_vector;
    int32_t slot_count;
    bool is_trivial;
    bool has_side_effects;
};

struct SkiaRsSwizzleReorderedArg {
    int8_t arg_index;
    int8_t components[4];
    uint8_t components_len;
};

// ============================================================================
// Mandatory compile-time static_asserts verifying FFI ABI & enum discriminants
// ============================================================================

static_assert(sizeof(SkiaRsSkSLExprString) == 3 * sizeof(size_t));
static_assert(offsetof(SkiaRsSkSLExprString, ptr) == 0);
static_assert(offsetof(SkiaRsSkSLExprString, len) == sizeof(void*));
static_assert(offsetof(SkiaRsSkSLExprString, cap) == 2 * sizeof(size_t));

static_assert(sizeof(SkiaRsSkSLExprStrView) == 2 * sizeof(size_t));
static_assert(offsetof(SkiaRsSkSLExprStrView, ptr) == 0);
static_assert(offsetof(SkiaRsSkSLExprStrView, len) == sizeof(void*));

static_assert(sizeof(SkiaRsSwizzleCtorArgInfo) == 12);
static_assert(offsetof(SkiaRsSwizzleCtorArgInfo, is_scalar) == 0);
static_assert(offsetof(SkiaRsSwizzleCtorArgInfo, is_vector) == 1);
static_assert(offsetof(SkiaRsSwizzleCtorArgInfo, slot_count) == 4);
static_assert(offsetof(SkiaRsSwizzleCtorArgInfo, is_trivial) == 8);
static_assert(offsetof(SkiaRsSwizzleCtorArgInfo, has_side_effects) == 9);

static_assert(sizeof(SkiaRsSwizzleReorderedArg) == 6);
static_assert(offsetof(SkiaRsSwizzleReorderedArg, arg_index) == 0);
static_assert(offsetof(SkiaRsSwizzleReorderedArg, components) == 1);
static_assert(offsetof(SkiaRsSwizzleReorderedArg, components_len) == 5);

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

static_assert(static_cast<uint8_t>(SkSL::OperatorPrecedence::kParentheses) == 1);
static_assert(static_cast<uint8_t>(SkSL::OperatorPrecedence::kPostfix) == 2);
static_assert(static_cast<uint8_t>(SkSL::OperatorPrecedence::kPrefix) == 3);
static_assert(static_cast<uint8_t>(SkSL::OperatorPrecedence::kTernary) == 15);
static_assert(static_cast<uint8_t>(SkSL::OperatorPrecedence::kAssignment) == 16);
static_assert(static_cast<uint8_t>(SkSL::OperatorPrecedence::kSequence) == 17);
static_assert(static_cast<uint8_t>(SkSL::OperatorPrecedence::kExpression) == 17);
static_assert(static_cast<uint8_t>(SkSL::OperatorPrecedence::kStatement) == 18);

static_assert(static_cast<int8_t>(SkSL::Type::NumberKind::kFloat) == 0);
static_assert(static_cast<int8_t>(SkSL::Type::NumberKind::kSigned) == 1);
static_assert(static_cast<int8_t>(SkSL::Type::NumberKind::kUnsigned) == 2);
static_assert(static_cast<int8_t>(SkSL::Type::NumberKind::kBoolean) == 3);
static_assert(static_cast<int8_t>(SkSL::Type::NumberKind::kNonnumeric) == 4);

static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kBinary) == 25);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kChildCall) == 26);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kConstructorArray) == 27);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kConstructorArrayCast) == 28);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kConstructorCompound) == 29);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kConstructorCompoundCast) == 30);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kConstructorDiagonalMatrix) == 31);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kConstructorMatrixResize) == 32);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kConstructorScalarCast) == 33);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kConstructorSplat) == 34);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kConstructorStruct) == 35);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kEmpty) == 36);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kFieldAccess) == 37);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kFunctionReference) == 38);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kFunctionCall) == 39);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kIndex) == 40);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kLiteral) == 41);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kMethodReference) == 42);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kPoison) == 43);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kPostfix) == 44);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kPrefix) == 45);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kSetting) == 46);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kSwizzle) == 47);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kTernary) == 48);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kTypeReference) == 49);
static_assert(static_cast<int32_t>(SkSL::ExpressionKind::kVariableReference) == 50);

static_assert(static_cast<int8_t>(SkSL::VariableRefKind::kRead) == 0);
static_assert(static_cast<int8_t>(SkSL::VariableRefKind::kWrite) == 1);
static_assert(static_cast<int8_t>(SkSL::VariableRefKind::kReadWrite) == 2);
static_assert(static_cast<int8_t>(SkSL::VariableRefKind::kPointer) == 3);

static_assert(static_cast<int8_t>(SkSL::FieldAccessOwnerKind::kDefault) == 0);
static_assert(static_cast<int8_t>(SkSL::FieldAccessOwnerKind::kAnonymousInterfaceBlock) == 1);

static_assert(static_cast<int8_t>(SkSL::SwizzleComponent::X) == 0);
static_assert(static_cast<int8_t>(SkSL::SwizzleComponent::Y) == 1);
static_assert(static_cast<int8_t>(SkSL::SwizzleComponent::Z) == 2);
static_assert(static_cast<int8_t>(SkSL::SwizzleComponent::W) == 3);
static_assert(static_cast<int8_t>(SkSL::SwizzleComponent::R) == 4);
static_assert(static_cast<int8_t>(SkSL::SwizzleComponent::G) == 5);
static_assert(static_cast<int8_t>(SkSL::SwizzleComponent::B) == 6);
static_assert(static_cast<int8_t>(SkSL::SwizzleComponent::A) == 7);
static_assert(static_cast<int8_t>(SkSL::SwizzleComponent::S) == 8);
static_assert(static_cast<int8_t>(SkSL::SwizzleComponent::T) == 9);
static_assert(static_cast<int8_t>(SkSL::SwizzleComponent::P) == 10);
static_assert(static_cast<int8_t>(SkSL::SwizzleComponent::Q) == 11);
static_assert(static_cast<int8_t>(SkSL::SwizzleComponent::UL) == 12);
static_assert(static_cast<int8_t>(SkSL::SwizzleComponent::UT) == 13);
static_assert(static_cast<int8_t>(SkSL::SwizzleComponent::UR) == 14);
static_assert(static_cast<int8_t>(SkSL::SwizzleComponent::UB) == 15);
static_assert(static_cast<int8_t>(SkSL::SwizzleComponent::ZERO) == 16);
static_assert(static_cast<int8_t>(SkSL::SwizzleComponent::ONE) == 17);

static_assert(SkSL::Type::kUnsizedArray == -1);

extern "C" {
void skia_rs_sksl_expr_free_string(SkiaRsSkSLExprString s);

SkiaRsSkSLExprString skia_rs_sksl_expr_format_literal(int8_t number_kind, double value);
bool skia_rs_sksl_expr_check_incomplete(int32_t expr_kind,
                                        bool is_sk_caps,
                                        bool* out_use_after,
                                        SkiaRsSkSLExprString* out_error);

bool skia_rs_sksl_expr_binary_assignment_ref_kind(uint8_t op, int8_t* out_ref_kind);
bool skia_rs_sksl_expr_validate_binary_convert(uint8_t op,
                                               bool binary_type_ok,
                                               SkiaRsSkSLExprStrView left_display,
                                               SkiaRsSkSLExprStrView right_display,
                                               bool left_comp_opaque,
                                               bool left_contains_atomic,
                                               bool strict_es2,
                                               bool left_contains_array,
                                               bool right_contains_array,
                                               int32_t* out_error_pos,
                                               SkiaRsSkSLExprString* out_error);
SkiaRsSkSLExprString skia_rs_sksl_expr_format_binary_description(
        uint8_t op,
        uint8_t parent_prec,
        SkiaRsSkSLExprStrView left_desc,
        SkiaRsSkSLExprStrView right_desc);

bool skia_rs_sksl_expr_validate_prefix_convert(uint8_t op,
                                               bool strict_es2,
                                               bool base_is_array,
                                               bool base_comp_is_number,
                                               bool base_is_boolean,
                                               bool base_comp_is_integer,
                                               SkiaRsSkSLExprStrView base_display,
                                               bool* out_needs_assignable,
                                               SkiaRsSkSLExprString* out_error);
int32_t skia_rs_sksl_expr_plan_prefix_simplify(uint8_t op,
                                               int32_t const_val_kind,
                                               bool const_val_is_compile_time_const,
                                               bool has_inner_prefix_op,
                                               uint8_t inner_prefix_op,
                                               bool has_inner_binary_op,
                                               uint8_t inner_binary_op,
                                               uint8_t* out_inverted_op);
double skia_rs_sksl_expr_negate_value(double value);
double skia_rs_sksl_expr_bitwise_not_value(double value);
SkiaRsSkSLExprString skia_rs_sksl_expr_format_prefix_description(
        uint8_t op, uint8_t parent_prec, SkiaRsSkSLExprStrView operand_desc);

bool skia_rs_sksl_expr_validate_postfix_convert(uint8_t op,
                                                bool base_is_array,
                                                bool base_comp_is_number,
                                                SkiaRsSkSLExprStrView base_display,
                                                SkiaRsSkSLExprString* out_error);
SkiaRsSkSLExprString skia_rs_sksl_expr_format_postfix_description(
        uint8_t op, uint8_t parent_prec, SkiaRsSkSLExprStrView operand_desc);

bool skia_rs_sksl_expr_validate_ternary_convert(bool if_true_comp_opaque,
                                                bool if_true_is_void,
                                                SkiaRsSkSLExprStrView if_true_display,
                                                SkiaRsSkSLExprStrView if_false_display,
                                                bool types_matched,
                                                bool true_contains_array,
                                                int32_t* out_error_pos,
                                                SkiaRsSkSLExprString* out_error);
int32_t skia_rs_sksl_expr_plan_ternary_make(bool optimize,
                                            bool test_is_bool_lit,
                                            bool test_bool_val,
                                            bool branches_same_tree,
                                            bool test_has_side_effects,
                                            bool if_true_is_bool_lit,
                                            bool if_true_bool_val,
                                            bool if_false_is_bool_lit,
                                            bool if_false_bool_val,
                                            bool if_true_is_lit,
                                            double if_true_val,
                                            bool if_false_is_lit,
                                            double if_false_val);
SkiaRsSkSLExprString skia_rs_sksl_expr_format_ternary_description(
        uint8_t parent_prec,
        SkiaRsSkSLExprStrView test_desc,
        SkiaRsSkSLExprStrView if_true_desc,
        SkiaRsSkSLExprStrView if_false_desc);

size_t skia_rs_sksl_expr_field_access_initial_slot(const size_t* field_slots,
                                                   size_t num_fields,
                                                   size_t field_index);
SkiaRsSkSLExprString skia_rs_sksl_expr_format_field_access_description(
        SkiaRsSkSLExprStrView base_desc, SkiaRsSkSLExprStrView field_name);
SkiaRsSkSLExprString skia_rs_sksl_expr_format_no_method_error(
        SkiaRsSkSLExprStrView base_display, SkiaRsSkSLExprStrView field);
SkiaRsSkSLExprString skia_rs_sksl_expr_format_no_field_error(
        SkiaRsSkSLExprStrView base_display, SkiaRsSkSLExprStrView field);

bool skia_rs_sksl_expr_check_index_in_range(int64_t index,
                                            int32_t base_columns,
                                            SkiaRsSkSLExprStrView base_display,
                                            SkiaRsSkSLExprString* out_error);
SkiaRsSkSLExprString skia_rs_sksl_expr_format_expected_array_error(
        SkiaRsSkSLExprStrView base_display);
SkiaRsSkSLExprString skia_rs_sksl_expr_format_index_description(
        SkiaRsSkSLExprStrView base_desc, SkiaRsSkSLExprStrView index_desc);

SkiaRsSkSLExprString skia_rs_sksl_expr_swizzle_mask_string(const int8_t* components, size_t len);
bool skia_rs_sksl_expr_swizzle_is_identity(const int8_t* components, size_t len);
size_t skia_rs_sksl_expr_swizzle_compose(const int8_t* base_comps,
                                         size_t base_len,
                                         const int8_t* outer_comps,
                                         size_t outer_len,
                                         int8_t* out_comps);
bool skia_rs_sksl_expr_swizzle_plan_convert(SkiaRsSkSLExprStrView component_str,
                                            bool base_is_vec_or_scalar,
                                            int32_t base_columns,
                                            SkiaRsSkSLExprStrView base_display,
                                            SkiaRsSkSLSwizzleConvertPlan* out_plan,
                                            SkiaRsSkSLExprString* out_error);
bool skia_rs_sksl_expr_swizzle_plan_optimize_ctor(int32_t num_ctor_cols,
                                                  const SkiaRsSwizzleCtorArgInfo* args,
                                                  size_t args_len,
                                                  const int8_t* comps,
                                                  size_t comps_len,
                                                  SkiaRsSwizzleReorderedArg* out_reordered,
                                                  size_t* out_len);
SkiaRsSkSLExprString skia_rs_sksl_expr_format_swizzle_description(
        SkiaRsSkSLExprStrView base_desc, const int8_t* comps, size_t comps_len);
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

}  // namespace

namespace SkSL {

// ============================================================================
// SkSLExpression.cpp
// ============================================================================

std::string Expression::description() const {
    return this->description(OperatorPrecedence::kExpression);
}

bool Expression::isIncomplete(const Context& context) const {
    bool useAfter = false;
    SkiaRsSkSLExprString err{};
    bool isSkCaps = this->kind() == Kind::kVariableReference &&
                    this->type().matches(*context.fTypes.fSkCaps);
    if (skia_rs_sksl_expr_check_incomplete(
                static_cast<int32_t>(this->kind()), isSkCaps, &useAfter, &err)) {
        context.fErrors->error(useAfter ? fPosition.after() : fPosition, take_string(err));
        return true;
    }
    skia_rs_sksl_expr_free_string(err);
    return false;
}

ExpressionArray ExpressionArray::clone() const {
    ExpressionArray cloned;
    cloned.reserve_exact(this->size());
    for (const std::unique_ptr<Expression>& expr : *this) {
        cloned.push_back(expr ? expr->clone() : nullptr);
    }
    return cloned;
}

// ============================================================================
// SkSLLiteral.cpp
// ============================================================================

std::string Literal::description(OperatorPrecedence) const {
    return take_string(skia_rs_sksl_expr_format_literal(
            static_cast<int8_t>(this->type().numberKind()), this->value()));
}

// ============================================================================
// SkSLBinaryExpression.cpp
// ============================================================================

std::unique_ptr<Expression> BinaryExpression::Convert(const Context& context,
                                                      Position pos,
                                                      std::unique_ptr<Expression> left,
                                                      Operator op,
                                                      std::unique_ptr<Expression> right) {
    if (!left || !right) {
        return nullptr;
    }
    const Type* rawLeftType = (left->isIntLiteral() && right->type().isInteger())
            ? &right->type()
            : &left->type();
    const Type* rawRightType = (right->isIntLiteral() && left->type().isInteger())
            ? &left->type()
            : &right->type();

    int8_t refKindRaw = 0;
    if (skia_rs_sksl_expr_binary_assignment_ref_kind(static_cast<uint8_t>(op.kind()),
                                                     &refKindRaw)) {
        if (!Analysis::UpdateVariableRefKind(
                    left.get(), static_cast<VariableRefKind>(refKindRaw), context.fErrors)) {
            return nullptr;
        }
    }

    const Type* leftType = nullptr;
    const Type* rightType = nullptr;
    const Type* resultType = nullptr;
    bool binaryTypeOk = op.determineBinaryType(context, *rawLeftType, *rawRightType,
                                               &leftType, &rightType, &resultType);

    std::string leftDisplay = left->type().displayName();
    std::string rightDisplay = right->type().displayName();
    int32_t errPosKind = 0;
    SkiaRsSkSLExprString err{};
    bool valid = skia_rs_sksl_expr_validate_binary_convert(
            static_cast<uint8_t>(op.kind()),
            binaryTypeOk,
            to_view(leftDisplay),
            to_view(rightDisplay),
            binaryTypeOk ? leftType->componentType().isOpaque() : false,
            binaryTypeOk ? leftType->isOrContainsAtomic() : false,
            context.fConfig->strictES2Mode(),
            binaryTypeOk ? leftType->isOrContainsArray() : false,
            binaryTypeOk ? rightType->isOrContainsArray() : false,
            &errPosKind,
            &err);
    if (!valid) {
        Position errorPos = pos;
        if (errPosKind == 1) {
            errorPos = left->position();
        } else if (errPosKind == 2) {
            errorPos = right->position();
        }
        context.fErrors->error(errorPos, take_string(err));
        return nullptr;
    }
    skia_rs_sksl_expr_free_string(err);

    left = leftType->coerceExpression(std::move(left), context);
    right = rightType->coerceExpression(std::move(right), context);
    if (!left || !right) {
        return nullptr;
    }

    return BinaryExpression::Make(context, pos, std::move(left), op, std::move(right), resultType);
}

std::unique_ptr<Expression> BinaryExpression::Make(const Context& context,
                                                   Position pos,
                                                   std::unique_ptr<Expression> left,
                                                   Operator op,
                                                   std::unique_ptr<Expression> right) {
    const Type* leftType;
    const Type* rightType;
    const Type* resultType;
    SkAssertResult(op.determineBinaryType(context, left->type(), right->type(),
                                          &leftType, &rightType, &resultType));

    return BinaryExpression::Make(context, pos, std::move(left), op, std::move(right), resultType);
}

std::unique_ptr<Expression> BinaryExpression::Make(const Context& context,
                                                   Position pos,
                                                   std::unique_ptr<Expression> left,
                                                   Operator op,
                                                   std::unique_ptr<Expression> right,
                                                   const Type* resultType) {
    SkASSERT(!context.fConfig->strictES2Mode() || op.isAllowedInStrictES2Mode());
    SkASSERT(!context.fConfig->strictES2Mode() || !left->type().isOrContainsArray());
    SkASSERT(!op.isAssignment() || Analysis::IsAssignable(*left));
    SkASSERT(!op.isAssignment() || !left->type().componentType().isOpaque());

    if (op.kind() == Operator::Kind::EQ) {
        left->type().checkForOutOfRangeLiteral(context, *right);
    }

    if (std::unique_ptr<Expression> result = ConstantFolder::Simplify(context, pos, *left,
                                                                      op, *right, *resultType)) {
        return result;
    }

    return std::make_unique<BinaryExpression>(pos, std::move(left), op,
                                              std::move(right), resultType);
}

bool BinaryExpression::CheckRef(const Expression& expr) {
    switch (expr.kind()) {
        case Expression::Kind::kFieldAccess:
            return CheckRef(*expr.as<FieldAccess>().base());

        case Expression::Kind::kIndex:
            return CheckRef(*expr.as<IndexExpression>().base());

        case Expression::Kind::kSwizzle:
            return CheckRef(*expr.as<Swizzle>().base());

        case Expression::Kind::kTernary: {
            const TernaryExpression& t = expr.as<TernaryExpression>();
            return CheckRef(*t.ifTrue()) && CheckRef(*t.ifFalse());
        }
        case Expression::Kind::kVariableReference: {
            const VariableReference& ref = expr.as<VariableReference>();
            return ref.refKind() == VariableRefKind::kWrite ||
                   ref.refKind() == VariableRefKind::kReadWrite;
        }
        default:
            return false;
    }
}

std::unique_ptr<Expression> BinaryExpression::clone(Position pos) const {
    return std::make_unique<BinaryExpression>(pos,
                                              this->left()->clone(),
                                              this->getOperator(),
                                              this->right()->clone(),
                                              &this->type());
}

std::string BinaryExpression::description(OperatorPrecedence parentPrecedence) const {
    OperatorPrecedence opPrec = this->getOperator().getBinaryPrecedence();
    std::string leftDesc = this->left()->description(opPrec);
    std::string rightDesc = this->right()->description(opPrec);
    return take_string(skia_rs_sksl_expr_format_binary_description(
            static_cast<uint8_t>(this->getOperator().kind()),
            static_cast<uint8_t>(parentPrecedence),
            to_view(leftDesc),
            to_view(rightDesc)));
}

VariableReference* BinaryExpression::isAssignmentIntoVariable() {
    if (this->getOperator().isAssignment()) {
        Analysis::AssignmentInfo assignmentInfo;
        if (Analysis::IsAssignable(*this->left(), &assignmentInfo, /*errors=*/nullptr)) {
            return assignmentInfo.fAssignedVar;
        }
    }
    return nullptr;
}

// ============================================================================
// SkSLPrefixExpression.cpp
// ============================================================================

static ExpressionArray negate_operands(const Context& context,
                                       Position pos,
                                       const ExpressionArray& array);

static std::unique_ptr<Expression> apply_to_elements(const Context& context,
                                                     Position pos,
                                                     const Expression& expr,
                                                     double (*fn)(double)) {
    const Type& elementType = expr.type().componentType();
    double values[16];
    size_t numSlots = expr.type().slotCount();
    if (numSlots > std::size(values)) {
        return nullptr;
    }
    for (size_t index = 0; index < numSlots; ++index) {
        if (std::optional<double> slotValue = expr.getConstantValue(index)) {
            values[index] = fn(*slotValue);
            if (elementType.checkForOutOfRangeLiteral(context, values[index], pos)) {
                return nullptr;
            }
        } else {
            return nullptr;
        }
    }
    return ConstructorCompound::MakeFromConstants(context, pos, expr.type(), values);
}

static std::unique_ptr<Expression> simplify_negation(const Context& context,
                                                     Position pos,
                                                     const Expression& originalExpr) {
    const Expression* value = ConstantFolder::GetConstantValueForVariable(originalExpr);
    bool isConst = (value->kind() == Expression::Kind::kConstructorArray ||
                    value->kind() == Expression::Kind::kConstructorDiagonalMatrix)
                           ? Analysis::IsCompileTimeConstant(*value)
                           : false;
    bool hasInnerPrefix = value->kind() == Expression::Kind::kPrefix;
    uint8_t innerPrefixOp = hasInnerPrefix
            ? static_cast<uint8_t>(value->as<PrefixExpression>().getOperator().kind())
            : 0;
    uint8_t invOp = 0;
    int32_t plan = skia_rs_sksl_expr_plan_prefix_simplify(
            static_cast<uint8_t>(OperatorKind::MINUS),
            static_cast<int32_t>(value->kind()),
            isConst,
            hasInnerPrefix,
            innerPrefixOp,
            false,
            0,
            &invOp);
    switch (plan) {
        case 2:  // NegateElements
            return apply_to_elements(context, pos, *value, skia_rs_sksl_expr_negate_value);
        case 3:  // UnwrapDoublePrefixClone
            return value->as<PrefixExpression>().operand()->clone(pos);
        case 5: {  // NegateArray
            const ConstructorArray& ctor = value->as<ConstructorArray>();
            return ConstructorArray::Make(context, pos, ctor.type(),
                                          negate_operands(context, pos, ctor.arguments()));
        }
        case 6: {  // NegateDiagonalMatrix
            const ConstructorDiagonalMatrix& ctor = value->as<ConstructorDiagonalMatrix>();
            if (std::unique_ptr<Expression> simplified =
                        simplify_negation(context, pos, *ctor.argument())) {
                return ConstructorDiagonalMatrix::Make(context, pos, ctor.type(),
                                                       std::move(simplified));
            }
            return nullptr;
        }
        default:
            return nullptr;
    }
}

static ExpressionArray negate_operands(const Context& context,
                                       Position pos,
                                       const ExpressionArray& array) {
    ExpressionArray replacement;
    replacement.reserve_exact(array.size());
    for (const std::unique_ptr<Expression>& expr : array) {
        if (std::unique_ptr<Expression> simplified = simplify_negation(context, pos, *expr)) {
            replacement.push_back(std::move(simplified));
        } else {
            replacement.push_back(std::make_unique<PrefixExpression>(pos, Operator::Kind::MINUS,
                                                                     expr->clone()));
        }
    }
    return replacement;
}

std::unique_ptr<Expression> PrefixExpression::Convert(const Context& context,
                                                      Position pos,
                                                      Operator op,
                                                      std::unique_ptr<Expression> base) {
    const Type& baseType = base->type();
    std::string baseDisplay = baseType.displayName();
    bool needsAssignable = false;
    SkiaRsSkSLExprString err{};
    if (!skia_rs_sksl_expr_validate_prefix_convert(
                static_cast<uint8_t>(op.kind()),
                context.fConfig->strictES2Mode(),
                baseType.isArray(),
                baseType.componentType().isNumber(),
                baseType.isBoolean(),
                baseType.componentType().isInteger(),
                to_view(baseDisplay),
                &needsAssignable,
                &err)) {
        std::string msg = take_string(err);
        if (msg == "unsupported prefix operator") {
            SK_ABORT("unsupported prefix operator");
        }
        context.fErrors->error(pos, msg);
        return nullptr;
    }
    skia_rs_sksl_expr_free_string(err);

    if (needsAssignable &&
        !Analysis::UpdateVariableRefKind(base.get(), VariableReference::RefKind::kReadWrite,
                                         context.fErrors)) {
        return nullptr;
    }

    std::unique_ptr<Expression> result = PrefixExpression::Make(context, pos, op, std::move(base));
    SkASSERT(result->fPosition == pos);
    return result;
}

std::unique_ptr<Expression> PrefixExpression::Make(const Context& context,
                                                   Position pos,
                                                   Operator op,
                                                   std::unique_ptr<Expression> base) {
    const Type& baseType = base->type();
    switch (op.kind()) {
        case Operator::Kind::PLUS:
            SkASSERT(!baseType.isArray());
            SkASSERT(baseType.componentType().isNumber());
            base->fPosition = pos;
            return base;

        case Operator::Kind::MINUS:
            SkASSERT(!baseType.isArray());
            SkASSERT(baseType.componentType().isNumber());
            if (std::unique_ptr<Expression> simplified = simplify_negation(context, pos, *base)) {
                return simplified;
            }
            return std::make_unique<PrefixExpression>(pos, Operator::Kind::MINUS, std::move(base));

        case Operator::Kind::LOGICALNOT: {
            SkASSERT(baseType.isBoolean());
            const Expression* value = ConstantFolder::GetConstantValueForVariable(*base);
            bool hasInnerPrefix = value->kind() == Expression::Kind::kPrefix;
            uint8_t innerPrefixOp = hasInnerPrefix
                    ? static_cast<uint8_t>(base->as<PrefixExpression>().getOperator().kind())
                    : 0;
            bool hasInnerBinary = value->kind() == Expression::Kind::kBinary;
            uint8_t innerBinaryOp = hasInnerBinary
                    ? static_cast<uint8_t>(base->as<BinaryExpression>().getOperator().kind())
                    : 0;
            uint8_t invOp = 0;
            int32_t plan = skia_rs_sksl_expr_plan_prefix_simplify(
                    static_cast<uint8_t>(OperatorKind::LOGICALNOT),
                    static_cast<int32_t>(value->kind()),
                    false,
                    hasInnerPrefix,
                    innerPrefixOp,
                    hasInnerBinary,
                    innerBinaryOp,
                    &invOp);
            if (plan == 7) {  // InvertBoolLiteral
                SkASSERT(value->type().isBoolean());
                return Literal::MakeBool(pos, !value->as<Literal>().boolValue(), &base->type());
            }
            if (plan == 4) {  // UnwrapDoublePrefixMove
                PrefixExpression& prefix = base->as<PrefixExpression>();
                prefix.operand()->fPosition = pos;
                return std::move(prefix.operand());
            }
            if (plan == 8) {  // InvertBinaryComparison
                BinaryExpression& binary = base->as<BinaryExpression>();
                return BinaryExpression::Make(context, pos, std::move(binary.left()),
                                              static_cast<OperatorKind>(invOp),
                                              std::move(binary.right()), &binary.type());
            }
            return std::make_unique<PrefixExpression>(pos, Operator::Kind::LOGICALNOT,
                                                      std::move(base));
        }

        case Operator::Kind::PLUSPLUS:
        case Operator::Kind::MINUSMINUS:
            SkASSERT(!baseType.isArray());
            SkASSERT(baseType.componentType().isNumber());
            SkASSERT(Analysis::IsAssignable(*base));
            break;

        case Operator::Kind::BITWISENOT: {
            SkASSERT(!context.fConfig->strictES2Mode());
            SkASSERT(!baseType.isArray());
            SkASSERT(baseType.componentType().isInteger());
            if (baseType.isLiteral()) {
                base = baseType.scalarTypeForLiteral().coerceExpression(std::move(base), context);
                SkASSERT(base);
            }
            const Expression* value = ConstantFolder::GetConstantValueForVariable(*base);
            bool hasInnerPrefix = value->kind() == Expression::Kind::kPrefix;
            uint8_t innerPrefixOp = hasInnerPrefix
                    ? static_cast<uint8_t>(base->as<PrefixExpression>().getOperator().kind())
                    : 0;
            uint8_t invOp = 0;
            int32_t plan = skia_rs_sksl_expr_plan_prefix_simplify(
                    static_cast<uint8_t>(OperatorKind::BITWISENOT),
                    static_cast<int32_t>(value->kind()),
                    false,
                    hasInnerPrefix,
                    innerPrefixOp,
                    false,
                    0,
                    &invOp);
            if (plan == 9) {  // BitwiseNotElements
                if (std::unique_ptr<Expression> expr =
                            apply_to_elements(context, pos, *value,
                                              skia_rs_sksl_expr_bitwise_not_value)) {
                    return expr;
                }
            } else if (plan == 4) {  // UnwrapDoublePrefixMove
                PrefixExpression& prefix = base->as<PrefixExpression>();
                prefix.operand()->fPosition = pos;
                return std::move(prefix.operand());
            }
            return std::make_unique<PrefixExpression>(pos, Operator::Kind::BITWISENOT,
                                                      std::move(base));
        }

        default:
            SkDEBUGFAILF("unsupported prefix operator: %s", op.operatorName());
    }

    return std::make_unique<PrefixExpression>(pos, op, std::move(base));
}

std::string PrefixExpression::description(OperatorPrecedence parentPrecedence) const {
    std::string operandDesc = this->operand()->description(OperatorPrecedence::kPrefix);
    return take_string(skia_rs_sksl_expr_format_prefix_description(
            static_cast<uint8_t>(this->getOperator().kind()),
            static_cast<uint8_t>(parentPrecedence),
            to_view(operandDesc)));
}

// ============================================================================
// SkSLPostfixExpression.cpp
// ============================================================================

std::unique_ptr<Expression> PostfixExpression::Convert(const Context& context,
                                                       Position pos,
                                                       std::unique_ptr<Expression> base,
                                                       Operator op) {
    std::string baseDisplay = base->type().displayName();
    SkiaRsSkSLExprString err{};
    if (!skia_rs_sksl_expr_validate_postfix_convert(
                static_cast<uint8_t>(op.kind()),
                base->type().isArray(),
                base->type().componentType().isNumber(),
                to_view(baseDisplay),
                &err)) {
        context.fErrors->error(pos, take_string(err));
        return nullptr;
    }
    skia_rs_sksl_expr_free_string(err);

    if (!Analysis::UpdateVariableRefKind(base.get(), VariableRefKind::kReadWrite,
                                         context.fErrors)) {
        return nullptr;
    }
    return PostfixExpression::Make(context, pos, std::move(base), op);
}

std::unique_ptr<Expression> PostfixExpression::Make(const Context& context,
                                                    Position pos,
                                                    std::unique_ptr<Expression> base,
                                                    Operator op) {
    SkASSERT(!base->type().isArray() && base->type().componentType().isNumber());
    SkASSERT(Analysis::IsAssignable(*base));
    return std::make_unique<PostfixExpression>(pos, std::move(base), op);
}

std::string PostfixExpression::description(OperatorPrecedence parentPrecedence) const {
    std::string operandDesc = this->operand()->description(OperatorPrecedence::kPostfix);
    return take_string(skia_rs_sksl_expr_format_postfix_description(
            static_cast<uint8_t>(this->getOperator().kind()),
            static_cast<uint8_t>(parentPrecedence),
            to_view(operandDesc)));
}

// ============================================================================
// SkSLTernaryExpression.cpp
// ============================================================================

std::unique_ptr<Expression> TernaryExpression::Convert(const Context& context,
                                                       Position pos,
                                                       std::unique_ptr<Expression> test,
                                                       std::unique_ptr<Expression> ifTrue,
                                                       std::unique_ptr<Expression> ifFalse) {
    test = context.fTypes.fBool->coerceExpression(std::move(test), context);
    if (!test || !ifTrue || !ifFalse) {
        return nullptr;
    }
    const Type* trueType = nullptr;
    const Type* falseType = nullptr;
    const Type* resultType = nullptr;
    bool typesMatched = false;
    if (!ifTrue->type().componentType().isOpaque()) {
        Operator equalityOp(Operator::Kind::EQEQ);
        typesMatched = equalityOp.determineBinaryType(context, ifTrue->type(), ifFalse->type(),
                                                      &trueType, &falseType, &resultType) &&
                       trueType->matches(*falseType);
    }

    std::string trueDisplay = ifTrue->type().displayName();
    std::string falseDisplay = ifFalse->type().displayName();
    int32_t errPosKind = 0;
    SkiaRsSkSLExprString err{};
    if (!skia_rs_sksl_expr_validate_ternary_convert(
                ifTrue->type().componentType().isOpaque(),
                ifTrue->type().isVoid(),
                to_view(trueDisplay),
                to_view(falseDisplay),
                typesMatched,
                typesMatched ? trueType->isOrContainsArray() : false,
                &errPosKind,
                &err)) {
        Position errorPos = (errPosKind == 1)
                ? ifTrue->fPosition.rangeThrough(ifFalse->fPosition)
                : pos;
        context.fErrors->error(errorPos, take_string(err));
        return nullptr;
    }
    skia_rs_sksl_expr_free_string(err);

    ifTrue = trueType->coerceExpression(std::move(ifTrue), context);
    if (!ifTrue) {
        return nullptr;
    }
    ifFalse = falseType->coerceExpression(std::move(ifFalse), context);
    if (!ifFalse) {
        return nullptr;
    }
    return TernaryExpression::Make(context, pos, std::move(test), std::move(ifTrue),
                                   std::move(ifFalse));
}

std::unique_ptr<Expression> TernaryExpression::Make(const Context& context,
                                                    Position pos,
                                                    std::unique_ptr<Expression> test,
                                                    std::unique_ptr<Expression> ifTrue,
                                                    std::unique_ptr<Expression> ifFalse) {
    SkASSERT(ifTrue->type().matches(ifFalse->type()));
    SkASSERT(!ifTrue->type().componentType().isOpaque());
    SkASSERT(!context.fConfig->strictES2Mode() || !ifTrue->type().isOrContainsArray());

    const Expression* testExpr = ConstantFolder::GetConstantValueForVariable(*test);
    bool testIsBool = testExpr->isBoolLiteral();
    bool testBoolVal = testIsBool ? static_cast<bool>(testExpr->as<Literal>().boolValue()) : false;

    bool optimize = context.fConfig->fSettings.fOptimize;
    bool branchesSame = false;
    bool testSideEffects = false;
    bool trueIsBool = false, trueBoolVal = false;
    bool falseIsBool = false, falseBoolVal = false;
    bool trueIsLit = false, falseIsLit = false;
    double trueVal = 0.0, falseVal = 0.0;

    if (!testIsBool && optimize) {
        const Expression* ifTrueExpr = ConstantFolder::GetConstantValueForVariable(*ifTrue);
        const Expression* ifFalseExpr = ConstantFolder::GetConstantValueForVariable(*ifFalse);
        branchesSame = Analysis::IsSameExpressionTree(*ifTrueExpr, *ifFalseExpr);
        if (branchesSame) {
            testSideEffects = Analysis::HasSideEffects(*test);
        }
        trueIsBool = ifTrueExpr->isBoolLiteral();
        if (trueIsBool) {
            trueBoolVal = static_cast<bool>(ifTrueExpr->as<Literal>().boolValue());
        }
        falseIsBool = ifFalseExpr->isBoolLiteral();
        if (falseIsBool) {
            falseBoolVal = static_cast<bool>(ifFalseExpr->as<Literal>().boolValue());
        }
        trueIsLit = ifTrueExpr->is<Literal>();
        if (trueIsLit) {
            trueVal = ifTrueExpr->as<Literal>().value();
        }
        falseIsLit = ifFalseExpr->is<Literal>();
        if (falseIsLit) {
            falseVal = ifFalseExpr->as<Literal>().value();
        }
    }

    int32_t plan = skia_rs_sksl_expr_plan_ternary_make(
            optimize, testIsBool, testBoolVal, branchesSame, testSideEffects,
            trueIsBool, trueBoolVal, falseIsBool, falseBoolVal,
            trueIsLit, trueVal, falseIsLit, falseVal);

    switch (plan) {
        case 1:  // ReturnIfTrue
            ifTrue->fPosition = pos;
            return ifTrue;
        case 2:  // ReturnIfFalse
            ifFalse->fPosition = pos;
            return ifFalse;
        case 3:  // CommaTestAndIfTrue
            return BinaryExpression::Make(context, pos, std::move(test),
                                          Operator::Kind::COMMA, std::move(ifTrue));
        case 4:  // LogicalAndTestIfTrue
            return BinaryExpression::Make(context, pos, std::move(test),
                                          Operator::Kind::LOGICALAND, std::move(ifTrue));
        case 5:  // LogicalOrTestIfFalse
            return BinaryExpression::Make(context, pos, std::move(test),
                                          Operator::Kind::LOGICALOR, std::move(ifFalse));
        case 6:  // LogicalNotTest
            return PrefixExpression::Make(context, pos, Operator::Kind::LOGICALNOT,
                                          std::move(test));
        case 7:  // ScalarCastTest
            return ConstructorScalarCast::Make(context, pos, ifTrue->type(), std::move(test));
        default:
            return std::make_unique<TernaryExpression>(pos, std::move(test), std::move(ifTrue),
                                                       std::move(ifFalse));
    }
}

std::string TernaryExpression::description(OperatorPrecedence parentPrecedence) const {
    std::string tDesc = this->test()->description(OperatorPrecedence::kTernary);
    std::string trDesc = this->ifTrue()->description(OperatorPrecedence::kTernary);
    std::string flDesc = this->ifFalse()->description(OperatorPrecedence::kTernary);
    return take_string(skia_rs_sksl_expr_format_ternary_description(
            static_cast<uint8_t>(parentPrecedence),
            to_view(tDesc),
            to_view(trDesc),
            to_view(flDesc)));
}

// ============================================================================
// SkSLFieldAccess.cpp
// ============================================================================

std::unique_ptr<Expression> FieldAccess::Convert(const Context& context,
                                                 Position pos,
                                                 std::unique_ptr<Expression> base,
                                                 std::string_view field) {
    const Type& baseType = base->type();
    if (baseType.isEffectChild()) {
        std::string methodName = "$" + std::string(field);
        const Symbol* result = context.fSymbolTable->find(methodName);
        if (result && result->is<FunctionDeclaration>()) {
            return std::make_unique<MethodReference>(context, pos, std::move(base),
                                                     &result->as<FunctionDeclaration>());
        }
        std::string baseDisplay = baseType.displayName();
        context.fErrors->error(pos, take_string(skia_rs_sksl_expr_format_no_method_error(
                                            to_view(baseDisplay), to_view(field))));
        return nullptr;
    }
    if (baseType.isStruct()) {
        SkSpan<const Field> fields = baseType.fields();
        for (size_t i = 0; i < fields.size(); i++) {
            if (fields[i].fName == field) {
                return FieldAccess::Make(context, pos, std::move(base), (int)i);
            }
        }
    }
    if (baseType.matches(*context.fTypes.fSkCaps)) {
        return Setting::Convert(context, pos, field);
    }

    std::string baseDisplay = baseType.displayName();
    context.fErrors->error(pos, take_string(skia_rs_sksl_expr_format_no_field_error(
                                        to_view(baseDisplay), to_view(field))));
    return nullptr;
}

static std::unique_ptr<Expression> extract_field(Position pos,
                                                 const ConstructorStruct& ctor,
                                                 int fieldIndex) {
    const ExpressionArray& args = ctor.arguments();
    int numFields = args.size();
    for (int index = 0; index < numFields; ++index) {
        if (fieldIndex == index) {
            continue;
        }
        if (Analysis::HasSideEffects(*args[index])) {
            return nullptr;
        }
    }
    return args[fieldIndex]->clone(pos);
}

std::unique_ptr<Expression> FieldAccess::Make(const Context& context,
                                              Position pos,
                                              std::unique_ptr<Expression> base,
                                              int fieldIndex,
                                              OwnerKind ownerKind) {
    SkASSERT(base->type().isStruct());
    SkASSERT(fieldIndex >= 0);
    SkASSERT(fieldIndex < (int)base->type().fields().size());

    const Expression* expr = ConstantFolder::GetConstantValueForVariable(*base);
    if (expr->is<ConstructorStruct>()) {
        if (std::unique_ptr<Expression> field = extract_field(pos, expr->as<ConstructorStruct>(),
                                                              fieldIndex)) {
            return field;
        }
    }

    return std::make_unique<FieldAccess>(pos, std::move(base), fieldIndex, ownerKind);
}

size_t FieldAccess::initialSlot() const {
    SkSpan<const Field> fields = this->base()->type().fields();
    std::vector<size_t> slotCounts;
    slotCounts.reserve(fields.size());
    for (const Field& f : fields) {
        slotCounts.push_back(f.fType->slotCount());
    }
    return skia_rs_sksl_expr_field_access_initial_slot(
            slotCounts.data(), slotCounts.size(), static_cast<size_t>(this->fieldIndex()));
}

std::string FieldAccess::description(OperatorPrecedence) const {
    std::string baseDesc = this->base()->description(OperatorPrecedence::kPostfix);
    std::string_view fieldName = this->base()->type().fields()[this->fieldIndex()].fName;
    return take_string(skia_rs_sksl_expr_format_field_access_description(
            to_view(baseDesc), to_view(fieldName)));
}

// ============================================================================
// SkSLIndexExpression.cpp
// ============================================================================

static bool index_out_of_range(const Context& context, Position pos, SKSL_INT index,
                               const Expression& base) {
    std::string baseDisplay = base.type().displayName();
    SkiaRsSkSLExprString err{};
    if (!skia_rs_sksl_expr_check_index_in_range(
                index, base.type().columns(), to_view(baseDisplay), &err)) {
        context.fErrors->error(pos, take_string(err));
        return true;
    }
    skia_rs_sksl_expr_free_string(err);
    return false;
}

const Type& IndexExpression::IndexType(const Context& context, const Type& type) {
    if (type.isMatrix()) {
        if (type.componentType().matches(*context.fTypes.fFloat)) {
            switch (type.rows()) {
                case 2: return *context.fTypes.fFloat2;
                case 3: return *context.fTypes.fFloat3;
                case 4: return *context.fTypes.fFloat4;
                default: SkASSERT(false);
            }
        } else if (type.componentType().matches(*context.fTypes.fHalf)) {
            switch (type.rows()) {
                case 2: return *context.fTypes.fHalf2;
                case 3: return *context.fTypes.fHalf3;
                case 4: return *context.fTypes.fHalf4;
                default: SkASSERT(false);
            }
        }
    }
    return type.componentType();
}

std::unique_ptr<Expression> IndexExpression::Convert(const Context& context,
                                                     Position pos,
                                                     std::unique_ptr<Expression> base,
                                                     std::unique_ptr<Expression> index) {
    if (base->is<TypeReference>()) {
        const Type& baseType = base->as<TypeReference>().value();
        SKSL_INT arraySize = baseType.convertArraySize(context, pos, std::move(index));
        if (!arraySize) {
            return nullptr;
        }
        return TypeReference::Convert(
                context,
                pos,
                context.fSymbolTable->addArrayDimension(context, &baseType, arraySize));
    }
    const Type& baseType = base->type();
    if (!baseType.isArray() && !baseType.isMatrix() && !baseType.isVector()) {
        std::string baseDisplay = baseType.displayName();
        context.fErrors->error(base->fPosition,
                               take_string(skia_rs_sksl_expr_format_expected_array_error(
                                       to_view(baseDisplay))));
        return nullptr;
    }
    if (!index->type().isInteger()) {
        index = context.fTypes.fInt->coerceExpression(std::move(index), context);
        if (!index) {
            return nullptr;
        }
    }
    const Expression* indexExpr = ConstantFolder::GetConstantValueForVariable(*index);
    if (indexExpr->isIntLiteral()) {
        SKSL_INT indexValue = indexExpr->as<Literal>().intValue();
        if (index_out_of_range(context, index->fPosition, indexValue, *base)) {
            return nullptr;
        }
    }
    return IndexExpression::Make(context, pos, std::move(base), std::move(index));
}

std::unique_ptr<Expression> IndexExpression::Make(const Context& context,
                                                  Position pos,
                                                  std::unique_ptr<Expression> base,
                                                  std::unique_ptr<Expression> index) {
    const Type& baseType = base->type();
    SkASSERT(baseType.isArray() || baseType.isMatrix() || baseType.isVector());
    SkASSERT(index->type().isInteger());

    const Expression* indexExpr = ConstantFolder::GetConstantValueForVariable(*index);
    if (indexExpr->isIntLiteral()) {
        SKSL_INT indexValue = indexExpr->as<Literal>().intValue();
        if (!index_out_of_range(context, index->fPosition, indexValue, *base)) {
            if (baseType.isVector()) {
                return Swizzle::Make(context, pos, std::move(base),
                                     ComponentArray{(int8_t)indexValue});
            }

            if (baseType.isArray() && !Analysis::HasSideEffects(*base)) {
                const Expression* baseExpr = ConstantFolder::GetConstantValueForVariable(*base);
                if (baseExpr->is<ConstructorArray>()) {
                    const ConstructorArray& arrayCtor = baseExpr->as<ConstructorArray>();
                    const ExpressionArray& arguments = arrayCtor.arguments();
                    SkASSERT(arguments.size() == baseType.columns());
                    return arguments[indexValue]->clone(pos);
                }
            }

            if (baseType.isMatrix() && !Analysis::HasSideEffects(*base)) {
                const Expression* baseExpr = ConstantFolder::GetConstantValueForVariable(*base);
                int vecWidth = baseType.rows();
                const Type& vecType = baseType.columnType(context);
                indexValue *= vecWidth;

                double ctorArgs[4];
                bool allConstant = true;
                for (int slot = 0; slot < vecWidth; ++slot) {
                    std::optional<double> slotVal = baseExpr->getConstantValue(indexValue + slot);
                    if (slotVal.has_value()) {
                        ctorArgs[slot] = *slotVal;
                    } else {
                        allConstant = false;
                        break;
                    }
                }
                if (allConstant) {
                    return ConstructorCompound::MakeFromConstants(context, pos, vecType, ctorArgs);
                }
            }
        }
    }

    return std::make_unique<IndexExpression>(context, pos, std::move(base), std::move(index));
}

std::string IndexExpression::description(OperatorPrecedence) const {
    std::string baseDesc = this->base()->description(OperatorPrecedence::kPostfix);
    std::string indexDesc = this->index()->description(OperatorPrecedence::kExpression);
    return take_string(skia_rs_sksl_expr_format_index_description(
            to_view(baseDesc), to_view(indexDesc)));
}

// ============================================================================
// SkSLSwizzle.cpp
// ============================================================================

std::string Swizzle::MaskString(const ComponentArray& components) {
    return take_string(skia_rs_sksl_expr_swizzle_mask_string(
            components.data(), static_cast<size_t>(components.size())));
}

static std::unique_ptr<Expression> optimize_constructor_swizzle(const Context& context,
                                                                Position pos,
                                                                const ConstructorCompound& base,
                                                                ComponentArray components) {
    auto baseArguments = base.argumentSpan();
    std::vector<SkiaRsSwizzleCtorArgInfo> argInfos;
    argInfos.reserve(baseArguments.size());
    for (const std::unique_ptr<Expression>& arg : baseArguments) {
        const Type& argType = arg->type();
        argInfos.push_back({
            argType.isScalar(),
            argType.isVector(),
            static_cast<int32_t>(argType.slotCount()),
            Analysis::IsTrivialExpression(*arg),
            Analysis::HasSideEffects(*arg),
        });
    }

    SkiaRsSwizzleReorderedArg reordered[4];
    size_t reorderedLen = 0;
    if (!skia_rs_sksl_expr_swizzle_plan_optimize_ctor(
                base.type().columns(),
                argInfos.data(),
                argInfos.size(),
                components.data(),
                static_cast<size_t>(components.size()),
                reordered,
                &reorderedLen)) {
        return nullptr;
    }

    ExpressionArray newArgs;
    newArgs.reserve_exact(components.size());
    for (size_t i = 0; i < reorderedLen; ++i) {
        std::unique_ptr<Expression> newArg = baseArguments[reordered[i].arg_index]->clone();
        if (reordered[i].components_len == 0) {
            newArgs.push_back(std::move(newArg));
        } else {
            ComponentArray subComps;
            for (uint8_t j = 0; j < reordered[i].components_len; ++j) {
                subComps.push_back(reordered[i].components[j]);
            }
            newArgs.push_back(Swizzle::Make(context, pos, std::move(newArg), subComps));
        }
    }

    const Type& componentType = base.type().componentType();
    return ConstructorCompound::Make(
            context,
            pos,
            componentType.toCompound(context, components.size(), /*rows=*/1),
            std::move(newArgs));
}

std::unique_ptr<Expression> Swizzle::Convert(const Context& context,
                                             Position pos,
                                             Position maskPos,
                                             std::unique_ptr<Expression> base,
                                             std::string_view componentString) {
    const Type& baseType = base->type().scalarTypeForLiteral();
    std::string baseDisplay = baseType.displayName();

    SkiaRsSkSLSwizzleConvertPlan plan{};
    SkiaRsSkSLExprString err{};
    if (!skia_rs_sksl_expr_swizzle_plan_convert(
                to_view(componentString),
                baseType.isVector() || baseType.isScalar(),
                baseType.columns(),
                to_view(baseDisplay),
                &plan,
                &err)) {
        Position errorPos = pos;
        if (plan.error_pos_kind == 2) {  // MaskPos
            errorPos = maskPos;
        } else if (plan.error_pos_kind == 3) {  // MaskSubRange
            if (plan.error_sub_start == 4 && plan.error_sub_end == componentString.size()) {
                errorPos = Position::Range(maskPos.startOffset() + 4, maskPos.endOffset());
            } else {
                errorPos = Position::Range(
                        maskPos.startOffset() + static_cast<int>(plan.error_sub_start),
                        maskPos.startOffset() + static_cast<int>(plan.error_sub_end));
            }
        }
        context.fErrors->error(errorPos, take_string(err));
        return nullptr;
    }
    skia_rs_sksl_expr_free_string(err);

    base = baseType.coerceExpression(std::move(base), context);
    if (!base) {
        return nullptr;
    }

    ComponentArray maskComponents;
    for (size_t i = 0; i < plan.mask_len; ++i) {
        maskComponents.push_back(plan.mask_components[i]);
    }
    std::unique_ptr<Expression> expr = Swizzle::Make(context, pos, std::move(base), maskComponents);

    if (!plan.needs_constant_shuffle) {
        return expr;
    }

    const Type* scalarType = &baseType.componentType();
    ExpressionArray constructorArgs;
    constructorArgs.reserve_exact(3);
    constructorArgs.push_back(std::move(expr));
    for (size_t i = 0; i < plan.const_literals_len; ++i) {
        constructorArgs.push_back(Literal::Make(pos, plan.const_literals[i], scalarType));
    }

    ComponentArray swizzleComponents;
    for (size_t i = 0; i < plan.shuffle_len; ++i) {
        swizzleComponents.push_back(plan.shuffle_components[i]);
    }

    expr = ConstructorCompound::Make(
            context,
            pos,
            scalarType->toCompound(context, plan.const_ctor_columns, /*rows=*/1),
            std::move(constructorArgs));
    return Swizzle::Make(context, pos, std::move(expr), swizzleComponents);
}

bool Swizzle::IsIdentity(const ComponentArray& components) {
    return skia_rs_sksl_expr_swizzle_is_identity(
            components.data(), static_cast<size_t>(components.size()));
}

std::unique_ptr<Expression> Swizzle::Make(const Context& context,
                                          Position pos,
                                          std::unique_ptr<Expression> expr,
                                          ComponentArray components) {
    const Type& exprType = expr->type();
    SkASSERTF(exprType.isVector() || exprType.isScalar(),
              "cannot swizzle type '%s'", exprType.description().c_str());
    SkASSERT(components.size() >= 1 && components.size() <= 4);
    SkASSERT(std::all_of(components.begin(), components.end(), [](int8_t component) {
        return component >= SwizzleComponent::X && component <= SwizzleComponent::W;
    }));

    if (exprType.isScalar()) {
        return ConstructorSplat::Make(context, pos,
                                      exprType.toCompound(context, components.size(), /*rows=*/1),
                                      std::move(expr));
    }

    if (components.size() == exprType.columns() && IsIdentity(components)) {
        expr->fPosition = pos;
        return expr;
    }

    if (expr->is<Swizzle>()) {
        Swizzle& base = expr->as<Swizzle>();
        int8_t composedBuf[4];
        size_t composedLen = skia_rs_sksl_expr_swizzle_compose(
                base.components().data(),
                static_cast<size_t>(base.components().size()),
                components.data(),
                static_cast<size_t>(components.size()),
                composedBuf);
        ComponentArray combined;
        for (size_t i = 0; i < composedLen; ++i) {
            combined.push_back(composedBuf[i]);
        }
        return Swizzle::Make(context, pos, std::move(base.base()), combined);
    }

    const Expression* value = ConstantFolder::GetConstantValueForVariable(*expr);

    if (value->is<ConstructorSplat>()) {
        const ConstructorSplat& splat = value->as<ConstructorSplat>();
        return ConstructorSplat::Make(
                context, pos,
                splat.type().componentType().toCompound(context, components.size(), /*rows=*/1),
                splat.argument()->clone());
    }

    if (value->is<ConstructorCompoundCast>()) {
        const ConstructorCompoundCast& cast = value->as<ConstructorCompoundCast>();
        const Type& castType = cast.type().componentType().toCompound(context, components.size(),
                                                                      /*rows=*/1);
        std::unique_ptr<Expression> swizzled = Swizzle::Make(context, pos, cast.argument()->clone(),
                                                             std::move(components));
        return (castType.columns() > 1)
                       ? ConstructorCompoundCast::Make(context, pos, castType, std::move(swizzled))
                       : ConstructorScalarCast::Make(context, pos, castType, std::move(swizzled));
    }

    if (value->is<ConstructorCompound>()) {
        const ConstructorCompound& ctor = value->as<ConstructorCompound>();
        if (auto replacement = optimize_constructor_swizzle(context, pos, ctor, components)) {
            return replacement;
        }
    }

    return std::make_unique<Swizzle>(context, pos, std::move(expr), components);
}

std::unique_ptr<Expression> Swizzle::MakeExact(const Context& context,
                                               Position pos,
                                               std::unique_ptr<Expression> expr,
                                               ComponentArray components) {
    SkASSERTF(expr->type().isVector() || expr->type().isScalar(),
              "cannot swizzle type '%s'", expr->type().description().c_str());
    SkASSERT(components.size() >= 1 && components.size() <= 4);
    SkASSERT(std::all_of(components.begin(), components.end(), [](int8_t component) {
        return component >= SwizzleComponent::X && component <= SwizzleComponent::W;
    }));

    return std::make_unique<Swizzle>(context, pos, std::move(expr), components);
}

std::string Swizzle::description(OperatorPrecedence) const {
    std::string baseDesc = this->base()->description(OperatorPrecedence::kPostfix);
    return take_string(skia_rs_sksl_expr_format_swizzle_description(
            to_view(baseDesc),
            this->components().data(),
            static_cast<size_t>(this->components().size())));
}

}  // namespace SkSL
