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

#include "src/rust_bridge/gen/skia_rs_sksl_ir_expr.h"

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

struct SwizzleCtorArgInfo {
    bool is_scalar;
    bool is_vector;
    int32_t slot_count;
    bool is_trivial;
    bool has_side_effects;
};

struct SwizzleReorderedArg {
    int8_t arg_index;
    int8_t components[4];
    uint8_t components_len;
};

namespace {

using SkiaRsSwizzleCtorArgInfo = SwizzleCtorArgInfo;
using SkiaRsSwizzleReorderedArg = SwizzleReorderedArg;

#ifndef SKIA_RS_U_SkiaRsSkSLExprStrView_anonymous_to_view_std_stri_718e67
#define SKIA_RS_U_SkiaRsSkSLExprStrView_anonymous_to_view_std_stri_718e67
static inline SkiaRsSkSLExprStrView to_view(std::string_view sv) {
    return {reinterpret_cast<const uint8_t*>(sv.data()), sv.size()};
}
#endif

#ifndef SKIA_RS_U_std_string_anonymous_take_string_SkiaRsSkSLExprS_232ba9
#define SKIA_RS_U_std_string_anonymous_take_string_SkiaRsSkSLExprS_232ba9
static inline std::string take_string(SkiaRsSkSLExprString s) {
    std::string out;
    if (s.ptr && s.len > 0) {
        out.assign(reinterpret_cast<const char*>(s.ptr), s.len);
    }
    skia_rs_sksl_expr_free_string(s);
    return out;
}
#endif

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
    const int fieldIndex = this->fieldIndex();
    if (fieldIndex <= 0) {
        return 0;
    }
    SkSpan<const Field> fields = this->base()->type().fields();
    const size_t limit = std::min(static_cast<size_t>(fieldIndex), fields.size());
    constexpr size_t kChunk = 64;
    size_t buf[kChunk];
    size_t slot = 0;
    for (size_t idx = 0; idx < limit; idx += kChunk) {
        const size_t count = std::min(kChunk, limit - idx);
        for (size_t i = 0; i < count; ++i) {
            buf[i] = fields[idx + i].fType->slotCount();
        }
        slot += skia_rs_sksl_expr_field_access_initial_slot(buf, count, count);
    }
    return slot;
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
