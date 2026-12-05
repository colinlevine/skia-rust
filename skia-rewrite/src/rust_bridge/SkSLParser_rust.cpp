/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++/Rust FFI bridge for `SkSL::Parser` (backed by `skia-rs-sksl-parser`).

#include "src/sksl/SkSLParser.h"

#include "include/core/SkTypes.h"
#include "include/private/SkTArray.h"
#include "include/sksl/SkSLVersion.h"
#include "src/partition_alloc/raw_ptr.h"
#include "src/rust_bridge/SkSLBridgeCommon.h"
#include "src/rust_bridge/gen/skia_rs_sksl_parser.h"
#include "src/sksl/SkSLBuiltinTypes.h"
#include "src/sksl/SkSLCompiler.h"
#include "src/sksl/SkSLConstantFolder.h"
#include "src/sksl/SkSLContext.h"
#include "src/sksl/SkSLErrorReporter.h"
#include "src/sksl/SkSLModule.h"
#include "src/sksl/SkSLOperator.h"
#include "src/sksl/ir/SkSLBinaryExpression.h"
#include "src/sksl/ir/SkSLBlock.h"
#include "src/sksl/ir/SkSLBreakStatement.h"
#include "src/sksl/ir/SkSLContinueStatement.h"
#include "src/sksl/ir/SkSLDiscardStatement.h"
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
#include "src/sksl/ir/SkSLIfStatement.h"
#include "src/sksl/ir/SkSLIndexExpression.h"
#include "src/sksl/ir/SkSLInterfaceBlock.h"
#include "src/sksl/ir/SkSLLayout.h"
#include "src/sksl/ir/SkSLLiteral.h"
#include "src/sksl/ir/SkSLModifierFlags.h"
#include "src/sksl/ir/SkSLModifiersDeclaration.h"
#include "src/sksl/ir/SkSLNop.h"
#include "src/sksl/ir/SkSLPoison.h"
#include "src/sksl/ir/SkSLPostfixExpression.h"
#include "src/sksl/ir/SkSLPrefixExpression.h"
#include "src/sksl/ir/SkSLProgram.h"
#include "src/sksl/ir/SkSLProgramElement.h"
#include "src/sksl/ir/SkSLReturnStatement.h"
#include "src/sksl/ir/SkSLStatement.h"
#include "src/sksl/ir/SkSLStructDefinition.h"
#include "src/sksl/ir/SkSLSwitchStatement.h"
#include "src/sksl/ir/SkSLSwizzle.h"
#include "src/sksl/ir/SkSLSymbol.h"
#include "src/sksl/ir/SkSLSymbolTable.h"
#include "src/sksl/ir/SkSLTernaryExpression.h"
#include "src/sksl/ir/SkSLType.h"
#include "src/sksl/ir/SkSLTypeReference.h"
#include "src/sksl/ir/SkSLVarDeclarations.h"
#include "src/sksl/ir/SkSLVariable.h"

#include <cstddef>
#include <cstdint>
#include <memory>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

// Struct definitions for pointer-only FFI types forward-declared in `skia_rs_sksl_parser.h`.
struct FfiLayout {
    int32_t flags, location, offset, binding, texture, sampler, index, set, builtin,
            input_attachment_index, local_size_x, local_size_y, local_size_z;
};
struct FfiModifiers {
    FfiPosition pos;
    FfiLayout layout;
    int32_t flags;
};
struct FfiParsedField {
    FfiPosition pos;
    FfiLayout layout;
    int32_t modifier_flags, name_offset, name_len;
    uintptr_t type_handle;
};

using namespace skia_private;

