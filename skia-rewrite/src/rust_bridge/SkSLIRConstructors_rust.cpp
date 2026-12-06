/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Rust bridge replacing 10 SkSL IR constructor files (Phase 3 Module P3.3):
//   SkSLConstructor.cpp, SkSLConstructorArray.cpp, SkSLConstructorArrayCast.cpp,
//   SkSLConstructorCompound.cpp, SkSLConstructorCompoundCast.cpp,
//   SkSLConstructorDiagonalMatrix.cpp, SkSLConstructorMatrixResize.cpp,
//   SkSLConstructorScalarCast.cpp, SkSLConstructorSplat.cpp, SkSLConstructorStruct.cpp

#include "include/core/SkSpan.h"
#include "include/core/SkTypes.h"
#include "include/private/SkTArray.h"
#include "include/private/SkTo.h"
#include "src/sksl/SkSLAnalysis.h"
#include "src/sksl/SkSLConstantFolder.h"
#include "src/sksl/SkSLContext.h"
#include "src/sksl/SkSLDefines.h"
#include "src/sksl/SkSLErrorReporter.h"
#include "src/sksl/SkSLOperator.h"
#include "src/sksl/SkSLProgramSettings.h"
#include "src/sksl/ir/SkSLConstructor.h"
#include "src/sksl/ir/SkSLConstructorArray.h"
#include "src/sksl/ir/SkSLConstructorArrayCast.h"
#include "src/sksl/ir/SkSLConstructorCompound.h"
#include "src/sksl/ir/SkSLConstructorCompoundCast.h"
#include "src/sksl/ir/SkSLConstructorDiagonalMatrix.h"
#include "src/sksl/ir/SkSLConstructorMatrixResize.h"
#include "src/sksl/ir/SkSLConstructorScalarCast.h"
#include "src/sksl/ir/SkSLConstructorSplat.h"
#include "src/sksl/ir/SkSLConstructorStruct.h"
#include "src/sksl/ir/SkSLExpression.h"
#include "src/sksl/ir/SkSLLiteral.h"
#include "src/sksl/ir/SkSLType.h"

#include "src/rust_bridge/gen/skia_rs_sksl_ir_expr.h"

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <iterator>
#include <memory>
#include <numeric>
#include <optional>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

