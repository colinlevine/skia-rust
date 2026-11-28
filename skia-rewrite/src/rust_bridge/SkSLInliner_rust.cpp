/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 3 Module P3.4 C++/Rust FFI bridge (Part 3 of 4):
// Replaces src/sksl/SkSLInliner.cpp.
// All inliner safety checks, statement-limit enforcement, scratch-variable
// heuristics, per-function cost filtering, return-rewriting classification,
// scoping rules, and statement-remap resolution execute in `#![forbid(unsafe_code)]`
// Rust crate `skia-rs-sksl-parser` (`inliner.rs`).

#include "src/sksl/SkSLInliner.h"

#ifndef SK_ENABLE_OPTIMIZE_SIZE

#include "include/core/SkSpan.h"
#include "include/core/SkTypes.h"
#include "include/private/SkEnumBitMask.h"
#include "include/private/SkOnlyStackAllocatable.h"
#include "include/private/SkTArray.h"
#include "src/partition_alloc/raw_ptr_exclusion.h"
#include "src/sksl/SkSLAnalysis.h"
#include "src/sksl/SkSLDefines.h"
#include "src/sksl/SkSLErrorReporter.h"
#include "src/sksl/SkSLOperator.h"
#include "src/sksl/SkSLPosition.h"
#include "src/sksl/analysis/SkSLProgramUsage.h"
#include "src/sksl/ir/SkSLBinaryExpression.h"
#include "src/sksl/ir/SkSLBreakStatement.h"
#include "src/sksl/ir/SkSLChildCall.h"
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
#include "src/sksl/ir/SkSLContinueStatement.h"
#include "src/sksl/ir/SkSLDiscardStatement.h"
#include "src/sksl/ir/SkSLDoStatement.h"
#include "src/sksl/ir/SkSLEmptyExpression.h"
#include "src/sksl/ir/SkSLExpressionStatement.h"
#include "src/sksl/ir/SkSLFieldAccess.h"
#include "src/sksl/ir/SkSLForStatement.h"
#include "src/sksl/ir/SkSLFunctionCall.h"
#include "src/sksl/ir/SkSLFunctionDeclaration.h"
#include "src/sksl/ir/SkSLFunctionDefinition.h"
#include "src/sksl/ir/SkSLIRNode.h"
#include "src/sksl/ir/SkSLIfStatement.h"
#include "src/sksl/ir/SkSLIndexExpression.h"
#include "src/sksl/ir/SkSLModifierFlags.h"
#include "src/sksl/ir/SkSLNop.h"
#include "src/sksl/ir/SkSLPostfixExpression.h"
#include "src/sksl/ir/SkSLPrefixExpression.h"
#include "src/sksl/ir/SkSLProgramElement.h"
#include "src/sksl/ir/SkSLReturnStatement.h"
#include "src/sksl/ir/SkSLSetting.h"
#include "src/sksl/ir/SkSLStatement.h"
#include "src/sksl/ir/SkSLSwitchCase.h"
#include "src/sksl/ir/SkSLSwitchStatement.h"
#include "src/sksl/ir/SkSLSwizzle.h"
#include "src/sksl/ir/SkSLSymbolTable.h"
#include "src/sksl/ir/SkSLTernaryExpression.h"
#include "src/sksl/ir/SkSLType.h"
#include "src/sksl/ir/SkSLVarDeclarations.h"
#include "src/sksl/ir/SkSLVariable.h"
#include "src/sksl/ir/SkSLVariableReference.h"
#include "src/sksl/transform/SkSLTransform.h"

#include <algorithm>
#include <climits>
#include <cstddef>
#include <cstdint>
#include <memory>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

using namespace skia_private;