namespace SkSL {

namespace {

using skia_rs_sksl::sv_from_raw;

inline Position to_cpp_pos(FfiPosition p) {
    return p.start_offset == -1 ? Position() : Position::Range(p.start_offset, p.end_offset);
}

inline FfiPosition to_rs_pos(Position p) {
    return p.valid() ? FfiPosition{p.startOffset(), p.endOffset()} : FfiPosition{-1, -1};
}

inline Layout to_cpp_layout(const FfiLayout& l) {
    Layout out;
    out.fFlags = LayoutFlags(static_cast<LayoutFlag>(l.flags));
    out.fLocation = l.location;
    out.fOffset = l.offset;
    out.fBinding = l.binding;
    out.fTexture = l.texture;
    out.fSampler = l.sampler;
    out.fIndex = l.index;
    out.fSet = l.set;
    out.fBuiltin = l.builtin;
    out.fInputAttachmentIndex = l.input_attachment_index;
    out.fLocalSizeX = l.local_size_x;
    out.fLocalSizeY = l.local_size_y;
    out.fLocalSizeZ = l.local_size_z;
    return out;
}

inline Modifiers to_cpp_modifiers(const FfiModifiers& m) {
    return Modifiers{to_cpp_pos(m.pos), to_cpp_layout(m.layout),
                     ModifierFlags(static_cast<ModifierFlag>(m.flags))};
}

class ForwardingCheckpointReporter : public ErrorReporter {
public:
    void handleError(std::string_view msg, Position pos) override {
        fErrors.push_back({std::string(msg), pos});
    }
    void forwardErrors(ErrorReporter* target) {
        for (const auto& e : fErrors) target->error(e.pos, e.msg);
    }
private:
    struct Entry { std::string msg; Position pos; };
    std::vector<Entry> fErrors;
};

struct HostCheckpoint {
    std::unique_ptr<ForwardingCheckpointReporter> reporter;
    ErrorReporter* oldReporter = nullptr;
};

struct ParserHostCtx {
    Compiler* compiler;
    Lexer* lexer;
    const std::string* text;
    std::vector<std::unique_ptr<ProgramElement>>* elements;
    std::vector<HostCheckpoint> checkpoints;
};

template <typename T> inline uintptr_t take_ptr(std::unique_ptr<T> p) {
    return reinterpret_cast<uintptr_t>(p.release());
}
template <typename T> inline std::unique_ptr<T> own_ptr(uintptr_t h) {
    return std::unique_ptr<T>(reinterpret_cast<T*>(h));
}
inline ParserHostCtx* hc(void* c) { return static_cast<ParserHostCtx*>(c); }

TArray<Field> convert_fields(const std::string& text, const FfiParsedField* ptr, size_t len) {
    TArray<Field> out;
    out.reserve_exact(static_cast<int>(len));
    for (size_t i = 0; i < len; ++i) {
        const FfiParsedField& f = ptr[i];
        out.push_back(Field(to_cpp_pos(f.pos), to_cpp_layout(f.layout),
                            ModifierFlags(static_cast<ModifierFlag>(f.modifier_flags)),
                            std::string_view(text.data() + f.name_offset, static_cast<size_t>(f.name_len)),
                            reinterpret_cast<const Type*>(f.type_handle)));
    }
    return out;
}

RawToken host_lexer_next(void* c) {
    Token t = hc(c)->lexer->next();
    return RawToken{static_cast<int32_t>(t.fKind), t.fOffset, t.fLength};
}
int32_t host_lexer_checkpoint(void* c) { return hc(c)->lexer->getCheckpoint().fOffset; }
void host_lexer_rewind(void* c, int32_t off) { hc(c)->lexer->rewindToCheckpoint(Lexer::Checkpoint{off}); }
void host_report_error(void* c, FfiPosition pos, const uint8_t* p, size_t n) {
    hc(c)->compiler->context().fErrors->error(to_cpp_pos(pos), sv_from_raw(p, n));
}
size_t host_push_checkpoint(void* c) {
    auto* h = hc(c);
    HostCheckpoint cp{std::make_unique<ForwardingCheckpointReporter>(), h->compiler->context().fErrors};
    h->compiler->context().setErrorReporter(cp.reporter.get());
    h->checkpoints.push_back(std::move(cp));
    return h->checkpoints.size();
}
void host_accept_checkpoint(void* c, size_t) {
    auto* h = hc(c);
    HostCheckpoint cp = std::move(h->checkpoints.back());
    h->checkpoints.pop_back();
    h->compiler->context().setErrorReporter(cp.oldReporter);
    cp.reporter->forwardErrors(cp.oldReporter);
}
void host_rewind_checkpoint(void* c, size_t) {
    auto* h = hc(c);
    HostCheckpoint cp = std::move(h->checkpoints.back());
    h->checkpoints.pop_back();
    h->compiler->context().setErrorReporter(cp.oldReporter);
}
void host_set_required_sksl_version(void* c, int32_t v) {
    hc(c)->compiler->context().fConfig->fRequiredSkSLVersion = static_cast<Version>(v);
}
bool host_is_builtin_type(void* c, const uint8_t* p, size_t n) {
    return hc(c)->compiler->symbolTable()->isBuiltinType(sv_from_raw(p, n));
}
bool host_is_type(void* c, const uint8_t* p, size_t n) {
    return hc(c)->compiler->symbolTable()->isType(sv_from_raw(p, n));
}
FfiTypeLookup host_resolve_type(void* c, FfiPosition pos, FfiPosition qRange, FfiModifiers* mods,
                                const uint8_t* p, size_t n) {
    auto* h = hc(c);
    const Context& ctx = h->compiler->context();
    uintptr_t poisonH = reinterpret_cast<uintptr_t>(ctx.fTypes.fPoison.get());
    const Symbol* sym = h->compiler->symbolTable()->find(sv_from_raw(p, n));
    if (!sym) return FfiTypeLookup{poisonH, 1, false, false, {}};
    if (!sym->is<Type>()) return FfiTypeLookup{poisonH, 2, false, false, {}};
    const Type* ty = &sym->as<Type>();
    if (!ctx.fConfig->isBuiltinCode() && !TypeReference::VerifyType(ctx, ty, to_cpp_pos(pos))) {
        return FfiTypeLookup{poisonH, 3, false, false, {}};
    }
    if (mods) {
        ModifierFlags flags(static_cast<ModifierFlag>(mods->flags));
        ty = ty->applyQualifiers(ctx, &flags, to_cpp_pos(qRange));
        mods->flags = static_cast<int32_t>(flags.value());
    }
    return FfiTypeLookup{reinterpret_cast<uintptr_t>(ty), 0, ty->isInterfaceBlock(),
                         ty->matches(*ctx.fTypes.fInvalid), {}};
}
uintptr_t host_invalid_type(void* c) {
    return reinterpret_cast<uintptr_t>(hc(c)->compiler->context().fTypes.fInvalid.get());
}
uintptr_t host_poison_type(void* c) {
    return reinterpret_cast<uintptr_t>(hc(c)->compiler->context().fTypes.fPoison.get());
}
uintptr_t host_array_type(void* c, uintptr_t baseH, int32_t count, FfiPosition pos) {
    auto* h = hc(c);
    const Context& ctx = h->compiler->context();
    const Type* base = reinterpret_cast<const Type*>(baseH);
    Position p = to_cpp_pos(pos);
    int converted = base->convertArraySize(ctx, p, p, count);
    if (!converted) return reinterpret_cast<uintptr_t>(ctx.fTypes.fPoison.get());
    return reinterpret_cast<uintptr_t>(h->compiler->symbolTable()->addArrayDimension(ctx, base, converted));
}
uintptr_t host_unsized_array_type(void* c, uintptr_t baseH, FfiPosition pos) {
    auto* h = hc(c);
    const Context& ctx = h->compiler->context();
    const Type* base = reinterpret_cast<const Type*>(baseH);
    if (!base->checkIfUsableInArray(ctx, to_cpp_pos(pos))) {
        return reinterpret_cast<uintptr_t>(ctx.fTypes.fPoison.get());
    }
    return reinterpret_cast<uintptr_t>(
            h->compiler->symbolTable()->addArrayDimension(ctx, base, Type::kUnsizedArray));
}
uintptr_t host_push_symbol_table(void* c) {
    raw_ptr<SymbolTable>& cur = hc(c)->compiler->context().fSymbolTable;
    auto st = std::make_unique<SymbolTable>(cur, cur->isBuiltin());
    cur = st.get();
    return take_ptr(std::move(st));
}
void host_pop_symbol_table(void* c) {
    raw_ptr<SymbolTable>& cur = hc(c)->compiler->context().fSymbolTable;
    cur = cur->fParent.get();
}
void host_free_symbol_table(void*, uintptr_t st) { own_ptr<SymbolTable>(st); }
void host_add_decl_params(void* c, uintptr_t declH, uintptr_t stH) {
    auto* decl = reinterpret_cast<FunctionDeclaration*>(declH);
    auto* st = reinterpret_cast<SymbolTable*>(stH);
    if (decl && st) {
        for (Variable* param : decl->parameters()) {
            st->addWithoutOwnership(hc(c)->compiler->context(), param);
        }
    }
}
void host_add_extension(void* c, FfiPosition pos, const uint8_t* np, size_t nl,
                        const uint8_t* bp, size_t bl) {
    if (auto ext = Extension::Convert(hc(c)->compiler->context(), to_cpp_pos(pos),
                                      sv_from_raw(np, nl), sv_from_raw(bp, bl))) {
        hc(c)->elements->push_back(std::move(ext));
    }
}
bool host_add_modifiers_decl(void* c, const FfiModifiers* mods) {
    auto decl = ModifiersDeclaration::Convert(hc(c)->compiler->context(), to_cpp_modifiers(*mods));
    if (!decl) return false;
    hc(c)->elements->push_back(std::move(decl));
    return true;
}
uintptr_t host_convert_func_decl(void* c, FfiPosition pos, const FfiModifiers* mods,
                                 const uint8_t* np, size_t nl, const uintptr_t* pp, size_t pl,
                                 FfiPosition startPos, uintptr_t retTypeH) {
    STArray<8, std::unique_ptr<Variable>> params;
    params.reserve_exact(static_cast<int>(pl));
    for (size_t i = 0; i < pl; ++i) params.push_back(own_ptr<Variable>(pp[i]));
    Modifiers cppMods = to_cpp_modifiers(*mods);
    return reinterpret_cast<uintptr_t>(FunctionDeclaration::Convert(
            hc(c)->compiler->context(), to_cpp_pos(pos), cppMods, sv_from_raw(np, nl),
            std::move(params), to_cpp_pos(startPos), reinterpret_cast<const Type*>(retTypeH)));
}
bool host_add_func_proto(void* c, uintptr_t declH) {
    auto* decl = reinterpret_cast<FunctionDeclaration*>(declH);
    if (!decl) return false;
    hc(c)->elements->push_back(std::make_unique<FunctionPrototype>(decl->fPosition, decl));
    return true;
}
bool host_define_func(void* c, FfiPosition pos, uintptr_t declH, uintptr_t bodyH) {
    auto* decl = reinterpret_cast<FunctionDeclaration*>(declH);
    auto block = own_ptr<Statement>(bodyH);
    if (!decl || !block) return false;
    SkASSERT(block->is<Block>());
    Position cppPos = to_cpp_pos(pos);
    block->fPosition = cppPos;
    auto fn = FunctionDefinition::Convert(hc(c)->compiler->context(), cppPos, *decl, std::move(block));
    if (!fn) return false;
    decl->setDefinition(fn.get());
    hc(c)->elements->push_back(std::move(fn));
    return true;
}
void host_add_global_var(void* c, FfiPosition pos, const FfiModifiers* mods, uintptr_t tyH,
                         FfiPosition namePos, const uint8_t* np, size_t nl, uintptr_t initH) {
    if (auto decl = VarDeclaration::Convert(
                hc(c)->compiler->context(), to_cpp_pos(pos), to_cpp_modifiers(*mods),
                *reinterpret_cast<const Type*>(tyH), to_cpp_pos(namePos), sv_from_raw(np, nl),
                VariableStorage::kGlobal, own_ptr<Expression>(initH))) {
        hc(c)->elements->push_back(std::make_unique<GlobalVarDeclaration>(std::move(decl)));
    }
}
uintptr_t host_convert_local_var(void* c, FfiPosition pos, const FfiModifiers* mods, uintptr_t tyH,
                                 FfiPosition namePos, const uint8_t* np, size_t nl, uintptr_t initH) {
    return take_ptr<Statement>(VarDeclaration::Convert(
            hc(c)->compiler->context(), to_cpp_pos(pos), to_cpp_modifiers(*mods),
            *reinterpret_cast<const Type*>(tyH), to_cpp_pos(namePos), sv_from_raw(np, nl),
            VariableStorage::kLocal, own_ptr<Expression>(initH)));
}
uintptr_t host_make_compound_stmt(void*, uintptr_t a, uintptr_t b) {
    return take_ptr(Block::MakeCompoundStatement(own_ptr<Statement>(a), own_ptr<Statement>(b)));
}
uintptr_t host_convert_struct(void* c, FfiPosition pos, const uint8_t* np, size_t nl,
                              const FfiParsedField* fp, size_t fl) {
    auto def = StructDefinition::Convert(hc(c)->compiler->context(), to_cpp_pos(pos),
                                         sv_from_raw(np, nl), convert_fields(*hc(c)->text, fp, fl));
    if (!def) return 0;
    const Type* ty = &def->type();
    hc(c)->elements->push_back(std::move(def));
    return reinterpret_cast<uintptr_t>(ty);
}
uintptr_t host_convert_param(void* c, FfiPosition pos, const FfiModifiers* mods, uintptr_t tyH,
                             FfiPosition namePos, const uint8_t* np, size_t nl, int8_t storage) {
    Modifiers m = to_cpp_modifiers(*mods);
    return take_ptr(Variable::Convert(hc(c)->compiler->context(), to_cpp_pos(pos), m.fPosition,
                                      m.fLayout, m.fFlags, reinterpret_cast<const Type*>(tyH),
                                      to_cpp_pos(namePos), sv_from_raw(np, nl),
                                      static_cast<VariableStorage>(storage)));
}
bool host_convert_interface_block(void* c, FfiPosition pos, const FfiModifiers* mods,
                                  const uint8_t* tnp, size_t tnl, const FfiParsedField* fp, size_t fl,
                                  const uint8_t* inp, size_t inl, int64_t arraySize) {
    auto ib = InterfaceBlock::Convert(hc(c)->compiler->context(), to_cpp_pos(pos),
                                      to_cpp_modifiers(*mods), sv_from_raw(tnp, tnl),
                                      convert_fields(*hc(c)->text, fp, fl),
                                      sv_from_raw(inp, inl), arraySize);
    if (!ib) return false;
    hc(c)->elements->push_back(std::move(ib));
    return true;
}
uintptr_t host_make_nop(void*) { return take_ptr(Nop::Make()); }
uintptr_t host_stmt_or_nop(void*, FfiPosition pos, uintptr_t stmtH) {
    auto stmt = own_ptr<Statement>(stmtH);
    if (!stmt) stmt = Nop::Make();
    Position p = to_cpp_pos(pos);
    if (p.valid() && !stmt->position().valid()) stmt->setPosition(p);
    return take_ptr(std::move(stmt));
}
uintptr_t host_make_block(void*, FfiPosition pos, const uintptr_t* sp, size_t sl,
                          int32_t kind, uintptr_t stH, bool forceReal) {
    StatementArray arr;
    arr.reserve_exact(static_cast<int>(sl));
    for (size_t i = 0; i < sl; ++i) arr.push_back(own_ptr<Statement>(sp[i]));
    auto k = static_cast<Block::Kind>(kind);
    return take_ptr(forceReal ? Block::MakeBlock(to_cpp_pos(pos), std::move(arr), k, own_ptr<SymbolTable>(stH))
                              : Block::Make(to_cpp_pos(pos), std::move(arr), k, own_ptr<SymbolTable>(stH)));
}
uintptr_t host_convert_if(void* c, FfiPosition pos, uintptr_t t, uintptr_t a, uintptr_t b) {
    return take_ptr(IfStatement::Convert(hc(c)->compiler->context(), to_cpp_pos(pos),
                                         own_ptr<Expression>(t), own_ptr<Statement>(a), own_ptr<Statement>(b)));
}
uintptr_t host_convert_do(void* c, FfiPosition pos, uintptr_t body, uintptr_t test) {
    return take_ptr(DoStatement::Convert(hc(c)->compiler->context(), to_cpp_pos(pos),
                                         own_ptr<Statement>(body), own_ptr<Expression>(test)));
}
uintptr_t host_convert_while(void* c, FfiPosition pos, uintptr_t test, uintptr_t body) {
    return take_ptr(ForStatement::ConvertWhile(hc(c)->compiler->context(), to_cpp_pos(pos),
                                               own_ptr<Expression>(test), own_ptr<Statement>(body)));
}
uintptr_t host_convert_for(void* c, FfiPosition pos, FfiForLoopPositions lp, uintptr_t initH,
                           uintptr_t testH, uintptr_t nextH, uintptr_t bodyH, uintptr_t stH) {
    ForLoopPositions flp{to_cpp_pos(lp.init_pos), to_cpp_pos(lp.condition_pos), to_cpp_pos(lp.next_pos)};
    return take_ptr(ForStatement::Convert(hc(c)->compiler->context(), to_cpp_pos(pos), flp,
                                          own_ptr<Statement>(initH), own_ptr<Expression>(testH),
                                          own_ptr<Expression>(nextH), own_ptr<Statement>(bodyH),
                                          own_ptr<SymbolTable>(stH)));
}
uintptr_t host_convert_switch(void* c, FfiPosition pos, uintptr_t valH, const uintptr_t* cvp,
                              const uintptr_t* cbp, size_t n, uintptr_t stH) {
    ExpressionArray vals;
    StatementArray blocks;
    vals.reserve_exact(static_cast<int>(n));
    blocks.reserve_exact(static_cast<int>(n));
    for (size_t i = 0; i < n; ++i) {
        vals.push_back(own_ptr<Expression>(cvp[i]));
        blocks.push_back(own_ptr<Statement>(cbp[i]));
    }
    return take_ptr(SwitchStatement::Convert(hc(c)->compiler->context(), to_cpp_pos(pos),
                                             own_ptr<Expression>(valH), std::move(vals),
                                             std::move(blocks), own_ptr<SymbolTable>(stH)));
}
uintptr_t host_make_return(void*, FfiPosition pos, uintptr_t e) {
    return take_ptr(ReturnStatement::Make(to_cpp_pos(pos), own_ptr<Expression>(e)));
}
uintptr_t host_make_break(void*, FfiPosition pos) { return take_ptr(BreakStatement::Make(to_cpp_pos(pos))); }
uintptr_t host_make_continue(void*, FfiPosition pos) { return take_ptr(ContinueStatement::Make(to_cpp_pos(pos))); }
uintptr_t host_convert_discard(void* c, FfiPosition pos) {
    return take_ptr(DiscardStatement::Convert(hc(c)->compiler->context(), to_cpp_pos(pos)));
}
uintptr_t host_convert_expr_stmt(void* c, uintptr_t e) {
    return take_ptr(ExpressionStatement::Convert(hc(c)->compiler->context(), own_ptr<Expression>(e)));
}
uintptr_t host_make_poison(void* c, FfiPosition pos) {
    return take_ptr(Poison::Make(to_cpp_pos(pos), hc(c)->compiler->context()));
}
uintptr_t host_expr_or_poison(void* c, FfiPosition pos, uintptr_t exprH) {
    auto expr = own_ptr<Expression>(exprH);
    Position p = to_cpp_pos(pos);
    if (!expr) expr = Poison::Make(p, hc(c)->compiler->context());
    SkASSERTF(!p.valid() || expr->position() == p,
              "expected expression position (%d-%d), but received (%d-%d)",
              p.startOffset(), p.endOffset(), expr->position().startOffset(), expr->position().endOffset());
    return take_ptr(std::move(expr));
}
FfiPosition host_expr_position(void*, uintptr_t h) {
    auto* e = reinterpret_cast<Expression*>(h);
    return e ? to_rs_pos(e->position()) : FfiPosition{-1, -1};
}
void host_set_expr_position(void*, uintptr_t h, FfiPosition pos) {
    if (auto* e = reinterpret_cast<Expression*>(h)) e->setPosition(to_cpp_pos(pos));
}
bool host_expr_is_poison(void*, uintptr_t h) {
    auto* e = reinterpret_cast<Expression*>(h);
    return e && e->is<Poison>();
}
bool host_expr_get_constant_int(void*, uintptr_t h, int64_t* out) {
    auto* e = reinterpret_cast<Expression*>(h);
    SKSL_INT val = 0;
    if (e && ConstantFolder::GetConstantInt(*e, &val)) {
        *out = val;
        return true;
    }
    return false;
}
uintptr_t host_instantiate_symbol_ref(void* c, const uint8_t* p, size_t n, FfiPosition pos) {
    return take_ptr(hc(c)->compiler->symbolTable()->instantiateSymbolRef(
            hc(c)->compiler->context(), sv_from_raw(p, n), to_cpp_pos(pos)));
}
uintptr_t host_make_int_literal(void* c, FfiPosition pos, int64_t v) {
    return take_ptr(Literal::MakeInt(hc(c)->compiler->context(), to_cpp_pos(pos), v));
}
uintptr_t host_make_float_literal(void* c, FfiPosition pos, float v) {
    return take_ptr(Literal::MakeFloat(hc(c)->compiler->context(), to_cpp_pos(pos), v));
}
uintptr_t host_make_bool_literal(void* c, FfiPosition pos, bool v) {
    return take_ptr(Literal::MakeBool(hc(c)->compiler->context(), to_cpp_pos(pos), v));
}
uintptr_t host_convert_binary(void* c, FfiPosition pos, uintptr_t l, uint8_t op, uintptr_t r) {
    return take_ptr(BinaryExpression::Convert(hc(c)->compiler->context(), to_cpp_pos(pos),
                                              own_ptr<Expression>(l), static_cast<Operator::Kind>(op),
                                              own_ptr<Expression>(r)));
}
uintptr_t host_convert_ternary(void* c, FfiPosition pos, uintptr_t t, uintptr_t a, uintptr_t b) {
    return take_ptr(TernaryExpression::Convert(hc(c)->compiler->context(), to_cpp_pos(pos),
                                               own_ptr<Expression>(t), own_ptr<Expression>(a),
                                               own_ptr<Expression>(b)));
}
uintptr_t host_convert_prefix(void* c, FfiPosition pos, uint8_t op, uintptr_t o) {
    return take_ptr(PrefixExpression::Convert(hc(c)->compiler->context(), to_cpp_pos(pos),
                                              static_cast<Operator::Kind>(op), own_ptr<Expression>(o)));
}
uintptr_t host_convert_postfix(void* c, FfiPosition pos, uintptr_t o, uint8_t op) {
    return take_ptr(PostfixExpression::Convert(hc(c)->compiler->context(), to_cpp_pos(pos),
                                               own_ptr<Expression>(o), static_cast<Operator::Kind>(op)));
}
uintptr_t host_convert_index(void* c, FfiPosition pos, uintptr_t b, uintptr_t i) {
    return take_ptr(IndexExpression::Convert(hc(c)->compiler->context(), to_cpp_pos(pos),
                                             own_ptr<Expression>(b), own_ptr<Expression>(i)));
}
uintptr_t host_convert_swizzle_or_field(void* c, FfiPosition pos, uintptr_t baseH,
                                        const uint8_t* mp, size_t ml, FfiPosition maskPos) {
    auto base = own_ptr<Expression>(baseH);
    std::string_view mask = sv_from_raw(mp, ml);
    Position p = to_cpp_pos(pos);
    if (!base->type().isVector() && !base->type().isScalar()) {
        return take_ptr(FieldAccess::Convert(hc(c)->compiler->context(), p, std::move(base), mask));
    }
    return take_ptr(Swizzle::Convert(hc(c)->compiler->context(), p, to_cpp_pos(maskPos),
                                     std::move(base), mask));
}
uintptr_t host_convert_call(void* c, FfiPosition pos, uintptr_t baseH, const uintptr_t* ap, size_t al) {
    ExpressionArray args;
    args.reserve_exact(static_cast<int>(al));
    for (size_t i = 0; i < al; ++i) args.push_back(own_ptr<Expression>(ap[i]));
    return take_ptr(FunctionCall::Convert(hc(c)->compiler->context(), to_cpp_pos(pos),
                                          own_ptr<Expression>(baseH), std::move(args)));
}
void host_free_expr(void*, uintptr_t h) { own_ptr<Expression>(h); }
void host_free_stmt(void*, uintptr_t h) { own_ptr<Statement>(h); }
void host_free_var(void*, uintptr_t h) { own_ptr<Variable>(h); }

static constexpr FfiParserHostVTable kParserHostVTable = {
    host_lexer_next, host_lexer_checkpoint, host_lexer_rewind, host_report_error,
    host_push_checkpoint, host_accept_checkpoint, host_rewind_checkpoint,
    host_set_required_sksl_version, host_is_builtin_type, host_is_type, host_resolve_type,
    host_invalid_type, host_poison_type, host_array_type, host_unsized_array_type,
    host_push_symbol_table, host_pop_symbol_table, host_free_symbol_table, host_add_decl_params,
    host_add_extension, host_add_modifiers_decl, host_convert_func_decl, host_add_func_proto,
    host_define_func, host_add_global_var, host_convert_local_var, host_make_compound_stmt,
    host_convert_struct, host_convert_param, host_convert_interface_block, host_make_nop,
    host_stmt_or_nop, host_make_block, host_convert_if, host_convert_do, host_convert_while,
    host_convert_for, host_convert_switch, host_make_return, host_make_break, host_make_continue,
    host_convert_discard, host_convert_expr_stmt, host_make_poison, host_expr_or_poison,
    host_expr_position, host_set_expr_position, host_expr_is_poison, host_expr_get_constant_int,
    host_instantiate_symbol_ref, host_make_int_literal, host_make_float_literal,
    host_make_bool_literal, host_convert_binary, host_convert_ternary, host_convert_prefix,
    host_convert_postfix, host_convert_index, host_convert_swizzle_or_field, host_convert_call,
    host_free_expr, host_free_stmt, host_free_var,
};

}  // namespace

Parser::Parser(Compiler* compiler,
               const ProgramSettings& settings,
               ProgramKind kind,
               std::unique_ptr<std::string> text)
        : fCompiler(*compiler)
        , fSettings(settings)
        , fKind(kind)
        , fText(std::move(text))
        , fPushback(Token::Kind::TK_NONE, /*offset=*/-1, /*length=*/-1) {
    fLexer.start(*fText);
}

Parser::~Parser() = default;

SymbolTable* Parser::symbolTable() { return fCompiler.symbolTable(); }

std::string_view Parser::text(Token token) {
    return std::string_view(fText->data() + token.fOffset, token.fLength);
}

Position Parser::position(Token t) {
    return t.fOffset >= 0 ? Position::Range(t.fOffset, t.fOffset + t.fLength) : Position();
}

std::unique_ptr<Program> Parser::programInheritingFrom(const SkSL::Module*) {
    this->declarations();
    if (fCompiler.errorReporter().errorCount() == 0) {
        return fCompiler.releaseProgram(std::move(fText), std::move(fProgramElements));
    }
    fProgramElements.clear();
    return nullptr;
}

std::unique_ptr<SkSL::Module> Parser::moduleInheritingFrom(const SkSL::Module* parentModule) {
    this->declarations();
    this->symbolTable()->takeOwnershipOfString(std::move(*fText));
    auto result = std::make_unique<SkSL::Module>();
    result->fParent = parentModule;
    result->fSymbols = std::move(fCompiler.fGlobalSymbols);
    result->fElements = std::move(fProgramElements);
    result->fModuleType = fCompiler.context().fConfig->fModuleType;
    return result;
}

void Parser::declarations() {
    fEncounteredFatalError = false;
    ParserHostCtx ctx{&fCompiler, &fLexer, fText.get(), &fProgramElements, {}};
    bool fatal = false;
    skia_rs_sksl_parser_parse_declarations(skia_rs_sksl::sv_ptr(*fText),
                                           fText->size(),
                                           static_cast<int8_t>(fKind),
                                           &kParserHostVTable,
                                           &ctx,
                                           &fatal);
    fEncounteredFatalError = fatal;
}

}  // namespace SkSL
