/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 3 Module P3.6 C++/Rust FFI bridge (Part 2 of 2 — `skia_sksl_tracing_sources`):
// Replaces 1 C++ file:
//   src/sksl/tracing/SkSLDebugTracePlayer.cpp

#include "include/core/SkRefCnt.h"
#include "include/core/SkTypes.h"
#include "src/sksl/ir/SkSLType.h"
#include "src/sksl/tracing/SkSLDebugTracePlayer.h"
#include "src/sksl/tracing/SkSLDebugTracePriv.h"
#include "src/utils/SkBitSet.h"

#include "src/rust_bridge/gen/skia_rs_sksl_transform.h"

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <unordered_set>
#include <utility>
#include <vector>

struct PlayerSlot {
    int32_t value;
    int32_t scope;
    size_t write_time;
};

struct SlotMeta {
    int32_t group_index;
    int32_t fn_return_value;
    int8_t number_kind;
    uint8_t pad[3];
};

struct StackFrameHeader {
    int32_t function;
    int32_t line;
};

struct LineCountEntry {
    int32_t line;
    int32_t count;
};

namespace {

using SkiaRsPlayerSlot = PlayerSlot;
using SkiaRsSlotMeta = SlotMeta;
using SkiaRsStackFrameHeader = StackFrameHeader;
using SkiaRsLineCountEntry = LineCountEntry;
using SkiaRsPlayerStateOut = FfiPlayerStateOut;

enum SkiaRsPlayerStepMode : int32_t {
    kStep = 0,
    kStepOver = 1,
    kStepOut = 2,
    kRun = 3,
    kTidyOnly = 4,
    kExecuteSingle = 5,
};

// ============================================================================
// BitSet & metadata conversion helpers
// ============================================================================

std::vector<SkiaRsSlotMeta> build_slot_meta(const SkSL::DebugTracePriv* trace) {
    std::vector<SkiaRsSlotMeta> meta;
    if (!trace) {
        return meta;
    }
    meta.reserve(trace->fSlotInfo.size());
    for (const SkSL::SlotDebugInfo& info : trace->fSlotInfo) {
        meta.push_back(SkiaRsSlotMeta{
                info.groupIndex,
                info.fnReturnValue,
                static_cast<int8_t>(info.numberKind),
                {0, 0, 0},
        });
    }
    return meta;
}

void pack_bitset(const SkBitSet& bs, uint8_t* dst, size_t nslots) {
    size_t nbytes = (nslots + 7) / 8;
    std::fill_n(dst, nbytes, uint8_t{0});
    bs.forEachSetIndex([&](int idx) {
        if (idx >= 0 && static_cast<size_t>(idx) < nslots) {
            dst[idx / 8] |= static_cast<uint8_t>(1u << (idx % 8));
        }
    });
}

SkBitSet unpack_bitset(const uint8_t* src, size_t srcLen, size_t nslots) {
    SkBitSet bs(nslots);
    for (size_t i = 0; i < nslots; ++i) {
        size_t byteIdx = i / 8;
        if (byteIdx < srcLen && (src[byteIdx] & (1u << (i % 8))) != 0) {
            bs.set(i);
        }
    }
    return bs;
}

void copy_var_data_cb(void* ctx, const ::VariableData* ptr, size_t len) {
    auto* out = static_cast<std::vector<SkSL::SkSLDebugTracePlayer::VariableData>*>(ctx);
    if (ptr && len > 0) {
        const auto* v = reinterpret_cast<const SkSL::SkSLDebugTracePlayer::VariableData*>(ptr);
        out->assign(v, v + len);
    } else {
        out->clear();
    }
}

void copy_i32_vec_cb(void* ctx, const int32_t* ptr, size_t len) {
    auto* out = static_cast<std::vector<int>*>(ctx);
    if (ptr && len > 0) {
        out->assign(ptr, ptr + len);
    } else {
        out->clear();
    }
}

}  // namespace

