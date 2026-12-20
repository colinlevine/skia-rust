/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 3 Module P3.5 C++/Rust FFI bridge (Part 2 of 2):
// Replaces 10 C++ files:
//   src/sksl/analysis/SkSLCanExitWithoutReturningValue.cpp
//   src/sksl/analysis/SkSLCheckProgramStructure.cpp
//   src/sksl/analysis/SkSLCheckSymbolTableCorrectness.cpp
//   src/sksl/analysis/SkSLFinalizationChecks.cpp
//   src/sksl/analysis/SkSLGetLoopControlFlowInfo.cpp
//   src/sksl/analysis/SkSLGetLoopUnrollInfo.cpp
//   src/sksl/analysis/SkSLGetReturnComplexity.cpp
//   src/sksl/analysis/SkSLProgramUsage.cpp
//   src/sksl/analysis/SkSLSpecialization.cpp
//   src/sksl/analysis/SkSLSwitchCaseContainsExit.cpp

#include "include/core/SkSpan.h"
#include "include/core/SkTypes.h"
#include "include/private/SkAssert.h"
#include "include/private/SkTArray.h"
#include "src/core/SkTHash.h"
#include "src/sksl/SkSLAnalysis.h"
#include "src/sksl/SkSLBuiltinTypes.h"
#include "src/sksl/SkSLConstantFolder.h"
#include "src/sksl/SkSLContext.h"
#include "src/sksl/SkSLDefines.h"
#include "src/sksl/SkSLErrorReporter.h"
#include "src/sksl/SkSLModule.h"
#include "src/sksl/SkSLOperator.h"
#include "src/sksl/SkSLPosition.h"
#include "src/sksl/SkSLProgramSettings.h"
#include "src/sksl/analysis/SkSLNoOpErrorReporter.h"
#include "src/sksl/analysis/SkSLProgramUsage.h"
#include "src/sksl/analysis/SkSLProgramVisitor.h"
#include "src/sksl/analysis/SkSLSpecialization.h"
#include "src/sksl/ir/SkSLBinaryExpression.h"
#include "src/sksl/ir/SkSLBlock.h"
#include "src/sksl/ir/SkSLDoStatement.h"
#include "src/sksl/ir/SkSLExpression.h"
#include "src/sksl/ir/SkSLFieldAccess.h"
#include "src/sksl/ir/SkSLForStatement.h"
#include "src/sksl/ir/SkSLFunctionCall.h"
#include "src/sksl/ir/SkSLFunctionDeclaration.h"
#include "src/sksl/ir/SkSLFunctionDefinition.h"
#include "src/sksl/ir/SkSLIRNode.h"
#include "src/sksl/ir/SkSLIfStatement.h"
#include "src/sksl/ir/SkSLInterfaceBlock.h"
#include "src/sksl/ir/SkSLLayout.h"
#include "src/sksl/ir/SkSLModifierFlags.h"
#include "src/sksl/ir/SkSLModifiersDeclaration.h"
#include "src/sksl/ir/SkSLPostfixExpression.h"
#include "src/sksl/ir/SkSLPrefixExpression.h"
#include "src/sksl/ir/SkSLProgram.h"
#include "src/sksl/ir/SkSLProgramElement.h"
#include "src/sksl/ir/SkSLStatement.h"
#include "src/sksl/ir/SkSLStructDefinition.h"
#include "src/sksl/ir/SkSLSwitchCase.h"
#include "src/sksl/ir/SkSLSwitchStatement.h"
#include "src/sksl/ir/SkSLSymbol.h"
#include "src/sksl/ir/SkSLSymbolTable.h"
#include "src/sksl/ir/SkSLType.h"
#include "src/sksl/ir/SkSLVarDeclarations.h"
#include "src/sksl/ir/SkSLVariable.h"
#include "src/sksl/ir/SkSLVariableReference.h"
#include "src/utils/SkBitSet.h"

#include "src/rust_bridge/gen/skia_rs_sksl_analysis.h"

#include <bit>
#include <cstddef>
#include <cstdint>
#include <deque>
#include <limits>
#include <memory>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

#ifndef SKIA_RS_SKSL_ANALYSIS_TYPEKEY_DEFINED
#define SKIA_RS_SKSL_ANALYSIS_TYPEKEY_DEFINED
struct TypeKey {
    uintptr_t resolved_id;
    int32_t array_columns;
    bool is_array;
    uint8_t pad[3];
};
#endif

struct StmtNode {
    int32_t kind;
    bool is_scope;
    bool is_default;
    uint8_t pad[2];
    uint32_t first_child;
    uint32_t child_count;
};

struct LoopUnrollInput {
    int32_t loop_termination_limit;
    bool has_init;
    bool init_is_var_decl;
    bool init_base_type_is_number;
    bool init_base_type_is_integer;
    bool init_base_type_is_float;
    bool init_has_value;
    bool init_const_ok;
    uint8_t pad0;
    int32_t init_array_size;
    double init_const_value;
    bool has_test;
    bool test_is_binary;
    bool test_left_is_loop_index;
    uint8_t test_op;
    bool test_right_const_ok;
    uint8_t pad1[3];
    double test_right_const_value;
    bool has_next;
    bool next_target_is_loop_index;
    uint8_t next_op;
    bool next_right_const_ok;
    int32_t next_kind;
    double next_right_const_value;
    bool body_writes_to_index;
    bool index_component_is_float;
    uint8_t pad2[6];
};

struct UsageEvent {
    uintptr_t id;
    int32_t count;
    int8_t kind;
    int8_t ref_kind;
    bool has_init_value;
    uint8_t pad;
};
static_assert(sizeof(UsageEvent) == sizeof(uintptr_t) + 8);

struct VarUsageDelta {
    uintptr_t var_id;
    int32_t var_exists_delta;
    int32_t read_delta;
    int32_t write_delta;
    int32_t pad;
};

struct SymbolCountDelta {
    uintptr_t symbol_id;
    int32_t count_delta;
    int32_t pad;
};

struct VarCountEntry {
    uintptr_t var_id;
    SkSL::ProgramUsage::VariableCounts counts;
    int32_t pad;
};

struct SymbolCountEntry {
    uintptr_t symbol_id;
    int32_t count;
    int32_t pad;
};

struct SpecializedExpr {
    uintptr_t expr_ptr;
    TypeKey type_key;
    TypeKey base_type_key;
    uintptr_t var_id;
    int32_t field_index;
    bool is_field_access;
    uint8_t pad[3];
};

struct SpecCallArg {
    SpecializedExpr expr;
    uintptr_t param_var_id;
    int8_t arg_base_storage;
    bool is_eligible_arg;
    bool param_matches;
    uint8_t pad[5];
};

struct SpecCallSite {
    uintptr_t call_stable_ptr;
    uint32_t callee_func_idx;
    uint32_t first_arg;
    uint32_t arg_count;
    uint32_t pad;
};

struct SpecFunction {
    uintptr_t decl_ptr;
    uint32_t first_call;
    uint32_t call_count;
    bool is_main;
    bool has_any_matching_param;
    uint8_t pad[6];
};

struct SpecMapEntry {
    uintptr_t func_decl_ptr;
    uintptr_t param_var_id;
    uintptr_t expr_ptr;
    int32_t specialization_index;
    int32_t pad;
};

struct SpecCallMapEntry {
    uintptr_t call_stable_ptr;
    int32_t parent_spec_index;
    int32_t target_spec_index;
};

