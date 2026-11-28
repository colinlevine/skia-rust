/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 3 Module P3.4 C++/Rust FFI bridge (Part 1 of 4):
// Replaces src/sksl/SkSLConstantFolder.cpp.
// All constant-folding, arithmetic simplification, matrix multiplication,
// overflow, shift-range, and division-by-zero logic executes in `#![forbid(unsafe_code)]`
// Rust crate `skia-rs-sksl-parser` (`constant_folder.rs`).

#include "src/sksl/SkSLConstantFolder.h"

#include "include/core/SkTypes.h"
#include "src/sksl/SkSLAnalysis.h"
#include "src/sksl/SkSLContext.h"
#include "src/sksl/SkSLErrorReporter.h"
#include "src/sksl/SkSLPosition.h"
#include "src/sksl/SkSLProgramSettings.h"
#include "src/sksl/ir/SkSLBinaryExpression.h"
#include "src/sksl/ir/SkSLConstructorCompound.h"
#include "src/sksl/ir/SkSLConstructorDiagonalMatrix.h"
#include "src/sksl/ir/SkSLConstructorSplat.h"
#include "src/sksl/ir/SkSLExpression.h"
#include "src/sksl/ir/SkSLLiteral.h"
#include "src/sksl/ir/SkSLModifierFlags.h"
#include "src/sksl/ir/SkSLPrefixExpression.h"
#include "src/sksl/ir/SkSLType.h"
#include "src/sksl/ir/SkSLVariable.h"
#include "src/sksl/ir/SkSLVariableReference.h"

#include <cstddef>
#include <cstdint>
#include <optional>
#include <string_view>
#include <utility>
#include <vector>

namespace {

// ============================================================================
// Shared #[repr(C)] FFI structs (verified by compile-time static_asserts)
// ============================================================================

struct SkiaRsSlotValue {
    double value;
    bool has_value;
    uint8_t pad[7];
};

struct SkiaRsFoldOperand {
    double comp_min;
    double comp_max;
    int64_t int_val;
    float float_val;
    int32_t columns;
    int32_t rows;
    int32_t slot_count;
    int8_t type_kind;
    int8_t comp_number_kind;
    bool is_bool_literal;
    bool bool_val;
    bool is_int_literal;
    bool is_float_literal;
    bool is_compile_time_constant;
    bool has_side_effects;
};

struct SkiaRsConstantFoldInput {
    SkiaRsFoldOperand left;
    SkiaRsFoldOperand right;
    double result_min;
    double result_max;
    int32_t compare_constant;
    uint8_t op;
    int8_t result_type_kind;
    bool result_is_number;
    bool is_same_expr_tree;
    bool types_match;
    bool left_comp_matches_right;
    bool right_comp_matches_left;
    bool left_matches_result;
    bool right_matches_result;
    bool optimize;
    uint8_t pad[2];
};

struct SkiaRsConstantFoldResult {
    double values[16];
    int32_t action;
    int32_t error;
    int32_t out_columns;
    int32_t out_rows;
    int32_t value_count;
    bool bool_value;
    bool is_assignment;
    uint8_t pad[2];
};

// Enum discriminant parity static_asserts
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

static_assert(static_cast<int>(SkSL::Expression::ComparisonResult::kUnknown) == -1);
static_assert(static_cast<int>(SkSL::Expression::ComparisonResult::kNotEqual) == 0);
static_assert(static_cast<int>(SkSL::Expression::ComparisonResult::kEqual) == 1);

static_assert(static_cast<int>(SkSL::VariableRefKind::kRead) == 0);
static_assert(static_cast<int>(SkSL::VariableRefKind::kWrite) == 1);
static_assert(static_cast<int>(SkSL::VariableRefKind::kReadWrite) == 2);
static_assert(static_cast<int>(SkSL::VariableRefKind::kPointer) == 3);

// Struct layout static_asserts
static_assert(sizeof(SkiaRsSlotValue) == 16);
static_assert(offsetof(SkiaRsSlotValue, value) == 0);
static_assert(offsetof(SkiaRsSlotValue, has_value) == 8);

static_assert(sizeof(SkiaRsFoldOperand) == 48);
static_assert(offsetof(SkiaRsFoldOperand, comp_min) == 0);
static_assert(offsetof(SkiaRsFoldOperand, comp_max) == 8);
static_assert(offsetof(SkiaRsFoldOperand, int_val) == 16);
static_assert(offsetof(SkiaRsFoldOperand, float_val) == 24);
static_assert(offsetof(SkiaRsFoldOperand, columns) == 28);
static_assert(offsetof(SkiaRsFoldOperand, rows) == 32);
static_assert(offsetof(SkiaRsFoldOperand, slot_count) == 36);
static_assert(offsetof(SkiaRsFoldOperand, type_kind) == 40);
static_assert(offsetof(SkiaRsFoldOperand, has_side_effects) == 47);

static_assert(sizeof(SkiaRsConstantFoldInput) == 128);
static_assert(offsetof(SkiaRsConstantFoldInput, left) == 0);
static_assert(offsetof(SkiaRsConstantFoldInput, right) == 48);
static_assert(offsetof(SkiaRsConstantFoldInput, result_min) == 96);
static_assert(offsetof(SkiaRsConstantFoldInput, result_max) == 104);
static_assert(offsetof(SkiaRsConstantFoldInput, compare_constant) == 112);
static_assert(offsetof(SkiaRsConstantFoldInput, op) == 116);
static_assert(offsetof(SkiaRsConstantFoldInput, optimize) == 125);

static_assert(sizeof(SkiaRsConstantFoldResult) == 152);
static_assert(offsetof(SkiaRsConstantFoldResult, values) == 0);
static_assert(offsetof(SkiaRsConstantFoldResult, action) == 128);
static_assert(offsetof(SkiaRsConstantFoldResult, error) == 132);
static_assert(offsetof(SkiaRsConstantFoldResult, out_columns) == 136);
static_assert(offsetof(SkiaRsConstantFoldResult, out_rows) == 140);
static_assert(offsetof(SkiaRsConstantFoldResult, value_count) == 144);
static_assert(offsetof(SkiaRsConstantFoldResult, bool_value) == 148);
static_assert(offsetof(SkiaRsConstantFoldResult, is_assignment) == 149);

enum FoldAction : int32_t {
    kNoChange = 0,
    kError = 1,
    kCloneLeft = 2,
    kCloneRight = 3,
    kBoolLiteral = 4,
    kNumericLiteral = 5,
    kCompoundMatrixMul = 6,
    kCompoundLeftType = 7,
    kCompoundRightType = 8,
    kCastLeft = 9,
    kCastRight = 10,
    kCastLeftUpdateRead = 11,
    kZeroResult = 12,
    kNegateLeft = 13,
    kNegateRight = 14,
    kMulLeftByReciprocal = 15,
    kMatrixDivByScalar = 16,
};

extern "C" {

bool skia_rs_sksl_parser_cf_is_constant_splat(const SkiaRsSlotValue* slots,
                                              size_t count,
                                              double value);

bool skia_rs_sksl_parser_cf_simplify(const SkiaRsConstantFoldInput* input,
                                     const SkiaRsSlotValue* left_slots,
                                     size_t left_count,
                                     const SkiaRsSlotValue* right_slots,
                                     size_t right_count,
                                     SkiaRsConstantFoldResult* out);

void skia_rs_sksl_parser_cf_error_message(int32_t error_code,
                                          const uint8_t** out_ptr,
                                          size_t* out_len);

}  // extern "C"

struct SlotBuffer {
    SkiaRsSlotValue inline_buf[16];
    std::vector<SkiaRsSlotValue> heap_buf;
    const SkiaRsSlotValue* ptr = nullptr;
    size_t count = 0;