namespace {

struct SkiaRsParamInlineInfo {
    int32_t write_count;
    bool is_out;
    bool is_array;
    bool is_struct;
    uint8_t pad;
};

struct SkiaRsArgScratchInfo {
    int32_t param_read_count;
    int32_t param_write_count;
    bool arg_is_trivial;
    bool arg_has_side_effects;
    uint8_t pad[2];
};

struct SkiaRsCandidateCostInfo {
    uint64_t func_decl_id;
    int32_t func_size;
    int32_t func_usage_count;
    bool is_inline_modifier;
    uint8_t pad[7];
};

// Enum & struct layout static_asserts
static_assert(static_cast<int>(SkSL::Analysis::ReturnComplexity::kSingleSafeReturn) == 0);
static_assert(static_cast<int>(SkSL::Analysis::ReturnComplexity::kScopedReturns) == 1);
static_assert(static_cast<int>(SkSL::Analysis::ReturnComplexity::kEarlyReturns) == 2);

static_assert(static_cast<int>(SkSL::StatementKind::kBlock) == 12);
static_assert(static_cast<int>(SkSL::StatementKind::kBreak) == 13);
static_assert(static_cast<int>(SkSL::StatementKind::kContinue) == 14);
static_assert(static_cast<int>(SkSL::StatementKind::kDiscard) == 15);
static_assert(static_cast<int>(SkSL::StatementKind::kDo) == 16);
static_assert(static_cast<int>(SkSL::StatementKind::kExpression) == 17);
static_assert(static_cast<int>(SkSL::StatementKind::kFor) == 18);
static_assert(static_cast<int>(SkSL::StatementKind::kIf) == 19);
static_assert(static_cast<int>(SkSL::StatementKind::kNop) == 20);
static_assert(static_cast<int>(SkSL::StatementKind::kReturn) == 21);
static_assert(static_cast<int>(SkSL::StatementKind::kSwitch) == 22);
static_assert(static_cast<int>(SkSL::StatementKind::kSwitchCase) == 23);
static_assert(static_cast<int>(SkSL::StatementKind::kVarDeclaration) == 24);

static_assert(static_cast<int>(SkSL::ExpressionKind::kBinary) == 25);
static_assert(static_cast<int>(SkSL::ExpressionKind::kChildCall) == 26);
static_assert(static_cast<int>(SkSL::ExpressionKind::kConstructorArray) == 27);
static_assert(static_cast<int>(SkSL::ExpressionKind::kConstructorStruct) == 35);
static_assert(static_cast<int>(SkSL::ExpressionKind::kEmpty) == 36);
static_assert(static_cast<int>(SkSL::ExpressionKind::kFunctionCall) == 39);
static_assert(static_cast<int>(SkSL::ExpressionKind::kIndex) == 40);
static_assert(static_cast<int>(SkSL::ExpressionKind::kLiteral) == 41);
static_assert(static_cast<int>(SkSL::ExpressionKind::kPostfix) == 44);
static_assert(static_cast<int>(SkSL::ExpressionKind::kPrefix) == 45);
static_assert(static_cast<int>(SkSL::ExpressionKind::kSwizzle) == 47);
static_assert(static_cast<int>(SkSL::ExpressionKind::kTernary) == 48);
static_assert(static_cast<int>(SkSL::ExpressionKind::kVariableReference) == 50);

static_assert(static_cast<int>(SkSL::Block::Kind::kUnbracedBlock) == 0);
static_assert(static_cast<int>(SkSL::Block::Kind::kBracedScope) == 1);
static_assert(static_cast<int>(SkSL::Block::Kind::kCompoundStatement) == 2);

static_assert(sizeof(SkiaRsParamInlineInfo) == 8);
static_assert(offsetof(SkiaRsParamInlineInfo, write_count) == 0);
static_assert(offsetof(SkiaRsParamInlineInfo, is_out) == 4);
static_assert(offsetof(SkiaRsParamInlineInfo, is_array) == 5);
static_assert(offsetof(SkiaRsParamInlineInfo, is_struct) == 6);

static_assert(sizeof(SkiaRsArgScratchInfo) == 12);
static_assert(offsetof(SkiaRsArgScratchInfo, param_read_count) == 0);
static_assert(offsetof(SkiaRsArgScratchInfo, param_write_count) == 4);
static_assert(offsetof(SkiaRsArgScratchInfo, arg_is_trivial) == 8);
static_assert(offsetof(SkiaRsArgScratchInfo, arg_has_side_effects) == 9);

static_assert(sizeof(SkiaRsCandidateCostInfo) == 24);
static_assert(offsetof(SkiaRsCandidateCostInfo, func_decl_id) == 0);
static_assert(offsetof(SkiaRsCandidateCostInfo, func_size) == 8);
static_assert(offsetof(SkiaRsCandidateCostInfo, func_usage_count) == 12);
static_assert(offsetof(SkiaRsCandidateCostInfo, is_inline_modifier) == 16);

enum ReturnInlineAction : int32_t {
    kReturnEmitNop = 0,
    kReturnReplaceResultExpr = 1,
    kReturnAssignToResultVar = 2,
};

enum CallReplacementAction : int32_t {
    kCallUseResultExpr = 0,
    kCallMakeEmptyExpression = 1,
    kCallErrorNoReturnValue = 2,
};

enum ExprCandidateVisitMode : int32_t {
    kVisitSkip = 0,
    kVisitBinary = 1,
    kVisitChildCall = 2,
    kVisitAnyConstructor = 3,
    kVisitFunctionCall = 4,
    kVisitIndex = 5,
    kVisitPostfix = 6,
    kVisitPrefix = 7,
    kVisitSwizzle = 8,
    kVisitTernary = 9,
    kVisitInvalid = 10,
};

using BytesCallback = void (*)(void* ctx, const uint8_t* ptr, size_t len);

extern "C" {

bool skia_rs_sksl_parser_inliner_over_statement_limit(bool is_builtin_code,
                                                      int32_t inlined_statement_counter);

bool skia_rs_sksl_parser_inliner_is_safe_to_inline(int32_t inline_threshold,
                                                   bool is_builtin_code,
                                                   int32_t inlined_statement_counter,
                                                   bool has_definition,
                                                   bool is_no_inline,
                                                   int32_t return_complexity,
                                                   const SkiaRsParamInlineInfo* params,
                                                   size_t param_count);

bool skia_rs_sksl_parser_inliner_argument_needs_scratch(const SkiaRsArgScratchInfo* info);

bool skia_rs_sksl_parser_inliner_candidate_can_be_inlined(bool func_inlinable,
                                                          const SkiaRsArgScratchInfo* opaque_args,
                                                          size_t opaque_arg_count);

void skia_rs_sksl_parser_inliner_filter_candidates_by_cost(
        const SkiaRsCandidateCostInfo* candidates,
        size_t count,
        int32_t inline_threshold,
        bool* keep_out);

bool skia_rs_sksl_parser_inliner_needs_result_scratch(int32_t return_complexity,
                                                      bool return_is_void);

int32_t skia_rs_sksl_parser_inliner_classify_return(bool has_return_expr,
                                                    int32_t return_complexity);

int32_t skia_rs_sksl_parser_inliner_classify_call_replacement(bool has_result_expr,
                                                              bool return_is_void);

void skia_rs_sksl_parser_inliner_format_missing_return_error(const uint8_t* name_ptr,
                                                             size_t name_len,
                                                             BytesCallback cb,
                                                             void* ctx);

int32_t skia_rs_sksl_parser_inliner_expected_stmt_count(int32_t arg_count,
                                                        int32_t body_child_count);

bool skia_rs_sksl_parser_inliner_parent_requires_scoped_block(bool inlined_is_block,
                                                              bool has_parent,
                                                              int32_t parent_stmt_kind,
                                                              bool parent_is_scopeless_block);

int32_t skia_rs_sksl_parser_inliner_find_parent_stmt_index(const bool* stack_is_scopeless_block,
                                                           size_t len);

bool skia_rs_sksl_parser_inliner_should_visit_binary_rhs(uint8_t op);

uint64_t skia_rs_sksl_parser_inliner_resolve_stmt_remap(uint64_t start,
                                                        const uint64_t* keys,
                                                        const uint64_t* values,
                                                        size_t len);

int32_t skia_rs_sksl_parser_inliner_classify_expr_visit(int32_t kind);

}  // extern "C"

void assign_string_cb(void* ctx, const uint8_t* ptr, size_t len) {
    if (ctx && ptr && len > 0) {
        auto* out = static_cast<std::string*>(ctx);
        out->assign(reinterpret_cast<const char*>(ptr), len);
    }
}

}  // namespace

