/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Rust bridge replacing 8 SkSL IR statement files (Phase 3 Module P3.2):
//   SkSLBlock.cpp, SkSLDoStatement.cpp, SkSLForStatement.cpp, SkSLIfStatement.cpp,
//   SkSLSwitchCase.cpp, SkSLSwitchStatement.cpp, SkSLDiscardStatement.cpp,
//   SkSLExpressionStatement.cpp

#include "include/core/SkTypes.h"
#include "include/private/SkAssert.h"
#include "include/private/SkTArray.h"
#include "include/private/SkTo.h"
#include "src/sksl/SkSLAnalysis.h"
#include "src/sksl/SkSLBuiltinTypes.h"
#include "src/sksl/SkSLConstantFolder.h"
#include "src/sksl/SkSLContext.h"
#include "src/sksl/SkSLDefines.h"
#include "src/sksl/SkSLErrorReporter.h"
#include "src/sksl/SkSLOperator.h"
#include "src/sksl/SkSLPosition.h"
#include "src/sksl/SkSLProgramKind.h"
#include "src/sksl/SkSLProgramSettings.h"
#include "src/sksl/analysis/SkSLProgramVisitor.h"
#include "src/sksl/ir/SkSLBinaryExpression.h"
#include "src/sksl/ir/SkSLBlock.h"
#include "src/sksl/ir/SkSLBreakStatement.h"
#include "src/sksl/ir/SkSLDiscardStatement.h"
#include "src/sksl/ir/SkSLDoStatement.h"
#include "src/sksl/ir/SkSLExpression.h"
#include "src/sksl/ir/SkSLExpressionStatement.h"
#include "src/sksl/ir/SkSLForStatement.h"
#include "src/sksl/ir/SkSLIRNode.h"
#include "src/sksl/ir/SkSLIfStatement.h"
#include "src/sksl/ir/SkSLLiteral.h"
#include "src/sksl/ir/SkSLNop.h"
#include "src/sksl/ir/SkSLStatement.h"
#include "src/sksl/ir/SkSLSwitchCase.h"
#include "src/sksl/ir/SkSLSwitchStatement.h"
#include "src/sksl/ir/SkSLSymbolTable.h"
#include "src/sksl/ir/SkSLType.h"
#include "src/sksl/ir/SkSLVarDeclarations.h"
#include "src/sksl/ir/SkSLVariable.h"
#include "src/sksl/ir/SkSLVariableReference.h"
#include "src/sksl/transform/SkSLProgramWriter.h"
#include "src/sksl/transform/SkSLTransform.h"

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <memory>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

using namespace skia_private;