namespace {

using SkiaRsMatrixSlotLookup = MatrixSlotLookup;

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
// SkSLConstructor.cpp
// ============================================================================

static std::unique_ptr<Expression> convert_compound_constructor(const Context& context,
                                                                Position pos,
                                                                const Type& type,
                                                                ExpressionArray args) {
    SkASSERT(type.isVector() || type.isMatrix());

    if (args.size() == 1) {
        std::unique_ptr<Expression>& argument = args.front();
        int32_t plan = skia_rs_sksl_expr_plan_compound_single_arg(
                type.isVector(),
                type.isMatrix(),
                type.columns(),
                type.slotCount(),
                argument->type().isScalar(),
                argument->type().isVector(),
                argument->type().isMatrix(),
                argument->type().columns(),
                argument->type().slotCount(),
                argument->type().componentType().matches(type.componentType()));

        switch (plan) {
            case 1: {  // ErrorVectorSlice
                std::string argDisplay = argument->type().displayName();
                std::string typeDisplay = type.displayName();
                context.fErrors->error(
                        pos,
                        take_string(skia_rs_sksl_expr_format_vector_slice_error(
                                to_view(argDisplay), to_view(typeDisplay), type.slotCount())));
                return nullptr;
            }
            case 2:    // Splat
            case 3: {  // DiagonalMatrix
                std::unique_ptr<Expression> typecast = ConstructorScalarCast::Convert(
                        context, pos, type.componentType(), std::move(args));
                if (!typecast) {
                    return nullptr;
                }
                return (plan == 3)
                        ? ConstructorDiagonalMatrix::Make(context, pos, type, std::move(typecast))
                        : ConstructorSplat::Make(context, pos, type, std::move(typecast));
            }
            case 4:  // CompoundCast
                return ConstructorCompoundCast::Make(context, pos, type, std::move(argument));
            case 5: {  // MatrixCastAndResize
                const Type& typecastType = type.componentType().toCompound(
                        context, argument->type().columns(), argument->type().rows());
                argument = ConstructorCompoundCast::Make(
                        context, pos, typecastType, std::move(argument));
                return ConstructorMatrixResize::Make(context, pos, type, std::move(argument));
            }
            case 6: {  // Matrix2x2ToVec4
                const Type& vectorType = argument->type().componentType().toCompound(
                        context, /*columns=*/4, /*rows=*/1);
                std::unique_ptr<Expression> vecCtor =
                        ConstructorCompound::Make(context, pos, vectorType, std::move(args));
                return ConstructorCompoundCast::Make(context, pos, type, std::move(vecCtor));
            }
            default:
                break;
        }
    }

    int expected = type.rows() * type.columns();
    int actual = 0;
    for (std::unique_ptr<Expression>& arg : args) {
        if (!arg->type().isScalar() && !arg->type().isVector()) {
            std::string argDisplay = arg->type().displayName();
            std::string typeDisplay = type.displayName();
            context.fErrors->error(pos, take_string(skia_rs_sksl_expr_format_invalid_ctor_param(
                                                to_view(argDisplay), to_view(typeDisplay))));
            return nullptr;
        }

        const Type& ctorType =
                type.componentType().toCompound(context, arg->type().columns(), /*rows=*/1);
        ExpressionArray ctorArg;
        ctorArg.push_back(std::move(arg));
        arg = Constructor::Convert(context, pos, ctorType, std::move(ctorArg));
        if (!arg) {
            return nullptr;
        }
        actual += ctorType.columns();
    }

    if (actual != expected) {
        std::string typeDisplay = type.displayName();
        context.fErrors->error(
                pos,
                take_string(skia_rs_sksl_expr_format_compound_scalar_count_error(
                        to_view(typeDisplay), expected, actual)));
        return nullptr;
    }

    return ConstructorCompound::Make(context, pos, type, std::move(args));
}

std::unique_ptr<Expression> Constructor::Convert(const Context& context,
                                                 Position pos,
                                                 const Type& type,
                                                 ExpressionArray args) {
    bool arg0Matches = (args.size() == 1) && args[0]->type().matches(type);
    int32_t dispatch = skia_rs_sksl_expr_dispatch_ctor_convert(
            static_cast<size_t>(args.size()),
            arg0Matches,
            type.componentType().isOpaque(),
            type.isScalar(),
            type.isVector(),
            type.isMatrix(),
            type.isArray(),
            type.columns(),
            type.isStruct(),
            type.isStruct() ? type.fields().size() : 0);

    switch (dispatch) {
        case 1:  // ReturnArg0
            args[0]->fPosition = pos;
            return std::move(args[0]);
        case 2:  // ScalarCast
            return ConstructorScalarCast::Convert(context, pos, type, std::move(args));
        case 3:  // Compound
            return convert_compound_constructor(context, pos, type, std::move(args));
        case 4:  // Array
            return ConstructorArray::Convert(context, pos, type, std::move(args));
        case 5:  // Struct
            return ConstructorStruct::Convert(context, pos, type, std::move(args));
        default: {
            std::string typeDisplay = type.displayName();
            context.fErrors->error(
                    pos,
                    take_string(skia_rs_sksl_expr_format_cannot_construct(to_view(typeDisplay))));
            return nullptr;
        }
    }
}

std::optional<double> AnyConstructor::getConstantValue(int n) const {
    SkASSERT(n >= 0 && n < (int)this->type().slotCount());
    SkSpan<const std::unique_ptr<Expression>> span = this->argumentSpan();
    std::vector<int32_t> slots;
    slots.reserve(span.size());
    for (const std::unique_ptr<Expression>& arg : span) {
        slots.push_back(static_cast<int32_t>(arg->type().slotCount()));
    }
    size_t argIdx = 0;
    int32_t localSlot = 0;
    if (skia_rs_sksl_expr_resolve_ctor_slot(slots.data(), slots.size(), n, &argIdx, &localSlot)) {
        return span[argIdx]->getConstantValue(localSlot);
    }
    SkDEBUGFAIL("argument-list slot count doesn't match constructor-type slot count");
    return std::nullopt;
}

Expression::ComparisonResult AnyConstructor::compareConstant(const Expression& other) const {
    SkASSERT(this->type().slotCount() == other.type().slotCount());

    if (!other.supportsConstantValues()) {
        return ComparisonResult::kUnknown;
    }

    size_t exprs = this->type().slotCount();
    std::vector<bool> lhsHas(exprs, false);
    std::vector<double> lhsVal(exprs, 0.0);
    std::vector<bool> rhsHas(exprs, false);
    std::vector<double> rhsVal(exprs, 0.0);

    for (size_t n = 0; n < exprs; ++n) {
        std::optional<double> left = this->getConstantValue(static_cast<int>(n));
        if (!left.has_value()) {
            return ComparisonResult::kUnknown;
        }
        std::optional<double> right = other.getConstantValue(static_cast<int>(n));
        if (!right.has_value()) {
            return ComparisonResult::kUnknown;
        }
        lhsHas[n] = true;
        lhsVal[n] = *left;
        rhsHas[n] = true;
        rhsVal[n] = *right;
    }

    // Note: std::vector<bool> is bit-packed, so copy into plain bool array for FFI.
    std::unique_ptr<bool[]> lh(new bool[exprs]);
    std::unique_ptr<bool[]> rh(new bool[exprs]);
    for (size_t n = 0; n < exprs; ++n) {
        lh[n] = lhsHas[n];
        rh[n] = rhsHas[n];
    }

    return static_cast<ComparisonResult>(skia_rs_sksl_expr_compare_constant_slots(
            lh.get(), lhsVal.data(), rh.get(), rhsVal.data(), exprs));
}

AnyConstructor& Expression::asAnyConstructor() {
    SkASSERT(this->isAnyConstructor());
    return static_cast<AnyConstructor&>(*this);
}

const AnyConstructor& Expression::asAnyConstructor() const {
    SkASSERT(this->isAnyConstructor());
    return static_cast<const AnyConstructor&>(*this);
}

std::string AnyConstructor::description(OperatorPrecedence) const {
    std::string typeDesc = this->type().description();
    SkSpan<const std::unique_ptr<Expression>> span = this->argumentSpan();
    std::vector<std::string> argStrs;
    argStrs.reserve(span.size());
    std::vector<SkiaRsSkSLExprStrView> argViews;
    argViews.reserve(span.size());
    for (const std::unique_ptr<Expression>& arg : span) {
        argStrs.push_back(arg->description(OperatorPrecedence::kSequence));
    }
    for (const std::string& s : argStrs) {
        argViews.push_back(to_view(s));
    }
    return take_string(skia_rs_sksl_expr_format_ctor_description(
            to_view(typeDesc), argViews.data(), argViews.size()));
}

// ============================================================================
// SkSLConstructorArray.cpp
// ============================================================================

std::unique_ptr<Expression> ConstructorArray::Convert(const Context& context,
                                                      Position pos,
                                                      const Type& type,
                                                      ExpressionArray args) {
    SkASSERTF(type.isArray() && type.columns() > 0, "%s", type.description().c_str());

    std::string typeDisplay = type.displayName();
    bool arg0IsArray = (args.size() == 1) && args.front()->type().isArray();
    bool arg0CanCoerce =
            arg0IsArray && args.front()->type().canCoerceTo(type, /*allowNarrowing=*/true);

    SkiaRsSkSLExprString err{};
    int32_t action = skia_rs_sksl_expr_validate_ctor_array_convert(
            context.fConfig->strictES2Mode(),
            type.isOrContainsAtomic(),
            type.columns(),
            to_view(typeDisplay),
            static_cast<size_t>(args.size()),
            arg0IsArray,
            arg0CanCoerce,
            &err);

    if (action == 0) {  // Error
        context.fErrors->error(pos, take_string(err));
        return nullptr;
    }
    skia_rs_sksl_expr_free_string(err);

    if (action == 1) {  // MakeArrayCast
        return ConstructorArrayCast::Make(context, pos, type, std::move(args.front()));
    }

    const Type& baseType = type.componentType();
    for (std::unique_ptr<Expression>& argument : args) {
        argument = baseType.coerceExpression(std::move(argument), context);
        if (!argument) {
            return nullptr;
        }
    }

    return ConstructorArray::Make(context, pos, type, std::move(args));
}

std::unique_ptr<Expression> ConstructorArray::Make(const Context& context,
                                                   Position pos,
                                                   const Type& type,
                                                   ExpressionArray args) {
    SkASSERT(!context.fConfig->strictES2Mode());
    SkASSERT(type.isAllowedInES2(context));
    SkASSERT(type.columns() == args.size());
    SkASSERT(!type.isOrContainsAtomic());
    SkASSERT(std::all_of(args.begin(), args.end(), [&](const std::unique_ptr<Expression>& arg) {
        return type.componentType().matches(arg->type());
    }));

    return std::make_unique<ConstructorArray>(pos, type, std::move(args));
}

// ============================================================================
// SkSLConstructorArrayCast.cpp
// ============================================================================

static std::unique_ptr<Expression> cast_constant_array(const Context& context,
                                                       Position pos,
                                                       const Type& destType,
                                                       std::unique_ptr<Expression> constCtor) {
    const Type& scalarType = destType.componentType();
    auto inputArgs = constCtor->as<ConstructorArray>().argumentSpan();
    ExpressionArray typecastArgs;
    typecastArgs.reserve_exact(inputArgs.size());
    for (std::unique_ptr<Expression>& arg : inputArgs) {
        Position argPos = arg->fPosition;
        if (arg->type().isScalar()) {
            typecastArgs.push_back(
                    ConstructorScalarCast::Make(context, argPos, scalarType, std::move(arg)));
        } else {
            typecastArgs.push_back(
                    ConstructorCompoundCast::Make(context, argPos, scalarType, std::move(arg)));
        }
    }
    return ConstructorArray::Make(context, pos, destType, std::move(typecastArgs));
}

std::unique_ptr<Expression> ConstructorArrayCast::Make(const Context& context,
                                                       Position pos,
                                                       const Type& type,
                                                       std::unique_ptr<Expression> arg) {
    SkASSERT(type.isArray());
    SkASSERT(type.isAllowedInES2(context));
    SkASSERT(arg->type().isArray());
    SkASSERT(type.columns() == arg->type().columns());

    if (type.matches(arg->type())) {
        arg->fPosition = pos;
        return arg;
    }

    arg = ConstantFolder::MakeConstantValueForVariable(pos, std::move(arg));

    if (Analysis::IsCompileTimeConstant(*arg)) {
        return cast_constant_array(context, pos, type, std::move(arg));
    }
    return std::make_unique<ConstructorArrayCast>(pos, type, std::move(arg));
}

// ============================================================================
// SkSLConstructorCompound.cpp
// ============================================================================

static const Expression* make_splat_from_arguments(const Type& type, const ExpressionArray& args) {
    if (type.isMatrix()) {
        return nullptr;
    }
    const Expression* splatExpression = nullptr;
    for (int index = 0; index < args.size(); ++index) {
        const Expression* expr;
        if (args[index]->type().isScalar()) {
            expr = args[index].get();
        } else if (args[index]->is<ConstructorSplat>()) {
            expr = args[index]->as<ConstructorSplat>().argument().get();
        } else {
            return nullptr;
        }
        if (index == 0) {
            splatExpression = expr;
            continue;
        }
        if (!Analysis::IsSameExpressionTree(*expr, *splatExpression)) {
            return nullptr;
        }
    }
    return splatExpression;
}

std::unique_ptr<Expression> ConstructorCompound::Make(const Context& context,
                                                      Position pos,
                                                      const Type& type,
                                                      ExpressionArray args) {
    SkASSERT(type.isAllowedInES2(context));
    SkASSERT(std::all_of(args.begin(), args.end(), [&](const std::unique_ptr<Expression>& arg) {
        const Type& argType = arg->type();
        return (argType.isScalar() || argType.isVector() || argType.isMatrix()) &&
               (argType.componentType().matches(type.componentType()));
    }));
    SkASSERT(type.slotCount() ==
             std::accumulate(args.begin(), args.end(), (size_t)0,
                             [](size_t n, const std::unique_ptr<Expression>& arg) {
                                 return n + arg->type().slotCount();
                             }));

    if (args.size() == 1 &&
        skia_rs_sksl_expr_compound_is_safe_to_eliminate(
                type.isScalar(), type.isVector(), args.front()->type().matches(type))) {
        SkASSERTF(!type.isScalar() || args.front()->type().matches(type),
                  "Creating type '%s' from '%s'",
                  type.description().c_str(), args.front()->type().description().c_str());
        args.front()->fPosition = pos;
        return std::move(args.front());
    }
    SkASSERT(type.isVector() || type.isMatrix());

    if (context.fConfig->fSettings.fOptimize) {
        int fields = 0;
        for (const std::unique_ptr<Expression>& arg : args) {
            fields += arg->is<ConstructorCompound>()
                              ? arg->as<ConstructorCompound>().arguments().size()
                              : 1;
        }
        if (fields > args.size()) {
            ExpressionArray flattened;
            flattened.reserve_exact(fields);
            for (std::unique_ptr<Expression>& arg : args) {
                if (!arg->is<ConstructorCompound>()) {
                    flattened.push_back(std::move(arg));
                    continue;
                }
                ConstructorCompound& compositeCtor = arg->as<ConstructorCompound>();
                for (std::unique_ptr<Expression>& innerArg : compositeCtor.arguments()) {
                    flattened.push_back(std::move(innerArg));
                }
            }
            args = std::move(flattened);
        }
    }

    for (std::unique_ptr<Expression>& arg : args) {
        arg = ConstantFolder::MakeConstantValueForVariable(pos, std::move(arg));
    }

    if (context.fConfig->fSettings.fOptimize) {
        if (const Expression* splat = make_splat_from_arguments(type, args)) {
            return ConstructorSplat::Make(context, pos, type, splat->clone());
        }
    }

    return std::make_unique<ConstructorCompound>(pos, type, std::move(args));
}

std::unique_ptr<Expression> ConstructorCompound::MakeFromConstants(const Context& context,
                                                                   Position pos,
                                                                   const Type& returnType,
                                                                   const double value[]) {
    int numSlots = returnType.slotCount();
    ExpressionArray array;
    array.reserve_exact(numSlots);
    for (int index = 0; index < numSlots; ++index) {
        array.push_back(Literal::Make(pos, value[index], &returnType.componentType()));
    }
    return ConstructorCompound::Make(context, pos, returnType, std::move(array));
}

// ============================================================================
// SkSLConstructorCompoundCast.cpp
// ============================================================================

static std::unique_ptr<Expression> cast_constant_composite(const Context& context,
                                                           Position pos,
                                                           const Type& destType,
                                                           std::unique_ptr<Expression> constCtor) {
    const Type& scalarType = destType.componentType();

    if (constCtor->is<ConstructorSplat>()) {
        ConstructorSplat& splat = constCtor->as<ConstructorSplat>();
        return ConstructorSplat::Make(
                context, pos, destType,
                ConstructorScalarCast::Make(context, pos, scalarType, std::move(splat.argument())));
    }

    if (constCtor->is<ConstructorDiagonalMatrix>() && destType.isMatrix()) {
        ConstructorDiagonalMatrix& matrixCtor = constCtor->as<ConstructorDiagonalMatrix>();
        return ConstructorDiagonalMatrix::Make(
                context, pos, destType,
                ConstructorScalarCast::Make(context, pos, scalarType,
                                            std::move(matrixCtor.argument())));
    }

    size_t numSlots = destType.slotCount();
    SkASSERT(numSlots == constCtor->type().slotCount());

    double typecastArgs[16];
    SkASSERT(numSlots <= std::size(typecastArgs));
    for (size_t index = 0; index < numSlots; ++index) {
        std::optional<double> slotVal = constCtor->getConstantValue(index);
        if (scalarType.checkForOutOfRangeLiteral(context, *slotVal, constCtor->fPosition)) {
            *slotVal = 0.0;
        }
        typecastArgs[index] = *slotVal;
    }

    return ConstructorCompound::MakeFromConstants(context, pos, destType, typecastArgs);
}

std::unique_ptr<Expression> ConstructorCompoundCast::Make(const Context& context,
                                                          Position pos,
                                                          const Type& type,
                                                          std::unique_ptr<Expression> arg) {
    SkASSERT(type.isVector() || type.isMatrix());
    SkASSERT(type.isAllowedInES2(context));
    SkASSERT(arg->type().isVector() == type.isVector());
    SkASSERT(arg->type().isMatrix() == type.isMatrix());
    SkASSERT(type.columns() == arg->type().columns());
    SkASSERT(type.rows() == arg->type().rows());

    if (type.matches(arg->type())) {
        arg->setPosition(pos);
        return arg;
    }
    arg = ConstantFolder::MakeConstantValueForVariable(pos, std::move(arg));

    if (Analysis::IsCompileTimeConstant(*arg)) {
        return cast_constant_composite(context, pos, type, std::move(arg));
    }
    return std::make_unique<ConstructorCompoundCast>(pos, type, std::move(arg));
}

// ============================================================================
// SkSLConstructorDiagonalMatrix.cpp
// ============================================================================

std::unique_ptr<Expression> ConstructorDiagonalMatrix::Make(const Context& context,
                                                            Position pos,
                                                            const Type& type,
                                                            std::unique_ptr<Expression> arg) {
    SkASSERT(type.isMatrix());
    SkASSERT(type.isAllowedInES2(context));
    SkASSERT(arg->type().isScalar());
    SkASSERT(arg->type().matches(type.componentType()));

    arg = ConstantFolder::MakeConstantValueForVariable(pos, std::move(arg));
    return std::make_unique<ConstructorDiagonalMatrix>(pos, type, std::move(arg));
}

std::optional<double> ConstructorDiagonalMatrix::getConstantValue(int n) const {
    int rows = this->type().rows();
    int cols = this->type().columns();
    SkASSERT(n >= 0 && n < rows * cols);
    SkiaRsMatrixSlotLookup lookup = skia_rs_sksl_expr_lookup_diagonal_matrix_slot(n, rows, cols);
    if (lookup.source == 2) {  // ForwardToArgSlot
        return this->argument()->getConstantValue(lookup.arg_slot);
    }
    return 0.0;
}

// ============================================================================
// SkSLConstructorMatrixResize.cpp
// ============================================================================

std::unique_ptr<Expression> ConstructorMatrixResize::Make(const Context& context,
                                                          Position pos,
                                                          const Type& type,
                                                          std::unique_ptr<Expression> arg) {
    SkASSERT(type.isMatrix());
    SkASSERT(type.isAllowedInES2(context));
    SkASSERT(arg->type().componentType().matches(type.componentType()));

    if (skia_rs_sksl_expr_matrix_resize_is_noop(
                type.rows(), type.columns(), arg->type().rows(), arg->type().columns())) {
        return arg;
    }

    return std::make_unique<ConstructorMatrixResize>(pos, type, std::move(arg));
}

std::optional<double> ConstructorMatrixResize::getConstantValue(int n) const {
    int destRows = this->type().rows();
    int destCols = this->type().columns();
    SkASSERT(n >= 0 && n < destRows * destCols);
    SkiaRsMatrixSlotLookup lookup = skia_rs_sksl_expr_lookup_matrix_resize_slot(
            n, destRows, destCols, this->argument()->type().rows(),
            this->argument()->type().columns());
    switch (lookup.source) {
        case 2:  // ForwardToArgSlot
            return this->argument()->getConstantValue(lookup.arg_slot);
        case 1:  // ConstantOne
            return 1.0;
        default:  // ConstantZero
            return 0.0;
    }
}

// ============================================================================
// SkSLConstructorScalarCast.cpp
// ============================================================================

std::unique_ptr<Expression> ConstructorScalarCast::Convert(const Context& context,
                                                           Position pos,
                                                           const Type& rawType,
                                                           ExpressionArray args) {
    const Type& type = rawType.scalarTypeForLiteral();
    SkASSERT(type.isScalar());

    std::string typeDisplay = type.displayName();
    bool hasArg0 = !args.empty();
    std::string arg0Display = hasArg0 ? args[0]->type().displayName() : std::string();
    SkiaRsSkSLExprString err{};
    if (!skia_rs_sksl_expr_validate_scalar_cast_convert(
                to_view(typeDisplay),
                static_cast<size_t>(args.size()),
                hasArg0 ? args[0]->type().isScalar() : false,
                hasArg0 ? args[0]->type().isVector() : false,
                hasArg0 ? args[0]->type().isMatrix() : false,
                hasArg0 ? args[0]->type().componentType().matches(type) : false,
                to_view(arg0Display),
                &err)) {
        context.fErrors->error(pos, take_string(err));
        return nullptr;
    }
    skia_rs_sksl_expr_free_string(err);

    if (type.checkForOutOfRangeLiteral(context, *args[0])) {
        return nullptr;
    }

    return ConstructorScalarCast::Make(context, pos, type, std::move(args[0]));
}

std::unique_ptr<Expression> ConstructorScalarCast::Make(const Context& context,
                                                        Position pos,
                                                        const Type& type,
                                                        std::unique_ptr<Expression> arg) {
    SkASSERT(type.isScalar());
    SkASSERT(type.isAllowedInES2(context));
    SkASSERT(arg->type().isScalar());

    if (arg->type().matches(type)) {
        arg->setPosition(pos);
        return arg;
    }
    arg = ConstantFolder::MakeConstantValueForVariable(pos, std::move(arg));

    if (arg->is<Literal>()) {
        double value = arg->as<Literal>().value();
        if (type.checkForOutOfRangeLiteral(context, value, arg->fPosition)) {
            value = 0.0;
        }
        return Literal::Make(pos, value, &type);
    }

    if (arg->is<ConstructorScalarCast>() && arg->type().isLiteral()) {
        std::unique_ptr<Expression> inner = std::move(arg->as<ConstructorScalarCast>().argument());
        return ConstructorScalarCast::Make(context, pos, type, std::move(inner));
    }

    return std::make_unique<ConstructorScalarCast>(pos, type, std::move(arg));
}

// ============================================================================
// SkSLConstructorSplat.cpp
// ============================================================================

std::unique_ptr<Expression> ConstructorSplat::Make(const Context& context,
                                                   Position pos,
                                                   const Type& type,
                                                   std::unique_ptr<Expression> arg) {
    SkASSERT(type.isAllowedInES2(context));
    SkASSERT(type.isScalar() || type.isVector());
    SkASSERT(arg->type().scalarTypeForLiteral().matches(
            type.componentType().scalarTypeForLiteral()));
    SkASSERT(arg->type().isScalar());

    if (type.isScalar()) {
        arg->fPosition = pos;
        return arg;
    }

    arg = ConstantFolder::MakeConstantValueForVariable(pos, std::move(arg));

    SkASSERT(type.isVector());
    return std::make_unique<ConstructorSplat>(pos, type, std::move(arg));
}

// ============================================================================
// SkSLConstructorStruct.cpp
// ============================================================================

std::unique_ptr<Expression> ConstructorStruct::Convert(const Context& context,
                                                       Position pos,
                                                       const Type& type,
                                                       ExpressionArray args) {
    SkASSERTF(type.isStruct() && type.fields().size() > 0, "%s", type.description().c_str());

    std::string typeDisplay = type.displayName();
    SkiaRsSkSLExprString err{};
    if (!skia_rs_sksl_expr_validate_ctor_struct_convert(
                to_view(typeDisplay),
                type.fields().size(),
                static_cast<size_t>(args.size()),
                type.isOrContainsAtomic(),
                &err)) {
        context.fErrors->error(pos, take_string(err));
        return nullptr;
    }
    skia_rs_sksl_expr_free_string(err);

    for (int index = 0; index < args.size(); ++index) {
        std::unique_ptr<Expression>& argument = args[index];
        const Field& field = type.fields()[index];

        argument = field.fType->coerceExpression(std::move(argument), context);
        if (!argument) {
            return nullptr;
        }
    }

    return ConstructorStruct::Make(context, pos, type, std::move(args));
}

[[maybe_unused]] static bool arguments_match_field_types(const ExpressionArray& args,
                                                         const Type& type) {
    SkASSERT(type.fields().size() == SkToSizeT(args.size()));
    for (int index = 0; index < args.size(); ++index) {
        const std::unique_ptr<Expression>& argument = args[index];
        const Field& field = type.fields()[index];
        if (!argument->type().matches(*field.fType)) {
            return false;
        }
    }
    return true;
}

std::unique_ptr<Expression> ConstructorStruct::Make(const Context& context,
                                                    Position pos,
                                                    const Type& type,
                                                    ExpressionArray args) {
    SkASSERT(type.isAllowedInES2(context));
    SkASSERT(arguments_match_field_types(args, type));
    SkASSERT(!type.isOrContainsAtomic());
    return std::make_unique<ConstructorStruct>(pos, type, std::move(args));
}

}  // namespace SkSL