namespace {

#if defined(SK_BUILD_FOR_FUZZER)
static constexpr int32_t kLoopTerminationLimit = 257;
#else
static constexpr int32_t kLoopTerminationLimit = 100000;
#endif

using SkiaRsTypeKey = TypeKey;
using SkiaRsStmtNode = StmtNode;
using SkiaRsLoopUnrollInput = LoopUnrollInput;
using SkiaRsLoopUnrollResult = LoopUnrollResult;
using SkiaRsCallGraphFunc = FfiCallGraphFunc;
using SkiaRsFinalizationEvent = FfiFinalizationEvent;
using SkiaRsSymTableEvent = FfiSymTableEvent;
using SkiaRsUsageEvent = UsageEvent;
using SkiaRsVarUsageDelta = VarUsageDelta;
using SkiaRsSymbolCountDelta = SymbolCountDelta;
using SkiaRsVarCountEntry = VarCountEntry;
using SkiaRsSymbolCountEntry = SymbolCountEntry;
using SkiaRsSpecializedExpr = SpecializedExpr;
using SkiaRsSpecCallArg = SpecCallArg;
using SkiaRsSpecCallSite = SpecCallSite;
using SkiaRsSpecFunction = SpecFunction;
using SkiaRsSpecMapEntry = SpecMapEntry;
using SkiaRsSpecCallMapEntry = SpecCallMapEntry;

// ============================================================================
// Helpers: StmtArena & TypeKey
// ============================================================================

struct StmtArena {
    std::vector<SkiaRsStmtNode> nodes;
    std::vector<uint32_t> children;

    void clear() {
        nodes.clear();
        children.clear();
    }

    void trimToCap() {
        constexpr size_t kMaxRetained = 4096;
        if (nodes.capacity() > kMaxRetained) {
            std::vector<SkiaRsStmtNode>().swap(nodes);
        } else {
            nodes.clear();
        }
        if (children.capacity() > kMaxRetained) {
            std::vector<uint32_t>().swap(children);
        } else {
            children.clear();
        }
    }

    uint32_t serialize(const SkSL::Statement& s) {
        using SK = SkSL::StatementKind;
        SkiaRsStmtNode node{};
        node.kind = static_cast<int32_t>(s.kind());

        constexpr size_t kSmallCap = 8;
        uint32_t smallKids[kSmallCap];
        size_t smallCount = 0;
        std::vector<uint32_t> largeKids;
        auto pushKid = [&](uint32_t childIdx) {
            if (!largeKids.empty()) {
                largeKids.push_back(childIdx);
            } else if (smallCount < kSmallCap) {
                smallKids[smallCount++] = childIdx;
            } else {
                largeKids.reserve(kSmallCap * 2);
                largeKids.insert(largeKids.end(), smallKids, smallKids + smallCount);
                largeKids.push_back(childIdx);
            }
        };

        switch (s.kind()) {
            case SK::kBreak:
            case SK::kContinue:
            case SK::kDiscard:
            case SK::kExpression:
            case SK::kNop:
            case SK::kReturn:
            case SK::kVarDeclaration:
                break;

            case SK::kBlock: {
                const auto& blk = s.as<SkSL::Block>();
                node.is_scope = blk.isScope();
                if (blk.children().size() > static_cast<int>(kSmallCap)) {
                    largeKids.reserve(blk.children().size());
                }
                for (const auto& c : blk.children()) {
                    if (c) {
                        pushKid(this->serialize(*c));
                    }
                }
                break;
            }
            case SK::kSwitchCase: {
                const auto& sc = s.as<SkSL::SwitchCase>();
                node.is_default = sc.isDefault();
                if (sc.statement()) {
                    pushKid(this->serialize(*sc.statement()));
                }
                break;
            }
            case SK::kDo: {
                const auto& d = s.as<SkSL::DoStatement>();
                if (d.statement()) {
                    pushKid(this->serialize(*d.statement()));
                }
                break;
            }
            case SK::kFor: {
                const auto& f = s.as<SkSL::ForStatement>();
                if (f.initializer()) {
                    pushKid(this->serialize(*f.initializer()));
                }
                if (f.statement()) {
                    pushKid(this->serialize(*f.statement()));
                }
                break;
            }
            case SK::kIf: {
                const auto& i = s.as<SkSL::IfStatement>();
                if (i.ifTrue()) {
                    pushKid(this->serialize(*i.ifTrue()));
                }
                if (i.ifFalse()) {
                    pushKid(this->serialize(*i.ifFalse()));
                }
                break;
            }
            case SK::kSwitch: {
                const auto& sw = s.as<SkSL::SwitchStatement>();
                if (sw.caseBlock()) {
                    pushKid(this->serialize(*sw.caseBlock()));
                }
                break;
            }
            default:
                SkUNREACHABLE;
        }

        node.first_child = static_cast<uint32_t>(children.size());
        if (!largeKids.empty()) {
            node.child_count = static_cast<uint32_t>(largeKids.size());
            children.insert(children.end(), largeKids.begin(), largeKids.end());
        } else {
            node.child_count = static_cast<uint32_t>(smallCount);
            children.insert(children.end(), smallKids, smallKids + smallCount);
        }

        uint32_t idx = static_cast<uint32_t>(nodes.size());
        nodes.push_back(node);
        return idx;
    }
};

struct StmtArenaTlsSlot {
    StmtArena arena;
    bool inUse = false;
};

static StmtArenaTlsSlot& tls_stmt_arena_slot() {
    thread_local StmtArenaTlsSlot slot;
    return slot;
}

class ScopedStmtArena {
public:
    ScopedStmtArena() {
        StmtArenaTlsSlot& slot = tls_stmt_arena_slot();
        if (!slot.inUse) {
            slot.inUse = true;
            fArena = &slot.arena;
            fFromTls = true;
            fArena->clear();
        } else {
            fArena = &fFallback;
            fFromTls = false;
        }
    }

    ~ScopedStmtArena() {
        if (fFromTls) {
            fArena->trimToCap();
            tls_stmt_arena_slot().inUse = false;
        }
    }

    StmtArena* operator->() { return fArena; }

private:
    StmtArena* fArena = nullptr;
    bool fFromTls = false;
    StmtArena fFallback;
};

#ifndef SKIA_RS_U_anonymous_SkiaRsTypeKey_anonymous_make_type_key__0c3a56
#define SKIA_RS_U_anonymous_SkiaRsTypeKey_anonymous_make_type_key__0c3a56
static SkiaRsTypeKey make_type_key(const SkSL::Type& type) {
    const SkSL::Type& resolved = type.resolve();
    if (resolved.isArray()) {
        return SkiaRsTypeKey{
            reinterpret_cast<uintptr_t>(&resolved.componentType().resolve()),
            static_cast<int32_t>(resolved.columns()),
            true,
            {0, 0, 0},
        };
    }
    return SkiaRsTypeKey{
        reinterpret_cast<uintptr_t>(&resolved),
        0,
        false,
        {0, 0, 0},
    };
}
#endif

// ============================================================================
// ProgramUsage event collector & delta applier
// ============================================================================

static void apply_usage_events(SkSL::ProgramUsage* usage,
                               const SkiaRsUsageEvent* events,
                               size_t count,
                               int32_t delta) {
    if (count == 0) {
        return;
    }
    auto cb = [](void* rawCtx,
                 const SkiaRsVarUsageDelta* vars, size_t varCount,
                 const SkiaRsSymbolCountDelta* calls, size_t callCount,
                 const SkiaRsSymbolCountDelta* structs, size_t structCount) {
        auto* u = static_cast<SkSL::ProgramUsage*>(rawCtx);
        for (size_t i = 0; i < varCount; ++i) {
            const auto* var = reinterpret_cast<const SkSL::Variable*>(vars[i].var_id);
            auto& counts = u->fVariableCounts[var];
            counts.fVarExists += vars[i].var_exists_delta;
            counts.fRead += vars[i].read_delta;
            counts.fWrite += vars[i].write_delta;
            SkASSERT(counts.fVarExists >= 0 && counts.fVarExists <= 1);
            SkASSERT(counts.fRead >= 0 && counts.fWrite >= 0);
        }
        for (size_t i = 0; i < callCount; ++i) {
            const auto* sym = reinterpret_cast<const SkSL::Symbol*>(calls[i].symbol_id);
            int& c = u->fCallCounts[sym];
            c += calls[i].count_delta;
            SkASSERT(c >= 0);
        }
        for (size_t i = 0; i < structCount; ++i) {
            const auto* sym = reinterpret_cast<const SkSL::Symbol*>(structs[i].symbol_id);
            int& c = u->fStructCounts[sym];
            c += structs[i].count_delta;
            SkASSERT(c >= 0);
        }
    };

    skia_rs_sksl_analysis_compute_usage_deltas(events, count, delta, cb, usage);
}

class UsageEventCollector : public SkSL::ProgramVisitor {
public:
    UsageEventCollector(SkSL::ProgramUsage* usage, int32_t delta)
            : fUsage(usage), fDelta(delta) {}

