/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 3 Module P3.7 C++/Rust FFI bridge (Part 1 of 2):
// Replaces src/sksl/codegen/SkSLRasterPipelineBuilder.cpp.
// All RP::Builder peepholes, instruction lowering, stack-depth analysis, slot-layout
// overflow checks, makeStages bytecode lowering, branch offset resolution, and exact
// .skrp Program::dump() disassembler logic execute in `#![forbid(unsafe_code)]` Rust
// crate `skia-rs-sksl-rp` (`builder.rs`).

#include "src/sksl/codegen/SkSLRasterPipelineBuilder.h"

#include "include/core/SkStream.h"
#include "include/private/SkMalloc.h"
#include "include/private/SkTo.h"
#include "src/core/SkArenaAlloc.h"
#include "src/core/SkOpts.h"
#include "src/core/SkRasterPipelineContextUtils.h"
#include "src/core/SkRasterPipelineOpContexts.h"
#include "src/core/SkRasterPipelineOpList.h"
#include "src/sksl/tracing/SkSLDebugTracePriv.h"
#include "src/sksl/tracing/SkSLTraceHook.h"

#if !defined(SKSL_STANDALONE)
#include "src/core/SkRasterPipeline.h"
#endif

#include <cstddef>
#include <cstdint>
#include <cstring>
#include <memory>
#include <optional>
#include <utility>
#include <vector>

using namespace skia_private;