namespace {

struct SkiaRsSkSLIRString {
    uint8_t* ptr;
    size_t len;
    size_t cap;
};

using SkiaRsSkSLIRErrorCb = void (*)(void*, int32_t, size_t, const uint8_t*, size_t);

struct SkiaRsSkSLSwitchCaseLabel {
    bool is_default;
    int64_t value;
};

// ============================================================================
// Mandatory compile-time static_asserts verifying FFI ABI & enum discriminants
// ============================================================================

static_assert(static_cast<int32_t>(SkSL::Block::Kind::kUnbracedBlock) == 0);
static_assert(static_cast<int32_t>(SkSL::Block::Kind::kBracedScope) == 1);
static_assert(static_cast<int32_t>(SkSL::Block::Kind::kCompoundStatement) == 2);

static_assert(static_cast<int32_t>(SkSL::StatementKind::kBlock) == 12);
static_assert(static_cast<int32_t>(SkSL::StatementKind::kBreak) == 13);
static_assert(static_cast<int32_t>(SkSL::StatementKind::kContinue) == 14);
static_assert(static_cast<int32_t>(SkSL::StatementKind::kDiscard) == 15);
static_assert(static_cast<int32_t>(SkSL::StatementKind::kDo) == 16);
static_assert(static_cast<int32_t>(SkSL::StatementKind::kExpression) == 17);
static_assert(static_cast<int32_t>(SkSL::StatementKind::kFor) == 18);
static_assert(static_cast<int32_t>(SkSL::StatementKind::kIf) == 19);
static_assert(static_cast<int32_t>(SkSL::StatementKind::kNop) == 20);
static_assert(static_cast<int32_t>(SkSL::StatementKind::kReturn) == 21);
static_assert(static_cast<int32_t>(SkSL::StatementKind::kSwitch) == 22);
static_assert(static_cast<int32_t>(SkSL::StatementKind::kSwitchCase) == 23);
static_assert(static_cast<int32_t>(SkSL::StatementKind::kVarDeclaration) == 24);

static_assert(static_cast<int8_t>(SkSL::ProgramKind::kFragment) == 0);
static_assert(static_cast<int8_t>(SkSL::ProgramKind::kGraphiteFragment) == 3);
static_assert(static_cast<int8_t>(SkSL::VariableRefKind::kRead) == 0);
static_assert(static_cast<int8_t>(SkSL::VariableRefKind::kWrite) == 1);
static_assert(static_cast<int8_t>(SkSL::VariableRefKind::kReadWrite) == 2);
static_assert(static_cast<int8_t>(SkSL::VariableRefKind::kPointer) == 3);

static_assert(sizeof(SKSL_INT) == sizeof(int64_t));
static_assert(sizeof(SkiaRsSkSLSwitchCaseLabel) == 16);
static_assert(offsetof(SkiaRsSkSLSwitchCaseLabel, is_default) == 0);
static_assert(offsetof(SkiaRsSkSLSwitchCaseLabel, value) == 8);

extern "C" {
void skia_rs_sksl_ir_free_string(SkiaRsSkSLIRString s);

int32_t skia_rs_sksl_ir_block_make_plan(int32_t kind,
                                        bool has_nonempty_symbols,
                                        const bool* child_empty,
                                        size_t child_count,
                                        size_t* out_unwrap_index);
int32_t skia_rs_sksl_ir_block_compound_plan(bool existing_present,
                                            bool existing_empty,
                                            bool existing_is_compound,
                                            bool additional_present,
                                            bool additional_empty);
SkiaRsSkSLIRString skia_rs_sksl_ir_block_description(bool is_scope,
                                                     bool is_empty,
                                                     const uint8_t* const* child_ptrs,
                                                     const size_t* child_lens,
                                                     size_t child_count);

bool skia_rs_sksl_ir_do_validate(bool strict_es2, SkiaRsSkSLIRErrorCb err_cb, void* err_ctx);
SkiaRsSkSLIRString skia_rs_sksl_ir_do_description(const uint8_t* stmt_ptr,
                                                  size_t stmt_len,
                                                  const uint8_t* test_ptr,
                                                  size_t test_len);

bool skia_rs_sksl_ir_while_validate(bool strict_es2, SkiaRsSkSLIRErrorCb err_cb, void* err_ctx);
int32_t skia_rs_sksl_ir_for_classify_init(bool is_simple,
                                          bool is_vardecl_block,
                                          SkiaRsSkSLIRErrorCb err_cb,
                                          void* err_ctx);
bool skia_rs_sksl_ir_for_should_replace_with_nop(bool has_unroll_info,
                                                 int32_t unroll_count,
                                                 bool body_is_empty);
SkiaRsSkSLIRString skia_rs_sksl_ir_for_description(bool has_init,
                                                   const uint8_t* init_ptr,
                                                   size_t init_len,
                                                   bool has_test,
                                                   const uint8_t* test_ptr,
                                                   size_t test_len,
                                                   bool has_next,
                                                   const uint8_t* next_ptr,
                                                   size_t next_len,
                                                   const uint8_t* body_ptr,
                                                   size_t body_len);

int32_t skia_rs_sksl_ir_if_make_plan(bool optimize,
                                     bool true_is_empty,
                                     bool true_is_nop,
                                     bool false_present,
                                     bool false_is_empty,
                                     bool false_is_nop,
                                     bool has_const_bool,
                                     bool const_bool_val,
                                     bool* out_flag_a,
                                     bool* out_flag_b);
SkiaRsSkSLIRString skia_rs_sksl_ir_if_description(const uint8_t* test_ptr,
                                                  size_t test_len,
                                                  const uint8_t* true_ptr,
                                                  size_t true_len,
                                                  bool has_false,
                                                  const uint8_t* false_ptr,
                                                  size_t false_len);

SkiaRsSkSLIRString skia_rs_sksl_ir_switch_case_description(bool is_default,
                                                           int64_t value,
                                                           const uint8_t* stmt_ptr,
                                                           size_t stmt_len);
SkiaRsSkSLIRString skia_rs_sksl_ir_switch_description(const uint8_t* val_ptr,
                                                      size_t val_len,
                                                      const uint8_t* block_ptr,
                                                      size_t block_len);
bool skia_rs_sksl_ir_switch_find_duplicates(const SkiaRsSkSLSwitchCaseLabel* cases,
                                            size_t case_count,
                                            SkiaRsSkSLIRErrorCb err_cb,
                                            void* err_ctx);
bool skia_rs_sksl_ir_switch_match_static(const SkiaRsSkSLSwitchCaseLabel* cases,
                                         size_t case_count,
                                         int64_t switch_value,
                                         size_t* out_matched_index);
bool skia_rs_sksl_ir_switch_capture_range(size_t start_index,
                                          const bool* cond_exits,
                                          const bool* uncond_exits,
                                          size_t case_count,
                                          size_t* out_end_exclusive,
                                          bool* out_remove_breaks);

bool skia_rs_sksl_ir_discard_validate(int8_t program_kind,
                                      SkiaRsSkSLIRErrorCb err_cb,
                                      void* err_ctx);

int32_t skia_rs_sksl_ir_expr_stmt_make_plan(bool optimize,
                                            bool has_side_effects,
                                            bool is_assign_var_rw);
SkiaRsSkSLIRString skia_rs_sksl_ir_expr_stmt_description(const uint8_t* expr_ptr,
                                                         size_t expr_len);
}  // extern "C"

inline std::string take_rust_string(SkiaRsSkSLIRString s) {
    std::string out(reinterpret_cast<const char*>(s.ptr), s.len);
    skia_rs_sksl_ir_free_string(s);
    return out;
}

inline const uint8_t* sv_ptr(std::string_view sv) {
    return reinterpret_cast<const uint8_t*>(sv.data());
}

struct StmtErrorCtx {
    SkSL::ErrorReporter* errors;
    SkSL::Position pos;
};

void stmt_error_cb(void* rawCtx, int32_t, size_t, const uint8_t* msg, size_t len) {
    auto* ctx = static_cast<StmtErrorCtx*>(rawCtx);
    ctx->errors->error(ctx->pos, std::string_view(reinterpret_cast<const char*>(msg), len));
}

}  // namespace