namespace SkSL {
namespace {

static bool is_scopeless_block(Statement* stmt) {
    return stmt->is<Block>() && !stmt->as<Block>().isScope();
}

static std::unique_ptr<Statement>* find_parent_statement(
        const std::vector<std::unique_ptr<Statement>*>& stmtStack) {
    SkASSERT(!stmtStack.empty());
    bool stackFlags[64];
    std::vector<bool> heapFlags;
    const bool* flagsPtr = nullptr;
    size_t n = stmtStack.size();
    if (n <= 64) {
        for (size_t i = 0; i < n; ++i) {
            stackFlags[i] = is_scopeless_block(stmtStack[i]->get());
        }
        flagsPtr = stackFlags;
    } else {
        heapFlags.resize(n);
        for (size_t i = 0; i < n; ++i) {
            heapFlags[i] = is_scopeless_block(stmtStack[i]->get());
        }
        // std::vector<bool> is bit-packed, copy to bool array
        std::vector<uint8_t> bytes(n);
        for (size_t i = 0; i < n; ++i) {
            bytes[i] = heapFlags[i] ? 1 : 0;
        }
        int32_t idx = skia_rs_sksl_parser_inliner_find_parent_stmt_index(
                reinterpret_cast<const bool*>(bytes.data()), n);
        return idx >= 0 ? stmtStack[static_cast<size_t>(idx)] : nullptr;
    }
    int32_t idx = skia_rs_sksl_parser_inliner_find_parent_stmt_index(flagsPtr, n);
    return idx >= 0 ? stmtStack[static_cast<size_t>(idx)] : nullptr;
}

static std::unique_ptr<Expression> clone_with_ref_kind(const Expression& expr,
                                                       VariableReference::RefKind refKind,
                                                       Position pos) {
    std::unique_ptr<Expression> clone = expr.clone(pos);
    Analysis::UpdateVariableRefKind(clone.get(), refKind);
    return clone;
}

static SkiaRsArgScratchInfo build_arg_scratch_info(const Expression* arg,
                                                   const Variable* param,
                                                   const ProgramUsage& usage) {
    const ProgramUsage::VariableCounts& paramUsage = usage.get(*param);
    SkiaRsArgScratchInfo info{};
    info.param_read_count = paramUsage.fRead;
    info.param_write_count = paramUsage.fWrite;
    if (!paramUsage.fWrite) {
        if (paramUsage.fRead > 1) {
            info.arg_is_trivial = Analysis::IsTrivialExpression(*arg);
        } else {
            info.arg_has_side_effects = Analysis::HasSideEffects(*arg);
        }
    }
    return info;
}

static bool argument_needs_scratch_variable(const Expression* arg,
                                            const Variable* param,
                                            const ProgramUsage& usage) {
    SkiaRsArgScratchInfo info = build_arg_scratch_info(arg, param, usage);
    return skia_rs_sksl_parser_inliner_argument_needs_scratch(&info);
}

}  // namespace

const Variable* Inliner::RemapVariable(const Variable* variable,
                                       const VariableRewriteMap* varMap) {
    std::unique_ptr<Expression>* remap = varMap->find(variable);
    if (!remap) {
        SkDEBUGFAILF("rewrite map does not contain variable '%.*s'",
                     (int)variable->name().size(), variable->name().data());
        return variable;
    }
    Expression* expr = remap->get();
    SkASSERT(expr);
    if (!expr->is<VariableReference>()) {
        SkDEBUGFAILF("rewrite map contains non-variable replacement for '%.*s'",
                     (int)variable->name().size(), variable->name().data());
        return variable;
    }
    return expr->as<VariableReference>().variable();
}

void Inliner::ensureScopedBlocks(Statement* inlinedBody, Statement* parentStmt) {
    bool inlinedIsBlock = inlinedBody && inlinedBody->is<Block>();
    bool hasParent = parentStmt != nullptr;
    int32_t parentKind = hasParent ? static_cast<int32_t>(parentStmt->kind()) : -1;
    bool parentScopeless = hasParent && is_scopeless_block(parentStmt);

    if (!skia_rs_sksl_parser_inliner_parent_requires_scoped_block(
                inlinedIsBlock, hasParent, parentKind, parentScopeless)) {
        return;
    }

    Block& block = inlinedBody->as<Block>();
    for (Block* nestedBlock = &block;;) {
        if (nestedBlock->isScope()) {
            return;
        }
        if (nestedBlock->children().size() == 1 && nestedBlock->children()[0]->is<Block>()) {
            nestedBlock = &nestedBlock->children()[0]->as<Block>();
            continue;
        }
        block.setBlockKind(Block::Kind::kBracedScope);
        return;
    }
}

std::unique_ptr<Expression> Inliner::inlineExpression(Position pos,
                                                      VariableRewriteMap* varMap,
                                                      SymbolTable* symbolTableForExpression,
                                                      const Expression& expression) {
    auto expr = [&](const std::unique_ptr<Expression>& e) -> std::unique_ptr<Expression> {
        if (e) {
            return this->inlineExpression(pos, varMap, symbolTableForExpression, *e);
        }
        return nullptr;
    };
    auto argList = [&](const ExpressionArray& originalArgs) -> ExpressionArray {
        ExpressionArray args;
        args.reserve_exact(originalArgs.size());
        for (const std::unique_ptr<Expression>& arg : originalArgs) {
            args.push_back(expr(arg));
        }
        return args;
    };
    auto childRemap = [&](const Variable& var) -> const Variable& {
        if (std::unique_ptr<Expression>* remap = varMap->find(&var)) {
            if ((*remap)->is<VariableReference>()) {
                const VariableReference& remappedRef = (*remap)->as<VariableReference>();
                return *remappedRef.variable();
            } else {
                SkDEBUGFAILF("Child effect '%.*s' remaps to unexpected expression '%s'",
                             (int)var.name().size(), var.name().data(),
                             (*remap)->description().c_str());
            }
        }
        return var;
    };

    switch (expression.kind()) {
        case Expression::Kind::kBinary: {
            const BinaryExpression& binaryExpr = expression.as<BinaryExpression>();
            return BinaryExpression::Make(*fContext,
                                          pos,
                                          expr(binaryExpr.left()),
                                          binaryExpr.getOperator(),
                                          expr(binaryExpr.right()));
        }
        case Expression::Kind::kEmpty:
            return expression.clone(pos);
        case Expression::Kind::kLiteral:
            return expression.clone(pos);
        case Expression::Kind::kChildCall: {
            const ChildCall& childCall = expression.as<ChildCall>();
            return ChildCall::Make(*fContext,
                                   pos,
                                   childCall.type().clone(*fContext, symbolTableForExpression),
                                   childRemap(childCall.child()),
                                   argList(childCall.arguments()));
        }
        case Expression::Kind::kConstructorArray: {
            const ConstructorArray& ctor = expression.as<ConstructorArray>();
            return ConstructorArray::Make(*fContext,
                                          pos,
                                          *ctor.type().clone(*fContext, symbolTableForExpression),
                                          argList(ctor.arguments()));
        }
        case Expression::Kind::kConstructorArrayCast: {
            const ConstructorArrayCast& ctor = expression.as<ConstructorArrayCast>();
            return ConstructorArrayCast::Make(
                    *fContext,
                    pos,
                    *ctor.type().clone(*fContext, symbolTableForExpression),
                    expr(ctor.argument()));
        }
        case Expression::Kind::kConstructorCompound: {
            const ConstructorCompound& ctor = expression.as<ConstructorCompound>();
            return ConstructorCompound::Make(
                    *fContext,
                    pos,
                    *ctor.type().clone(*fContext, symbolTableForExpression),
                    argList(ctor.arguments()));
        }
        case Expression::Kind::kConstructorCompoundCast: {
            const ConstructorCompoundCast& ctor = expression.as<ConstructorCompoundCast>();
            return ConstructorCompoundCast::Make(
                    *fContext,
                    pos,
                    *ctor.type().clone(*fContext, symbolTableForExpression),
                    expr(ctor.argument()));
        }
        case Expression::Kind::kConstructorDiagonalMatrix: {
            const ConstructorDiagonalMatrix& ctor = expression.as<ConstructorDiagonalMatrix>();
            return ConstructorDiagonalMatrix::Make(
                    *fContext,
                    pos,
                    *ctor.type().clone(*fContext, symbolTableForExpression),
                    expr(ctor.argument()));
        }
        case Expression::Kind::kConstructorMatrixResize: {
            const ConstructorMatrixResize& ctor = expression.as<ConstructorMatrixResize>();
            return ConstructorMatrixResize::Make(
                    *fContext,
                    pos,
                    *ctor.type().clone(*fContext, symbolTableForExpression),
                    expr(ctor.argument()));
        }
        case Expression::Kind::kConstructorScalarCast: {
            const ConstructorScalarCast& ctor = expression.as<ConstructorScalarCast>();
            return ConstructorScalarCast::Make(
                    *fContext,
                    pos,
                    *ctor.type().clone(*fContext, symbolTableForExpression),
                    expr(ctor.argument()));
        }
        case Expression::Kind::kConstructorSplat: {
            const ConstructorSplat& ctor = expression.as<ConstructorSplat>();
            return ConstructorSplat::Make(*fContext,
                                          pos,
                                          *ctor.type().clone(*fContext, symbolTableForExpression),
                                          expr(ctor.argument()));
        }
        case Expression::Kind::kConstructorStruct: {
            const ConstructorStruct& ctor = expression.as<ConstructorStruct>();
            return ConstructorStruct::Make(*fContext,
                                           pos,
                                           *ctor.type().clone(*fContext, symbolTableForExpression),
                                           argList(ctor.arguments()));
        }
        case Expression::Kind::kFieldAccess: {
            const FieldAccess& f = expression.as<FieldAccess>();
            return FieldAccess::Make(*fContext, pos, expr(f.base()), f.fieldIndex(), f.ownerKind());
        }
        case Expression::Kind::kFunctionCall: {
            const FunctionCall& funcCall = expression.as<FunctionCall>();
            return FunctionCall::Make(*fContext,
                                      pos,
                                      funcCall.type().clone(*fContext, symbolTableForExpression),
                                      funcCall.function(),
                                      argList(funcCall.arguments()));
        }
        case Expression::Kind::kFunctionReference:
            return expression.clone(pos);
        case Expression::Kind::kIndex: {
            const IndexExpression& idx = expression.as<IndexExpression>();
            return IndexExpression::Make(*fContext, pos, expr(idx.base()), expr(idx.index()));
        }
        case Expression::Kind::kMethodReference:
            return expression.clone(pos);
        case Expression::Kind::kPrefix: {
            const PrefixExpression& p = expression.as<PrefixExpression>();
            return PrefixExpression::Make(*fContext, pos, p.getOperator(), expr(p.operand()));
        }
        case Expression::Kind::kPostfix: {
            const PostfixExpression& p = expression.as<PostfixExpression>();
            return PostfixExpression::Make(*fContext, pos, expr(p.operand()), p.getOperator());
        }
        case Expression::Kind::kSetting: {
            const Setting& s = expression.as<Setting>();
            return Setting::Make(*fContext, pos, s.capsPtr());
        }
        case Expression::Kind::kSwizzle: {
            const Swizzle& s = expression.as<Swizzle>();
            return Swizzle::Make(*fContext, pos, expr(s.base()), s.components());
        }
        case Expression::Kind::kTernary: {
            const TernaryExpression& t = expression.as<TernaryExpression>();
            return TernaryExpression::Make(*fContext, pos, expr(t.test()),
                                           expr(t.ifTrue()), expr(t.ifFalse()));
        }
        case Expression::Kind::kTypeReference:
            return expression.clone(pos);
        case Expression::Kind::kVariableReference: {
            const VariableReference& v = expression.as<VariableReference>();
            std::unique_ptr<Expression>* remap = varMap->find(v.variable());
            if (remap) {
                return clone_with_ref_kind(**remap, v.refKind(), pos);
            }
            return expression.clone(pos);
        }
        default:
            SkDEBUGFAILF("unsupported expression: %s", expression.description().c_str());
            return nullptr;
    }
}

std::unique_ptr<Statement> Inliner::inlineStatement(Position pos,
                                                    VariableRewriteMap* varMap,
                                                    SymbolTable* symbolTableForStatement,
                                                    SymbolTable* topLevelSymbolTable,
                                                    std::unique_ptr<Expression>* resultExpr,
                                                    Analysis::ReturnComplexity returnComplexity,
                                                    const Statement& statement,
                                                    const ProgramUsage& usage,
                                                    bool isBuiltinCode) {
    auto stmt = [&](const std::unique_ptr<Statement>& s) -> std::unique_ptr<Statement> {
        if (s) {
            return this->inlineStatement(pos, varMap, symbolTableForStatement, topLevelSymbolTable,
                                         resultExpr, returnComplexity, *s, usage, isBuiltinCode);
        }
        return nullptr;
    };
    auto expr = [&](const std::unique_ptr<Expression>& e) -> std::unique_ptr<Expression> {
        if (e) {
            return this->inlineExpression(pos, varMap, symbolTableForStatement, *e);
        }
        return nullptr;
    };
    auto variableModifiers = [&](const Variable& variable,
                                 const Expression* initialValue) -> ModifierFlags {
        return Transform::AddConstToVarModifiers(variable, initialValue, &usage);
    };
    auto makeWithChildSymbolTable = [&](bool needsChildSymbolTable,
                                        auto callback) -> std::unique_ptr<Statement> {
        if (!needsChildSymbolTable) {
            return callback(/*symbolTable=*/nullptr);
        }
        SymbolTable* origSymbolTable = symbolTableForStatement;
        auto childSymbols = std::make_unique<SymbolTable>(origSymbolTable, isBuiltinCode);
        symbolTableForStatement = childSymbols.get();

        std::unique_ptr<Statement> result = callback(std::move(childSymbols));

        symbolTableForStatement = origSymbolTable;
        return result;
    };

    ++fInlinedStatementCounter;

    switch (statement.kind()) {
        case Statement::Kind::kBlock: {
            const Block& block = statement.as<Block>();
            return makeWithChildSymbolTable(
                    block.isScope() && block.symbolTable() != nullptr,
                    [&](std::unique_ptr<SymbolTable> symbolTable) {
                        StatementArray statements;
                        statements.reserve_exact(block.children().size());
                        for (const std::unique_ptr<Statement>& child : block.children()) {
                            statements.push_back(stmt(child));
                        }
                        return Block::Make(pos,
                                           std::move(statements),
                                           block.blockKind(),
                                           std::move(symbolTable));
                    });
        }
        case Statement::Kind::kBreak:
            return BreakStatement::Make(pos);
        case Statement::Kind::kContinue:
            return ContinueStatement::Make(pos);
        case Statement::Kind::kDiscard:
            return DiscardStatement::Make(*fContext, pos);
        case Statement::Kind::kDo: {
            const DoStatement& d = statement.as<DoStatement>();
            return DoStatement::Make(*fContext, pos, stmt(d.statement()), expr(d.test()));
        }
        case Statement::Kind::kExpression: {
            const ExpressionStatement& e = statement.as<ExpressionStatement>();
            return ExpressionStatement::Make(*fContext, expr(e.expression()));
        }
        case Statement::Kind::kFor: {
            const ForStatement& f = statement.as<ForStatement>();
            return makeWithChildSymbolTable(
                    f.symbols() != nullptr,
                    [&](std::unique_ptr<SymbolTable> symbolTable) {
                        std::unique_ptr<Statement> initializerStmt = stmt(f.initializer());
                        std::unique_ptr<Expression> testExpr = expr(f.test());
                        std::unique_ptr<Expression> nextExpr = expr(f.next());
                        std::unique_ptr<Statement> bodyStmt = stmt(f.statement());

                        std::unique_ptr<LoopUnrollInfo> unrollInfo;
                        if (f.unrollInfo()) {
                            unrollInfo = std::make_unique<LoopUnrollInfo>(*f.unrollInfo());
                            unrollInfo->fIndex = RemapVariable(unrollInfo->fIndex, varMap);
                        }

                        return ForStatement::Make(*fContext, pos, ForLoopPositions{},
                                                  std::move(initializerStmt),
                                                  std::move(testExpr),
                                                  std::move(nextExpr),
                                                  std::move(bodyStmt),
                                                  std::move(unrollInfo),
                                                  std::move(symbolTable));
                    });
        }
        case Statement::Kind::kIf: {
            const IfStatement& i = statement.as<IfStatement>();
            return IfStatement::Make(*fContext, pos, expr(i.test()),
                                     stmt(i.ifTrue()), stmt(i.ifFalse()));
        }
        case Statement::Kind::kNop:
            return Nop::Make();
        case Statement::Kind::kReturn: {
            const ReturnStatement& r = statement.as<ReturnStatement>();
            int32_t action = skia_rs_sksl_parser_inliner_classify_return(
                    r.expression() != nullptr, static_cast<int32_t>(returnComplexity));
            switch (action) {
                case kReturnEmitNop:
                    return Nop::Make();
                case kReturnReplaceResultExpr:
                    SkASSERT(resultExpr);
                    *resultExpr = this->inlineExpression(pos, varMap, topLevelSymbolTable,
                                                         *r.expression());
                    return Nop::Make();
                case kReturnAssignToResultVar:
                    SkASSERT(resultExpr && *resultExpr);
                    return ExpressionStatement::Make(
                            *fContext,
                            BinaryExpression::Make(
                                    *fContext,
                                    pos,
                                    clone_with_ref_kind(**resultExpr, VariableRefKind::kWrite, pos),
                                    Operator::Kind::EQ,
                                    expr(r.expression())));
                default:
                    SkUNREACHABLE;
            }
        }
        case Statement::Kind::kSwitch: {
            const SwitchStatement& ss = statement.as<SwitchStatement>();
            return SwitchStatement::Make(*fContext, pos, expr(ss.value()), stmt(ss.caseBlock()));
        }
        case Statement::Kind::kSwitchCase: {
            const SwitchCase& sc = statement.as<SwitchCase>();
            return sc.isDefault() ? SwitchCase::MakeDefault(pos, stmt(sc.statement()))
                                  : SwitchCase::Make(pos, sc.value(), stmt(sc.statement()));
        }
        case Statement::Kind::kVarDeclaration: {
            const VarDeclaration& decl = statement.as<VarDeclaration>();
            std::unique_ptr<Expression> initialValue = expr(decl.value());
            const Variable* variable = decl.var();

            const std::string* name = symbolTableForStatement->takeOwnershipOfString(
                    fMangler.uniqueName(variable->name(), symbolTableForStatement));
            auto clonedVar =
                    Variable::Make(pos,
                                   variable->modifiersPosition(),
                                   variable->layout(),
                                   variableModifiers(*variable, initialValue.get()),
                                   variable->type().clone(*fContext, symbolTableForStatement),
                                   name->c_str(),
                                   /*mangledName=*/"",
                                   isBuiltinCode,
                                   variable->storage());
            varMap->set(variable, VariableReference::Make(pos, clonedVar.get()));
            std::unique_ptr<Statement> result =
                    VarDeclaration::Make(*fContext,
                                         clonedVar.get(),
                                         decl.baseType().clone(*fContext, symbolTableForStatement),
                                         decl.arraySize(),
                                         std::move(initialValue));
            symbolTableForStatement->add(*fContext, std::move(clonedVar));
            return result;
        }
        default:
            SkASSERT(false);
            return nullptr;
    }
}

Inliner::InlinedCall Inliner::inlineCall(const FunctionCall& call,
                                         SymbolTable* symbolTable,
                                         const ProgramUsage& usage,
                                         const FunctionDeclaration* caller) {
    using ScratchVariable = Variable::ScratchVariable;

    SkASSERT(fContext);
    SkASSERT(this->isSafeToInline(call.function().definition(), usage));

    const ExpressionArray& arguments = call.arguments();
    const Position pos = call.fPosition;
    const FunctionDefinition& function = *call.function().definition();
    const Block& body = function.body()->as<Block>();
    const Analysis::ReturnComplexity returnComplexity = Analysis::GetReturnComplexity(function);

    StatementArray inlineStatements;
    int expectedStmtCount = skia_rs_sksl_parser_inliner_expected_stmt_count(
            arguments.size(), body.children().size());
    inlineStatements.reserve_exact(expectedStmtCount);

    std::unique_ptr<Expression> resultExpr;
    if (skia_rs_sksl_parser_inliner_needs_result_scratch(
                static_cast<int32_t>(returnComplexity),
                function.declaration().returnType().isVoid())) {
        ScratchVariable var = Variable::MakeScratchVariable(*fContext,
                                                            fMangler,
                                                            function.declaration().name(),
                                                            &function.declaration().returnType(),
                                                            symbolTable,
                                                            /*initialValue=*/nullptr);
        inlineStatements.push_back(std::move(var.fVarDecl));
        resultExpr = VariableReference::Make(Position(), var.fVarSymbol);
    }

    VariableRewriteMap varMap;
    for (int i = 0; i < arguments.size(); ++i) {
        const Expression* arg = arguments[i].get();
        const Variable* param = function.declaration().parameters()[i];
        if (!argument_needs_scratch_variable(arg, param, usage)) {
            varMap.set(param, arg->clone());
            continue;
        }
        ScratchVariable var = Variable::MakeScratchVariable(*fContext,
                                                            fMangler,
                                                            param->name(),
                                                            &arg->type(),
                                                            symbolTable,
                                                            arg->clone());
        inlineStatements.push_back(std::move(var.fVarDecl));
        varMap.set(param, VariableReference::Make(Position(), var.fVarSymbol));
    }

    for (const std::unique_ptr<Statement>& stmt : body.children()) {
        inlineStatements.push_back(this->inlineStatement(pos, &varMap, symbolTable, symbolTable,
                                                         &resultExpr, returnComplexity, *stmt,
                                                         usage, caller->isBuiltin()));
    }

    SkASSERT(inlineStatements.size() <= expectedStmtCount);

    InlinedCall inlinedCall;
    inlinedCall.fInlinedBody = Block::MakeBlock(pos, std::move(inlineStatements),
                                                Block::Kind::kUnbracedBlock);
    int32_t action = skia_rs_sksl_parser_inliner_classify_call_replacement(
            resultExpr != nullptr, function.declaration().returnType().isVoid());
    switch (action) {
        case kCallUseResultExpr:
            inlinedCall.fReplacementExpr = std::move(resultExpr);
            break;
        case kCallMakeEmptyExpression:
            inlinedCall.fReplacementExpr = EmptyExpression::Make(pos, *fContext);
            break;
        case kCallErrorNoReturnValue: {
            SkDEBUGFAIL("inliner found non-void function that fails to return a value on any path");
            std::string_view fnName = function.declaration().name();
            std::string errMsg;
            skia_rs_sksl_parser_inliner_format_missing_return_error(
                    reinterpret_cast<const uint8_t*>(fnName.data()),
                    fnName.size(),
                    assign_string_cb,
                    &errMsg);
            fContext->fErrors->error(function.fPosition, errMsg);
            inlinedCall = {};
            break;
        }
        default:
            SkUNREACHABLE;
    }

    return inlinedCall;
}

bool Inliner::overInlineStatementLimit() const {
    return skia_rs_sksl_parser_inliner_over_statement_limit(
            fContext->fConfig->isBuiltinCode(), fInlinedStatementCounter);
}

bool Inliner::isSafeToInline(const FunctionDefinition* functionDef, const ProgramUsage& usage) {
    bool hasDef = functionDef != nullptr;
    bool isNoInline = hasDef && functionDef->declaration().modifierFlags().isNoInline();

    std::vector<SkiaRsParamInlineInfo> params;
    int32_t returnComplexity = static_cast<int32_t>(Analysis::ReturnComplexity::kSingleSafeReturn);

    if (hasDef && !isNoInline && this->settings().fInlineThreshold > 0 &&
        !this->overInlineStatementLimit()) {
        const auto& fnParams = functionDef->declaration().parameters();
        params.reserve(fnParams.size());
        for (const Variable* param : fnParams) {
            bool isOut = static_cast<bool>(param->modifierFlags() & ModifierFlag::kOut);
            bool isArr = param->type().isArray();
            bool isStr = param->type().isStruct();
            int32_t writes = (isOut || isArr || isStr) ? usage.get(*param).fWrite : 0;
            params.push_back(SkiaRsParamInlineInfo{writes, isOut, isArr, isStr, 0});
        }
        returnComplexity = static_cast<int32_t>(Analysis::GetReturnComplexity(*functionDef));
    }

    return skia_rs_sksl_parser_inliner_is_safe_to_inline(
            this->settings().fInlineThreshold,
            fContext->fConfig->isBuiltinCode(),
            fInlinedStatementCounter,
            hasDef,
            isNoInline,
            returnComplexity,
            params.data(),
            params.size());
}

struct InlineCandidate {
    RAW_PTR_EXCLUSION SymbolTable* fSymbols;
    RAW_PTR_EXCLUSION std::unique_ptr<Statement>* fParentStmt;
    RAW_PTR_EXCLUSION std::unique_ptr<Statement>* fEnclosingStmt;
    RAW_PTR_EXCLUSION std::unique_ptr<Expression>* fCandidateExpr;
    RAW_PTR_EXCLUSION FunctionDefinition* fEnclosingFunction;
};

struct InlineCandidateList {
    std::vector<InlineCandidate> fCandidates;
};

class InlineCandidateAnalyzer {
public:
    SK_ONLY_STACK_ALLOCATABLE;

