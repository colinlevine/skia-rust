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
#include "src/rust_bridge/gen/skia_rs_sksl_parser.h"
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

struct SlotValue {
    double value;
    bool has_value;
    uint8_t pad[7];
};
struct FoldOperand {
    double comp_min, comp_max;
    int64_t int_val;
    float float_val;
    int32_t columns, rows, slot_count;
    int8_t type_kind, comp_number_kind;
    bool is_bool_literal, bool_val, is_int_literal, is_float_literal,
            is_compile_time_constant, has_side_effects;
};
struct ConstantFoldInput {
    FoldOperand left, right;
    double result_min, result_max;
    int32_t compare_constant;
    uint8_t op;
    int8_t result_type_kind;
    bool result_is_number, is_same_expr_tree, types_match, left_comp_matches_right,
            right_comp_matches_left, left_matches_result, right_matches_result, optimize;
    uint8_t pad[2];
};
struct ConstantFoldResult {
    double values[16];
    int32_t action, error, out_columns, out_rows, value_count;
    bool bool_value, is_assignment;
    uint8_t pad[2];
};

namespace {

using SkiaRsSlotValue = SlotValue;
using SkiaRsFoldOperand = FoldOperand;
using SkiaRsConstantFoldInput = ConstantFoldInput;
using SkiaRsConstantFoldResult = ConstantFoldResult;

enum FoldAction : int32_t {
    kNoChange = 0, kError = 1, kCloneLeft = 2, kCloneRight = 3, kBoolLiteral = 4,
    kNumericLiteral = 5, kCompoundMatrixMul = 6, kCompoundLeftType = 7, kCompoundRightType = 8,
    kCastLeft = 9, kCastRight = 10, kCastLeftUpdateRead = 11, kZeroResult = 12,
    kNegateLeft = 13, kNegateRight = 14, kMulLeftByReciprocal = 15, kMatrixDivByScalar = 16,
};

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

SkiaRsFoldOperand build_operand(const SkSL::Expression& expr, bool isCompileTimeConstant) {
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
    op.is_compile_time_constant = isCompileTimeConstant;
    op.has_side_effects = isCompileTimeConstant ? false : SkSL::Analysis::HasSideEffects(expr);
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
    const Expression* leftConst = GetConstantValueOrNull(leftExpr);
    const Expression* rightConst = GetConstantValueOrNull(rightExpr);
    const Expression* left = leftConst ? leftConst : &leftExpr;
    const Expression* right = rightConst ? rightConst : &rightExpr;

    SkiaRsConstantFoldInput input{};
    input.left = build_operand(*left, leftConst != nullptr);
    input.right = build_operand(*right, rightConst != nullptr);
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