namespace SkSL {

// ============================================================================
// SkSLBlock.cpp
// ============================================================================

std::unique_ptr<Statement> Block::Make(Position pos,
                                       StatementArray statements,
                                       Kind kind,
                                       std::unique_ptr<SymbolTable> symbols) {
    bool hasNonEmptySymbols = symbols && symbols->count();
    std::unique_ptr<bool[]> empties;
    if (kind != Kind::kBracedScope && !hasNonEmptySymbols && statements.size() > 1) {
        empties = std::make_unique<bool[]>(statements.size());
        for (int i = 0; i < statements.size(); ++i) {
            empties[i] = statements[i]->isEmpty();
        }
    }
    size_t unwrapIdx = 0;
    int32_t plan = skia_rs_sksl_ir_block_make_plan(
            static_cast<int32_t>(kind),
            hasNonEmptySymbols,
            empties.get(),
            static_cast<size_t>(statements.size()),
            &unwrapIdx);

    switch (plan) {
        case 0:  // KeepBlockWithSymbols
            return std::make_unique<Block>(pos, std::move(statements), kind, std::move(symbols));
        case 1:  // KeepBlockNoSymbols
            return std::make_unique<Block>(pos, std::move(statements), kind, /*symbols=*/nullptr);
        case 2:  // SynthesizeNop
            return Nop::Make();
        case 3:  // UnwrapChild
        default:
            return std::move(statements[static_cast<int>(unwrapIdx)]);
    }
}

std::unique_ptr<Block> Block::MakeBlock(Position pos,
                                        StatementArray statements,
                                        Kind kind,
                                        std::unique_ptr<SymbolTable> symbols) {
    return std::make_unique<Block>(pos, std::move(statements), kind, std::move(symbols));
}

std::unique_ptr<Statement> Block::MakeCompoundStatement(std::unique_ptr<Statement> existing,
                                                        std::unique_ptr<Statement> additional) {
    bool existingPresent = existing != nullptr;
    bool existingEmpty = existingPresent && existing->isEmpty();
    bool existingIsCompound = existingPresent && existing->is<Block>() &&
                              existing->as<Block>().blockKind() == Block::Kind::kCompoundStatement;
    bool additionalPresent = additional != nullptr;
    bool additionalEmpty = additionalPresent && additional->isEmpty();

    switch (skia_rs_sksl_ir_block_compound_plan(existingPresent,
                                                existingEmpty,
                                                existingIsCompound,
                                                additionalPresent,
                                                additionalEmpty)) {
        case 0:  // ReturnAdditional
            return additional;
        case 1:  // ReturnExisting
            return existing;
        case 2:  // AppendToExistingCompound
            existing->as<Block>().children().push_back(std::move(additional));
            return existing;
        case 3:  // CreateNewCompound
        default: {
            Position pos = existing->fPosition.rangeThrough(additional->fPosition);
            StatementArray stmts;
            stmts.reserve_exact(2);
            stmts.push_back(std::move(existing));
            stmts.push_back(std::move(additional));
            return Block::Make(pos, std::move(stmts), Block::Kind::kCompoundStatement);
        }
    }
}

std::string Block::description() const {
    const StatementArray& children = this->children();
    std::vector<std::string> childStrs;
    std::vector<const uint8_t*> childPtrs;
    std::vector<size_t> childLens;
    childStrs.reserve(children.size());
    childPtrs.reserve(children.size());
    childLens.reserve(children.size());
    for (const std::unique_ptr<Statement>& stmt : children) {
        childStrs.push_back(stmt->description());
        childPtrs.push_back(sv_ptr(childStrs.back()));
        childLens.push_back(childStrs.back().size());
    }
    return take_rust_string(skia_rs_sksl_ir_block_description(
            this->isScope(), this->isEmpty(), childPtrs.data(), childLens.data(), childPtrs.size()));
}

// ============================================================================
// SkSLDoStatement.cpp
// ============================================================================

std::unique_ptr<Statement> DoStatement::Convert(const Context& context,
                                                Position pos,
                                                std::unique_ptr<Statement> stmt,
                                                std::unique_ptr<Expression> test) {
    StmtErrorCtx ctx{context.fErrors, pos};
    if (!skia_rs_sksl_ir_do_validate(context.fConfig->strictES2Mode(), stmt_error_cb, &ctx)) {
        return nullptr;
    }
    test = context.fTypes.fBool->coerceExpression(std::move(test), context);
    if (!test) {
        return nullptr;
    }
    if (Analysis::DetectVarDeclarationWithoutScope(*stmt, context.fErrors)) {
        return nullptr;
    }
    return DoStatement::Make(context, pos, std::move(stmt), std::move(test));
}

std::unique_ptr<Statement> DoStatement::Make(const Context& context,
                                             Position pos,
                                             std::unique_ptr<Statement> stmt,
                                             std::unique_ptr<Expression> test) {
    SkASSERT(!context.fConfig->strictES2Mode());
    SkASSERT(test->type().matches(*context.fTypes.fBool));
    SkASSERT(!Analysis::DetectVarDeclarationWithoutScope(*stmt));
    return std::make_unique<DoStatement>(pos, std::move(stmt), std::move(test));
}

std::string DoStatement::description() const {
    std::string s = this->statement()->description();
    std::string t = this->test()->description();
    return take_rust_string(
            skia_rs_sksl_ir_do_description(sv_ptr(s), s.size(), sv_ptr(t), t.size()));
}

// ============================================================================
// SkSLForStatement.cpp
// ============================================================================

static bool is_vardecl_block_initializer(const Statement* stmt) {
    if (!stmt || !stmt->is<SkSL::Block>()) {
        return false;
    }
    const SkSL::Block& b = stmt->as<SkSL::Block>();
    if (b.isScope()) {
        return false;
    }
    for (const auto& child : b.children()) {
        if (!child->is<SkSL::VarDeclaration>()) {
            return false;
        }
    }
    return true;
}

static bool is_simple_initializer(const Statement* stmt) {
    return !stmt || stmt->isEmpty() || stmt->is<SkSL::VarDeclaration>() ||
           stmt->is<SkSL::ExpressionStatement>();
}

std::string ForStatement::description() const {
    std::string initStr = this->initializer() ? this->initializer()->description() : std::string{};
    std::string testStr = this->test() ? this->test()->description() : std::string{};
    std::string nextStr = this->next() ? this->next()->description() : std::string{};
    std::string bodyStr = this->statement()->description();

    return take_rust_string(skia_rs_sksl_ir_for_description(
            this->initializer() != nullptr,
            sv_ptr(initStr),
            initStr.size(),
            this->test() != nullptr,
            sv_ptr(testStr),
            testStr.size(),
            this->next() != nullptr,
            sv_ptr(nextStr),
            nextStr.size(),
            sv_ptr(bodyStr),
            bodyStr.size()));
}

static void hoist_vardecl_symbols_into_outer_scope(const Context& context,
                                                   const Block& initBlock,
                                                   SymbolTable* innerSymbols,
                                                   SymbolTable* hoistedSymbols) {
    class SymbolHoister : public ProgramVisitor {
    public:
        SymbolHoister(const Context& ctx, SymbolTable* innerSym, SymbolTable* hoistSym)
                : fContext(ctx)
                , fInnerSymbols(innerSym)
                , fHoistedSymbols(hoistSym) {}

        bool visitStatement(const Statement& stmt) override {
            if (stmt.is<VarDeclaration>()) {
                Variable* var = stmt.as<VarDeclaration>().var();
                fInnerSymbols->moveSymbolTo(fHoistedSymbols, var, fContext);
                return false;
            }
            return ProgramVisitor::visitStatement(stmt);
        }

        const Context& fContext;
        SymbolTable* fInnerSymbols;
        SymbolTable* fHoistedSymbols;
    };

    SymbolHoister{context, innerSymbols, hoistedSymbols}.visitStatement(initBlock);
}

#if defined(SK_BUILD_FOR_FUZZER)
static constexpr int64_t kFuzzerLoopIterationLimit = 256;

static bool loop_exceeds_nested_iteration_limit(const Statement& loopBody, int64_t loopCount) {
    if (loopCount <= 0) {
        return false;
    }
    if (loopCount > kFuzzerLoopIterationLimit) {
        return true;
    }

    class NestedLoopVisitor : public ProgramVisitor {
    public:
        int64_t fCurrentIterations = 1;

        bool visitExpression(const Expression&) override { return false; }

        bool visitStatement(const Statement& s) override {
            if (!s.is<ForStatement>()) {
                return ProgramVisitor::visitStatement(s);
            }
            const ForStatement& forStmt = s.as<ForStatement>();
            if (!forStmt.unrollInfo()) {
                return ProgramVisitor::visitStatement(s);
            }
            int64_t count = forStmt.unrollInfo()->fCount;
            if (count <= 0) {
                return false;
            }
            int64_t prevIterations = fCurrentIterations;
            fCurrentIterations *= count;
            if (fCurrentIterations > kFuzzerLoopIterationLimit) {
                return true;
            }
            bool exceeded = this->visitStatement(*forStmt.statement());
            fCurrentIterations = prevIterations;
            return exceeded;
        }
    };

    NestedLoopVisitor visitor;
    visitor.fCurrentIterations = loopCount;
    return visitor.visitStatement(loopBody);
}
#endif

std::unique_ptr<Statement> ForStatement::Convert(const Context& context,
                                                 Position pos,
                                                 ForLoopPositions positions,
                                                 std::unique_ptr<Statement> initializer,
                                                 std::unique_ptr<Expression> test,
                                                 std::unique_ptr<Expression> next,
                                                 std::unique_ptr<Statement> statement,
                                                 std::unique_ptr<SymbolTable> symbolTable) {
    bool isSimpleInitializer = is_simple_initializer(initializer.get());
    bool isVardeclBlockInitializer = !isSimpleInitializer &&
                                     is_vardecl_block_initializer(initializer.get());

    StmtErrorCtx initErrCtx{context.fErrors, initializer ? initializer->fPosition : pos};
    int32_t initPlan = skia_rs_sksl_ir_for_classify_init(
            isSimpleInitializer, isVardeclBlockInitializer, stmt_error_cb, &initErrCtx);
    if (initPlan == 0) {
        return nullptr;
    }

    if (test) {
        test = context.fTypes.fBool->coerceExpression(std::move(test), context);
        if (!test) {
            return nullptr;
        }
    }

    if (next && next->isIncomplete(context)) {
        return nullptr;
    }

    std::unique_ptr<LoopUnrollInfo> unrollInfo;
    if (context.fConfig->strictES2Mode()) {
        unrollInfo = Analysis::GetLoopUnrollInfo(context, pos, positions, initializer.get(), &test,
                                                 next.get(), statement.get(), context.fErrors);
        if (!unrollInfo) {
            return nullptr;
        }
    } else {
        unrollInfo = Analysis::GetLoopUnrollInfo(context, pos, positions, initializer.get(), &test,
                                                 next.get(), statement.get(), /*errors=*/nullptr);
    }

#if defined(SK_BUILD_FOR_FUZZER)
    if (unrollInfo && loop_exceeds_nested_iteration_limit(*statement, unrollInfo->fCount)) {
        context.fErrors->error(pos, "loop iteration count exceeds fuzzer limit of " +
                                    std::to_string(kFuzzerLoopIterationLimit));
        return nullptr;
    }
#endif

    if (Analysis::DetectVarDeclarationWithoutScope(*statement, context.fErrors)) {
        return nullptr;
    }

    if (initPlan == 2) {  // HoistVardeclBlock
        std::unique_ptr<SymbolTable> hoistedSymbols = symbolTable->insertNewParent();
        hoist_vardecl_symbols_into_outer_scope(context, initializer->as<Block>(),
                                               symbolTable.get(), hoistedSymbols.get());
        StatementArray scope;
        scope.push_back(std::move(initializer));
        scope.push_back(ForStatement::Make(context,
                                           pos,
                                           positions,
                                           /*initializer=*/nullptr,
                                           std::move(test),
                                           std::move(next),
                                           std::move(statement),
                                           std::move(unrollInfo),
                                           std::move(symbolTable)));
        return Block::Make(pos,
                           std::move(scope),
                           Block::Kind::kBracedScope,
                           std::move(hoistedSymbols));
    }

    return ForStatement::Make(context,
                              pos,
                              positions,
                              std::move(initializer),
                              std::move(test),
                              std::move(next),
                              std::move(statement),
                              std::move(unrollInfo),
                              std::move(symbolTable));
}

std::unique_ptr<Statement> ForStatement::ConvertWhile(const Context& context,
                                                      Position pos,
                                                      std::unique_ptr<Expression> test,
                                                      std::unique_ptr<Statement> statement) {
    StmtErrorCtx ctx{context.fErrors, pos};
    if (!skia_rs_sksl_ir_while_validate(context.fConfig->strictES2Mode(), stmt_error_cb, &ctx)) {
        return nullptr;
    }
    return ForStatement::Convert(context,
                                 pos,
                                 ForLoopPositions(),
                                 /*initializer=*/nullptr,
                                 std::move(test),
                                 /*next=*/nullptr,
                                 std::move(statement),
                                 /*symbolTable=*/nullptr);
}

std::unique_ptr<Statement> ForStatement::Make(const Context& context,
                                              Position pos,
                                              ForLoopPositions positions,
                                              std::unique_ptr<Statement> initializer,
                                              std::unique_ptr<Expression> test,
                                              std::unique_ptr<Expression> next,
                                              std::unique_ptr<Statement> statement,
                                              std::unique_ptr<LoopUnrollInfo> unrollInfo,
                                              std::unique_ptr<SymbolTable> symbolTable) {
    SkASSERT(is_simple_initializer(initializer.get()) ||
             is_vardecl_block_initializer(initializer.get()));
    SkASSERT(!test || test->type().matches(*context.fTypes.fBool));
    SkASSERT(!Analysis::DetectVarDeclarationWithoutScope(*statement));
    SkASSERT(unrollInfo || !context.fConfig->strictES2Mode());

    if (skia_rs_sksl_ir_for_should_replace_with_nop(
                unrollInfo != nullptr,
                unrollInfo ? unrollInfo->fCount : 0,
                unrollInfo ? statement->isEmpty() : false)) {
        return Nop::Make();
    }

    return std::make_unique<ForStatement>(pos,
                                          positions,
                                          std::move(initializer),
                                          std::move(test),
                                          std::move(next),
                                          std::move(statement),
                                          std::move(unrollInfo),
                                          std::move(symbolTable));
}

// ============================================================================
// SkSLIfStatement.cpp
// ============================================================================

std::string IfStatement::description() const {
    std::string testStr = this->test()->description();
    std::string trueStr = this->ifTrue()->description();
    std::string falseStr = this->ifFalse() ? this->ifFalse()->description() : std::string{};
    return take_rust_string(skia_rs_sksl_ir_if_description(
            sv_ptr(testStr),
            testStr.size(),
            sv_ptr(trueStr),
            trueStr.size(),
            this->ifFalse() != nullptr,
            sv_ptr(falseStr),
            falseStr.size()));
}

std::unique_ptr<Statement> IfStatement::Convert(const Context& context,
                                                Position pos,
                                                std::unique_ptr<Expression> test,
                                                std::unique_ptr<Statement> ifTrue,
                                                std::unique_ptr<Statement> ifFalse) {
    test = context.fTypes.fBool->coerceExpression(std::move(test), context);
    if (!test) {
        return nullptr;
    }
    SkASSERT(ifTrue);
    if (Analysis::DetectVarDeclarationWithoutScope(*ifTrue, context.fErrors)) {
        return nullptr;
    }
    if (ifFalse && Analysis::DetectVarDeclarationWithoutScope(*ifFalse, context.fErrors)) {
        return nullptr;
    }
    return IfStatement::Make(context, pos, std::move(test), std::move(ifTrue), std::move(ifFalse));
}

std::unique_ptr<Statement> IfStatement::Make(const Context& context,
                                             Position pos,
                                             std::unique_ptr<Expression> test,
                                             std::unique_ptr<Statement> ifTrue,
                                             std::unique_ptr<Statement> ifFalse) {
    SkASSERT(test->type().matches(*context.fTypes.fBool));
    SkASSERT(!Analysis::DetectVarDeclarationWithoutScope(*ifTrue));
    SkASSERT(!ifFalse || !Analysis::DetectVarDeclarationWithoutScope(*ifFalse));

    const bool optimize = context.fConfig->fSettings.fOptimize;
    bool trueIsEmpty = false;
    bool falseIsEmpty = false;
    bool hasConstBool = false;
    bool constBoolVal = false;

    if (optimize) {
        trueIsEmpty = ifTrue->isEmpty();
        falseIsEmpty = !ifFalse || ifFalse->isEmpty();
        const Expression* testValue = ConstantFolder::GetConstantValueForVariable(*test);
        if (testValue->isBoolLiteral()) {
            hasConstBool = true;
            constBoolVal = testValue->as<Literal>().boolValue();
        }
    }

    bool flagA = false;
    bool flagB = false;
    int32_t plan = skia_rs_sksl_ir_if_make_plan(optimize,
                                                trueIsEmpty,
                                                ifTrue->is<Nop>(),
                                                ifFalse != nullptr,
                                                falseIsEmpty,
                                                ifFalse && ifFalse->is<Nop>(),
                                                hasConstBool,
                                                constBoolVal,
                                                &flagA,
                                                &flagB);

    switch (plan) {
        case 0:  // ReduceToTestExpression
            return ExpressionStatement::Make(context, std::move(test));
        case 1:  // FoldTrueBranch
            return flagA ? Nop::Make() : std::move(ifTrue);
        case 2:  // FoldFalseBranch
            return flagA ? Nop::Make() : std::move(ifFalse);
        case 3:  // BuildIf
        default:
            if (flagA) {
                ifTrue = Nop::Make();
            }
            if (flagB) {
                ifFalse = nullptr;
            }
            return std::make_unique<IfStatement>(
                    pos, std::move(test), std::move(ifTrue), std::move(ifFalse));
    }
}

// ============================================================================
// SkSLSwitchCase.cpp
// ============================================================================

std::unique_ptr<SwitchCase> SwitchCase::Make(Position pos,
                                             SKSL_INT value,
                                             std::unique_ptr<Statement> statement) {
    return std::unique_ptr<SwitchCase>(
            new SwitchCase(pos, /*isDefault=*/false, value, std::move(statement)));
}

std::unique_ptr<SwitchCase> SwitchCase::MakeDefault(Position pos,
                                                    std::unique_ptr<Statement> statement) {
    return std::unique_ptr<SwitchCase>(
            new SwitchCase(pos, /*isDefault=*/true, /*value=*/-1, std::move(statement)));
}

std::string SwitchCase::description() const {
    std::string stmtDesc = fStatement->description();
    return take_rust_string(skia_rs_sksl_ir_switch_case_description(
            fDefault, fValue, sv_ptr(stmtDesc), stmtDesc.size()));
}

// ============================================================================
// SkSLSwitchStatement.cpp
// ============================================================================

std::string SwitchStatement::description() const {
    std::string valDesc = this->value()->description();
    std::string blkDesc = this->caseBlock()->description();
    return take_rust_string(skia_rs_sksl_ir_switch_description(
            sv_ptr(valDesc), valDesc.size(), sv_ptr(blkDesc), blkDesc.size()));
}

static std::vector<SkiaRsSkSLSwitchCaseLabel> build_case_labels(const StatementArray& cases) {
    std::vector<SkiaRsSkSLSwitchCaseLabel> labels;
    labels.reserve(cases.size());
    for (const std::unique_ptr<Statement>& stmt : cases) {
        const SwitchCase& sc = stmt->as<SwitchCase>();
        labels.push_back(SkiaRsSkSLSwitchCaseLabel{
            sc.isDefault(),
            sc.isDefault() ? -1 : sc.value(),
        });
    }
    return labels;
}

static void remove_break_statements(std::unique_ptr<Statement>& stmt) {
    class RemoveBreaksWriter : public ProgramWriter {
    public:
        bool visitStatementPtr(std::unique_ptr<Statement>& s) override {
            if (s->is<BreakStatement>()) {
                s = Nop::Make();
                return false;
            }
            return ProgramWriter::visitStatementPtr(s);
        }

        bool visitExpressionPtr(std::unique_ptr<Expression>&) override {
            return false;
        }
    };
    RemoveBreaksWriter{}.visitStatementPtr(stmt);
}

static bool block_for_case(Statement* caseBlock, size_t startIndex) {
    StatementArray& cases = caseBlock->as<Block>().children();
    const size_t n = static_cast<size_t>(cases.size());
    std::unique_ptr<bool[]> condExits = std::make_unique<bool[]>(n);
    std::unique_ptr<bool[]> uncondExits = std::make_unique<bool[]>(n);
    for (size_t i = 0; i < n; ++i) {
        condExits[i] = false;
        uncondExits[i] = false;
    }
    for (size_t i = startIndex; i < n; ++i) {
        const Statement& stmt = *cases[static_cast<int>(i)]->as<SwitchCase>().statement();
        condExits[i] = Analysis::SwitchCaseContainsConditionalExit(stmt);
        if (condExits[i]) {
            break;
        }
        uncondExits[i] = Analysis::SwitchCaseContainsUnconditionalExit(stmt);
        if (uncondExits[i]) {
            break;
        }
    }

    size_t endExclusive = 0;
    bool removeBreaks = false;
    if (!skia_rs_sksl_ir_switch_capture_range(
                startIndex, condExits.get(), uncondExits.get(), n, &endExclusive, &removeBreaks)) {
        return false;
    }

    const int numElements = SkToInt(endExclusive - startIndex);
    for (int index = 0; index < numElements; ++index) {
        cases[index] = std::move(
                cases[static_cast<int>(startIndex) + index]->as<SwitchCase>().statement());
    }
    cases.pop_back_n(cases.size() - numElements);

    if (removeBreaks) {
        remove_break_statements(cases.back());
    }
    return true;
}

std::unique_ptr<Statement> SwitchStatement::Convert(const Context& context,
                                                    Position pos,
                                                    std::unique_ptr<Expression> value,
                                                    ExpressionArray caseValues,
                                                    StatementArray caseStatements,
                                                    std::unique_ptr<SymbolTable> symbolTable) {
    SkASSERT(caseValues.size() == caseStatements.size());

    value = context.fTypes.fInt->coerceExpression(std::move(value), context);
    if (!value) {
        return nullptr;
    }

    StatementArray cases;
    for (int i = 0; i < caseValues.size(); ++i) {
        if (caseValues[i]) {
            Position casePos = caseValues[i]->fPosition;
            std::unique_ptr<Expression> caseValue = value->type().coerceExpression(
                    std::move(caseValues[i]), context);
            if (!caseValue) {
                return nullptr;
            }
            SKSL_INT intValue;
            if (!ConstantFolder::GetConstantInt(*caseValue, &intValue)) {
                context.fErrors->error(casePos, "case value must be a constant integer");
                return nullptr;
            }
            cases.push_back(SwitchCase::Make(casePos, intValue, std::move(caseStatements[i])));
        } else {
            cases.push_back(SwitchCase::MakeDefault(pos, std::move(caseStatements[i])));
        }
    }

    // Detect duplicate `case` labels via Rust and report errors at each duplicate case's position.
    std::vector<SkiaRsSkSLSwitchCaseLabel> labels = build_case_labels(cases);
    struct DupCaseCtx {
        ErrorReporter* errors;
        const StatementArray* cases;
    } dupCtx{context.fErrors, &cases};

    auto dupCb = [](void* rawCtx, int32_t, size_t caseIdx, const uint8_t* msg, size_t len) {
        auto* c = static_cast<DupCaseCtx*>(rawCtx);
        Position p = (*c->cases)[static_cast<int>(caseIdx)]->fPosition;
        c->errors->error(p, std::string_view(reinterpret_cast<const char*>(msg), len));
    };

    if (skia_rs_sksl_ir_switch_find_duplicates(labels.data(), labels.size(), dupCb, &dupCtx)) {
        return nullptr;
    }

    std::unique_ptr<Block> block =
            Transform::HoistSwitchVarDeclarationsAtTopLevel(context, cases, *symbolTable, pos);

    std::unique_ptr<Statement> switchStmt = SwitchStatement::Make(
            context, pos, std::move(value),
            Block::MakeBlock(pos, std::move(cases), Block::Kind::kBracedScope,
                             std::move(symbolTable)));
    if (block) {
        block->children().push_back(std::move(switchStmt));
        return block;
    } else {
        return switchStmt;
    }
}

std::unique_ptr<Statement> SwitchStatement::Make(const Context& context,
                                                 Position pos,
                                                 std::unique_ptr<Expression> value,
                                                 std::unique_ptr<Statement> caseBlock) {
    const StatementArray& cases = caseBlock->as<Block>().children();
    SkASSERT(std::all_of(cases.begin(), cases.end(), [&](const std::unique_ptr<Statement>& stmt) {
        return stmt->is<SwitchCase>();
    }));

    std::vector<SkiaRsSkSLSwitchCaseLabel> labels = build_case_labels(cases);
    SkASSERT(!skia_rs_sksl_ir_switch_find_duplicates(labels.data(), labels.size(), nullptr, nullptr));

    if (context.fConfig->fSettings.fOptimize) {
        SKSL_INT switchValue;
        if (ConstantFolder::GetConstantInt(*value, &switchValue)) {
            size_t matchedIdx = 0;
            if (!skia_rs_sksl_ir_switch_match_static(
                        labels.data(), labels.size(), switchValue, &matchedIdx)) {
                caseBlock->as<Block>().children().clear();
                return caseBlock;
            }
            if (block_for_case(caseBlock.get(), matchedIdx)) {
                return caseBlock;
            }
        }
    }

    return std::make_unique<SwitchStatement>(pos, std::move(value), std::move(caseBlock));
}

// ============================================================================
// SkSLDiscardStatement.cpp
// ============================================================================

std::unique_ptr<Statement> DiscardStatement::Convert(const Context& context, Position pos) {
    StmtErrorCtx ctx{context.fErrors, pos};
    if (!skia_rs_sksl_ir_discard_validate(
                static_cast<int8_t>(context.fConfig->fKind), stmt_error_cb, &ctx)) {
        return nullptr;
    }
    return DiscardStatement::Make(context, pos);
}

std::unique_ptr<Statement> DiscardStatement::Make(const Context& context, Position pos) {
    SkASSERT(ProgramConfig::IsFragment(context.fConfig->fKind));
    return std::make_unique<DiscardStatement>(pos);
}

// ============================================================================
// SkSLExpressionStatement.cpp
// ============================================================================

std::unique_ptr<Statement> ExpressionStatement::Convert(const Context& context,
                                                        std::unique_ptr<Expression> expr) {
    if (expr->isIncomplete(context)) {
        return nullptr;
    }
    return ExpressionStatement::Make(context, std::move(expr));
}

std::unique_ptr<Statement> ExpressionStatement::Make(const Context& context,
                                                     std::unique_ptr<Expression> expr) {
    SkASSERT(!expr->isIncomplete(context));

    const bool optimize = context.fConfig->fSettings.fOptimize;
    bool hasSideEffects = true;
    VariableReference* assignedVar = nullptr;
    bool isAssignVarRW = false;

    if (optimize) {
        hasSideEffects = Analysis::HasSideEffects(*expr);
        if (hasSideEffects && expr->is<BinaryExpression>()) {
            assignedVar = expr->as<BinaryExpression>().isAssignmentIntoVariable();
            if (assignedVar && assignedVar->refKind() == VariableRefKind::kReadWrite) {
                isAssignVarRW = true;
            }
        }
    }

    switch (skia_rs_sksl_ir_expr_stmt_make_plan(optimize, hasSideEffects, isAssignVarRW)) {
        case 1:  // ReturnNop
            return Nop::Make();
        case 2:  // DemoteAssignReadWriteToWrite
            assignedVar->setRefKind(VariableRefKind::kWrite);
            break;
        case 0:  // Keep
        default:
            break;
    }

    return std::make_unique<ExpressionStatement>(std::move(expr));
}

std::string ExpressionStatement::description() const {
    std::string exprDesc = this->expression()->description(OperatorPrecedence::kStatement);
    return take_rust_string(
            skia_rs_sksl_ir_expr_stmt_description(sv_ptr(exprDesc), exprDesc.size()));
}

}  // namespace SkSL