    InlineCandidateList* fCandidateList;
    std::vector<SymbolTable*> fSymbolTableStack;
    std::vector<std::unique_ptr<Statement>*> fEnclosingStmtStack;
    FunctionDefinition* fEnclosingFunction = nullptr;

    void visit(const std::vector<std::unique_ptr<ProgramElement>>& elements,
               SymbolTable* symbols,
               InlineCandidateList* candidateList) {
        fCandidateList = candidateList;
        fSymbolTableStack.push_back(symbols);

        for (const std::unique_ptr<ProgramElement>& pe : elements) {
            this->visitProgramElement(pe.get());
        }

        fSymbolTableStack.pop_back();
        fCandidateList = nullptr;
    }

    void visitProgramElement(ProgramElement* pe) {
        switch (pe->kind()) {
            case ProgramElement::Kind::kFunction: {
                FunctionDefinition& funcDef = pe->as<FunctionDefinition>();
                bool foundShadowingParameterName = false;
                for (const Variable* param : funcDef.declaration().parameters()) {
                    if (fSymbolTableStack.front()->find(param->name())) {
                        foundShadowingParameterName = true;
                        break;
                    }
                }
                if (!foundShadowingParameterName) {
                    fEnclosingFunction = &funcDef;
                    this->visitStatement(&funcDef.body());
                }
                break;
            }
            default:
                break;
        }
    }