    bool visitProgramElement(const SkSL::ProgramElement& pe) override {
        if (pe.is<SkSL::FunctionDefinition>()) {
            for (const SkSL::Variable* param :
                 pe.as<SkSL::FunctionDefinition>().declaration().parameters()) {
                this->emitEvent(SkiaRsUsageEvent{
                    reinterpret_cast<uintptr_t>(param),
                    1,
                    /*ParamDecl=*/0,
                    0,
                    false,
                    0,
                });
                this->visitType(param->type());
            }
        } else if (pe.is<SkSL::InterfaceBlock>()) {
            const SkSL::Variable* var = pe.as<SkSL::InterfaceBlock>().var();
            this->emitEvent(SkiaRsUsageEvent{
                reinterpret_cast<uintptr_t>(var),
                1,
                /*InterfaceBlockVar=*/1,
                0,
                false,
                0,
            });
            this->visitType(var->type());
        } else if (pe.is<SkSL::StructDefinition>()) {
            this->visitStructFields(pe.as<SkSL::StructDefinition>().type());
        }
        return INHERITED::visitProgramElement(pe);
    }

    bool visitStatement(const SkSL::Statement& s) override {
        if (s.is<SkSL::VarDeclaration>()) {
            const SkSL::VarDeclaration& vd = s.as<SkSL::VarDeclaration>();
            const SkSL::Variable* var = vd.var();
            this->emitEvent(SkiaRsUsageEvent{
                reinterpret_cast<uintptr_t>(var),
                1,
                /*VarDecl=*/2,
                0,
                vd.value() != nullptr,
                0,
            });
            this->visitType(var->type());
        }
        return INHERITED::visitStatement(s);
    }

    bool visitExpression(const SkSL::Expression& e) override {
        this->visitType(e.type());
        if (e.is<SkSL::FunctionCall>()) {
            const SkSL::FunctionDeclaration* f = &e.as<SkSL::FunctionCall>().function();
            this->emitEvent(SkiaRsUsageEvent{
                reinterpret_cast<uintptr_t>(f),
                1,
                /*FunctionCall=*/3,
                0,
                false,
                0,
            });
        } else if (e.is<SkSL::VariableReference>()) {
            const SkSL::VariableReference& ref = e.as<SkSL::VariableReference>();
            this->emitEvent(SkiaRsUsageEvent{
                reinterpret_cast<uintptr_t>(ref.variable()),
                1,
                /*VariableRef=*/4,
                static_cast<int8_t>(ref.refKind()),
                false,
                0,
            });
        }
        return INHERITED::visitExpression(e);
    }

    void visitType(const SkSL::Type& raw) {
        const SkSL::Type* t = &raw;
        while (t->isArray()) {
            t = &t->componentType();
        }
        if (t->isStruct()) {
            if (t == fLastStructType) {
                ++fLastStructCount;
            } else {
                if (fLastStructType) {
                    fStructTypeUses[fLastStructType] += fLastStructCount;
                }
                fLastStructType = t;
                fLastStructCount = 1;
            }
        }
    }

    void visitStructFields(const SkSL::Type& t) {
        fStructDefUses[&t] += 1;
    }

    void finish() {
        this->emitStructUses();
        this->flush();
    }

    using ProgramVisitor::visitProgramElement;
    using ProgramVisitor::visitStatement;

private:
    static constexpr size_t kBatchSize = 1024;

    void emitEvent(SkiaRsUsageEvent ev) {
        if (ev.kind == /*FunctionCall=*/3 && fBufCount > 0) {
            SkiaRsUsageEvent& prev = fBuf[fBufCount - 1];
            if (prev.kind == 3 && prev.id == ev.id &&
                prev.count <= std::numeric_limits<int32_t>::max() - ev.count) {
                prev.count += ev.count;
                return;
            }
        }
        if (fBufCount == kBatchSize) {
            this->flush();
        }
        fBuf[fBufCount++] = ev;
    }

    void flush() {
        if (fBufCount > 0) {
            apply_usage_events(fUsage, fBuf, fBufCount, fDelta);
            fBufCount = 0;
        }
    }

    void emitStructUses() {
        if (!fLastStructType && fStructTypeUses.empty() && fStructDefUses.empty()) {
            return;
        }

        // Fast path: single struct type visited directly, no struct definitions.
        // If it contains no nested struct fields, avoid all DAG/map allocations.
        if (fLastStructType && fStructTypeUses.empty() && fStructDefUses.empty()) {
            bool hasNestedStruct = false;
            for (const SkSL::Field& f : fLastStructType->fields()) {
                const SkSL::Type* ft = f.fType;
                while (ft->isArray()) {
                    ft = &ft->componentType();
                }
                if (ft->isStruct()) {
                    hasNestedStruct = true;
                    break;
                }
            }
            if (!hasNestedStruct) {
                this->emitEvent(SkiaRsUsageEvent{
                    reinterpret_cast<uintptr_t>(fLastStructType),
                    fLastStructCount,
                    /*StructUse=*/5,
                    0,
                    false,
                    0,
                });
                fLastStructType = nullptr;
                fLastStructCount = 0;
                return;
            }
        }

        if (fLastStructType) {
            fStructTypeUses[fLastStructType] += fLastStructCount;
            fLastStructType = nullptr;
            fLastStructCount = 0;
        }

        struct StructEdge {
            uint32_t childIdx;
            int32_t mult;
        };
        struct StructNode {
            const SkSL::Type* type;
            uint32_t firstEdge;
            uint32_t edgeCount;
            int32_t totalCount;
            int32_t expandCount;
        };

        skia_private::THashMap<const SkSL::Type*, uint32_t> nodeMap;
        std::vector<StructNode> nodes;
        std::vector<StructEdge> edges;
        std::vector<uint32_t> postOrder;

        auto dfs = [&](auto&& self, const SkSL::Type* s) -> uint32_t {
            if (uint32_t* found = nodeMap.find(s)) {
                return *found;
            }
            uint32_t myIdx = static_cast<uint32_t>(nodes.size());
            nodeMap.set(s, myIdx);
            nodes.push_back(StructNode{s, 0, 0, 0, 0});

            std::vector<std::pair<const SkSL::Type*, int32_t>> directChildren;
            for (const SkSL::Field& f : s->fields()) {
                const SkSL::Type* ft = f.fType;
                while (ft->isArray()) {
                    ft = &ft->componentType();
                }
                if (ft->isStruct()) {
                    if (!directChildren.empty() && directChildren.back().first == ft) {
                        directChildren.back().second += 1;
                    } else {
                        directChildren.emplace_back(ft, 1);
                    }
                }
            }

            for (const auto& [childType, mult] : directChildren) {
                (void)mult;
                self(self, childType);
            }

            uint32_t firstEdge = static_cast<uint32_t>(edges.size());
            for (const auto& [childType, mult] : directChildren) {
                uint32_t childIdx = *nodeMap.find(childType);
                edges.push_back(StructEdge{childIdx, mult});
            }
            nodes[myIdx].firstEdge = firstEdge;
            nodes[myIdx].edgeCount = static_cast<uint32_t>(directChildren.size());
            postOrder.push_back(myIdx);
            return myIdx;
        };

        for (const auto& [s, cnt] : fStructTypeUses) {
            uint32_t idx = dfs(dfs, s);
            nodes[idx].totalCount += cnt;
            nodes[idx].expandCount += cnt;
        }
        for (const auto& [s, cnt] : fStructDefUses) {
            uint32_t idx = dfs(dfs, s);
            nodes[idx].expandCount += cnt;
        }

        // Propagate transitive struct-use multiplicities in topological order (outer -> inner).
        for (size_t i = postOrder.size(); i-- > 0;) {
            const StructNode& n = nodes[postOrder[i]];
            int32_t exp = n.expandCount;
            if (exp != 0) {
                for (uint32_t e = n.firstEdge; e < n.firstEdge + n.edgeCount; ++e) {
                    const StructEdge& edge = edges[e];
                    int32_t add = exp * edge.mult;
                    nodes[edge.childIdx].totalCount += add;
                    nodes[edge.childIdx].expandCount += add;
                }
            }
        }

        for (const StructNode& n : nodes) {
            if (n.totalCount != 0) {
                this->emitEvent(SkiaRsUsageEvent{
                    reinterpret_cast<uintptr_t>(n.type),
                    n.totalCount,
                    /*StructUse=*/5,
                    0,
                    false,
                    0,
                });
            }
        }
    }