namespace SkSL {

namespace {

// Helper to apply Rust state snapshot back into C++ SkSLDebugTracePlayer members.
struct PlayerWriteback {
    size_t* fCursor;
    int* fScope;
    void* fSlotsPtr;  // std::vector<SkSLDebugTracePlayer::Slot>*
    void* fStackPtr;  // std::vector<SkSLDebugTracePlayer::StackFrame>*
    std::optional<SkBitSet>* fDirtyMask;
    std::optional<SkBitSet>* fReturnValues;
    SkSLDebugTracePlayer::LineNumberMap* fLineNumbers;
    void (*fApplySlotsAndStack)(void* slotsVec,
                                void* stackVec,
                                const SkiaRsPlayerStateOut* st);
};

void apply_player_state_cb(void* ctx, const SkiaRsPlayerStateOut* st) {
    auto* wb = static_cast<PlayerWriteback*>(ctx);
    *wb->fCursor = st->cursor;
    *wb->fScope = st->scope;
    wb->fApplySlotsAndStack(wb->fSlotsPtr, wb->fStackPtr, st);
    *wb->fDirtyMask = unpack_bitset(st->dirty_mask_ptr, st->dirty_mask_len, st->slots_len);
    *wb->fReturnValues =
            unpack_bitset(st->return_values_ptr, st->return_values_len, st->slots_len);
    wb->fLineNumbers->clear();
    for (size_t i = 0; i < st->line_numbers_len; ++i) {
        (*wb->fLineNumbers)[st->line_numbers_ptr[i].line] = st->line_numbers_ptr[i].count;
    }
}

}  // namespace

void SkSLDebugTracePlayer::reset(sk_sp<DebugTracePriv> debugTrace) {
    // Compile-time layout verification of private nested `Slot` struct.
    static_assert(sizeof(Slot) == sizeof(SkiaRsPlayerSlot));
    static_assert(offsetof(Slot, fValue) == offsetof(SkiaRsPlayerSlot, value));
    static_assert(offsetof(Slot, fScope) == offsetof(SkiaRsPlayerSlot, scope));
    static_assert(offsetof(Slot, fWriteTime) == offsetof(SkiaRsPlayerSlot, write_time));

    fDebugTrace = std::move(debugTrace);
    std::vector<SkiaRsSlotMeta> meta = build_slot_meta(fDebugTrace.get());

    std::vector<SkiaRsLineCountEntry> existingLines;
    existingLines.reserve(fLineNumbers.size());
    for (const auto& [line, count] : fLineNumbers) {
        existingLines.push_back(SkiaRsLineCountEntry{line, count});
    }

    auto applySlotsAndStack = [](void* slotsVecPtr,
                                 void* stackVecPtr,
                                 const SkiaRsPlayerStateOut* st) {
        auto* slotsVec = static_cast<std::vector<Slot>*>(slotsVecPtr);
        slotsVec->resize(st->slots_len);
        if (st->slots_len > 0) {
            std::memcpy(slotsVec->data(),
                        st->slots_ptr,
                        st->slots_len * sizeof(SkiaRsPlayerSlot));
        }
        auto* stackVec = static_cast<std::vector<StackFrame>*>(stackVecPtr);
        stackVec->clear();
        stackVec->reserve(st->stack_headers_len);
        size_t maskBytes = (st->slots_len + 7) / 8;
        for (size_t i = 0; i < st->stack_headers_len; ++i) {
            const uint8_t* mPtr =
                    (maskBytes > 0 && (i + 1) * maskBytes <= st->stack_masks_len)
                            ? (st->stack_masks_ptr + i * maskBytes)
                            : nullptr;
            stackVec->push_back(StackFrame{
                    st->stack_headers_ptr[i].function,
                    st->stack_headers_ptr[i].line,
                    unpack_bitset(mPtr, maskBytes, st->slots_len),
            });
        }
    };

    PlayerWriteback wb{
            &fCursor,
            &fScope,
            &fSlots,
            &fStack,
            &fDirtyMask,
            &fReturnValues,
            &fLineNumbers,
            applySlotsAndStack,
    };

    skia_rs_sksl_trace_player_reset(
            fDebugTrace != nullptr,
            meta.data(),
            meta.size(),
            fDebugTrace ? reinterpret_cast<const ::TraceInfo*>(fDebugTrace->fTraceInfo.data()) : nullptr,
            fDebugTrace ? fDebugTrace->fTraceInfo.size() : 0,
            existingLines.data(),
            existingLines.size(),
            apply_player_state_cb,
            &wb);
}

static bool run_step_mode(int32_t mode,
                          size_t singlePos,
                          const DebugTracePriv* trace,
                          size_t& cursor,
                          int& scope,
                          void* slotsVecRaw,
                          const SkiaRsPlayerSlot* slotsData,
                          size_t nslots,
                          void* stackVecRaw,
                          const std::vector<SkiaRsStackFrameHeader>& stackHeaders,
                          const std::vector<uint8_t>& stackMasks,
                          std::optional<SkBitSet>& dirtyMask,
                          std::optional<SkBitSet>& returnValues,
                          SkSLDebugTracePlayer::LineNumberMap& lineNumbers,
                          const SkSLDebugTracePlayer::BreakpointSet& breakpoints,
                          void (*applyFn)(void*, void*, const SkiaRsPlayerStateOut*)) {
    std::vector<SkiaRsSlotMeta> meta = build_slot_meta(trace);
    size_t maskBytes = (nslots + 7) / 8;
    std::vector<uint8_t> dirtyPacked(maskBytes, 0);
    if (dirtyMask.has_value()) {
        pack_bitset(*dirtyMask, dirtyPacked.data(), nslots);
    }
    std::vector<uint8_t> retvalPacked(maskBytes, 0);
    if (returnValues.has_value()) {
        pack_bitset(*returnValues, retvalPacked.data(), nslots);
    }

    std::vector<SkiaRsLineCountEntry> lineEntries;
    lineEntries.reserve(lineNumbers.size());
    for (const auto& [line, count] : lineNumbers) {
        lineEntries.push_back(SkiaRsLineCountEntry{line, count});
    }

    std::vector<int32_t> bpVec(breakpoints.begin(), breakpoints.end());

    PlayerWriteback wb{
            &cursor,
            &scope,
            slotsVecRaw,
            stackVecRaw,
            &dirtyMask,
            &returnValues,
            &lineNumbers,
            applyFn,
    };

    return skia_rs_sksl_trace_player_step_op(
            mode,
            singlePos,
            trace != nullptr,
            meta.data(),
            meta.size(),
            trace ? reinterpret_cast<const ::TraceInfo*>(trace->fTraceInfo.data()) : nullptr,
            trace ? trace->fTraceInfo.size() : 0,
            cursor,
            scope,
            slotsData,
            stackHeaders.data(),
            stackHeaders.size(),
            stackMasks.data(),
            stackMasks.size(),
            dirtyPacked.data(),
            dirtyPacked.size(),
            retvalPacked.data(),
            retvalPacked.size(),
            lineEntries.data(),
            lineEntries.size(),
            bpVec.data(),
            bpVec.size(),
            apply_player_state_cb,
            &wb);
}

#define SKIA_RS_PREPARE_AND_RUN_STEP(MODE, SINGLE_POS)                                        \
    const size_t nslots = fSlots.size();                                                      \
    const size_t maskBytes = (nslots + 7) / 8;                                                \
    std::vector<SkiaRsStackFrameHeader> stackHeaders;                                         \
    stackHeaders.reserve(fStack.size());                                                      \
    std::vector<uint8_t> stackMasks(fStack.size() * maskBytes, 0);                            \
    for (size_t i = 0; i < fStack.size(); ++i) {                                              \
        stackHeaders.push_back(SkiaRsStackFrameHeader{fStack[i].fFunction, fStack[i].fLine}); \
        if (maskBytes > 0) {                                                                  \
            pack_bitset(fStack[i].fDisplayMask, stackMasks.data() + i * maskBytes, nslots);   \
        }                                                                                     \
    }                                                                                         \
    auto applyFn = [](void* slotsVecPtr, void* stackVecPtr, const SkiaRsPlayerStateOut* st) { \
        auto* slotsVec = static_cast<std::vector<Slot>*>(slotsVecPtr);                        \
        slotsVec->resize(st->slots_len);                                                      \
        if (st->slots_len > 0) {                                                              \
            std::memcpy(slotsVec->data(),                                                     \
                        st->slots_ptr,                                                        \
                        st->slots_len * sizeof(SkiaRsPlayerSlot));                            \
        }                                                                                     \
        auto* stackVec = static_cast<std::vector<StackFrame>*>(stackVecPtr);                  \
        stackVec->clear();                                                                    \
        stackVec->reserve(st->stack_headers_len);                                             \
        size_t mb = (st->slots_len + 7) / 8;                                                  \
        for (size_t i = 0; i < st->stack_headers_len; ++i) {                                  \
            const uint8_t* mPtr =                                                             \
                    (mb > 0 && (i + 1) * mb <= st->stack_masks_len)                           \
                            ? (st->stack_masks_ptr + i * mb)                                  \
                            : nullptr;                                                        \
            stackVec->push_back(StackFrame{                                                   \
                    st->stack_headers_ptr[i].function,                                        \
                    st->stack_headers_ptr[i].line,                                            \
                    unpack_bitset(mPtr, mb, st->slots_len),                                   \
            });                                                                               \
        }                                                                                     \
    };                                                                                        \
    bool stepResult = run_step_mode(                                                          \
            (MODE),                                                                           \
            (SINGLE_POS),                                                                     \
            fDebugTrace.get(),                                                                \
            fCursor,                                                                          \
            fScope,                                                                           \
            &fSlots,                                                                          \
            reinterpret_cast<const SkiaRsPlayerSlot*>(fSlots.data()),                         \
            nslots,                                                                           \
            &fStack,                                                                          \
            stackHeaders,                                                                     \
            stackMasks,                                                                       \
            fDirtyMask,                                                                       \
            fReturnValues,                                                                    \
            fLineNumbers,                                                                     \
            fBreakpointLines,                                                                 \
            applyFn)

void SkSLDebugTracePlayer::step() {
    SKIA_RS_PREPARE_AND_RUN_STEP(kStep, 0);
    (void)stepResult;
}

void SkSLDebugTracePlayer::stepOver() {
    SKIA_RS_PREPARE_AND_RUN_STEP(kStepOver, 0);
    (void)stepResult;
}

void SkSLDebugTracePlayer::stepOut() {
    SKIA_RS_PREPARE_AND_RUN_STEP(kStepOut, 0);
    (void)stepResult;
}

void SkSLDebugTracePlayer::run() {
    SKIA_RS_PREPARE_AND_RUN_STEP(kRun, 0);
    (void)stepResult;
}

void SkSLDebugTracePlayer::tidyState() {
    SKIA_RS_PREPARE_AND_RUN_STEP(kTidyOnly, 0);
    (void)stepResult;
}

bool SkSLDebugTracePlayer::execute(size_t position) {
    if (!fDebugTrace || position >= fDebugTrace->fTraceInfo.size()) {
        SkDEBUGFAILF("position %zu out of range", position);
        return true;
    }
    SKIA_RS_PREPARE_AND_RUN_STEP(kExecuteSingle, position);
    return stepResult;
}

#undef SKIA_RS_PREPARE_AND_RUN_STEP

bool SkSLDebugTracePlayer::traceHasCompleted() const {
    return skia_rs_sksl_trace_player_trace_has_completed(
            fDebugTrace != nullptr,
            fCursor,
            fDebugTrace ? fDebugTrace->fTraceInfo.size() : 0);
}

int32_t SkSLDebugTracePlayer::getCurrentLine() const {
    SkASSERT(!fStack.empty());
    std::vector<SkiaRsStackFrameHeader> headers;
    headers.reserve(fStack.size());
    for (const StackFrame& sf : fStack) {
        headers.push_back(SkiaRsStackFrameHeader{sf.fFunction, sf.fLine});
    }
    return skia_rs_sksl_trace_player_get_current_line(headers.data(), headers.size());
}

int32_t SkSLDebugTracePlayer::getCurrentLineInStackFrame(int stackFrameIndex) const {
    SkASSERT(stackFrameIndex + 1 > 0);
    SkASSERT(static_cast<size_t>(stackFrameIndex + 1) < fStack.size());
    std::vector<SkiaRsStackFrameHeader> headers;
    headers.reserve(fStack.size());
    for (const StackFrame& sf : fStack) {
        headers.push_back(SkiaRsStackFrameHeader{sf.fFunction, sf.fLine});
    }
    return skia_rs_sksl_trace_player_get_current_line_in_stack_frame(
            headers.data(), headers.size(), stackFrameIndex);
}

bool SkSLDebugTracePlayer::atBreakpoint() const {
    std::vector<int32_t> bpVec(fBreakpointLines.begin(), fBreakpointLines.end());
    return skia_rs_sksl_trace_player_at_breakpoint(
            this->getCurrentLine(), bpVec.data(), bpVec.size());
}

void SkSLDebugTracePlayer::setBreakpoints(std::unordered_set<int> breakpointLines) {
    fBreakpointLines = std::move(breakpointLines);
}

void SkSLDebugTracePlayer::addBreakpoint(int line) {
    fBreakpointLines.insert(line);
}

void SkSLDebugTracePlayer::removeBreakpoint(int line) {
    fBreakpointLines.erase(line);
}

std::vector<int> SkSLDebugTracePlayer::getCallStack() const {
    SkASSERT(!fStack.empty());
    std::vector<SkiaRsStackFrameHeader> headers;
    headers.reserve(fStack.size());
    for (const StackFrame& sf : fStack) {
        headers.push_back(SkiaRsStackFrameHeader{sf.fFunction, sf.fLine});
    }
    std::vector<int> funcs;
    skia_rs_sksl_trace_player_get_call_stack(
            headers.data(), headers.size(), copy_i32_vec_cb, &funcs);
    return funcs;
}

int SkSLDebugTracePlayer::getStackDepth() const {
    SkASSERT(!fStack.empty());
    return skia_rs_sksl_trace_player_get_stack_depth(fStack.size());
}

std::vector<SkSLDebugTracePlayer::VariableData> SkSLDebugTracePlayer::getVariablesForDisplayMask(
        const SkBitSet& displayMask) const {
    SkASSERT(displayMask.size() == fSlots.size());
    if (!fDebugTrace || fSlots.empty()) {
        return {};
    }
    std::vector<SkiaRsSlotMeta> meta = build_slot_meta(fDebugTrace.get());
    size_t nslots = fSlots.size();
    size_t maskBytes = (nslots + 7) / 8;
    std::vector<uint8_t> displayPacked(maskBytes, 0);
    pack_bitset(displayMask, displayPacked.data(), nslots);
    std::vector<uint8_t> dirtyPacked(maskBytes, 0);
    if (fDirtyMask.has_value()) {
        pack_bitset(*fDirtyMask, dirtyPacked.data(), nslots);
    }

    std::vector<VariableData> vars;
    skia_rs_sksl_trace_player_get_variables_for_display_mask(
            meta.data(),
            meta.size(),
            reinterpret_cast<const SkiaRsPlayerSlot*>(fSlots.data()),
            displayPacked.data(),
            displayPacked.size(),
            dirtyPacked.data(),
            dirtyPacked.size(),
            copy_var_data_cb,
            &vars);
    return vars;
}

std::vector<SkSLDebugTracePlayer::VariableData> SkSLDebugTracePlayer::getLocalVariables(
        int stackFrameIndex) const {
    ++stackFrameIndex;
    if (stackFrameIndex <= 0 || static_cast<size_t>(stackFrameIndex) >= fStack.size()) {
        SkDEBUGFAILF("stack frame %d doesn't exist", stackFrameIndex - 1);
        return {};
    }
    return this->getVariablesForDisplayMask(fStack[stackFrameIndex].fDisplayMask);
}

std::vector<SkSLDebugTracePlayer::VariableData> SkSLDebugTracePlayer::getGlobalVariables() const {
    if (fStack.empty()) {
        return {};
    }
    return this->getVariablesForDisplayMask(fStack.front().fDisplayMask);
}

void SkSLDebugTracePlayer::updateVariableWriteTime(int slotIdx, size_t cursor) {
    if (!fDebugTrace) {
        return;
    }
    std::vector<SkiaRsSlotMeta> meta = build_slot_meta(fDebugTrace.get());
    skia_rs_sksl_trace_player_update_variable_write_time(
            meta.data(),
            meta.size(),
            reinterpret_cast<SkiaRsPlayerSlot*>(fSlots.data()),
            slotIdx,
            cursor);
}

}  // namespace SkSL