    void visitStatement(std::unique_ptr<Statement>* stmt,
                        bool isViableAsEnclosingStatement = true) {
        if (!*stmt) {
            return;
        }

        Analysis::SymbolTableStackBuilder scopedStackBuilder(stmt->get(), &fSymbolTableStack);
        if (scopedStackBuilder.foundSymbolTable() &&
            fSymbolTableStack.back()->wouldShadowSymbolsFrom(fSymbolTableStack.front())) {
            return;
        }

        size_t oldEnclosingStmtStackSize = fEnclosingStmtStack.size();
        if (isViableAsEnclosingStatement) {
            fEnclosingStmtStack.push_back(stmt);
        }

        switch ((*stmt)->kind()) {
            case Statement::Kind::kBreak:
            case Statement::Kind::kContinue:
            case Statement::Kind::kDiscard:
            case Statement::Kind::kNop:
                break;
            case Statement::Kind::kBlock: {
                Block& block = (*stmt)->as<Block>();
                for (std::unique_ptr<Statement>& blockStmt : block.children()) {
                    this->visitStatement(&blockStmt, isViableAsEnclosingStatement);
                }
                break;
            }
            case Statement::Kind::kDo: {
                DoStatement& doStmt = (*stmt)->as<DoStatement>();
                this->visitStatement(&doStmt.statement());
                break;
            }
            case Statement::Kind::kExpression: {
                ExpressionStatement& expr = (*stmt)->as<ExpressionStatement>();
                this->visitExpression(&expr.expression());
                break;
            }
            case Statement::Kind::kFor: {
                ForStatement& forStmt = (*stmt)->as<ForStatement>();
                if (scopedStackBuilder.foundSymbolTable()) {
                    fSymbolTableStack.pop_back();
                }
                this->visitStatement(&forStmt.initializer(),
                                     /*isViableAsEnclosingStatement=*/false);
                if (scopedStackBuilder.foundSymbolTable()) {
                    fSymbolTableStack.push_back(forStmt.symbols());
                }
                this->visitStatement(&forStmt.statement());
                break;
            }
            case Statement::Kind::kIf: {
                IfStatement& ifStmt = (*stmt)->as<IfStatement>();
                this->visitExpression(&ifStmt.test());
                this->visitStatement(&ifStmt.ifTrue());
                this->visitStatement(&ifStmt.ifFalse());
                break;
            }
            case Statement::Kind::kReturn: {
                ReturnStatement& returnStmt = (*stmt)->as<ReturnStatement>();
                this->visitExpression(&returnStmt.expression());
                break;
            }
            case Statement::Kind::kSwitch: {
                SwitchStatement& switchStmt = (*stmt)->as<SwitchStatement>();
                this->visitExpression(&switchStmt.value());
                for (const std::unique_ptr<Statement>& switchCase : switchStmt.cases()) {
                    this->visitStatement(&switchCase->as<SwitchCase>().statement());
                }
                break;
            }
            case Statement::Kind::kVarDeclaration: {
                VarDeclaration& varDeclStmt = (*stmt)->as<VarDeclaration>();
                this->visitExpression(&varDeclStmt.value());
                break;
            }
            default:
                SkUNREACHABLE;
        }

        fEnclosingStmtStack.resize(oldEnclosingStmtStackSize);
    }