    void fill(const SkSL::Expression& expr) {
        int numSlots = expr.type().slotCount();
        if (numSlots <= 0) {
            ptr = nullptr;
            count = 0;
            return;
        }
        if (!expr.supportsConstantValues()) {
            inline_buf[0] = SkiaRsSlotValue{0.0, false, {}};
            ptr = inline_buf;
            count = 1;
            return;
        }
        if (numSlots <= 16) {
            for (int i = 0; i < numSlots; ++i) {
                std::optional<double> v = expr.getConstantValue(i);
                inline_buf[i] = SkiaRsSlotValue{v.value_or(0.0), v.has_value(), {}};
            }
            ptr = inline_buf;
            count = static_cast<size_t>(numSlots);
        } else {
            heap_buf.resize(static_cast<size_t>(numSlots));
            for (int i = 0; i < numSlots; ++i) {
                std::optional<double> v = expr.getConstantValue(i);
                heap_buf[i] = SkiaRsSlotValue{v.value_or(0.0), v.has_value(), {}};
            }
            ptr = heap_buf.data();
            count = heap_buf.size();
        }
    }
};

SkiaRsFoldOperand build_operand(const SkSL::Expression& expr) {
    const SkSL::Type& ty = expr.type();
    const SkSL::Type& comp = ty.componentType();
    SkiaRsFoldOperand op{};
    if (comp.isNumber()) {
        op.comp_min = comp.minimumValue();
        op.comp_max = comp.maximumValue();
    }
    op.columns = ty.columns();
    op.rows = ty.rows();
    op.slot_count = static_cast<int32_t>(ty.slotCount());
    op.type_kind = static_cast<int8_t>(ty.typeKind());
    op.comp_number_kind = static_cast<int8_t>(comp.numberKind());
    op.is_bool_literal = expr.isBoolLiteral();
    if (op.is_bool_literal) {
        op.bool_val = expr.as<SkSL::Literal>().boolValue();
    }
    op.is_int_literal = expr.isIntLiteral();
    if (op.is_int_literal) {
        op.int_val = expr.as<SkSL::Literal>().intValue();
    }
    op.is_float_literal = expr.isFloatLiteral();
    if (op.is_float_literal) {
        op.float_val = expr.as<SkSL::Literal>().floatValue();
    }
    op.is_compile_time_constant = SkSL::Analysis::IsCompileTimeConstant(expr);
    op.has_side_effects = SkSL::Analysis::HasSideEffects(expr);
    return op;
}

std::unique_ptr<SkSL::Expression> cast_expression(const SkSL::Context& context,
                                                  SkSL::Position pos,
                                                  const SkSL::Expression& expr,
                                                  const SkSL::Type& type) {
    SkASSERT(type.componentType().matches(expr.type().componentType()));
    if (expr.type().isScalar()) {
        if (type.isMatrix()) {
            return SkSL::ConstructorDiagonalMatrix::Make(context, pos, type, expr.clone());
        }
        if (type.isVector()) {
            return SkSL::ConstructorSplat::Make(context, pos, type, expr.clone());
        }
    }
    if (type.matches(expr.type())) {
        return expr.clone(pos);
    }
    return nullptr;
}

std::unique_ptr<SkSL::Expression> zero_expression(const SkSL::Context& context,
                                                  SkSL::Position pos,
                                                  const SkSL::Type& type) {
    std::unique_ptr<SkSL::Expression> zero = SkSL::Literal::Make(pos, 0.0, &type.componentType());
    if (type.isScalar()) {
        return zero;
    }
    if (type.isVector()) {
        return SkSL::ConstructorSplat::Make(context, pos, type, std::move(zero));
    }
    if (type.isMatrix()) {
        return SkSL::ConstructorDiagonalMatrix::Make(context, pos, type, std::move(zero));
    }
    SkDEBUGFAILF("unsupported type %s", type.description().c_str());
    return nullptr;
}

std::unique_ptr<SkSL::Expression> negate_expression(const SkSL::Context& context,
                                                    SkSL::Position pos,
                                                    const SkSL::Expression& expr,
                                                    const SkSL::Type& type) {
    std::unique_ptr<SkSL::Expression> ctor = cast_expression(context, pos, expr, type);
    return ctor ? SkSL::PrefixExpression::Make(context, pos, SkSL::Operator::Kind::MINUS,
                                               std::move(ctor))
                : nullptr;
}

}  // namespace