namespace {

// ============================================================================
// Shared #[repr(C)] FFI structs (verified by compile-time static_asserts)
// ============================================================================

struct SkiaRsBuilderView {
    void* list_ctx;
    size_t (*len_fn)(void*);
    SkSL::RP::Instruction (*get_fn)(void*, size_t);
    void (*set_fn)(void*, size_t, SkSL::RP::Instruction);
    void (*push_fn)(void*, SkSL::RP::Instruction);
    bool (*pop_fn)(void*);
    int32_t num_labels;
    int32_t execution_mask_writes_enabled;
    int32_t current_stack_id;
    int32_t pad;
};

struct SkiaRsSlotLayout {
    size_t alloc_size;
    size_t alignment;
    size_t values_float_count;
    size_t stack_float_count;
    size_t immutable_float_count;
};

struct SkiaRsMakeStagesConfig {
    int32_t num_value_slots;
    int32_t num_uniform_slots;
    int32_t num_immutable_slots;
    int32_t num_labels;
    size_t stride_n;
    bool emit_non_tailcall_rewinds;
    uint8_t pad[7];
};

enum SkiaRsStageCtxKind : uint8_t {
    kCtxNone = 0,
    kCtxBitPunInt = 1,
    kCtxInitLaneMasks = 2,
    kCtxBranch = 3,
    kCtxBranchIfAllLanesActive = 4,
    kCtxBranchIfEqual = 5,
    kCtxPtrOffset = 6,
    kCtxConstant = 7,
    kCtxBinaryOp = 8,
    kCtxTernaryOp = 9,
    kCtxSwizzle = 10,
    kCtxShuffle = 11,
    kCtxMatrixMultiply = 12,
    kCtxUniform = 13,
    kCtxSwizzleCopy = 14,
    kCtxCopyIndirect = 15,
    kCtxSwizzleCopyIndirect = 16,
    kCtxCaseOp = 17,
    kCtxTraceLine = 18,
    kCtxTraceScope = 19,
    kCtxTraceFunc = 20,
    kCtxTraceVar = 21,
};

struct SkiaRsStage {
    int32_t op;
    uint32_t u0;
    uint32_t u1;
    uint32_t u2;
    uint32_t u3;
    uint32_t u4;
    int32_t i0;
    int32_t i1;
    uint16_t offsets16[16];
    uint8_t bytes4[4];
    uint8_t ctx_kind;
    bool flag0;
    uint8_t pad[2];
};

struct SkiaRsDumpSlotDebugInfo {
    const uint8_t* name_ptr;
    size_t name_len;
    int32_t group_index;
    int32_t pos_start_offset;
    int32_t fn_return_value;
    uint8_t columns;
    uint8_t rows;
    uint8_t component_index;
    int8_t number_kind;
    bool pos_valid;
    uint8_t pad[7];
};

struct SkiaRsStringView {
    const uint8_t* ptr;
    size_t len;
};

struct SkiaRsDumpDebugTrace {
    const SkiaRsDumpSlotDebugInfo* slot_info_ptr;
    size_t slot_info_len;
    const SkiaRsDumpSlotDebugInfo* uniform_info_ptr;
    size_t uniform_info_len;
    const SkiaRsStringView* func_names_ptr;
    size_t func_names_len;
};

// ============================================================================
// Mandatory compile-time static_asserts verifying EVERY shared enum & struct
// ============================================================================

static_assert(SkSL::RP::NA == -1);
static_assert(kNumRasterPipelineHighpOps == 528);
static_assert(static_cast<int>(SkRasterPipelineOp::move_src_dst) == 0);
static_assert(static_cast<int>(SkRasterPipelineOp::lerp_u8) == 56);
static_assert(static_cast<int>(SkRasterPipelineOp::init_lane_masks) == 236);
static_assert(static_cast<int>(SkRasterPipelineOp::trace_scope) == 527);

static_assert(static_cast<int>(SkSL::RP::ProgramOp::label) == 528);
static_assert(static_cast<int>(SkSL::RP::ProgramOp::invoke_shader) == 529);
static_assert(static_cast<int>(SkSL::RP::ProgramOp::invoke_color_filter) == 530);
static_assert(static_cast<int>(SkSL::RP::ProgramOp::invoke_blender) == 531);
static_assert(static_cast<int>(SkSL::RP::ProgramOp::invoke_to_linear_srgb) == 532);
static_assert(static_cast<int>(SkSL::RP::ProgramOp::invoke_from_linear_srgb) == 533);

static_assert(static_cast<int>(SkSL::RP::BuilderOp::label) == 528);
static_assert(static_cast<int>(SkSL::RP::BuilderOp::invoke_from_linear_srgb) == 533);
static_assert(static_cast<int>(SkSL::RP::BuilderOp::push_clone) == 534);
static_assert(static_cast<int>(SkSL::RP::BuilderOp::push_clone_from_stack) == 535);
static_assert(static_cast<int>(SkSL::RP::BuilderOp::push_clone_indirect_from_stack) == 536);
static_assert(static_cast<int>(SkSL::RP::BuilderOp::push_constant) == 537);
static_assert(static_cast<int>(SkSL::RP::BuilderOp::push_immutable) == 538);
static_assert(static_cast<int>(SkSL::RP::BuilderOp::push_immutable_indirect) == 539);
static_assert(static_cast<int>(SkSL::RP::BuilderOp::push_slots) == 540);
static_assert(static_cast<int>(SkSL::RP::BuilderOp::push_slots_indirect) == 541);
static_assert(static_cast<int>(SkSL::RP::BuilderOp::push_uniform) == 542);
static_assert(static_cast<int>(SkSL::RP::BuilderOp::push_uniform_indirect) == 543);
static_assert(static_cast<int>(SkSL::RP::BuilderOp::copy_stack_to_slots) == 544);
static_assert(static_cast<int>(SkSL::RP::BuilderOp::copy_stack_to_slots_unmasked) == 545);
static_assert(static_cast<int>(SkSL::RP::BuilderOp::copy_stack_to_slots_indirect) == 546);
static_assert(static_cast<int>(SkSL::RP::BuilderOp::copy_uniform_to_slots_unmasked) == 547);
static_assert(static_cast<int>(SkSL::RP::BuilderOp::store_immutable_value) == 548);
static_assert(static_cast<int>(SkSL::RP::BuilderOp::swizzle_copy_stack_to_slots) == 549);
static_assert(static_cast<int>(SkSL::RP::BuilderOp::swizzle_copy_stack_to_slots_indirect) == 550);
static_assert(static_cast<int>(SkSL::RP::BuilderOp::discard_stack) == 551);
static_assert(static_cast<int>(SkSL::RP::BuilderOp::pad_stack) == 552);
static_assert(static_cast<int>(SkSL::RP::BuilderOp::select) == 553);
static_assert(static_cast<int>(SkSL::RP::BuilderOp::push_condition_mask) == 554);
static_assert(static_cast<int>(SkSL::RP::BuilderOp::pop_condition_mask) == 555);
static_assert(static_cast<int>(SkSL::RP::BuilderOp::push_loop_mask) == 556);
static_assert(static_cast<int>(SkSL::RP::BuilderOp::pop_loop_mask) == 557);
static_assert(static_cast<int>(SkSL::RP::BuilderOp::pop_and_reenable_loop_mask) == 558);
static_assert(static_cast<int>(SkSL::RP::BuilderOp::push_return_mask) == 559);
static_assert(static_cast<int>(SkSL::RP::BuilderOp::pop_return_mask) == 560);
static_assert(static_cast<int>(SkSL::RP::BuilderOp::push_src_rgba) == 561);
static_assert(static_cast<int>(SkSL::RP::BuilderOp::push_dst_rgba) == 562);
static_assert(static_cast<int>(SkSL::RP::BuilderOp::push_device_xy01) == 563);
static_assert(static_cast<int>(SkSL::RP::BuilderOp::pop_src_rgba) == 564);
static_assert(static_cast<int>(SkSL::RP::BuilderOp::pop_dst_rgba) == 565);
static_assert(static_cast<int>(SkSL::RP::BuilderOp::trace_var_indirect) == 566);
static_assert(static_cast<int>(SkSL::RP::BuilderOp::branch_if_no_active_lanes_on_stack_top_equal) == 567);
static_assert(static_cast<int>(SkSL::RP::BuilderOp::unsupported) == 568);

// Verify key SkSL op contiguous ordering assumptions used by Rust arithmetic
static_assert(static_cast<int>(SkSL::RP::BuilderOp::add_imm_float) + 1 ==
              static_cast<int>(SkSL::RP::BuilderOp::add_n_floats));
static_assert(static_cast<int>(SkSL::RP::BuilderOp::add_n_floats) + 4 ==
              static_cast<int>(SkSL::RP::BuilderOp::add_4_floats));
static_assert(static_cast<int>(SkSL::RP::BuilderOp::bitwise_and_imm_int) - 3 ==
              static_cast<int>(SkSL::RP::BuilderOp::bitwise_and_imm_4_ints));
static_assert(static_cast<int>(SkSL::RP::BuilderOp::copy_constant) + 3 ==
              static_cast<int>(SkSL::RP::BuilderOp::splat_4_constants));
static_assert(static_cast<int>(SkSL::RP::BuilderOp::swizzle_1) + 3 ==
              static_cast<int>(SkSL::RP::BuilderOp::swizzle_4));
static_assert(static_cast<int>(SkSL::RP::BuilderOp::swizzle_copy_slot_masked) + 3 ==
              static_cast<int>(SkSL::RP::BuilderOp::swizzle_copy_4_slots_masked));
static_assert(static_cast<int>(SkSL::RP::BuilderOp::mix_n_floats) + 4 ==
              static_cast<int>(SkSL::RP::BuilderOp::mix_4_floats));

static_assert(static_cast<int>(SkSL::Type::NumberKind::kFloat) == 0);
static_assert(static_cast<int>(SkSL::Type::NumberKind::kSigned) == 1);
static_assert(static_cast<int>(SkSL::Type::NumberKind::kUnsigned) == 2);
static_assert(static_cast<int>(SkSL::Type::NumberKind::kBoolean) == 3);
static_assert(static_cast<int>(SkSL::Type::NumberKind::kNonnumeric) == 4);

static_assert(sizeof(SkSL::RP::SlotRange) == 8);
static_assert(offsetof(SkSL::RP::SlotRange, index) == 0);
static_assert(offsetof(SkSL::RP::SlotRange, count) == 4);

static_assert(sizeof(SkSL::RP::Instruction) == 32);
static_assert(offsetof(SkSL::RP::Instruction, fOp) == 0);
static_assert(offsetof(SkSL::RP::Instruction, fSlotA) == 4);
static_assert(offsetof(SkSL::RP::Instruction, fSlotB) == 8);
static_assert(offsetof(SkSL::RP::Instruction, fImmA) == 12);
static_assert(offsetof(SkSL::RP::Instruction, fImmB) == 16);
static_assert(offsetof(SkSL::RP::Instruction, fImmC) == 20);
static_assert(offsetof(SkSL::RP::Instruction, fImmD) == 24);
static_assert(offsetof(SkSL::RP::Instruction, fStackID) == 28);

static_assert(sizeof(SkiaRsBuilderView) == 64);
static_assert(offsetof(SkiaRsBuilderView, list_ctx) == 0);
static_assert(offsetof(SkiaRsBuilderView, num_labels) == 48);
static_assert(offsetof(SkiaRsBuilderView, execution_mask_writes_enabled) == 52);
static_assert(offsetof(SkiaRsBuilderView, current_stack_id) == 56);

static_assert(sizeof(SkiaRsSlotLayout) == 40);
static_assert(offsetof(SkiaRsSlotLayout, alloc_size) == 0);
static_assert(offsetof(SkiaRsSlotLayout, alignment) == 8);
static_assert(offsetof(SkiaRsSlotLayout, values_float_count) == 16);
static_assert(offsetof(SkiaRsSlotLayout, stack_float_count) == 24);
static_assert(offsetof(SkiaRsSlotLayout, immutable_float_count) == 32);

static_assert(sizeof(SkiaRsMakeStagesConfig) == 32);
static_assert(offsetof(SkiaRsMakeStagesConfig, num_value_slots) == 0);
static_assert(offsetof(SkiaRsMakeStagesConfig, num_uniform_slots) == 4);
static_assert(offsetof(SkiaRsMakeStagesConfig, num_immutable_slots) == 8);
static_assert(offsetof(SkiaRsMakeStagesConfig, num_labels) == 12);
static_assert(offsetof(SkiaRsMakeStagesConfig, stride_n) == 16);
static_assert(offsetof(SkiaRsMakeStagesConfig, emit_non_tailcall_rewinds) == 24);

static_assert(sizeof(SkiaRsStage) == 72);
static_assert(offsetof(SkiaRsStage, op) == 0);
static_assert(offsetof(SkiaRsStage, u0) == 4);
static_assert(offsetof(SkiaRsStage, i0) == 24);
static_assert(offsetof(SkiaRsStage, offsets16) == 32);
static_assert(offsetof(SkiaRsStage, bytes4) == 64);
static_assert(offsetof(SkiaRsStage, ctx_kind) == 68);
static_assert(offsetof(SkiaRsStage, flag0) == 69);

static_assert(sizeof(SkiaRsDumpSlotDebugInfo) == 40);
static_assert(offsetof(SkiaRsDumpSlotDebugInfo, name_ptr) == 0);
static_assert(offsetof(SkiaRsDumpSlotDebugInfo, name_len) == 8);
static_assert(offsetof(SkiaRsDumpSlotDebugInfo, group_index) == 16);
static_assert(offsetof(SkiaRsDumpSlotDebugInfo, pos_start_offset) == 20);
static_assert(offsetof(SkiaRsDumpSlotDebugInfo, fn_return_value) == 24);
static_assert(offsetof(SkiaRsDumpSlotDebugInfo, columns) == 28);
static_assert(offsetof(SkiaRsDumpSlotDebugInfo, rows) == 29);
static_assert(offsetof(SkiaRsDumpSlotDebugInfo, component_index) == 30);
static_assert(offsetof(SkiaRsDumpSlotDebugInfo, number_kind) == 31);
static_assert(offsetof(SkiaRsDumpSlotDebugInfo, pos_valid) == 32);

static_assert(sizeof(SkiaRsStringView) == 16);
static_assert(sizeof(SkiaRsDumpDebugTrace) == 48);

// ============================================================================
// Rust FFI declarations
// ============================================================================

extern "C" {

void skia_rs_sksl_rp_builder_append_instruction(SkiaRsBuilderView* view,
                                                int32_t op,
                                                int32_t slot_a,
                                                int32_t slot_b,
                                                int32_t imm_a,
                                                int32_t imm_b,
                                                int32_t imm_c,
                                                int32_t imm_d);
void skia_rs_sksl_rp_builder_unary_op(SkiaRsBuilderView* view, int32_t op, int32_t slots);
void skia_rs_sksl_rp_builder_binary_op(SkiaRsBuilderView* view, int32_t op, int32_t slots);
void skia_rs_sksl_rp_builder_ternary_op(SkiaRsBuilderView* view, int32_t op, int32_t slots);
void skia_rs_sksl_rp_builder_dot_floats(SkiaRsBuilderView* view, int32_t slots);
void skia_rs_sksl_rp_builder_refract_floats(SkiaRsBuilderView* view);
void skia_rs_sksl_rp_builder_inverse_matrix(SkiaRsBuilderView* view, int32_t n);
void skia_rs_sksl_rp_builder_pad_stack(SkiaRsBuilderView* view, int32_t count);
bool skia_rs_sksl_rp_builder_simplify_immediate_unmasked_op(SkiaRsBuilderView* view);
void skia_rs_sksl_rp_builder_discard_stack(SkiaRsBuilderView* view, int32_t count, int32_t stack_id);
void skia_rs_sksl_rp_builder_label(SkiaRsBuilderView* view, int32_t label_id);
void skia_rs_sksl_rp_builder_jump(SkiaRsBuilderView* view, int32_t label_id);
void skia_rs_sksl_rp_builder_branch_if_any_lanes_active(SkiaRsBuilderView* view, int32_t label_id);
void skia_rs_sksl_rp_builder_branch_if_all_lanes_active(SkiaRsBuilderView* view, int32_t label_id);
void skia_rs_sksl_rp_builder_branch_if_no_lanes_active(SkiaRsBuilderView* view, int32_t label_id);
void skia_rs_sksl_rp_builder_branch_if_no_active_lanes_on_stack_top_equal(
        SkiaRsBuilderView* view, int32_t value, int32_t label_id);
void skia_rs_sksl_rp_builder_push_slots_or_immutable(SkiaRsBuilderView* view,
                                                     SkSL::RP::SlotRange src,
                                                     int32_t op);
void skia_rs_sksl_rp_builder_push_slots_or_immutable_indirect(SkiaRsBuilderView* view,
                                                              SkSL::RP::SlotRange fixed_range,
                                                              int32_t dynamic_stack_id,
                                                              SkSL::RP::SlotRange limit_range,
                                                              int32_t op);
void skia_rs_sksl_rp_builder_push_uniform(SkiaRsBuilderView* view, SkSL::RP::SlotRange src);
void skia_rs_sksl_rp_builder_push_uniform_indirect(SkiaRsBuilderView* view,
                                                   SkSL::RP::SlotRange fixed_range,
                                                   int32_t dynamic_stack_id,
                                                   SkSL::RP::SlotRange limit_range);
void skia_rs_sksl_rp_builder_trace_var_indirect(SkiaRsBuilderView* view,
                                                int32_t trace_mask_stack_id,
                                                SkSL::RP::SlotRange fixed_range,
                                                int32_t dynamic_stack_id,
                                                SkSL::RP::SlotRange limit_range);
void skia_rs_sksl_rp_builder_push_constant_i(SkiaRsBuilderView* view, int32_t val, int32_t count);
void skia_rs_sksl_rp_builder_push_duplicates(SkiaRsBuilderView* view, int32_t count);
void skia_rs_sksl_rp_builder_push_clone(SkiaRsBuilderView* view,
                                        int32_t num_slots,
                                        int32_t offset_from_stack_top);
void skia_rs_sksl_rp_builder_push_clone_from_stack(SkiaRsBuilderView* view,
                                                   SkSL::RP::SlotRange range,
                                                   int32_t other_stack_id,
                                                   int32_t offset_from_stack_top);
void skia_rs_sksl_rp_builder_push_clone_indirect_from_stack(SkiaRsBuilderView* view,
                                                            SkSL::RP::SlotRange fixed_offset,
                                                            int32_t dynamic_stack_id,
                                                            int32_t other_stack_id,
                                                            int32_t offset_from_stack_top);
void skia_rs_sksl_rp_builder_pop_slots(SkiaRsBuilderView* view, SkSL::RP::SlotRange dst);
void skia_rs_sksl_rp_builder_simplify_pop_slots_unmasked(SkiaRsBuilderView* view,
                                                         SkSL::RP::SlotRange* dst);
void skia_rs_sksl_rp_builder_pop_slots_unmasked(SkiaRsBuilderView* view, SkSL::RP::SlotRange dst);
void skia_rs_sksl_rp_builder_exchange_src(SkiaRsBuilderView* view);
void skia_rs_sksl_rp_builder_pop_src_rgba(SkiaRsBuilderView* view);
void skia_rs_sksl_rp_builder_copy_stack_to_slots(SkiaRsBuilderView* view,
                                                 SkSL::RP::SlotRange dst,
                                                 int32_t offset_from_stack_top);
void skia_rs_sksl_rp_builder_copy_stack_to_slots_indirect(SkiaRsBuilderView* view,
                                                          SkSL::RP::SlotRange fixed_range,
                                                          int32_t dynamic_stack_id,
                                                          SkSL::RP::SlotRange limit_range);
void skia_rs_sksl_rp_builder_copy_constant(SkiaRsBuilderView* view,
                                           int32_t slot,
                                           int32_t constant_value);
void skia_rs_sksl_rp_builder_copy_slots_unmasked(SkiaRsBuilderView* view,
                                                 SkSL::RP::SlotRange dst,
                                                 SkSL::RP::SlotRange src);
void skia_rs_sksl_rp_builder_copy_immutable_unmasked(SkiaRsBuilderView* view,
                                                     SkSL::RP::SlotRange dst,
                                                     SkSL::RP::SlotRange src);
void skia_rs_sksl_rp_builder_copy_uniform_to_slots_unmasked(SkiaRsBuilderView* view,
                                                            SkSL::RP::SlotRange dst,
                                                            SkSL::RP::SlotRange src);
void skia_rs_sksl_rp_builder_copy_stack_to_slots_unmasked(SkiaRsBuilderView* view,
                                                          SkSL::RP::SlotRange dst,
                                                          int32_t offset_from_stack_top);
void skia_rs_sksl_rp_builder_pop_return_mask(SkiaRsBuilderView* view);
void skia_rs_sksl_rp_builder_push_condition_mask(SkiaRsBuilderView* view);
void skia_rs_sksl_rp_builder_merge_condition_mask(SkiaRsBuilderView* view);
void skia_rs_sksl_rp_builder_zero_slots_unmasked(SkiaRsBuilderView* view, SkSL::RP::SlotRange dst);
void skia_rs_sksl_rp_builder_swizzle_copy_stack_to_slots(SkiaRsBuilderView* view,
                                                         SkSL::RP::SlotRange dst,
                                                         const int8_t* comp_ptr,
                                                         size_t comp_len,
                                                         int32_t offset_from_stack_top);
void skia_rs_sksl_rp_builder_swizzle_copy_stack_to_slots_indirect(
        SkiaRsBuilderView* view,
        SkSL::RP::SlotRange fixed_range,
        int32_t dynamic_stack_id,
        SkSL::RP::SlotRange limit_range,
        const int8_t* comp_ptr,
        size_t comp_len,
        int32_t offset_from_stack_top);
void skia_rs_sksl_rp_builder_swizzle(SkiaRsBuilderView* view,
                                     int32_t consumed_slots,
                                     const int8_t* comp_ptr,
                                     size_t comp_len);
void skia_rs_sksl_rp_builder_transpose(SkiaRsBuilderView* view, int32_t columns, int32_t rows);
void skia_rs_sksl_rp_builder_diagonal_matrix(SkiaRsBuilderView* view, int32_t columns, int32_t rows);
void skia_rs_sksl_rp_builder_matrix_resize(SkiaRsBuilderView* view,
                                           int32_t orig_cols,
                                           int32_t orig_rows,
                                           int32_t new_cols,
                                           int32_t new_rows);
void skia_rs_sksl_rp_builder_matrix_multiply(SkiaRsBuilderView* view,
                                             int32_t left_cols,
                                             int32_t left_rows,
                                             int32_t right_cols,
                                             int32_t right_rows);
void skia_rs_sksl_rp_builder_invoke_shader(SkiaRsBuilderView* view, int32_t child_idx);
void skia_rs_sksl_rp_builder_invoke_color_filter(SkiaRsBuilderView* view, int32_t child_idx);
void skia_rs_sksl_rp_builder_invoke_blender(SkiaRsBuilderView* view, int32_t child_idx);
void skia_rs_sksl_rp_builder_invoke_to_linear_srgb(SkiaRsBuilderView* view);
void skia_rs_sksl_rp_builder_invoke_from_linear_srgb(SkiaRsBuilderView* view);

void skia_rs_sksl_rp_temp_stack_max_depths(const SkSL::RP::Instruction* instrs_ptr,
                                           size_t instrs_len,
                                           int32_t* out_total_slots,
                                           bool* out_underflow,
                                           void (*depths_cb)(void*, const int32_t*, size_t),
                                           void* cb_ctx);

bool skia_rs_sksl_rp_compute_slot_layout(int32_t num_value_slots,
                                         int32_t num_uniform_slots,
                                         int32_t num_temp_stack_slots,
                                         int32_t num_immutable_slots,
                                         int32_t num_labels,
                                         size_t stride_n,
                                         SkiaRsSlotLayout* out_layout);

void skia_rs_sksl_rp_make_stages(const SkSL::RP::Instruction* instrs_ptr,
                                 size_t instrs_len,
                                 const int32_t* depths_ptr,
                                 size_t depths_len,
                                 const SkiaRsMakeStagesConfig* cfg_ptr,
                                 void (*imm_cb)(void*, const int32_t*, size_t),
                                 void (*stages_cb)(void*, const SkiaRsStage*, size_t),
                                 void* cb_ctx);

void skia_rs_sksl_rp_resolve_branch_offsets(const int32_t* branch_from_ptr,
                                            const int32_t* branch_labels_ptr,
                                            size_t branch_count,
                                            const int32_t* label_offsets_ptr,
                                            size_t num_labels,
                                            int32_t* out_rel_ptr);

void skia_rs_sksl_rp_dump_program(const SkSL::RP::Instruction* instrs_ptr,
                                  size_t instrs_len,
                                  const int32_t* depths_ptr,
                                  size_t depths_len,
                                  const SkiaRsMakeStagesConfig* cfg_ptr,
                                  const SkiaRsDumpDebugTrace* debug_trace_ptr,
                                  bool write_instruction_count,
                                  void (*out_cb)(void*, const uint8_t*, size_t),
                                  void* cb_ctx);

}  // extern "C"

// ============================================================================
// Instruction-list callbacks for SkSL::RP::Builder
// ============================================================================

size_t instr_vec_len(void* ctx) {
    return static_cast<const TArray<SkSL::RP::Instruction>*>(ctx)->size();
}

SkSL::RP::Instruction instr_vec_get(void* ctx, size_t idx) {
    return (*static_cast<const TArray<SkSL::RP::Instruction>*>(ctx))[SkToInt(idx)];
}

void instr_vec_set(void* ctx, size_t idx, SkSL::RP::Instruction inst) {
    (*static_cast<TArray<SkSL::RP::Instruction>*>(ctx))[SkToInt(idx)] = inst;
}

void instr_vec_push(void* ctx, SkSL::RP::Instruction inst) {
    static_cast<TArray<SkSL::RP::Instruction>*>(ctx)->push_back(inst);
}

bool instr_vec_pop(void* ctx) {
    auto* vec = static_cast<TArray<SkSL::RP::Instruction>*>(ctx);
    if (vec->empty()) {
        return false;
    }
    vec->pop_back();
    return true;
}

static void* context_bit_pun(intptr_t val) {
    return sk_bit_cast<void*>(val);
}

static bool emit_non_tailcall_rewinds() {
#if defined(SKSL_STANDALONE) || !SK_HAS_MUSTTAIL
    return true;
#else
    return false;
#endif
}

}  // namespace