    void visitExpression(std::unique_ptr<Expression>* expr) {
        if (!*expr) {
            return;
        }

        switch (skia_rs_sksl_parser_inliner_classify_expr_visit(
                static_cast<int32_t>((*expr)->kind()))) {
            case kVisitSkip:
                break;
            case kVisitBinary: {
                BinaryExpression& binaryExpr = (*expr)->as<BinaryExpression>();
                this->visitExpression(&binaryExpr.left());
                if (skia_rs_sksl_parser_inliner_should_visit_binary_rhs(
                            static_cast<uint8_t>(binaryExpr.getOperator().kind()))) {
                    this->visitExpression(&binaryExpr.right());
                }
                break;
            }
            case kVisitChildCall: {
                ChildCall& childCallExpr = (*expr)->as<ChildCall>();
                for (std::unique_ptr<Expression>& arg : childCallExpr.arguments()) {
                    this->visitExpression(&arg);
                }
                break;
            }
            case kVisitAnyConstructor: {
                AnyConstructor& constructorExpr = (*expr)->asAnyConstructor();
                for (std::unique_ptr<Expression>& arg : constructorExpr.argumentSpan()) {
                    this->visitExpression(&arg);
                }
                break;
            }
            case kVisitFunctionCall: {
                FunctionCall& funcCallExpr = (*expr)->as<FunctionCall>();
                for (std::unique_ptr<Expression>& arg : funcCallExpr.arguments()) {
                    this->visitExpression(&arg);
                }
                this->addInlineCandidate(expr);
                break;
            }
            case kVisitIndex: {
                IndexExpression& indexExpr = (*expr)->as<IndexExpression>();
                this->visitExpression(&indexExpr.base());
                this->visitExpression(&indexExpr.index());
                break;
            }
            case kVisitPostfix: {
                PostfixExpression& postfixExpr = (*expr)->as<PostfixExpression>();
                this->visitExpression(&postfixExpr.operand());
                break;
            }
            case kVisitPrefix: {
                PrefixExpression& prefixExpr = (*expr)->as<PrefixExpression>();
                this->visitExpression(&prefixExpr.operand());
                break;
            }
            case kVisitSwizzle: {
                Swizzle& swizzleExpr = (*expr)->as<Swizzle>();
                this->visitExpression(&swizzleExpr.base());
                break;
            }
            case kVisitTernary: {
                TernaryExpression& ternaryExpr = (*expr)->as<TernaryExpression>();
                this->visitExpression(&ternaryExpr.test());
                break;
            }
            default:
                SkUNREACHABLE;
        }
    }