namespace SkSL {

bool ConstantFolder::GetConstantInt(const Expression& value, SKSL_INT* out) {
    const Expression* expr = GetConstantValueForVariable(value);
    if (!expr->isIntLiteral()) {
        return false;
    }
    *out = expr->as<Literal>().intValue();
    return true;
}

bool ConstantFolder::GetConstantValue(const Expression& value, double* out) {
    const Expression* expr = GetConstantValueForVariable(value);
    if (!expr->is<Literal>()) {
        return false;
    }
    *out = expr->as<Literal>().value();
    return true;
}

bool ConstantFolder::IsConstantSplat(const Expression& expr, double value) {
    SlotBuffer buf;
    buf.fill(expr);
    return skia_rs_sksl_parser_cf_is_constant_splat(buf.ptr, buf.count, value);
}

const Expression* ConstantFolder::GetConstantValueOrNull(const Expression& inExpr) {
    const Expression* expr = &inExpr;
    while (expr->is<VariableReference>()) {
        const VariableReference& varRef = expr->as<VariableReference>();
        if (varRef.refKind() != VariableRefKind::kRead) {
            return nullptr;
        }
        const Variable& var = *varRef.variable();
        if (!var.modifierFlags().isConst()) {
            return nullptr;
        }
        expr = var.initialValue();
        if (!expr) {
            return nullptr;
        }
    }
    return Analysis::IsCompileTimeConstant(*expr) ? expr : nullptr;
}

const Expression* ConstantFolder::GetConstantValueForVariable(const Expression& inExpr) {
    const Expression* expr = GetConstantValueOrNull(inExpr);
    return expr ? expr : &inExpr;
}

std::unique_ptr<Expression> ConstantFolder::MakeConstantValueForVariable(
        Position pos, std::unique_ptr<Expression> inExpr) {
    const Expression* expr = GetConstantValueOrNull(*inExpr);
    return expr ? expr->clone(pos) : std::move(inExpr);
}

std::unique_ptr<Expression> ConstantFolder::Simplify(const Context& context,
                                                     Position pos,
                                                     const Expression& leftExpr,
                                                     Operator op,
                                                     const Expression& rightExpr,
                                                     const Type& resultType) {
    const Expression* left = GetConstantValueForVariable(leftExpr);
    const Expression* right = GetConstantValueForVariable(rightExpr);

    SkiaRsConstantFoldInput input{};
    input.left = build_operand(*left);
    input.right = build_operand(*right);
    if (resultType.isNumber()) {
        input.result_min = resultType.minimumValue();
        input.result_max = resultType.maximumValue();
    }
    input.op = static_cast<uint8_t>(op.kind());
    input.result_type_kind = static_cast<int8_t>(resultType.typeKind());
    input.result_is_number = resultType.isNumber();
    input.is_same_expr_tree =
            (op.kind() == Operator::Kind::EQ || op.kind() == Operator::Kind::EQEQ ||
             op.kind() == Operator::Kind::NEQ) &&
            Analysis::IsSameExpressionTree(*left, *right);
    input.compare_constant = static_cast<int32_t>(Expression::ComparisonResult::kUnknown);
    if ((op.kind() == Operator::Kind::EQEQ || op.kind() == Operator::Kind::NEQ) &&
        input.left.is_compile_time_constant && input.right.is_compile_time_constant) {
        input.compare_constant = static_cast<int32_t>(left->compareConstant(*right));
    }
    input.types_match = left->type().matches(right->type());
    input.left_comp_matches_right = left->type().componentType().matches(right->type());
    input.right_comp_matches_left = right->type().componentType().matches(left->type());
    input.left_matches_result = resultType.matches(left->type());
    input.right_matches_result = resultType.matches(right->type());
    input.optimize = context.fConfig->fSettings.fOptimize;

    SlotBuffer leftSlots;
    SlotBuffer rightSlots;
    leftSlots.fill(*left);
    rightSlots.fill(*right);

    SkiaRsConstantFoldResult res{};
    if (!skia_rs_sksl_parser_cf_simplify(&input,
                                         leftSlots.ptr, leftSlots.count,
                                         rightSlots.ptr, rightSlots.count,
                                         &res)) {
        return nullptr;
    }

    switch (res.action) {
        case kNoChange:
            return nullptr;
        case kError: {
            const uint8_t* ptr = nullptr;
            size_t len = 0;
            skia_rs_sksl_parser_cf_error_message(res.error, &ptr, &len);
            if (ptr && len > 0) {
                context.fErrors->error(pos, std::string_view(reinterpret_cast<const char*>(ptr), len));
            }
            return nullptr;
        }
        case kCloneLeft:
            return left->clone(pos);
        case kCloneRight:
            return right->clone(pos);
        case kBoolLiteral:
            return Literal::MakeBool(context, pos, res.bool_value);
        case kNumericLiteral:
            return Literal::Make(pos, res.values[0], &resultType);
        case kCompoundMatrixMul: {
            const Type& compType = left->type().componentType();
            const Type& matResType = compType.toCompound(context, res.out_columns, res.out_rows);
            return ConstructorCompound::MakeFromConstants(context, pos, matResType, res.values);
        }
        case kCompoundLeftType:
            return ConstructorCompound::MakeFromConstants(context, pos, left->type(), res.values);
        case kCompoundRightType:
            return ConstructorCompound::MakeFromConstants(context, pos, right->type(), res.values);
        case kCastLeft:
            return cast_expression(context, pos, *left, resultType);
        case kCastRight:
            return cast_expression(context, pos, *right, resultType);
        case kCastLeftUpdateRead: {
            std::unique_ptr<Expression> var = cast_expression(context, pos, *left, resultType);
            if (var) {
                Analysis::UpdateVariableRefKind(var.get(), VariableRefKind::kRead);
            }
            return var;
        }
        case kZeroResult:
            return zero_expression(context, pos, resultType);
        case kNegateLeft:
            return negate_expression(context, pos, *left, resultType);
        case kNegateRight:
            return negate_expression(context, pos, *right, resultType);
        case kMulLeftByReciprocal: {
            std::unique_ptr<Expression> recip = ConstructorCompound::MakeFromConstants(
                    context, right->fPosition, right->type(), res.values);
            Operator::Kind mulOp = res.is_assignment ? Operator::Kind::STAREQ
                                                     : Operator::Kind::STAR;
            return BinaryExpression::Make(context, pos, left->clone(), mulOp, std::move(recip));
        }
        case kMatrixDivByScalar: {
            Operator multiplyOp = res.is_assignment ? OperatorKind::STAREQ : OperatorKind::STAR;
            Position rpos = right->fPosition;
            std::unique_ptr<Expression> oneOver = BinaryExpression::Make(
                    context, rpos, Literal::Make(rpos, 1.0, &right->type()),
                    Operator::Kind::SLASH, right->clone());
            return BinaryExpression::Make(context, pos, left->clone(), multiplyOp,
                                          std::move(oneOver));
        }
        default:
            return nullptr;
    }
}

}  // namespace SkSL