    SkSL::ProgramUsage* fUsage;
    int32_t fDelta;
    SkiaRsUsageEvent fBuf[kBatchSize];
    size_t fBufCount = 0;
    const SkSL::Type* fLastStructType = nullptr;
    int32_t fLastStructCount = 0;
    skia_private::THashMap<const SkSL::Type*, int32_t> fStructTypeUses;
    skia_private::THashMap<const SkSL::Type*, int32_t> fStructDefUses;
    using INHERITED = ProgramVisitor;
};

}  // namespace

namespace SkSL {

// ============================================================================
// 1. Control Flow Passes
// ============================================================================

bool Analysis::CanExitWithoutReturningValue(const FunctionDeclaration& funcDecl,
                                            const Statement& body) {
    if (funcDecl.returnType().isVoid()) {
        return skia_rs_sksl_analysis_can_exit_without_returning_value(
            true, nullptr, 0, nullptr, 0, 0);
    }
    ScopedStmtArena arena;
    uint32_t root = arena->serialize(body);
    return skia_rs_sksl_analysis_can_exit_without_returning_value(
        false,
        arena->nodes.data(), arena->nodes.size(),
        arena->children.data(), arena->children.size(),
        root);
}

Analysis::LoopControlFlowInfo Analysis::GetLoopControlFlowInfo(const Statement& stmt) {
    ScopedStmtArena arena;
    uint32_t root = arena->serialize(stmt);
    return std::bit_cast<Analysis::LoopControlFlowInfo>(
        skia_rs_sksl_analysis_get_loop_control_flow_info(
            arena->nodes.data(), arena->nodes.size(),
            arena->children.data(), arena->children.size(),
            root));
}

bool Analysis::SwitchCaseContainsUnconditionalExit(const Statement& stmt) {
    ScopedStmtArena arena;
    uint32_t root = arena->serialize(stmt);
    return skia_rs_sksl_analysis_switch_case_contains_exit(
        arena->nodes.data(), arena->nodes.size(),
        arena->children.data(), arena->children.size(),
        root, /*conditional_exits=*/false);
}

bool Analysis::SwitchCaseContainsConditionalExit(const Statement& stmt) {
    ScopedStmtArena arena;
    uint32_t root = arena->serialize(stmt);
    return skia_rs_sksl_analysis_switch_case_contains_exit(
        arena->nodes.data(), arena->nodes.size(),
        arena->children.data(), arena->children.size(),
        root, /*conditional_exits=*/true);
}

Analysis::ReturnComplexity Analysis::GetReturnComplexity(const FunctionDefinition& funcDef) {
    ScopedStmtArena arena;
    uint32_t root = arena->serialize(*funcDef.body());
    int32_t raw = skia_rs_sksl_analysis_get_return_complexity(
        arena->nodes.data(), arena->nodes.size(),
        arena->children.data(), arena->children.size(),
        root);
    return static_cast<ReturnComplexity>(raw);
}

// ============================================================================
// 2. GetLoopUnrollInfo
// ============================================================================

std::unique_ptr<LoopUnrollInfo> Analysis::GetLoopUnrollInfo(
    const Context& context,
    Position loopPos,
    const ForLoopPositions& positions,
    const Statement* loopInitializer,
    std::unique_ptr<Expression>* loopTest,
    const Expression* loopNext,
    const Statement* loopStatement,
    ErrorReporter* errorPtr) {
    NoOpErrorReporter unused;
    ErrorReporter& errors = errorPtr ? *errorPtr : unused;

    SkiaRsLoopUnrollInput input{};
    input.loop_termination_limit = kLoopTerminationLimit;

    const Variable* indexVar = nullptr;
    if (loopInitializer) {
        input.has_init = true;
        if (loopInitializer->is<VarDeclaration>()) {
            input.init_is_var_decl = true;
            const VarDeclaration& initDecl = loopInitializer->as<VarDeclaration>();
            input.init_base_type_is_number = initDecl.baseType().isNumber();
            input.init_base_type_is_integer = initDecl.baseType().isInteger();
            input.init_base_type_is_float = initDecl.baseType().isFloat();
            input.init_array_size = initDecl.arraySize();
            if (initDecl.value()) {
                input.init_has_value = true;
                double startVal = 0.0;
                if (ConstantFolder::GetConstantValue(*initDecl.value(), &startVal)) {
                    input.init_const_ok = true;
                    input.init_const_value = startVal;
                }
            }
            indexVar = initDecl.var();
            input.index_component_is_float = indexVar->type().componentType().isFloat();
        }
    }

    auto is_loop_index = [&](const std::unique_ptr<Expression>& expr) -> bool {
        return indexVar != nullptr && expr && expr->is<VariableReference>() &&
               expr->as<VariableReference>().variable() == indexVar;
    };

    const BinaryExpression* cond = nullptr;
    if (loopTest && *loopTest) {
        input.has_test = true;
        if (loopTest->get()->is<BinaryExpression>()) {
            input.test_is_binary = true;
            cond = &loopTest->get()->as<BinaryExpression>();
            input.test_left_is_loop_index = is_loop_index(cond->left());
            input.test_op = static_cast<uint8_t>(cond->getOperator().kind());
            double endVal = 0.0;
            if (ConstantFolder::GetConstantValue(*cond->right(), &endVal)) {
                input.test_right_const_ok = true;
                input.test_right_const_value = endVal;
            }
        }
    }

    if (loopNext) {
        input.has_next = true;
        input.next_kind = static_cast<int32_t>(loopNext->kind());
        switch (loopNext->kind()) {
            case Expression::Kind::kBinary: {
                const BinaryExpression& next = loopNext->as<BinaryExpression>();
                input.next_target_is_loop_index = is_loop_index(next.left());
                input.next_op = static_cast<uint8_t>(next.getOperator().kind());
                double deltaVal = 0.0;
                if (ConstantFolder::GetConstantValue(*next.right(), &deltaVal)) {
                    input.next_right_const_ok = true;
                    input.next_right_const_value = deltaVal;
                }
                break;
            }
            case Expression::Kind::kPrefix: {
                const PrefixExpression& next = loopNext->as<PrefixExpression>();
                input.next_target_is_loop_index = is_loop_index(next.operand());
                input.next_op = static_cast<uint8_t>(next.getOperator().kind());
                break;
            }
            case Expression::Kind::kPostfix: {
                const PostfixExpression& next = loopNext->as<PostfixExpression>();
                input.next_target_is_loop_index = is_loop_index(next.operand());
                input.next_op = static_cast<uint8_t>(next.getOperator().kind());
                break;
            }
            default:
                break;
        }
    }

    if (indexVar && loopStatement) {
        input.body_writes_to_index =
            Analysis::StatementWritesToVariable(*loopStatement, *indexVar);
    }

    SkiaRsLoopUnrollResult res = skia_rs_sksl_analysis_get_loop_unroll_info(&input);

    // Apply float `!=` rewrite even if count >= kLoopTerminationLimit (exact C++ order).
    if (res.rewrite_neq_op != 0 && loopTest && cond) {
        Operator::Kind op = static_cast<Operator::Kind>(res.rewrite_neq_op);
        *loopTest = BinaryExpression::Make(
            context, cond->fPosition, cond->left()->clone(), op, cond->right()->clone());
    }

    if (!res.ok) {
        Position pos = loopPos;
        switch (res.error_pos) {
            case 1: pos = positions.initPosition.valid() ? positions.initPosition : loopPos; break;
            case 2: pos = loopInitializer->fPosition; break;
            case 3: pos = positions.conditionPosition.valid() ? positions.conditionPosition : loopPos; break;
            case 4: pos = loopTest->get()->fPosition; break;
            case 5: pos = positions.nextPosition.valid() ? positions.nextPosition : loopPos; break;
            case 6: pos = loopNext->fPosition; break;
            case 7: pos = loopStatement->fPosition; break;
            case 8: pos = loopPos; break;
            default: break;
        }
        size_t msgLen = 0;
        const uint8_t* msgPtr =
            skia_rs_sksl_analysis_loop_unroll_error_message(res.error_code, &msgLen);
        errors.error(pos, std::string_view(reinterpret_cast<const char*>(msgPtr), msgLen));
        return nullptr;
    }

    auto loopInfo = std::make_unique<LoopUnrollInfo>();
    loopInfo->fIndex = indexVar;
    loopInfo->fStart = res.start;
    loopInfo->fDelta = res.delta;
    loopInfo->fCount = res.count;
    return loopInfo;
}

// ============================================================================
// 3. CheckProgramStructure
// ============================================================================

bool Analysis::CheckProgramStructure(const Program& program) {
    const Context& context = *program.fContext;

    skia_private::THashMap<const FunctionDefinition*, uint32_t> defToIdx;
    std::vector<const FunctionDefinition*> funcDefs;
    std::vector<uint32_t> ownedRoots;

    auto internFuncDef = [&](const FunctionDefinition* def) -> uint32_t {
        if (uint32_t* found = defToIdx.find(def)) {
            return *found;
        }
        uint32_t idx = static_cast<uint32_t>(funcDefs.size());
        defToIdx.set(def, idx);
        funcDefs.push_back(def);
        return idx;
    };

    for (const std::unique_ptr<ProgramElement>& element : program.fOwnedElements) {
        if (element->is<FunctionDefinition>()) {
            uint32_t idx = internFuncDef(&element->as<FunctionDefinition>());
            ownedRoots.push_back(idx);
        }
    }

    std::deque<std::string> ownedDescs;
    std::vector<SkiaRsCallGraphFunc> cgFuncs;
    std::vector<uint32_t> allCallees;

    class CalleeCollector : public ProgramVisitor {
    public:
        CalleeCollector(const std::function<uint32_t(const FunctionDefinition*)>& intern,
                        std::vector<uint32_t>& callees)
                : fIntern(intern), fCallees(callees) {}

        bool visitExpression(const Expression& expr) override {
            if (expr.is<FunctionCall>()) {
                const FunctionDeclaration& decl = expr.as<FunctionCall>().function();
                if (decl.definition() && !decl.isIntrinsic()) {
                    uint32_t idx = fIntern(decl.definition());
                    if (!fHasLast || idx != fLastCallee) {
                        if (!fSeen.contains(idx)) {
                            fSeen.add(idx);
                            fCallees.push_back(idx);
                        }
                        fLastCallee = idx;
                        fHasLast = true;
                    }
                }
            }
            return INHERITED::visitExpression(expr);
        }

        using ProgramVisitor::visitProgramElement;

    private:
        const std::function<uint32_t(const FunctionDefinition*)>& fIntern;
        std::vector<uint32_t>& fCallees;
        skia_private::THashSet<uint32_t> fSeen;
        uint32_t fLastCallee = 0;
        bool fHasLast = false;
        using INHERITED = ProgramVisitor;
    };

    std::function<uint32_t(const FunctionDefinition*)> internFn = internFuncDef;
    for (size_t i = 0; i < funcDefs.size(); ++i) {
        const FunctionDefinition* def = funcDefs[i];
        ownedDescs.push_back(def->declaration().description());
        const std::string& desc = ownedDescs.back();

        uint32_t firstCallee = static_cast<uint32_t>(allCallees.size());
        CalleeCollector collector(internFn, allCallees);
        collector.visitProgramElement(*def);
        uint32_t calleeCount = static_cast<uint32_t>(allCallees.size()) - firstCallee;

        cgFuncs.push_back(SkiaRsCallGraphFunc{
            reinterpret_cast<const uint8_t*>(desc.data()),
            desc.size(),
            firstCallee,
            calleeCount,
        });
    }

    struct ErrCtx {
        const Context* context;
        const std::vector<const FunctionDefinition*>* funcDefs;
    };
    ErrCtx errCtx{&context, &funcDefs};

    auto errCb = [](void* rawCtx, uint32_t funcIdx, const uint8_t* msgPtr, size_t msgLen) {
        auto* ctx = static_cast<ErrCtx*>(rawCtx);
        ctx->context->fErrors->error(
            (*ctx->funcDefs)[funcIdx]->fPosition,
            std::string_view(reinterpret_cast<const char*>(msgPtr), msgLen));
    };

    skia_rs_sksl_analysis_check_program_structure(
        cgFuncs.data(), cgFuncs.size(),
        allCallees.data(), allCallees.size(),
        ownedRoots.data(), ownedRoots.size(),
        errCb, &errCtx);

    return true;
}

// ============================================================================
// 4. DoFinalizationChecks & CheckSymbolTableCorrectness
// ============================================================================

void Analysis::DoFinalizationChecks(const Program& program) {
    const Context& context = *program.fContext;
    const ProgramUsage& usage = *program.usage();

    class EventCollector : public ProgramVisitor {
    public:
        EventCollector(const Context& c, const ProgramUsage& u) : fContext(c), fUsage(u) {}

        uint32_t addPos(Position p) {
            uint32_t idx = static_cast<uint32_t>(fPositions.size());
            fPositions.push_back(p);
            return idx;
        }

        bool visitProgramElement(const ProgramElement& pe) override {
            switch (pe.kind()) {
                case ProgramElement::Kind::kGlobalVar: {
                    const VarDeclaration& decl = pe.as<GlobalVarDeclaration>().varDeclaration();
                    std::string_view name = decl.var()->name();
                    SkiaRsFinalizationEvent ev{};
                    ev.event_kind = 0;
                    ev.pos_index = this->addPos(decl.fPosition);
                    ev.str1_ptr = reinterpret_cast<const uint8_t*>(name.data());
                    ev.str1_len = name.size();
                    ev.slot_count = decl.var()->type().slotCount();
                    fEvents.push_back(ev);
                    break;
                }
                case ProgramElement::Kind::kInterfaceBlock: {
                    const InterfaceBlock& block = pe.as<InterfaceBlock>();
                    const Variable* var = block.var();
                    SkiaRsFinalizationEvent ev{};
                    ev.event_kind = 1;
                    ev.pos_index = this->addPos(block.fPosition);
                    ev.i0 = var->layout().fSet;
                    ev.i1 = var->layout().fBinding;
                    fEvents.push_back(ev);
                    break;
                }
                case ProgramElement::Kind::kFunction: {
                    const FunctionDeclaration& funcDecl = pe.as<FunctionDefinition>().declaration();
                    std::string_view funcName = funcDecl.name();
                    for (const Variable* param : funcDecl.parameters()) {
                        std::string_view paramName = param->name();
                        SkiaRsFinalizationEvent ev{};
                        ev.event_kind = 2;
                        ev.pos_index = this->addPos(param->fPosition);
                        ev.str1_ptr = reinterpret_cast<const uint8_t*>(funcName.data());
                        ev.str1_len = funcName.size();
                        ev.str2_ptr = reinterpret_cast<const uint8_t*>(paramName.data());
                        ev.str2_len = paramName.size();
                        ev.i0 = static_cast<int32_t>(param->modifierFlags().value());
                        ev.i1 = static_cast<int32_t>(fUsage.get(*param).fWrite);
                        fEvents.push_back(ev);
                    }
                    break;
                }
                case ProgramElement::Kind::kModifiers: {
                    const ModifiersDeclaration& d = pe.as<ModifiersDeclaration>();
                    SkiaRsFinalizationEvent ev{};
                    ev.event_kind = 3;
                    ev.pos_index = this->addPos(d.fPosition);
                    ev.i0 = d.layout().fLocalSizeX;
                    ev.i1 = d.layout().fLocalSizeY;
                    ev.i2 = d.layout().fLocalSizeZ;
                    fEvents.push_back(ev);
                    break;
                }
                default:
                    break;
            }
            return INHERITED::visitProgramElement(pe);
        }

        bool visitExpression(const Expression& expr) override {
            if (expr.is<FunctionCall>()) {
                const FunctionDeclaration& decl = expr.as<FunctionCall>().function();
                if (!(decl.isBuiltin() || (decl.definition() != nullptr))) {
                    SkiaRsFinalizationEvent ev{};
                    ev.event_kind = 4;
                    ev.pos_index = this->addPos(expr.fPosition);
                    ev.i0 = static_cast<int32_t>(expr.kind());
                    ev.flag0 = false;
                    fOwnedStrings.push_back(decl.description());
                    const std::string& s = fOwnedStrings.back();
                    ev.str1_ptr = reinterpret_cast<const uint8_t*>(s.data());
                    ev.str1_len = s.size();
                    fEvents.push_back(ev);
                }
            } else if (expr.kind() == Expression::Kind::kFunctionReference ||
                       expr.kind() == Expression::Kind::kMethodReference ||
                       expr.kind() == Expression::Kind::kTypeReference) {
                SkDEBUGFAIL("invalid reference-expr, should have been reported by coerce()");
                SkiaRsFinalizationEvent ev{};
                ev.event_kind = 4;
                ev.pos_index = this->addPos(expr.fPosition);
                ev.i0 = static_cast<int32_t>(expr.kind());
                fEvents.push_back(ev);
            } else if (expr.type().matches(*fContext.fTypes.fInvalid)) {
                SkiaRsFinalizationEvent ev{};
                ev.event_kind = 4;
                ev.pos_index = this->addPos(expr.fPosition);
                ev.i0 = static_cast<int32_t>(expr.kind());
                ev.flag1 = true;
                fEvents.push_back(ev);
            }
            return INHERITED::visitExpression(expr);
        }

        using ProgramVisitor::visitProgramElement;

        std::vector<Position> fPositions;
        std::vector<SkiaRsFinalizationEvent> fEvents;
        std::deque<std::string> fOwnedStrings;

    private:
        const Context& fContext;
        const ProgramUsage& fUsage;
        using INHERITED = ProgramVisitor;
    };

    EventCollector collector(context, usage);
    for (const std::unique_ptr<ProgramElement>& element : program.fOwnedElements) {
        collector.visitProgramElement(*element);
    }

    struct ErrCtx {
        const Context* context;
        const std::vector<Position>* positions;
    };
    ErrCtx errCtx{&context, &collector.fPositions};

    auto errCb = [](void* rawCtx, uint32_t posIdx, const uint8_t* msgPtr, size_t msgLen) {
        auto* ctx = static_cast<ErrCtx*>(rawCtx);
        Position pos = (posIdx == std::numeric_limits<uint32_t>::max())
                           ? Position()
                           : (*ctx->positions)[posIdx];
        ctx->context->fErrors->error(
            pos, std::string_view(reinterpret_cast<const char*>(msgPtr), msgLen));
    };

    skia_rs_sksl_analysis_do_finalization_checks(
        static_cast<int8_t>(program.fConfig->fKind),
        collector.fEvents.data(),
        collector.fEvents.size(),
        errCb,
        &errCtx);
}

void Analysis::CheckSymbolTableCorrectness(const Program& program) {
    const Context& context = *program.fContext;

    std::vector<uintptr_t> rootSyms;
    program.fSymbols->foreach([&](std::string_view, const Symbol* sym) {
        rootSyms.push_back(reinterpret_cast<uintptr_t>(sym));
    });

    class SymEventCollector : public ProgramVisitor {
    public:
        bool visitStatement(const Statement& stmt) override {
            SymbolTable* pushedTable = nullptr;
            if (stmt.is<Block>()) {
                pushedTable = stmt.as<Block>().symbolTable();
            } else if (stmt.is<ForStatement>()) {
                pushedTable = stmt.as<ForStatement>().symbols();
            }

            if (pushedTable) {
                uint32_t firstSym = static_cast<uint32_t>(fScopeSyms.size());
                pushedTable->foreach([&](std::string_view, const Symbol* sym) {
                    fScopeSyms.push_back(reinterpret_cast<uintptr_t>(sym));
                });
                uint32_t symCount = static_cast<uint32_t>(fScopeSyms.size()) - firstSym;
                fEvents.push_back(SkiaRsSymTableEvent{
                    /*PushScope=*/0, 0, 0, firstSym, symCount, nullptr, 0,
                });
            }

            if (stmt.is<VarDeclaration>()) {
                const VarDeclaration& vd = stmt.as<VarDeclaration>();
                uint32_t posIdx = static_cast<uint32_t>(fPositions.size());
                fPositions.push_back(vd.position());
                std::string_view name = vd.var()->name();
                fEvents.push_back(SkiaRsSymTableEvent{
                    /*CheckVarDecl=*/1,
                    posIdx,
                    reinterpret_cast<uintptr_t>(vd.var()),
                    0,
                    0,
                    reinterpret_cast<const uint8_t*>(name.data()),
                    name.size(),
                });
            }

            bool res = INHERITED::visitStatement(stmt);

            if (pushedTable) {
                fEvents.push_back(SkiaRsSymTableEvent{/*PopScope=*/2, 0, 0, 0, 0, nullptr, 0});
            }
            return res;
        }

        bool visitExpression(const Expression&) override { return false; }

        using ProgramVisitor::visitProgramElement;

        std::vector<Position> fPositions;
        std::vector<uintptr_t> fScopeSyms;
        std::vector<SkiaRsSymTableEvent> fEvents;

    private:
        using INHERITED = ProgramVisitor;
    };

    SymEventCollector collector;
    for (const std::unique_ptr<ProgramElement>& pe : program.fOwnedElements) {
        collector.visitProgramElement(*pe);
    }

    struct ErrCtx {
        const Context* context;
        const std::vector<Position>* positions;
    };
    ErrCtx errCtx{&context, &collector.fPositions};

    auto errCb = [](void* rawCtx, uint32_t posIdx, const uint8_t* msgPtr, size_t msgLen) {
        auto* ctx = static_cast<ErrCtx*>(rawCtx);
        ctx->context->fErrors->error(
            (*ctx->positions)[posIdx],
            std::string_view(reinterpret_cast<const char*>(msgPtr), msgLen));
    };

    skia_rs_sksl_analysis_check_symbol_table_correctness(
        rootSyms.data(), rootSyms.size(),
        collector.fEvents.data(), collector.fEvents.size(),
        collector.fScopeSyms.data(), collector.fScopeSyms.size(),
        errCb, &errCtx);
}

// ============================================================================
// 5. ProgramUsage
// ============================================================================

std::unique_ptr<ProgramUsage> Analysis::GetUsage(const Program& program) {
    auto usage = std::make_unique<ProgramUsage>();
    UsageEventCollector collector(usage.get(), /*delta=*/+1);
    collector.visit(program);
    collector.finish();
    return usage;
}

std::unique_ptr<ProgramUsage> Analysis::GetUsage(const Module& module) {
    auto usage = std::make_unique<ProgramUsage>();
    UsageEventCollector collector(usage.get(), /*delta=*/+1);
    for (const Module* m = &module; m != nullptr; m = m->fParent) {
        for (const std::unique_ptr<ProgramElement>& element : m->fElements) {
            collector.visitProgramElement(*element);
        }
    }
    collector.finish();
    return usage;
}

ProgramUsage::VariableCounts ProgramUsage::get(const Variable& v) const {
    const VariableCounts* counts = fVariableCounts.find(&v);
    SkASSERT(counts);
    return *counts;
}

bool ProgramUsage::isDead(const Variable& v) const {
    VariableCounts counts = this->get(v);
    return skia_rs_sksl_analysis_program_usage_is_dead(
        static_cast<int32_t>(v.modifierFlags().value()),
        v.type().componentType().isOpaque(),
        v.initialValue() != nullptr,
        std::bit_cast<::VariableCounts>(counts));
}

int ProgramUsage::get(const FunctionDeclaration& f) const {
    const int* count = fCallCounts.find(&f);
    return count ? *count : 0;
}

void ProgramUsage::add(const Expression* expr) {
    UsageEventCollector collector(this, /*delta=*/+1);
    collector.visitExpression(*expr);
    collector.finish();
}

void ProgramUsage::add(const Statement* stmt) {
    UsageEventCollector collector(this, /*delta=*/+1);
    collector.visitStatement(*stmt);
    collector.finish();
}

void ProgramUsage::add(const ProgramElement& element) {
    UsageEventCollector collector(this, /*delta=*/+1);
    collector.visitProgramElement(element);
    collector.finish();
}

void ProgramUsage::remove(const Expression* expr) {
    UsageEventCollector collector(this, /*delta=*/-1);
    collector.visitExpression(*expr);
    collector.finish();
}

void ProgramUsage::remove(const Statement* stmt) {
    UsageEventCollector collector(this, /*delta=*/-1);
    collector.visitStatement(*stmt);
    collector.finish();
}

void ProgramUsage::remove(const ProgramElement& element) {
    UsageEventCollector collector(this, /*delta=*/-1);
    collector.visitProgramElement(element);
    collector.finish();
}

bool ProgramUsage::operator==(const ProgramUsage& that) const {
    auto snapshotVars = [](const ProgramUsage& u) {
        std::vector<SkiaRsVarCountEntry> out;
        out.reserve(u.fVariableCounts.count());
        for (const auto& [var, counts] : u.fVariableCounts) {
            out.push_back(SkiaRsVarCountEntry{reinterpret_cast<uintptr_t>(var), counts, 0});
        }
        return out;
    };
    auto snapshotSyms = [](const skia_private::THashMap<const Symbol*, int>& m) {
        std::vector<SkiaRsSymbolCountEntry> out;
        out.reserve(m.count());
        for (const auto& [sym, count] : m) {
            out.push_back(SkiaRsSymbolCountEntry{reinterpret_cast<uintptr_t>(sym), count, 0});
        }
        return out;
    };

    auto aVars = snapshotVars(*this);
    auto aCalls = snapshotSyms(this->fCallCounts);
    auto aStructs = snapshotSyms(this->fStructCounts);
    auto bVars = snapshotVars(that);
    auto bCalls = snapshotSyms(that.fCallCounts);
    auto bStructs = snapshotSyms(that.fStructCounts);

    return skia_rs_sksl_analysis_program_usage_equals(
        aVars.data(), aVars.size(),
        aCalls.data(), aCalls.size(),
        aStructs.data(), aStructs.size(),
        bVars.data(), bVars.size(),
        bCalls.data(), bCalls.size(),
        bStructs.data(), bStructs.size());
}

// ============================================================================
// 6. Specialization
// ============================================================================

namespace Analysis {

void FindFunctionsToSpecialize(const Program& program,
                               SpecializationInfo* info,
                               const ParameterMatchesFn& parameterMatchesFn) {
    bool anyMatchingParam = false;
    for (const ProgramElement* elem : program.elements()) {
        if (elem->is<FunctionDefinition>()) {
            const FunctionDeclaration& decl = elem->as<FunctionDefinition>().declaration();
            for (const Variable* param : decl.parameters()) {
                if (parameterMatchesFn(*param)) {
                    anyMatchingParam = true;
                    break;
                }
            }
            if (anyMatchingParam) {
                break;
            }
        }
    }
    if (!anyMatchingParam) {
        return;
    }

    skia_private::THashMap<const FunctionDeclaration*, uint32_t> declToIdx;
    std::vector<const FunctionDefinition*> funcDefs;

    for (const ProgramElement* elem : program.elements()) {
        if (elem->is<FunctionDefinition>()) {
            const auto* def = &elem->as<FunctionDefinition>();
            uint32_t idx = static_cast<uint32_t>(funcDefs.size());
            declToIdx.set(&def->declaration(), idx);
            funcDefs.push_back(def);
        }
    }

    std::vector<SkiaRsSpecFunction> specFuncs;
    specFuncs.reserve(funcDefs.size());
    std::vector<SkiaRsSpecCallSite> callSites;
    std::vector<SkiaRsSpecCallArg> callArgs;

    class CallCollector : public ProgramVisitor {
    public:
        CallCollector(const skia_private::THashMap<const FunctionDeclaration*, uint32_t>& declToIdx,
                      const ParameterMatchesFn& paramMatchesFn,
                      std::vector<SkiaRsSpecCallSite>& sites,
                      std::vector<SkiaRsSpecCallArg>& args)
                : fDeclToIdx(declToIdx)
                , fParamMatchesFn(paramMatchesFn)
                , fSites(sites)
                , fArgs(args) {}

        bool visitExpression(const Expression& expr) override {
            if (expr.is<FunctionCall>()) {
                const FunctionCall& call = expr.as<FunctionCall>();
                const FunctionDeclaration& decl = call.function();
                if (!decl.isIntrinsic()) {
                    uint32_t calleeIdx = std::numeric_limits<uint32_t>::max();
                    if (const uint32_t* found = fDeclToIdx.find(&decl)) {
                        calleeIdx = *found;
                    }
                    uint32_t firstArg = static_cast<uint32_t>(fArgs.size());
                    const int numParams = decl.parameters().size();
                    SkASSERT(call.arguments().size() == numParams);

                    for (int i = 0; i < numParams; ++i) {
                        const Expression& arg = *call.arguments()[i];
                        const Variable* param = decl.parameters()[i];
                        SkiaRsSpecCallArg specArg{};
                        specArg.param_var_id = reinterpret_cast<uintptr_t>(param);
                        specArg.expr.expr_ptr = reinterpret_cast<uintptr_t>(&arg);
                        specArg.expr.type_key = make_type_key(arg.type());

                        const Variable* argBase = nullptr;
                        if (arg.is<VariableReference>()) {
                            argBase = arg.as<VariableReference>().variable();
                            specArg.is_eligible_arg = true;
                            specArg.expr.is_field_access = false;
                            specArg.expr.var_id = reinterpret_cast<uintptr_t>(argBase);
                        } else if (arg.is<FieldAccess>() &&
                                   arg.as<FieldAccess>().base()->is<VariableReference>()) {
                            const FieldAccess& fa = arg.as<FieldAccess>();
                            argBase = fa.base()->as<VariableReference>().variable();
                            specArg.is_eligible_arg = true;
                            specArg.expr.is_field_access = true;
                            specArg.expr.field_index = fa.fieldIndex();
                            specArg.expr.base_type_key = make_type_key(fa.base()->type());
                            specArg.expr.var_id = reinterpret_cast<uintptr_t>(argBase);
                        }

                        if (specArg.is_eligible_arg) {
                            SkASSERT(argBase);
                            specArg.arg_base_storage = static_cast<int8_t>(argBase->storage());
                            specArg.param_matches = fParamMatchesFn(*param);
                        }
                        fArgs.push_back(specArg);
                    }

                    fSites.push_back(SkiaRsSpecCallSite{
                        reinterpret_cast<uintptr_t>(call.stablePointer()),
                        calleeIdx,
                        firstArg,
                        static_cast<uint32_t>(numParams),
                        0,
                    });
                }
            }
            return INHERITED::visitExpression(expr);
        }

        using ProgramVisitor::visitProgramElement;

    private:
        const skia_private::THashMap<const FunctionDeclaration*, uint32_t>& fDeclToIdx;
        const ParameterMatchesFn& fParamMatchesFn;
        std::vector<SkiaRsSpecCallSite>& fSites;
        std::vector<SkiaRsSpecCallArg>& fArgs;
        using INHERITED = ProgramVisitor;
    };

    for (const FunctionDefinition* def : funcDefs) {
        const FunctionDeclaration& decl = def->declaration();
        bool hasAnyMatching = false;
        if (!decl.isMain()) {
            for (const Variable* param : decl.parameters()) {
                if (parameterMatchesFn(*param)) {
                    hasAnyMatching = true;
                    break;
                }
            }
        }

        uint32_t firstCall = static_cast<uint32_t>(callSites.size());
        CallCollector collector(declToIdx, parameterMatchesFn, callSites, callArgs);
        collector.visitProgramElement(*def);
        uint32_t callCount = static_cast<uint32_t>(callSites.size()) - firstCall;

        specFuncs.push_back(SkiaRsSpecFunction{
            reinterpret_cast<uintptr_t>(&decl),
            firstCall,
            callCount,
            decl.isMain(),
            hasAnyMatching,
            {0, 0, 0, 0, 0, 0},
        });
    }

    auto outCb = [](void* rawCtx,
                    const uintptr_t* mapFuncDecls,
                    const uint32_t* mapFuncSpecCounts,
                    size_t mapFuncCount,
                    const SkiaRsSpecMapEntry* mapEntries,
                    size_t mapEntryCount,
                    const SkiaRsSpecCallMapEntry* callMapEntries,
                    size_t callMapEntryCount) {
        auto* outInfo = static_cast<SpecializationInfo*>(rawCtx);
        for (size_t i = 0; i < mapFuncCount; ++i) {
            const auto* decl = reinterpret_cast<const FunctionDeclaration*>(mapFuncDecls[i]);
            Specializations& specs = outInfo->fSpecializationMap[decl];
            specs.resize(static_cast<int>(mapFuncSpecCounts[i]));
        }
        for (size_t i = 0; i < mapEntryCount; ++i) {
            const auto& e = mapEntries[i];
            const auto* decl = reinterpret_cast<const FunctionDeclaration*>(e.func_decl_ptr);
            const auto* param = reinterpret_cast<const Variable*>(e.param_var_id);
            const auto* expr = reinterpret_cast<const Expression*>(e.expr_ptr);
            outInfo->fSpecializationMap[decl][e.specialization_index][param] = expr;
        }
        for (size_t i = 0; i < callMapEntryCount; ++i) {
            const auto& c = callMapEntries[i];
            SpecializedCallKey key{
                reinterpret_cast<const FunctionCall*>(c.call_stable_ptr),
                c.parent_spec_index,
            };
            outInfo->fSpecializedCallMap[key] = c.target_spec_index;
        }
    };

    bool ok = skia_rs_sksl_analysis_find_functions_to_specialize(
        specFuncs.data(), specFuncs.size(),
        callSites.data(), callSites.size(),
        callArgs.data(), callArgs.size(),
        outCb, info);
    if (!ok) {
        SK_ABORT("Specialization requires a uniform or parameter variable");
    }
}

SpecializationIndex FindSpecializationIndexForCall(const FunctionCall& call,
                                                   const SpecializationInfo& info,
                                                   SpecializationIndex parentSpecializationIndex) {
    std::vector<SkiaRsSpecCallMapEntry> entries;
    entries.reserve(info.fSpecializedCallMap.count());
    for (const auto& [key, val] : info.fSpecializedCallMap) {
        entries.push_back(SkiaRsSpecCallMapEntry{
            reinterpret_cast<uintptr_t>(key.fStablePointer),
            key.fParentSpecializationIndex,
            val,
        });
    }
    return skia_rs_sksl_analysis_find_specialization_index_for_call(
        entries.data(), entries.size(),
        reinterpret_cast<uintptr_t>(call.stablePointer()),
        parentSpecializationIndex);
}

SkBitSet FindSpecializedParametersForFunction(const FunctionDeclaration& func,
                                              const SpecializationInfo& info) {
    const SkSpan<Variable* const> funcParams = func.parameters();
    SkBitSet result(funcParams.size());
    if (const Specializations* specializations = info.fSpecializationMap.find(&func)) {
        if (!specializations->empty()) {
            const Analysis::SpecializedParameters& specializedParams = specializations->front();
            std::vector<uintptr_t> funcParamIds;
            funcParamIds.reserve(funcParams.size());
            for (const Variable* p : funcParams) {
                funcParamIds.push_back(reinterpret_cast<uintptr_t>(p));
            }
            std::vector<uintptr_t> firstSpecIds;
            firstSpecIds.reserve(specializedParams.count());
            for (const auto& [param, expr] : specializedParams) {
                (void)expr;
                firstSpecIds.push_back(reinterpret_cast<uintptr_t>(param));
            }
            std::unique_ptr<bool[]> outBits(new bool[funcParams.size()]());
            skia_rs_sksl_analysis_find_specialized_parameters_for_function(
                funcParamIds.data(), funcParamIds.size(),
                firstSpecIds.data(), firstSpecIds.size(),
                outBits.get());
            for (size_t i = 0; i < funcParams.size(); ++i) {
                if (outBits[i]) {
                    result.set(i);
                }
            }
        }
    }
    return result;
}

void GetParameterMappingsForFunction(const FunctionDeclaration& func,
                                     const SpecializationInfo& info,
                                     SpecializationIndex specializationIndex,
                                     const ParameterMappingCallback& callback) {
    if (specializationIndex == Analysis::kUnspecialized) {
        return;
    }
    if (const Specializations* specializations = info.fSpecializationMap.find(&func)) {
        const Analysis::SpecializedParameters& specializedParams =
            specializations->at(specializationIndex);
        const SkSpan<Variable* const> funcParams = func.parameters();

        std::vector<uintptr_t> funcParamIds;
        funcParamIds.reserve(funcParams.size());
        for (const Variable* p : funcParams) {
            funcParamIds.push_back(reinterpret_cast<uintptr_t>(p));
        }

        std::vector<uintptr_t> bindingParams;
        std::vector<uintptr_t> bindingExprs;
        bindingParams.reserve(specializedParams.count());
        bindingExprs.reserve(specializedParams.count());
        for (const auto& [param, expr] : specializedParams) {
            bindingParams.push_back(reinterpret_cast<uintptr_t>(param));
            bindingExprs.push_back(reinterpret_cast<uintptr_t>(expr));
        }

        auto cb = [](void* rawCtx, int32_t paramIdx, uintptr_t paramId, uintptr_t exprPtr) {
            const auto* fn = static_cast<const ParameterMappingCallback*>(rawCtx);
            (*fn)(paramIdx,
                  reinterpret_cast<const Variable*>(paramId),
                  reinterpret_cast<const Expression*>(exprPtr));
        };

        skia_rs_sksl_analysis_get_parameter_mappings_for_function(
            specializationIndex,
            funcParamIds.data(), funcParamIds.size(),
            bindingParams.data(), bindingExprs.data(), bindingParams.size(),
            cb, const_cast<ParameterMappingCallback*>(&callback));
    }
}

}  // namespace Analysis

}  // namespace SkSL