    void addInlineCandidate(std::unique_ptr<Expression>* candidate) {
        fCandidateList->fCandidates.push_back(
                InlineCandidate{fSymbolTableStack.back(),
                                find_parent_statement(fEnclosingStmtStack),
                                fEnclosingStmtStack.back(),
                                candidate,
                                fEnclosingFunction});
    }
};

static const FunctionDeclaration& candidate_func(const InlineCandidate& candidate) {
    return (*candidate.fCandidateExpr)->as<FunctionCall>().function();
}

bool Inliner::functionCanBeInlined(const FunctionDeclaration& funcDecl,
                                   const ProgramUsage& usage,
                                   InlinabilityCache* cache) {
    if (const bool* cachedInlinability = cache->find(&funcDecl)) {
        return *cachedInlinability;
    }
    bool inlinability = this->isSafeToInline(funcDecl.definition(), usage);
    cache->set(&funcDecl, inlinability);
    return inlinability;
}

bool Inliner::candidateCanBeInlined(const InlineCandidate& candidate,
                                    const ProgramUsage& usage,
                                    InlinabilityCache* cache) {
    const FunctionDeclaration& funcDecl = candidate_func(candidate);
    bool funcInlinable = this->functionCanBeInlined(funcDecl, usage, cache);
    if (!funcInlinable) {
        return false;
    }

    const FunctionCall& call = candidate.fCandidateExpr->get()->as<FunctionCall>();
    const ExpressionArray& arguments = call.arguments();
    std::vector<SkiaRsArgScratchInfo> opaqueArgs;
    for (int i = 0; i < arguments.size(); ++i) {
        const Expression* arg = arguments[i].get();
        if (arg->type().isOpaque()) {
            const Variable* param = funcDecl.parameters()[i];
            opaqueArgs.push_back(build_arg_scratch_info(arg, param, usage));
        }
    }

    return skia_rs_sksl_parser_inliner_candidate_can_be_inlined(
            funcInlinable, opaqueArgs.data(), opaqueArgs.size());
}

int Inliner::getFunctionSize(const FunctionDeclaration& funcDecl, FunctionSizeCache* cache) {
    if (const int* cachedSize = cache->find(&funcDecl)) {
        return *cachedSize;
    }
    int size = Analysis::NodeCountUpToLimit(*funcDecl.definition(),
                                            this->settings().fInlineThreshold);
    cache->set(&funcDecl, size);
    return size;
}

void Inliner::buildCandidateList(const std::vector<std::unique_ptr<ProgramElement>>& elements,
                                 SymbolTable* symbols,
                                 ProgramUsage* usage,
                                 InlineCandidateList* candidateList) {
    InlineCandidateAnalyzer analyzer;
    analyzer.visit(elements, symbols, candidateList);

    std::vector<InlineCandidate>& candidates = candidateList->fCandidates;
    if (candidates.empty()) {
        return;
    }

    InlinabilityCache cache;
    candidates.erase(std::remove_if(candidates.begin(),
                                    candidates.end(),
                                    [&](const InlineCandidate& candidate) {
                                        return !this->candidateCanBeInlined(
                                                candidate, *usage, &cache);
                                    }),
                     candidates.end());

    if (this->settings().fInlineThreshold == INT_MAX || candidates.empty()) {
        return;
    }

    FunctionSizeCache functionSizeCache;
    std::vector<SkiaRsCandidateCostInfo> costInfos;
    costInfos.reserve(candidates.size());
    for (const InlineCandidate& candidate : candidates) {
        const FunctionDeclaration& fnDecl = candidate_func(candidate);
        SkiaRsCandidateCostInfo info{};
        info.func_decl_id = reinterpret_cast<uintptr_t>(&fnDecl);
        info.func_size = this->getFunctionSize(fnDecl, &functionSizeCache);
        info.func_usage_count = usage->get(fnDecl);
        info.is_inline_modifier = fnDecl.modifierFlags().isInline();
        costInfos.push_back(info);
    }

    std::vector<uint8_t> keepFlags(candidates.size(), 0);
    skia_rs_sksl_parser_inliner_filter_candidates_by_cost(
            costInfos.data(),
            costInfos.size(),
            this->settings().fInlineThreshold,
            reinterpret_cast<bool*>(keepFlags.data()));

    size_t writeIdx = 0;
    for (size_t i = 0; i < candidates.size(); ++i) {
        if (keepFlags[i]) {
            if (writeIdx != i) {
                candidates[writeIdx] = candidates[i];
            }
            ++writeIdx;
        }
    }
    candidates.resize(writeIdx);
}

bool Inliner::analyze(const std::vector<std::unique_ptr<ProgramElement>>& elements,
                      SymbolTable* symbols,
                      ProgramUsage* usage) {
    if (this->settings().fInlineThreshold <= 0) {
        return false;
    }
    if (this->overInlineStatementLimit()) {
        return false;
    }

    InlineCandidateList candidateList;
    this->buildCandidateList(elements, symbols, usage, &candidateList);

    std::vector<uint64_t> remapKeys;
    std::vector<uint64_t> remapValues;

    bool madeChanges = false;
    for (const InlineCandidate& candidate : candidateList.fCandidates) {
        const FunctionCall& funcCall = (*candidate.fCandidateExpr)->as<FunctionCall>();

        InlinedCall inlinedCall = this->inlineCall(funcCall, candidate.fSymbols, *usage,
                                                   &candidate.fEnclosingFunction->declaration());

        if (!inlinedCall.fInlinedBody && !inlinedCall.fReplacementExpr) {
            break;
        }

        this->ensureScopedBlocks(inlinedCall.fInlinedBody.get(), candidate.fParentStmt->get());
        usage->add(inlinedCall.fInlinedBody.get());

        uint64_t resolved = skia_rs_sksl_parser_inliner_resolve_stmt_remap(
                reinterpret_cast<uintptr_t>(candidate.fEnclosingStmt),
                remapKeys.data(),
                remapValues.data(),
                remapKeys.size());
        auto* enclosingStmt =
                reinterpret_cast<std::unique_ptr<Statement>*>(static_cast<uintptr_t>(resolved));

        inlinedCall.fInlinedBody->children().push_back(std::move(*enclosingStmt));
        *enclosingStmt = std::move(inlinedCall.fInlinedBody);

        usage->remove(candidate.fCandidateExpr->get());
        usage->add(inlinedCall.fReplacementExpr.get());
        *candidate.fCandidateExpr = std::move(inlinedCall.fReplacementExpr);
        madeChanges = true;

        uint64_t key = reinterpret_cast<uintptr_t>(enclosingStmt);
        uint64_t val = reinterpret_cast<uintptr_t>(&(*enclosingStmt)->as<Block>().children().back());
        bool updated = false;
        for (size_t i = 0; i < remapKeys.size(); ++i) {
            if (remapKeys[i] == key) {
                remapValues[i] = val;
                updated = true;
                break;
            }
        }
        if (!updated) {
            remapKeys.push_back(key);
            remapValues.push_back(val);
        }

        if (this->overInlineStatementLimit()) {
            break;
        }
    }

    return madeChanges;
}

}  // namespace SkSL

#endif  // SK_ENABLE_OPTIMIZE_SIZE