namespace SkSL::RP {

// Helper macro to synchronize Builder fields around an FFI call.
#define SKIA_RS_BUILDER_CALL(fn, ...)                                                            \
    do {                                                                                         \
        SkiaRsBuilderView view{                                                                  \
                &fInstructions, instr_vec_len, instr_vec_get, instr_vec_set,                     \
                instr_vec_push, instr_vec_pop, fNumLabels, fExecutionMaskWritesEnabled,          \
                fCurrentStackID, 0};                                                             \
        fn(&view, ##__VA_ARGS__);                                                                \
        fNumLabels = view.num_labels;                                                            \
        fExecutionMaskWritesEnabled = view.execution_mask_writes_enabled;                        \
        fCurrentStackID = view.current_stack_id;                                                 \
    } while (false)

void Builder::appendInstruction(BuilderOp op, SlotList slots,
                                int immA, int immB, int immC, int immD) {
    SKIA_RS_BUILDER_CALL(skia_rs_sksl_rp_builder_append_instruction,
                         static_cast<int32_t>(op), slots.fSlotA, slots.fSlotB,
                         immA, immB, immC, immD);
}

Instruction* Builder::lastInstruction(int fromBack) {
    if (fInstructions.size() <= fromBack) {
        return nullptr;
    }
    Instruction* inst = &fInstructions.fromBack(fromBack);
    if (inst->fStackID != fCurrentStackID) {
        return nullptr;
    }
    return inst;
}

Instruction* Builder::lastInstructionOnAnyStack(int fromBack) {
    if (fInstructions.size() <= fromBack) {
        return nullptr;
    }
    return &fInstructions.fromBack(fromBack);
}

void Builder::unary_op(BuilderOp op, int32_t slots) {
    SKIA_RS_BUILDER_CALL(skia_rs_sksl_rp_builder_unary_op, static_cast<int32_t>(op), slots);
}

void Builder::binary_op(BuilderOp op, int32_t slots) {
    SKIA_RS_BUILDER_CALL(skia_rs_sksl_rp_builder_binary_op, static_cast<int32_t>(op), slots);
}

void Builder::ternary_op(BuilderOp op, int32_t slots) {
    SKIA_RS_BUILDER_CALL(skia_rs_sksl_rp_builder_ternary_op, static_cast<int32_t>(op), slots);
}

void Builder::dot_floats(int32_t slots) {
    SKIA_RS_BUILDER_CALL(skia_rs_sksl_rp_builder_dot_floats, slots);
}

void Builder::refract_floats() {
    SKIA_RS_BUILDER_CALL(skia_rs_sksl_rp_builder_refract_floats);
}

void Builder::inverse_matrix(int32_t n) {
    SKIA_RS_BUILDER_CALL(skia_rs_sksl_rp_builder_inverse_matrix, n);
}

void Builder::pad_stack(int32_t count) {
    SKIA_RS_BUILDER_CALL(skia_rs_sksl_rp_builder_pad_stack, count);
}

bool Builder::simplifyImmediateUnmaskedOp() {
    SkiaRsBuilderView view{
            &fInstructions, instr_vec_len, instr_vec_get, instr_vec_set,
            instr_vec_push, instr_vec_pop, fNumLabels, fExecutionMaskWritesEnabled,
            fCurrentStackID, 0};
    bool result = skia_rs_sksl_rp_builder_simplify_immediate_unmasked_op(&view);
    fNumLabels = view.num_labels;
    fExecutionMaskWritesEnabled = view.execution_mask_writes_enabled;
    fCurrentStackID = view.current_stack_id;
    return result;
}

void Builder::discard_stack(int32_t count, int stackID) {
    SKIA_RS_BUILDER_CALL(skia_rs_sksl_rp_builder_discard_stack, count, stackID);
}

void Builder::label(int labelID) {
    SkASSERT(labelID >= 0 && labelID < fNumLabels);
    SKIA_RS_BUILDER_CALL(skia_rs_sksl_rp_builder_label, labelID);
}

void Builder::jump(int labelID) {
    SkASSERT(labelID >= 0 && labelID < fNumLabels);
    SKIA_RS_BUILDER_CALL(skia_rs_sksl_rp_builder_jump, labelID);
}

void Builder::branch_if_any_lanes_active(int labelID) {
    SKIA_RS_BUILDER_CALL(skia_rs_sksl_rp_builder_branch_if_any_lanes_active, labelID);
}

void Builder::branch_if_all_lanes_active(int labelID) {
    SKIA_RS_BUILDER_CALL(skia_rs_sksl_rp_builder_branch_if_all_lanes_active, labelID);
}

void Builder::branch_if_no_lanes_active(int labelID) {
    SKIA_RS_BUILDER_CALL(skia_rs_sksl_rp_builder_branch_if_no_lanes_active, labelID);
}

void Builder::branch_if_no_active_lanes_on_stack_top_equal(int value, int labelID) {
    SkASSERT(labelID >= 0 && labelID < fNumLabels);
    SKIA_RS_BUILDER_CALL(skia_rs_sksl_rp_builder_branch_if_no_active_lanes_on_stack_top_equal,
                         value, labelID);
}

void Builder::push_slots_or_immutable(SlotRange src, BuilderOp op) {
    SKIA_RS_BUILDER_CALL(skia_rs_sksl_rp_builder_push_slots_or_immutable,
                         src, static_cast<int32_t>(op));
}

void Builder::push_slots_or_immutable_indirect(SlotRange fixedRange,
                                               int dynamicStackID,
                                               SlotRange limitRange,
                                               BuilderOp op) {
    SKIA_RS_BUILDER_CALL(skia_rs_sksl_rp_builder_push_slots_or_immutable_indirect,
                         fixedRange, dynamicStackID, limitRange, static_cast<int32_t>(op));
}

void Builder::push_uniform(SlotRange src) {
    SKIA_RS_BUILDER_CALL(skia_rs_sksl_rp_builder_push_uniform, src);
}

void Builder::push_uniform_indirect(SlotRange fixedRange,
                                    int dynamicStackID,
                                    SlotRange limitRange) {
    SKIA_RS_BUILDER_CALL(skia_rs_sksl_rp_builder_push_uniform_indirect,
                         fixedRange, dynamicStackID, limitRange);
}

void Builder::trace_var_indirect(int traceMaskStackID,
                                 SlotRange fixedRange,
                                 int dynamicStackID,
                                 SlotRange limitRange) {
    SKIA_RS_BUILDER_CALL(skia_rs_sksl_rp_builder_trace_var_indirect,
                         traceMaskStackID, fixedRange, dynamicStackID, limitRange);
}

void Builder::push_constant_i(int32_t val, int count) {
    SKIA_RS_BUILDER_CALL(skia_rs_sksl_rp_builder_push_constant_i, val, count);
}

void Builder::push_duplicates(int count) {
    SKIA_RS_BUILDER_CALL(skia_rs_sksl_rp_builder_push_duplicates, count);
}

void Builder::push_clone(int numSlots, int offsetFromStackTop) {
    SKIA_RS_BUILDER_CALL(skia_rs_sksl_rp_builder_push_clone, numSlots, offsetFromStackTop);
}

void Builder::push_clone_from_stack(SlotRange range, int otherStackID, int offsetFromStackTop) {
    SKIA_RS_BUILDER_CALL(skia_rs_sksl_rp_builder_push_clone_from_stack,
                         range, otherStackID, offsetFromStackTop);
}

void Builder::push_clone_indirect_from_stack(SlotRange fixedOffset,
                                             int dynamicStackID,
                                             int otherStackID,
                                             int offsetFromStackTop) {
    SKIA_RS_BUILDER_CALL(skia_rs_sksl_rp_builder_push_clone_indirect_from_stack,
                         fixedOffset, dynamicStackID, otherStackID, offsetFromStackTop);
}

void Builder::pop_slots(SlotRange dst) {
    SKIA_RS_BUILDER_CALL(skia_rs_sksl_rp_builder_pop_slots, dst);
}

void Builder::simplifyPopSlotsUnmasked(SlotRange* dst) {
    SKIA_RS_BUILDER_CALL(skia_rs_sksl_rp_builder_simplify_pop_slots_unmasked, dst);
}

void Builder::pop_slots_unmasked(SlotRange dst) {
    SKIA_RS_BUILDER_CALL(skia_rs_sksl_rp_builder_pop_slots_unmasked, dst);
}

void Builder::exchange_src() {
    SKIA_RS_BUILDER_CALL(skia_rs_sksl_rp_builder_exchange_src);
}

void Builder::pop_src_rgba() {
    SKIA_RS_BUILDER_CALL(skia_rs_sksl_rp_builder_pop_src_rgba);
}

void Builder::copy_stack_to_slots(SlotRange dst, int offsetFromStackTop) {
    SKIA_RS_BUILDER_CALL(skia_rs_sksl_rp_builder_copy_stack_to_slots, dst, offsetFromStackTop);
}

void Builder::copy_stack_to_slots_indirect(SlotRange fixedRange,
                                           int dynamicStackID,
                                           SlotRange limitRange) {
    SKIA_RS_BUILDER_CALL(skia_rs_sksl_rp_builder_copy_stack_to_slots_indirect,
                         fixedRange, dynamicStackID, limitRange);
}

void Builder::copy_constant(Slot slot, int constantValue) {
    SKIA_RS_BUILDER_CALL(skia_rs_sksl_rp_builder_copy_constant, slot, constantValue);
}

void Builder::copy_slots_unmasked(SlotRange dst, SlotRange src) {
    SKIA_RS_BUILDER_CALL(skia_rs_sksl_rp_builder_copy_slots_unmasked, dst, src);
}

void Builder::copy_immutable_unmasked(SlotRange dst, SlotRange src) {
    SKIA_RS_BUILDER_CALL(skia_rs_sksl_rp_builder_copy_immutable_unmasked, dst, src);
}

void Builder::copy_uniform_to_slots_unmasked(SlotRange dst, SlotRange src) {
    SKIA_RS_BUILDER_CALL(skia_rs_sksl_rp_builder_copy_uniform_to_slots_unmasked, dst, src);
}

void Builder::copy_stack_to_slots_unmasked(SlotRange dst, int offsetFromStackTop) {
    SKIA_RS_BUILDER_CALL(skia_rs_sksl_rp_builder_copy_stack_to_slots_unmasked,
                         dst, offsetFromStackTop);
}

void Builder::pop_return_mask() {
    SKIA_RS_BUILDER_CALL(skia_rs_sksl_rp_builder_pop_return_mask);
}

void Builder::push_condition_mask() {
    SKIA_RS_BUILDER_CALL(skia_rs_sksl_rp_builder_push_condition_mask);
}

void Builder::merge_condition_mask() {
    SKIA_RS_BUILDER_CALL(skia_rs_sksl_rp_builder_merge_condition_mask);
}

void Builder::zero_slots_unmasked(SlotRange dst) {
    SKIA_RS_BUILDER_CALL(skia_rs_sksl_rp_builder_zero_slots_unmasked, dst);
}

void Builder::swizzle_copy_stack_to_slots(SlotRange dst,
                                          SkSpan<const int8_t> components,
                                          int offsetFromStackTop) {
    SKIA_RS_BUILDER_CALL(skia_rs_sksl_rp_builder_swizzle_copy_stack_to_slots,
                         dst, components.data(), components.size(), offsetFromStackTop);
}

void Builder::swizzle_copy_stack_to_slots_indirect(SlotRange fixedRange,
                                                   int dynamicStackID,
                                                   SlotRange limitRange,
                                                   SkSpan<const int8_t> components,
                                                   int offsetFromStackTop) {
    SKIA_RS_BUILDER_CALL(skia_rs_sksl_rp_builder_swizzle_copy_stack_to_slots_indirect,
                         fixedRange, dynamicStackID, limitRange,
                         components.data(), components.size(), offsetFromStackTop);
}

void Builder::swizzle(int consumedSlots, SkSpan<const int8_t> components) {
    SkASSERT_RELEASE(components.size() <= 16);
    SKIA_RS_BUILDER_CALL(skia_rs_sksl_rp_builder_swizzle,
                         consumedSlots, components.data(), components.size());
}

void Builder::transpose(int columns, int rows) {
    SKIA_RS_BUILDER_CALL(skia_rs_sksl_rp_builder_transpose, columns, rows);
}

void Builder::diagonal_matrix(int columns, int rows) {
    SKIA_RS_BUILDER_CALL(skia_rs_sksl_rp_builder_diagonal_matrix, columns, rows);
}

void Builder::matrix_resize(int origColumns, int origRows, int newColumns, int newRows) {
    SKIA_RS_BUILDER_CALL(skia_rs_sksl_rp_builder_matrix_resize,
                         origColumns, origRows, newColumns, newRows);
}

void Builder::matrix_multiply(int leftColumns, int leftRows, int rightColumns, int rightRows) {
    SKIA_RS_BUILDER_CALL(skia_rs_sksl_rp_builder_matrix_multiply,
                         leftColumns, leftRows, rightColumns, rightRows);
}

void Builder::invoke_shader(int childIdx) {
    SKIA_RS_BUILDER_CALL(skia_rs_sksl_rp_builder_invoke_shader, childIdx);
}

void Builder::invoke_color_filter(int childIdx) {
    SKIA_RS_BUILDER_CALL(skia_rs_sksl_rp_builder_invoke_color_filter, childIdx);
}

void Builder::invoke_blender(int childIdx) {
    SKIA_RS_BUILDER_CALL(skia_rs_sksl_rp_builder_invoke_blender, childIdx);
}

void Builder::invoke_to_linear_srgb() {
    SKIA_RS_BUILDER_CALL(skia_rs_sksl_rp_builder_invoke_to_linear_srgb);
}

void Builder::invoke_from_linear_srgb() {
    SKIA_RS_BUILDER_CALL(skia_rs_sksl_rp_builder_invoke_from_linear_srgb);
}

std::unique_ptr<Program> Builder::finish(int numValueSlots,
                                         int numUniformSlots,
                                         int numImmutableSlots,
                                         DebugTracePriv* debugTrace) {
    SkASSERT(fExecutionMaskWritesEnabled == 0);
    return std::make_unique<Program>(std::move(fInstructions), numValueSlots, numUniformSlots,
                                     numImmutableSlots, fNumLabels, debugTrace);
}

#undef SKIA_RS_BUILDER_CALL

// ============================================================================
// Program implementation
// ============================================================================

Program::StackDepths Program::tempStackMaxDepths() const {
    StackDepths depths;
    int32_t totalSlots = 0;
    bool underflow = false;
    auto cb = [](void* ctx, const int32_t* ptr, size_t len) {
        auto* out = static_cast<StackDepths*>(ctx);
        out->reserve_exact(SkToInt(len));
        for (size_t i = 0; i < len; ++i) {
            out->push_back(ptr[i]);
        }
    };
    skia_rs_sksl_rp_temp_stack_max_depths(fInstructions.data(),
                                          fInstructions.size(),
                                          &totalSlots,
                                          &underflow,
                                          cb,
                                          &depths);
    SkASSERTF_RELEASE(!underflow, "unbalanced temp stack push/pop on stack");
    return depths;
}

Program::Program(TArray<Instruction> instrs,
                 int numValueSlots,
                 int numUniformSlots,
                 int numImmutableSlots,
                 int numLabels,
                 DebugTracePriv* debugTrace)
        : fInstructions(std::move(instrs))
        , fNumValueSlots(numValueSlots)
        , fNumUniformSlots(numUniformSlots)
        , fNumImmutableSlots(numImmutableSlots)
        , fNumLabels(numLabels)
        , fDebugTrace(debugTrace) {
    int32_t totalSlots = 0;
    bool underflow = false;
    auto cb = [](void* ctx, const int32_t* ptr, size_t len) {
        auto* out = static_cast<StackDepths*>(ctx);
        out->reserve_exact(SkToInt(len));
        for (size_t i = 0; i < len; ++i) {
            out->push_back(ptr[i]);
        }
    };
    skia_rs_sksl_rp_temp_stack_max_depths(fInstructions.data(),
                                          fInstructions.size(),
                                          &totalSlots,
                                          &underflow,
                                          cb,
                                          &fTempStackMaxDepths);
    SkASSERTF_RELEASE(!underflow, "unbalanced temp stack push/pop on stack");
    fNumTempStackSlots = totalSlots;

    if (fDebugTrace) {
        fTraceHook = SkSL::Tracer::Make(&fDebugTrace->fTraceInfo);
    }
}

Program::~Program() = default;

std::optional<Program::SlotData> Program::allocateSlotData(SkArenaAlloc* alloc) const {
    SkiaRsSlotLayout layout{};
    if (!skia_rs_sksl_rp_compute_slot_layout(fNumValueSlots,
                                             fNumUniformSlots,
                                             fNumTempStackSlots,
                                             fNumImmutableSlots,
                                             fNumLabels,
                                             SkOpts::raster_pipeline_highp_stride,
                                             &layout)) {
        return std::nullopt;
    }

    float* slotPtr =
            static_cast<float*>(alloc->makeBytesAlignedTo(layout.alloc_size, layout.alignment));
    sk_bzero(slotPtr, layout.alloc_size);

    SlotData s;
    s.values    = {slotPtr,        layout.values_float_count};
    s.stack     = {s.values.end(), layout.stack_float_count};
    s.immutable = {s.stack.end(),  layout.immutable_float_count};
    return s;
}

void Program::makeStages(TArray<Stage>* pipeline,
                         SkArenaAlloc* alloc,
                         SkSpan<const float> uniforms,
                         const SlotData& slots) const {
    SkASSERT(fNumUniformSlots == SkToInt(uniforms.size()));

    struct MakeStagesCtx {
        TArray<Stage>* pipeline;
        SkArenaAlloc* alloc;
        SkSpan<const float> uniforms;
        const SlotData* slots;
        SkSL::TraceHook* traceHook;
    };
    MakeStagesCtx cbCtx{pipeline, alloc, uniforms, &slots, fTraceHook.get()};

    SkiaRsMakeStagesConfig cfg{};
    cfg.num_value_slots = fNumValueSlots;
    cfg.num_uniform_slots = fNumUniformSlots;
    cfg.num_immutable_slots = fNumImmutableSlots;
    cfg.num_labels = fNumLabels;
    cfg.stride_n = SkOpts::raster_pipeline_highp_stride;
    cfg.emit_non_tailcall_rewinds = emit_non_tailcall_rewinds();

    auto immCb = [](void* rawCtx, const int32_t* ptr, size_t len) {
        auto* c = static_cast<MakeStagesCtx*>(rawCtx);
        SkASSERT(len == c->slots->immutable.size());
        for (size_t i = 0; i < len; ++i) {
            c->slots->immutable[i] = sk_bit_cast<float>(ptr[i]);
        }
    };

    auto stagesCb = [](void* rawCtx, const SkiaRsStage* stagesPtr, size_t len) {
        auto* c = static_cast<MakeStagesCtx*>(rawCtx);
        std::byte* basePtr = reinterpret_cast<std::byte*>(c->slots->values.data());
        c->pipeline->reserve_exact(c->pipeline->size() + SkToInt(len));

        for (size_t idx = 0; idx < len; ++idx) {
            const SkiaRsStage& s = stagesPtr[idx];
            ProgramOp op = static_cast<ProgramOp>(s.op);
            void* ctx = nullptr;

            switch (s.ctx_kind) {
                case kCtxNone:
                    ctx = nullptr;
                    break;
                case kCtxBitPunInt:
                    ctx = context_bit_pun(static_cast<intptr_t>(s.i0));
                    break;
                case kCtxInitLaneMasks:
                    ctx = c->alloc->make<SkRasterPipelineContexts::InitLaneMasksCtx>();
                    break;
                case kCtxBranch: {
                    auto* b = c->alloc->make<SkRasterPipelineContexts::BranchCtx>();
                    b->offset = s.i0;
                    ctx = b;
                    break;
                }
                case kCtxBranchIfAllLanesActive: {
                    auto* b = c->alloc->make<SkRasterPipelineContexts::BranchIfAllLanesActiveCtx>();
                    b->offset = s.i0;
                    ctx = b;
                    break;
                }
                case kCtxBranchIfEqual: {
                    auto* b = c->alloc->make<SkRasterPipelineContexts::BranchIfEqualCtx>();
                    b->offset = s.i0;
                    b->value = s.i1;
                    b->ptr = reinterpret_cast<const int*>(basePtr + s.u0);
                    ctx = b;
                    break;
                }
                case kCtxPtrOffset:
                    ctx = basePtr + s.u0;
                    break;
                case kCtxConstant: {
                    SkRasterPipelineContexts::ConstantCtx cc;
                    cc.dst = s.u0;
                    cc.value = s.i0;
                    ctx = SkRPCtxUtils::Pack(cc, c->alloc);
                    break;
                }
                case kCtxBinaryOp: {
                    SkRasterPipelineContexts::BinaryOpCtx bc;
                    bc.dst = s.u0;
                    bc.src = s.u1;
                    ctx = SkRPCtxUtils::Pack(bc, c->alloc);
                    break;
                }
                case kCtxTernaryOp: {
                    SkRasterPipelineContexts::TernaryOpCtx tc;
                    tc.dst = s.u0;
                    tc.delta = s.u1;
                    ctx = SkRPCtxUtils::Pack(tc, c->alloc);
                    break;
                }
                case kCtxSwizzle: {
                    SkRasterPipelineContexts::SwizzleCtx sc;
                    sc.dst = s.u0;
                    std::memcpy(sc.offsets, s.bytes4, 4);
                    ctx = SkRPCtxUtils::Pack(sc, c->alloc);
                    break;
                }
                case kCtxShuffle: {
                    auto* sc = c->alloc->make<SkRasterPipelineContexts::ShuffleCtx>();
                    sc->ptr = reinterpret_cast<int32_t*>(basePtr + s.u0);
                    sc->count = s.i0;
                    std::memcpy(sc->offsets, s.offsets16, sizeof(sc->offsets));
                    ctx = sc;
                    break;
                }
                case kCtxMatrixMultiply: {
                    SkRasterPipelineContexts::MatrixMultiplyCtx mc;
                    mc.dst = s.u0;
                    mc.leftColumns = s.bytes4[0];
                    mc.leftRows = s.bytes4[1];
                    mc.rightColumns = s.bytes4[2];
                    mc.rightRows = s.bytes4[3];
                    ctx = SkRPCtxUtils::Pack(mc, c->alloc);
                    break;
                }
                case kCtxUniform: {
                    auto* uc = c->alloc->make<SkRasterPipelineContexts::UniformCtx>();
                    uc->dst = reinterpret_cast<int32_t*>(basePtr + s.u0);
                    uc->src = reinterpret_cast<const int32_t*>(&c->uniforms[s.u1]);
                    ctx = uc;
                    break;
                }
                case kCtxSwizzleCopy: {
                    auto* sc = c->alloc->make<SkRasterPipelineContexts::SwizzleCopyCtx>();
                    sc->dst = reinterpret_cast<int32_t*>(basePtr + s.u0);
                    sc->src = reinterpret_cast<const int32_t*>(basePtr + s.u1);
                    std::memcpy(sc->offsets, s.offsets16, sizeof(sc->offsets));
                    ctx = sc;
                    break;
                }
                case kCtxCopyIndirect: {
                    auto* ic = c->alloc->make<SkRasterPipelineContexts::CopyIndirectCtx>();
                    ic->dst = reinterpret_cast<int32_t*>(basePtr + s.u0);
                    ic->src = s.flag0
                            ? reinterpret_cast<const int32_t*>(&c->uniforms[s.u1])
                            : reinterpret_cast<const int32_t*>(basePtr + s.u1);
                    ic->indirectOffset = reinterpret_cast<const uint32_t*>(basePtr + s.u2);
                    ic->indirectLimit = s.u3;
                    ic->slots = s.u4;
                    ctx = ic;
                    break;
                }
                case kCtxSwizzleCopyIndirect: {
                    auto* ic = c->alloc->make<SkRasterPipelineContexts::SwizzleCopyIndirectCtx>();
                    ic->dst = reinterpret_cast<int32_t*>(basePtr + s.u0);
                    ic->src = reinterpret_cast<const int32_t*>(basePtr + s.u1);
                    ic->indirectOffset = reinterpret_cast<const uint32_t*>(basePtr + s.u2);
                    ic->indirectLimit = s.u3;
                    ic->slots = s.u4;
                    std::memcpy(ic->offsets, s.offsets16, sizeof(ic->offsets));
                    ctx = ic;
                    break;
                }
                case kCtxCaseOp: {
                    SkRasterPipelineContexts::CaseOpCtx cc;
                    cc.expectedValue = s.i0;
                    cc.offset = s.u0;
                    ctx = SkRPCtxUtils::Pack(cc, c->alloc);
                    break;
                }
                case kCtxTraceLine: {
                    auto* tc = c->alloc->make<SkRasterPipelineContexts::TraceLineCtx>();
                    tc->traceMask = reinterpret_cast<const int*>(basePtr + s.u0);
                    tc->traceHook = c->traceHook;
                    tc->lineNumber = s.i0;
                    ctx = tc;
                    break;
                }
                case kCtxTraceScope: {
                    auto* tc = c->alloc->make<SkRasterPipelineContexts::TraceScopeCtx>();
                    tc->traceMask = reinterpret_cast<const int*>(basePtr + s.u0);
                    tc->traceHook = c->traceHook;
                    tc->delta = s.i0;
                    ctx = tc;
                    break;
                }
                case kCtxTraceFunc: {
                    auto* tc = c->alloc->make<SkRasterPipelineContexts::TraceFuncCtx>();
                    tc->traceMask = reinterpret_cast<const int*>(basePtr + s.u0);
                    tc->traceHook = c->traceHook;
                    tc->funcIdx = s.i0;
                    ctx = tc;
                    break;
                }
                case kCtxTraceVar: {
                    auto* tc = c->alloc->make<SkRasterPipelineContexts::TraceVarCtx>();
                    tc->traceMask = reinterpret_cast<const int*>(basePtr + s.u0);
                    tc->traceHook = c->traceHook;
                    tc->slotIdx = s.i0;
                    tc->numSlots = s.i1;
                    tc->data = reinterpret_cast<const int*>(basePtr + s.u1);
                    tc->indirectOffset = s.flag0
                            ? reinterpret_cast<const uint32_t*>(basePtr + s.u2)
                            : nullptr;
                    tc->indirectLimit = s.u3;
                    ctx = tc;
                    break;
                }
            }
            c->pipeline->push_back({op, ctx});
        }
    };

    skia_rs_sksl_rp_make_stages(fInstructions.data(),
                                fInstructions.size(),
                                fTempStackMaxDepths.data(),
                                fTempStackMaxDepths.size(),
                                &cfg,
                                immCb,
                                stagesCb,
                                &cbCtx);
}

bool Program::appendStages(SkRasterPipeline* pipeline,
                           SkArenaAlloc* alloc,
                           RP::Callbacks* callbacks,
                           SkSpan<const float> uniforms) const {
#if defined(SKSL_STANDALONE)
    return false;
#else
    TArray<Stage> stages;
    std::optional<SlotData> slotData = this->allocateSlotData(alloc);
    if (!slotData) {
        return false;
    }
    this->makeStages(&stages, alloc, uniforms, *slotData);

    TArray<SkRasterPipelineContexts::BranchCtx*> branchContexts;
    branchContexts.reserve_exact(fNumLabels);
    TArray<int32_t> branchFromIndices;
    branchFromIndices.reserve_exact(fNumLabels);
    TArray<int32_t> labelOffsets;
    labelOffsets.push_back_n(fNumLabels, -1);
    TArray<int32_t> branchGoesToLabel;
    branchGoesToLabel.reserve_exact(fNumLabels);

    auto resetBasePointer = [&]() {
        pipeline->append(SkRasterPipelineOp::set_base_pointer, (*slotData).values.data());
    };

    auto failAndNeutralizeBranches = [&]() -> bool {
        for (SkRasterPipelineContexts::BranchCtx* branchCtx : branchContexts) {
            branchCtx->offset = 1;
        }
        return false;
    };

    resetBasePointer();

    for (const Stage& stage : stages) {
        switch (stage.op) {
            case ProgramOp::stack_rewind:
                pipeline->appendStackRewind();
                break;

            case ProgramOp::invoke_shader:
                if (!callbacks || !callbacks->appendShader(sk_bit_cast<intptr_t>(stage.ctx))) {
                    return failAndNeutralizeBranches();
                }
                resetBasePointer();
                break;

            case ProgramOp::invoke_color_filter:
                if (!callbacks ||
                    !callbacks->appendColorFilter(sk_bit_cast<intptr_t>(stage.ctx))) {
                    return failAndNeutralizeBranches();
                }
                resetBasePointer();
                break;

            case ProgramOp::invoke_blender:
                if (!callbacks || !callbacks->appendBlender(sk_bit_cast<intptr_t>(stage.ctx))) {
                    return failAndNeutralizeBranches();
                }
                resetBasePointer();
                break;

            case ProgramOp::invoke_to_linear_srgb:
                if (!callbacks) {
                    return failAndNeutralizeBranches();
                }
                callbacks->toLinearSrgb(stage.ctx);
                break;

            case ProgramOp::invoke_from_linear_srgb:
                if (!callbacks) {
                    return failAndNeutralizeBranches();
                }
                callbacks->fromLinearSrgb(stage.ctx);
                break;

            case ProgramOp::label: {
                int labelID = sk_bit_cast<intptr_t>(stage.ctx);
                SkASSERT(labelID >= 0 && labelID < fNumLabels);
                labelOffsets[labelID] = pipeline->getNumStages();
                break;
            }
            case ProgramOp::jump:
            case ProgramOp::branch_if_all_lanes_active:
            case ProgramOp::branch_if_any_lanes_active:
            case ProgramOp::branch_if_no_lanes_active:
            case ProgramOp::branch_if_no_active_lanes_eq: {
                auto* branchCtx = static_cast<SkRasterPipelineContexts::BranchCtx*>(stage.ctx);
                int labelID = branchCtx->offset;
                SkASSERT(labelID >= 0 && labelID < fNumLabels);

                int fromIdx = pipeline->getNumStages();
                branchCtx->offset = fromIdx;

                branchContexts.push_back(branchCtx);
                branchFromIndices.push_back(fromIdx);
                branchGoesToLabel.push_back(labelID);
                [[fallthrough]];
            }
            default:
                SkASSERT((int)stage.op < kNumRasterPipelineHighpOps);
                pipeline->append((SkRasterPipelineOp)stage.op, stage.ctx);
                break;
        }
    }

    if (!branchContexts.empty()) {
        TArray<int32_t> relOffsets;
        relOffsets.resize(branchContexts.size());
        skia_rs_sksl_rp_resolve_branch_offsets(branchFromIndices.data(),
                                               branchGoesToLabel.data(),
                                               branchContexts.size(),
                                               labelOffsets.data(),
                                               labelOffsets.size(),
                                               relOffsets.data());
        for (int i = 0; i < branchContexts.size(); ++i) {
            branchContexts[i]->offset = relOffsets[i];
        }
    }

    return true;
#endif
}

void Program::dump(SkWStream* out, bool writeInstructionCount) const {
    SkiaRsMakeStagesConfig cfg{};
    cfg.num_value_slots = fNumValueSlots;
    cfg.num_uniform_slots = fNumUniformSlots;
    cfg.num_immutable_slots = fNumImmutableSlots;
    cfg.num_labels = fNumLabels;
    cfg.stride_n = SkOpts::raster_pipeline_highp_stride;
    cfg.emit_non_tailcall_rewinds = emit_non_tailcall_rewinds();

    std::vector<SkiaRsDumpSlotDebugInfo> slotInfo;
    std::vector<SkiaRsDumpSlotDebugInfo> uniformInfo;
    std::vector<SkiaRsStringView> funcNames;
    SkiaRsDumpDebugTrace dt{};
    const SkiaRsDumpDebugTrace* dtPtr = nullptr;

    if (fDebugTrace) {
        slotInfo.reserve(fDebugTrace->fSlotInfo.size());
        for (const SlotDebugInfo& info : fDebugTrace->fSlotInfo) {
            SkiaRsDumpSlotDebugInfo fi{};
            fi.name_ptr = reinterpret_cast<const uint8_t*>(info.name.data());
            fi.name_len = info.name.size();
            fi.group_index = info.groupIndex;
            fi.pos_start_offset = info.pos.valid() ? info.pos.startOffset() : 0;
            fi.fn_return_value = info.fnReturnValue;
            fi.columns = info.columns;
            fi.rows = info.rows;
            fi.component_index = info.componentIndex;
            fi.number_kind = static_cast<int8_t>(info.numberKind);
            fi.pos_valid = info.pos.valid();
            slotInfo.push_back(fi);
        }

        uniformInfo.reserve(fDebugTrace->fUniformInfo.size());
        for (const SlotDebugInfo& info : fDebugTrace->fUniformInfo) {
            SkiaRsDumpSlotDebugInfo fi{};
            fi.name_ptr = reinterpret_cast<const uint8_t*>(info.name.data());
            fi.name_len = info.name.size();
            fi.group_index = info.groupIndex;
            fi.pos_start_offset = info.pos.valid() ? info.pos.startOffset() : 0;
            fi.fn_return_value = info.fnReturnValue;
            fi.columns = info.columns;
            fi.rows = info.rows;
            fi.component_index = info.componentIndex;
            fi.number_kind = static_cast<int8_t>(info.numberKind);
            fi.pos_valid = info.pos.valid();
            uniformInfo.push_back(fi);
        }

        funcNames.reserve(fDebugTrace->fFuncInfo.size());
        for (const FunctionDebugInfo& fn : fDebugTrace->fFuncInfo) {
            funcNames.push_back(SkiaRsStringView{
                    reinterpret_cast<const uint8_t*>(fn.name.data()),
                    fn.name.size(),
            });
        }

        dt.slot_info_ptr = slotInfo.data();
        dt.slot_info_len = slotInfo.size();
        dt.uniform_info_ptr = uniformInfo.data();
        dt.uniform_info_len = uniformInfo.size();
        dt.func_names_ptr = funcNames.data();
        dt.func_names_len = funcNames.size();
        dtPtr = &dt;
    }

    auto outCb = [](void* ctx, const uint8_t* ptr, size_t len) {
        static_cast<SkWStream*>(ctx)->write(ptr, len);
    };

    skia_rs_sksl_rp_dump_program(fInstructions.data(),
                                 fInstructions.size(),
                                 fTempStackMaxDepths.data(),
                                 fTempStackMaxDepths.size(),
                                 &cfg,
                                 dtPtr,
                                 writeInstructionCount,
                                 outCb,
                                 out);
}

}  // namespace SkSL::RP
