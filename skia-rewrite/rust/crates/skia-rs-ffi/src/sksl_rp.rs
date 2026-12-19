//! C++/Rust FFI exports for Phase 3 Module P3.7 (`skia-rs-sksl-rp`).
//!
//! Thin `extern "C"` wrappers delegating all Raster Pipeline builder, disassembler,
//! and AST-to-RP codegen logic to `#![forbid(unsafe_code)]` crate `skia_rs_sksl_rp`.

use std::ffi::c_void;
use std::slice;

use skia_rs_sksl_rp::builder::{
    compute_slot_layout, dump_program, make_stages, resolve_branch_offsets, temp_stack_max_depths,
    DumpDebugTrace, DumpSlotDebugInfo, InstructionList, MakeStagesConfig, RpBuilder, SlotLayout,
    StageContext,
};
use skia_rs_sksl_rp::codegen::{
    generate_raster_pipeline_program, IrExpr, IrExprKind, IrField, IrFunction, IrGlobalVarDecl,
    IrPos, IrProgram, IrStmt, IrStmtKind, IrSwitchCase, IrType, IrVariable,
};
use skia_rs_sksl_rp::types::{
    BlockKind, BuilderOp, Instruction, IntrinsicKind, NumberKind, OperatorKind, ReturnComplexity,
    Slot, SlotRange, TypeKind,
};

// ============================================================================
// Raw slice helpers
// ============================================================================

#[inline]
unsafe fn slice_from_raw<'a, T>(ptr: *const T, len: usize) -> &'a [T] {
    if ptr.is_null() || len == 0 {
        &[]
    } else {
        slice::from_raw_parts(ptr, len)
    }
}

#[inline]
unsafe fn slice_from_raw_mut<'a, T>(ptr: *mut T, len: usize) -> &'a mut [T] {
    if ptr.is_null() || len == 0 {
        &mut []
    } else {
        slice::from_raw_parts_mut(ptr, len)
    }
}

#[inline]
unsafe fn str_from_raw<'a>(ptr: *const u8, len: usize) -> &'a str {
    if ptr.is_null() || len == 0 {
        ""
    } else {
        std::str::from_utf8_unchecked(slice::from_raw_parts(ptr, len))
    }
}

// ============================================================================
// Part 1: Builder FFI
// ============================================================================

#[repr(C)]
pub struct FfiBuilderView {
    pub list_ctx: *mut c_void,
    pub len_fn: unsafe extern "C" fn(*mut c_void) -> usize,
    pub get_fn: unsafe extern "C" fn(*mut c_void, usize) -> Instruction,
    pub set_fn: unsafe extern "C" fn(*mut c_void, usize, Instruction),
    pub push_fn: unsafe extern "C" fn(*mut c_void, Instruction),
    pub pop_fn: unsafe extern "C" fn(*mut c_void) -> bool,
    pub num_labels: i32,
    pub execution_mask_writes_enabled: i32,
    pub current_stack_id: i32,
    pub pad: i32,
}

struct CppInstructionList {
    ctx: *mut c_void,
    len_fn: unsafe extern "C" fn(*mut c_void) -> usize,
    get_fn: unsafe extern "C" fn(*mut c_void, usize) -> Instruction,
    set_fn: unsafe extern "C" fn(*mut c_void, usize, Instruction),
    push_fn: unsafe extern "C" fn(*mut c_void, Instruction),
    pop_fn: unsafe extern "C" fn(*mut c_void) -> bool,
}

impl InstructionList for CppInstructionList {
    #[inline]
    fn len(&self) -> usize {
        unsafe { (self.len_fn)(self.ctx) }
    }
    #[inline]
    fn get(&self, index: usize) -> Instruction {
        unsafe { (self.get_fn)(self.ctx, index) }
    }
    #[inline]
    fn set(&mut self, index: usize, inst: Instruction) {
        unsafe { (self.set_fn)(self.ctx, index, inst) }
    }
    #[inline]
    fn push(&mut self, inst: Instruction) {
        unsafe { (self.push_fn)(self.ctx, inst) }
    }
    #[inline]
    fn pop(&mut self) -> Option<Instruction> {
        let len = self.len();
        if len == 0 {
            return None;
        }
        let last = self.get(len - 1);
        if unsafe { (self.pop_fn)(self.ctx) } {
            Some(last)
        } else {
            None
        }
    }
}

#[inline]
unsafe fn with_builder<R>(
    view: *mut FfiBuilderView,
    f: impl FnOnce(&mut RpBuilder<CppInstructionList>) -> R,
) -> R {
    let v = &mut *view;
    let list = CppInstructionList {
        ctx: v.list_ctx,
        len_fn: v.len_fn,
        get_fn: v.get_fn,
        set_fn: v.set_fn,
        push_fn: v.push_fn,
        pop_fn: v.pop_fn,
    };
    let mut builder = RpBuilder::with_list(
        list,
        v.num_labels,
        v.execution_mask_writes_enabled,
        v.current_stack_id,
    );
    let r = f(&mut builder);
    v.num_labels = builder.num_labels;
    v.execution_mask_writes_enabled = builder.execution_mask_writes_enabled;
    v.current_stack_id = builder.current_stack_id;
    r
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_builder_append_instruction(
    view: *mut FfiBuilderView,
    op: i32,
    slot_a: Slot,
    slot_b: Slot,
    imm_a: i32,
    imm_b: i32,
    imm_c: i32,
    imm_d: i32,
) {
    let op = BuilderOp::from_i32(op).unwrap_or(BuilderOp::unsupported);
    with_builder(view, |b| {
        b.append_instruction(op, slot_a, slot_b, imm_a, imm_b, imm_c, imm_d)
    });
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_builder_unary_op(
    view: *mut FfiBuilderView,
    op: i32,
    slots: i32,
) {
    let op = BuilderOp::from_i32(op).unwrap_or(BuilderOp::unsupported);
    with_builder(view, |b| b.unary_op(op, slots));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_builder_binary_op(
    view: *mut FfiBuilderView,
    op: i32,
    slots: i32,
) {
    let op = BuilderOp::from_i32(op).unwrap_or(BuilderOp::unsupported);
    with_builder(view, |b| b.binary_op(op, slots));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_builder_ternary_op(
    view: *mut FfiBuilderView,
    op: i32,
    slots: i32,
) {
    let op = BuilderOp::from_i32(op).unwrap_or(BuilderOp::unsupported);
    with_builder(view, |b| b.ternary_op(op, slots));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_builder_dot_floats(
    view: *mut FfiBuilderView,
    slots: i32,
) {
    with_builder(view, |b| b.dot_floats(slots));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_builder_refract_floats(view: *mut FfiBuilderView) {
    with_builder(view, |b| b.refract_floats());
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_builder_inverse_matrix(
    view: *mut FfiBuilderView,
    n: i32,
) {
    with_builder(view, |b| b.inverse_matrix(n));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_builder_pad_stack(
    view: *mut FfiBuilderView,
    count: i32,
) {
    with_builder(view, |b| b.pad_stack(count));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_builder_simplify_immediate_unmasked_op(
    view: *mut FfiBuilderView,
) -> bool {
    with_builder(view, |b| b.simplify_immediate_unmasked_op())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_builder_discard_stack(
    view: *mut FfiBuilderView,
    count: i32,
    stack_id: i32,
) {
    with_builder(view, |b| b.discard_stack(count, stack_id));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_builder_label(
    view: *mut FfiBuilderView,
    label_id: i32,
) {
    with_builder(view, |b| b.label(label_id));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_builder_jump(
    view: *mut FfiBuilderView,
    label_id: i32,
) {
    with_builder(view, |b| b.jump(label_id));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_builder_branch_if_any_lanes_active(
    view: *mut FfiBuilderView,
    label_id: i32,
) {
    with_builder(view, |b| b.branch_if_any_lanes_active(label_id));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_builder_branch_if_all_lanes_active(
    view: *mut FfiBuilderView,
    label_id: i32,
) {
    with_builder(view, |b| b.branch_if_all_lanes_active(label_id));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_builder_branch_if_no_lanes_active(
    view: *mut FfiBuilderView,
    label_id: i32,
) {
    with_builder(view, |b| b.branch_if_no_lanes_active(label_id));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_builder_branch_if_no_active_lanes_on_stack_top_equal(
    view: *mut FfiBuilderView,
    value: i32,
    label_id: i32,
) {
    with_builder(view, |b| {
        b.branch_if_no_active_lanes_on_stack_top_equal(value, label_id)
    });
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_builder_push_slots_or_immutable(
    view: *mut FfiBuilderView,
    src: SlotRange,
    op: i32,
) {
    let op = BuilderOp::from_i32(op).unwrap_or(BuilderOp::unsupported);
    with_builder(view, |b| b.push_slots_or_immutable(src, op));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_builder_push_slots_or_immutable_indirect(
    view: *mut FfiBuilderView,
    fixed_range: SlotRange,
    dynamic_stack_id: i32,
    limit_range: SlotRange,
    op: i32,
) {
    let op = BuilderOp::from_i32(op).unwrap_or(BuilderOp::unsupported);
    with_builder(view, |b| {
        b.push_slots_or_immutable_indirect(fixed_range, dynamic_stack_id, limit_range, op)
    });
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_builder_push_uniform(
    view: *mut FfiBuilderView,
    src: SlotRange,
) {
    with_builder(view, |b| b.push_uniform(src));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_builder_push_uniform_indirect(
    view: *mut FfiBuilderView,
    fixed_range: SlotRange,
    dynamic_stack_id: i32,
    limit_range: SlotRange,
) {
    with_builder(view, |b| {
        b.push_uniform_indirect(fixed_range, dynamic_stack_id, limit_range)
    });
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_builder_trace_var_indirect(
    view: *mut FfiBuilderView,
    trace_mask_stack_id: i32,
    fixed_range: SlotRange,
    dynamic_stack_id: i32,
    limit_range: SlotRange,
) {
    with_builder(view, |b| {
        b.trace_var_indirect(
            trace_mask_stack_id,
            fixed_range,
            dynamic_stack_id,
            limit_range,
        )
    });
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_builder_push_constant_i(
    view: *mut FfiBuilderView,
    val: i32,
    count: i32,
) {
    with_builder(view, |b| b.push_constant_i(val, count));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_builder_push_duplicates(
    view: *mut FfiBuilderView,
    count: i32,
) {
    with_builder(view, |b| b.push_duplicates(count));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_builder_push_clone(
    view: *mut FfiBuilderView,
    num_slots: i32,
    offset_from_stack_top: i32,
) {
    with_builder(view, |b| b.push_clone(num_slots, offset_from_stack_top));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_builder_push_clone_from_stack(
    view: *mut FfiBuilderView,
    range: SlotRange,
    other_stack_id: i32,
    offset_from_stack_top: i32,
) {
    with_builder(view, |b| {
        b.push_clone_from_stack(range, other_stack_id, offset_from_stack_top)
    });
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_builder_push_clone_indirect_from_stack(
    view: *mut FfiBuilderView,
    fixed_offset: SlotRange,
    dynamic_stack_id: i32,
    other_stack_id: i32,
    offset_from_stack_top: i32,
) {
    with_builder(view, |b| {
        b.push_clone_indirect_from_stack(
            fixed_offset,
            dynamic_stack_id,
            other_stack_id,
            offset_from_stack_top,
        )
    });
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_builder_pop_slots(
    view: *mut FfiBuilderView,
    dst: SlotRange,
) {
    with_builder(view, |b| b.pop_slots(dst));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_builder_simplify_pop_slots_unmasked(
    view: *mut FfiBuilderView,
    dst: *mut SlotRange,
) {
    if !dst.is_null() {
        with_builder(view, |b| b.simplify_pop_slots_unmasked(&mut *dst));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_builder_pop_slots_unmasked(
    view: *mut FfiBuilderView,
    dst: SlotRange,
) {
    with_builder(view, |b| b.pop_slots_unmasked(dst));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_builder_exchange_src(view: *mut FfiBuilderView) {
    with_builder(view, |b| b.exchange_src());
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_builder_pop_src_rgba(view: *mut FfiBuilderView) {
    with_builder(view, |b| b.pop_src_rgba());
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_builder_copy_stack_to_slots(
    view: *mut FfiBuilderView,
    dst: SlotRange,
    offset_from_stack_top: i32,
) {
    with_builder(view, |b| {
        b.copy_stack_to_slots(dst, offset_from_stack_top)
    });
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_builder_copy_stack_to_slots_indirect(
    view: *mut FfiBuilderView,
    fixed_range: SlotRange,
    dynamic_stack_id: i32,
    limit_range: SlotRange,
) {
    with_builder(view, |b| {
        b.copy_stack_to_slots_indirect(fixed_range, dynamic_stack_id, limit_range)
    });
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_builder_copy_constant(
    view: *mut FfiBuilderView,
    slot: Slot,
    constant_value: i32,
) {
    with_builder(view, |b| b.copy_constant(slot, constant_value));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_builder_copy_slots_unmasked(
    view: *mut FfiBuilderView,
    dst: SlotRange,
    src: SlotRange,
) {
    with_builder(view, |b| b.copy_slots_unmasked(dst, src));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_builder_copy_immutable_unmasked(
    view: *mut FfiBuilderView,
    dst: SlotRange,
    src: SlotRange,
) {
    with_builder(view, |b| b.copy_immutable_unmasked(dst, src));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_builder_copy_uniform_to_slots_unmasked(
    view: *mut FfiBuilderView,
    dst: SlotRange,
    src: SlotRange,
) {
    with_builder(view, |b| b.copy_uniform_to_slots_unmasked(dst, src));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_builder_copy_stack_to_slots_unmasked(
    view: *mut FfiBuilderView,
    dst: SlotRange,
    offset_from_stack_top: i32,
) {
    with_builder(view, |b| {
        b.copy_stack_to_slots_unmasked(dst, offset_from_stack_top)
    });
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_builder_pop_return_mask(view: *mut FfiBuilderView) {
    with_builder(view, |b| b.pop_return_mask());
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_builder_push_condition_mask(view: *mut FfiBuilderView) {
    with_builder(view, |b| b.push_condition_mask());
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_builder_merge_condition_mask(view: *mut FfiBuilderView) {
    with_builder(view, |b| b.merge_condition_mask());
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_builder_zero_slots_unmasked(
    view: *mut FfiBuilderView,
    dst: SlotRange,
) {
    with_builder(view, |b| b.zero_slots_unmasked(dst));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_builder_swizzle_copy_stack_to_slots(
    view: *mut FfiBuilderView,
    dst: SlotRange,
    comp_ptr: *const i8,
    comp_len: usize,
    offset_from_stack_top: i32,
) {
    let comps = slice_from_raw(comp_ptr, comp_len);
    with_builder(view, |b| {
        b.swizzle_copy_stack_to_slots(dst, comps, offset_from_stack_top)
    });
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_builder_swizzle_copy_stack_to_slots_indirect(
    view: *mut FfiBuilderView,
    fixed_range: SlotRange,
    dynamic_stack_id: i32,
    limit_range: SlotRange,
    comp_ptr: *const i8,
    comp_len: usize,
    offset_from_stack_top: i32,
) {
    let comps = slice_from_raw(comp_ptr, comp_len);
    with_builder(view, |b| {
        b.swizzle_copy_stack_to_slots_indirect(
            fixed_range,
            dynamic_stack_id,
            limit_range,
            comps,
            offset_from_stack_top,
        )
    });
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_builder_swizzle(
    view: *mut FfiBuilderView,
    consumed_slots: i32,
    comp_ptr: *const i8,
    comp_len: usize,
) {
    let comps = slice_from_raw(comp_ptr, comp_len);
    with_builder(view, |b| b.swizzle(consumed_slots, comps));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_builder_transpose(
    view: *mut FfiBuilderView,
    columns: i32,
    rows: i32,
) {
    with_builder(view, |b| b.transpose(columns, rows));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_builder_diagonal_matrix(
    view: *mut FfiBuilderView,
    columns: i32,
    rows: i32,
) {
    with_builder(view, |b| b.diagonal_matrix(columns, rows));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_builder_matrix_resize(
    view: *mut FfiBuilderView,
    orig_cols: i32,
    orig_rows: i32,
    new_cols: i32,
    new_rows: i32,
) {
    with_builder(view, |b| {
        b.matrix_resize(orig_cols, orig_rows, new_cols, new_rows)
    });
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_builder_matrix_multiply(
    view: *mut FfiBuilderView,
    left_cols: i32,
    left_rows: i32,
    right_cols: i32,
    right_rows: i32,
) {
    with_builder(view, |b| {
        b.matrix_multiply(left_cols, left_rows, right_cols, right_rows)
    });
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_builder_invoke_shader(
    view: *mut FfiBuilderView,
    child_idx: i32,
) {
    with_builder(view, |b| b.invoke_shader(child_idx));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_builder_invoke_color_filter(
    view: *mut FfiBuilderView,
    child_idx: i32,
) {
    with_builder(view, |b| b.invoke_color_filter(child_idx));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_builder_invoke_blender(
    view: *mut FfiBuilderView,
    child_idx: i32,
) {
    with_builder(view, |b| b.invoke_blender(child_idx));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_builder_invoke_to_linear_srgb(view: *mut FfiBuilderView) {
    with_builder(view, |b| b.invoke_to_linear_srgb());
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_builder_invoke_from_linear_srgb(
    view: *mut FfiBuilderView,
) {
    with_builder(view, |b| b.invoke_from_linear_srgb());
}

// ============================================================================
// Part 2: Program FFI (stack depths, slot layout, makeStages, branch patching, dump)
// ============================================================================

pub type FfiI32SliceCallback =
    Option<unsafe extern "C" fn(ctx: *mut c_void, ptr: *const i32, len: usize)>;
pub type FfiStringCallback =
    Option<unsafe extern "C" fn(ctx: *mut c_void, ptr: *const u8, len: usize)>;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FfiMakeStagesConfig {
    pub num_value_slots: i32,
    pub num_uniform_slots: i32,
    pub num_immutable_slots: i32,
    pub num_labels: i32,
    pub stride_n: usize,
    pub emit_non_tailcall_rewinds: bool,
    pub pad: [u8; 7],
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FfiStageCtxKind {
    None = 0,
    BitPunInt = 1,
    InitLaneMasks = 2,
    Branch = 3,
    BranchIfAllLanesActive = 4,
    BranchIfEqual = 5,
    PtrOffset = 6,
    Constant = 7,
    BinaryOp = 8,
    TernaryOp = 9,
    Swizzle = 10,
    Shuffle = 11,
    MatrixMultiply = 12,
    Uniform = 13,
    SwizzleCopy = 14,
    CopyIndirect = 15,
    SwizzleCopyIndirect = 16,
    CaseOp = 17,
    TraceLine = 18,
    TraceScope = 19,
    TraceFunc = 20,
    TraceVar = 21,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FfiStage {
    pub op: i32,
    pub u0: u32,
    pub u1: u32,
    pub u2: u32,
    pub u3: u32,
    pub u4: u32,
    pub i0: i32,
    pub i1: i32,
    pub offsets16: [u16; 16],
    pub bytes4: [u8; 4],
    pub ctx_kind: u8,
    pub flag0: bool,
    pub pad: [u8; 2],
}

pub type FfiStagesCallback =
    Option<unsafe extern "C" fn(ctx: *mut c_void, ptr: *const FfiStage, len: usize)>;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FfiDumpSlotDebugInfo {
    pub name_ptr: *const u8,
    pub name_len: usize,
    pub group_index: i32,
    pub pos_start_offset: i32,
    pub fn_return_value: i32,
    pub columns: u8,
    pub rows: u8,
    pub component_index: u8,
    pub number_kind: i8,
    pub pos_valid: bool,
    pub pad: [u8; 7],
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FfiStringView {
    pub ptr: *const u8,
    pub len: usize,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FfiDumpDebugTrace {
    pub slot_info_ptr: *const FfiDumpSlotDebugInfo,
    pub slot_info_len: usize,
    pub uniform_info_ptr: *const FfiDumpSlotDebugInfo,
    pub uniform_info_len: usize,
    pub func_names_ptr: *const FfiStringView,
    pub func_names_len: usize,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_temp_stack_max_depths(
    instrs_ptr: *const Instruction,
    instrs_len: usize,
    out_total_slots: *mut i32,
    out_underflow: *mut bool,
    depths_cb: FfiI32SliceCallback,
    cb_ctx: *mut c_void,
) {
    let instrs = slice_from_raw(instrs_ptr, instrs_len);
    let res = temp_stack_max_depths(instrs);
    if !out_total_slots.is_null() {
        *out_total_slots = res.total_temp_stack_slots;
    }
    if !out_underflow.is_null() {
        *out_underflow = res.underflow;
    }
    if let Some(cb) = depths_cb {
        cb(cb_ctx, res.depths.as_ptr(), res.depths.len());
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_compute_slot_layout(
    num_value_slots: i32,
    num_uniform_slots: i32,
    num_temp_stack_slots: i32,
    num_immutable_slots: i32,
    num_labels: i32,
    stride_n: usize,
    out_layout: *mut SlotLayout,
) -> bool {
    if out_layout.is_null() {
        return false;
    }
    match compute_slot_layout(
        num_value_slots,
        num_uniform_slots,
        num_temp_stack_slots,
        num_immutable_slots,
        num_labels,
        stride_n,
    ) {
        Some(layout) => {
            *out_layout = layout;
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_make_stages(
    instrs_ptr: *const Instruction,
    instrs_len: usize,
    depths_ptr: *const i32,
    depths_len: usize,
    cfg_ptr: *const FfiMakeStagesConfig,
    imm_cb: FfiI32SliceCallback,
    stages_cb: FfiStagesCallback,
    cb_ctx: *mut c_void,
) {
    if cfg_ptr.is_null() {
        return;
    }
    let c = *cfg_ptr;
    let instrs = slice_from_raw(instrs_ptr, instrs_len);
    let depths = slice_from_raw(depths_ptr, depths_len);
    let cfg = MakeStagesConfig {
        num_value_slots: c.num_value_slots,
        num_uniform_slots: c.num_uniform_slots,
        num_immutable_slots: c.num_immutable_slots,
        num_labels: c.num_labels,
        stride_n: c.stride_n,
        emit_non_tailcall_rewinds: c.emit_non_tailcall_rewinds,
    };

    let lowered = make_stages(instrs, depths, cfg);

    if let Some(cb) = imm_cb {
        cb(
            cb_ctx,
            lowered.immutable_bits.as_ptr(),
            lowered.immutable_bits.len(),
        );
    }

    if let Some(cb) = stages_cb {
        let mut ffi_stages = Vec::with_capacity(lowered.stages.len());
        for s in &lowered.stages {
            let mut fs = FfiStage {
                op: s.op.as_i32(),
                u0: 0,
                u1: 0,
                u2: 0,
                u3: 0,
                u4: 0,
                i0: 0,
                i1: 0,
                offsets16: [0; 16],
                bytes4: [0; 4],
                ctx_kind: FfiStageCtxKind::None as u8,
                flag0: false,
                pad: [0; 2],
            };
            match s.ctx {
                StageContext::None => {
                    fs.ctx_kind = FfiStageCtxKind::None as u8;
                }
                StageContext::BitPunInt(v) => {
                    fs.ctx_kind = FfiStageCtxKind::BitPunInt as u8;
                    fs.i0 = v;
                }
                StageContext::InitLaneMasks => {
                    fs.ctx_kind = FfiStageCtxKind::InitLaneMasks as u8;
                }
                StageContext::Branch(label_id) => {
                    fs.ctx_kind = FfiStageCtxKind::Branch as u8;
                    fs.i0 = label_id;
                }
                StageContext::BranchIfAllLanesActive(label_id) => {
                    fs.ctx_kind = FfiStageCtxKind::BranchIfAllLanesActive as u8;
                    fs.i0 = label_id;
                }
                StageContext::BranchIfEqual {
                    label_id,
                    value,
                    ptr_offset,
                } => {
                    fs.ctx_kind = FfiStageCtxKind::BranchIfEqual as u8;
                    fs.i0 = label_id;
                    fs.i1 = value;
                    fs.u0 = ptr_offset;
                }
                StageContext::PtrOffset(off) => {
                    fs.ctx_kind = FfiStageCtxKind::PtrOffset as u8;
                    fs.u0 = off;
                }
                StageContext::Constant { dst, value } => {
                    fs.ctx_kind = FfiStageCtxKind::Constant as u8;
                    fs.u0 = dst;
                    fs.i0 = value;
                }
                StageContext::BinaryOp { dst, src } => {
                    fs.ctx_kind = FfiStageCtxKind::BinaryOp as u8;
                    fs.u0 = dst;
                    fs.u1 = src;
                }
                StageContext::TernaryOp { dst, delta } => {
                    fs.ctx_kind = FfiStageCtxKind::TernaryOp as u8;
                    fs.u0 = dst;
                    fs.u1 = delta;
                }
                StageContext::Swizzle { dst, offsets } => {
                    fs.ctx_kind = FfiStageCtxKind::Swizzle as u8;
                    fs.u0 = dst;
                    fs.bytes4 = offsets;
                }
                StageContext::Shuffle {
                    ptr_offset,
                    count,
                    offsets,
                } => {
                    fs.ctx_kind = FfiStageCtxKind::Shuffle as u8;
                    fs.u0 = ptr_offset;
                    fs.i0 = count;
                    fs.offsets16 = offsets;
                }
                StageContext::MatrixMultiply {
                    dst,
                    left_cols,
                    left_rows,
                    right_cols,
                    right_rows,
                } => {
                    fs.ctx_kind = FfiStageCtxKind::MatrixMultiply as u8;
                    fs.u0 = dst;
                    fs.bytes4 = [left_cols, left_rows, right_cols, right_rows];
                }
                StageContext::Uniform {
                    dst_offset,
                    uniform_slot,
                } => {
                    fs.ctx_kind = FfiStageCtxKind::Uniform as u8;
                    fs.u0 = dst_offset;
                    fs.u1 = uniform_slot;
                }
                StageContext::SwizzleCopy {
                    dst_offset,
                    src_offset,
                    offsets,
                } => {
                    fs.ctx_kind = FfiStageCtxKind::SwizzleCopy as u8;
                    fs.u0 = dst_offset;
                    fs.u1 = src_offset;
                    fs.offsets16[..4].copy_from_slice(&offsets);
                }
                StageContext::CopyIndirect {
                    dst_offset,
                    src_is_uniform,
                    src_offset_or_uniform,
                    indirect_offset,
                    indirect_limit,
                    slots,
                } => {
                    fs.ctx_kind = FfiStageCtxKind::CopyIndirect as u8;
                    fs.u0 = dst_offset;
                    fs.u1 = src_offset_or_uniform;
                    fs.u2 = indirect_offset;
                    fs.u3 = indirect_limit;
                    fs.u4 = slots;
                    fs.flag0 = src_is_uniform;
                }
                StageContext::SwizzleCopyIndirect {
                    dst_offset,
                    src_offset,
                    indirect_offset,
                    indirect_limit,
                    slots,
                    offsets,
                } => {
                    fs.ctx_kind = FfiStageCtxKind::SwizzleCopyIndirect as u8;
                    fs.u0 = dst_offset;
                    fs.u1 = src_offset;
                    fs.u2 = indirect_offset;
                    fs.u3 = indirect_limit;
                    fs.u4 = slots;
                    fs.offsets16[..4].copy_from_slice(&offsets);
                }
                StageContext::CaseOp {
                    expected_value,
                    offset,
                } => {
                    fs.ctx_kind = FfiStageCtxKind::CaseOp as u8;
                    fs.i0 = expected_value;
                    fs.u0 = offset;
                }
                StageContext::TraceLine {
                    trace_mask_offset,
                    line_number,
                } => {
                    fs.ctx_kind = FfiStageCtxKind::TraceLine as u8;
                    fs.u0 = trace_mask_offset;
                    fs.i0 = line_number;
                }
                StageContext::TraceScope {
                    trace_mask_offset,
                    delta,
                } => {
                    fs.ctx_kind = FfiStageCtxKind::TraceScope as u8;
                    fs.u0 = trace_mask_offset;
                    fs.i0 = delta;
                }
                StageContext::TraceFunc {
                    trace_mask_offset,
                    func_idx,
                } => {
                    fs.ctx_kind = FfiStageCtxKind::TraceFunc as u8;
                    fs.u0 = trace_mask_offset;
                    fs.i0 = func_idx;
                }
                StageContext::TraceVar {
                    trace_mask_offset,
                    slot_idx,
                    num_slots,
                    data_offset,
                    has_indirect,
                    indirect_offset,
                    indirect_limit,
                } => {
                    fs.ctx_kind = FfiStageCtxKind::TraceVar as u8;
                    fs.u0 = trace_mask_offset;
                    fs.u1 = data_offset;
                    fs.u2 = indirect_offset;
                    fs.u3 = indirect_limit;
                    fs.i0 = slot_idx;
                    fs.i1 = num_slots;
                    fs.flag0 = has_indirect;
                }
            }
            ffi_stages.push(fs);
        }
        cb(cb_ctx, ffi_stages.as_ptr(), ffi_stages.len());
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_resolve_branch_offsets(
    branch_from_ptr: *const i32,
    branch_labels_ptr: *const i32,
    branch_count: usize,
    label_offsets_ptr: *const i32,
    num_labels: usize,
    out_rel_ptr: *mut i32,
) {
    let from = slice_from_raw(branch_from_ptr, branch_count);
    let labels = slice_from_raw(branch_labels_ptr, branch_count);
    let label_offsets = slice_from_raw(label_offsets_ptr, num_labels);
    let out = slice_from_raw_mut(out_rel_ptr, branch_count);
    let rel = resolve_branch_offsets(from, labels, label_offsets);
    out.copy_from_slice(&rel);
}

unsafe fn convert_slot_debug_infos(
    ptr: *const FfiDumpSlotDebugInfo,
    len: usize,
) -> Vec<DumpSlotDebugInfo> {
    let raw = slice_from_raw(ptr, len);
    let mut out = Vec::with_capacity(raw.len());
    for info in raw {
        out.push(DumpSlotDebugInfo {
            name: str_from_raw(info.name_ptr, info.name_len).to_string(),
            columns: info.columns,
            rows: info.rows,
            component_index: info.component_index,
            group_index: info.group_index,
            number_kind: NumberKind::from_i8(info.number_kind).unwrap_or(NumberKind::Nonnumeric),
            pos_start_offset: info.pos_start_offset,
            pos_valid: info.pos_valid,
            fn_return_value: info.fn_return_value,
        });
    }
    out
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_dump_program(
    instrs_ptr: *const Instruction,
    instrs_len: usize,
    depths_ptr: *const i32,
    depths_len: usize,
    cfg_ptr: *const FfiMakeStagesConfig,
    debug_trace_ptr: *const FfiDumpDebugTrace,
    write_instruction_count: bool,
    out_cb: FfiStringCallback,
    cb_ctx: *mut c_void,
) {
    if cfg_ptr.is_null() {
        return;
    }
    let c = *cfg_ptr;
    let instrs = slice_from_raw(instrs_ptr, instrs_len);
    let depths = slice_from_raw(depths_ptr, depths_len);
    let cfg = MakeStagesConfig {
        num_value_slots: c.num_value_slots,
        num_uniform_slots: c.num_uniform_slots,
        num_immutable_slots: c.num_immutable_slots,
        num_labels: c.num_labels,
        stride_n: c.stride_n,
        emit_non_tailcall_rewinds: c.emit_non_tailcall_rewinds,
    };

    let dt = if !debug_trace_ptr.is_null() {
        let raw = &*debug_trace_ptr;
        let slot_info = convert_slot_debug_infos(raw.slot_info_ptr, raw.slot_info_len);
        let uniform_info = convert_slot_debug_infos(raw.uniform_info_ptr, raw.uniform_info_len);
        let raw_funcs = slice_from_raw(raw.func_names_ptr, raw.func_names_len);
        let func_names = raw_funcs
            .iter()
            .map(|sv| str_from_raw(sv.ptr, sv.len).to_string())
            .collect();
        Some(DumpDebugTrace {
            slot_info,
            uniform_info,
            func_names,
        })
    } else {
        None
    };

    let dumped = dump_program(instrs, depths, cfg, dt.as_ref(), write_instruction_count);
    if let Some(cb) = out_cb {
        cb(cb_ctx, dumped.as_ptr(), dumped.len());
    }
}

// ============================================================================
// Part 3: Codegen FFI (IrProgram builder + generate_raster_pipeline_program)
// ============================================================================

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FfiIrFieldDesc {
    pub name_ptr: *const u8,
    pub name_len: usize,
    pub type_id: u32,
    pub pad: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FfiIrTypeDesc {
    pub desc_ptr: *const u8,
    pub desc_len: usize,
    pub slot_count: usize,
    pub component_type_id: u32,
    pub columns: i32,
    pub rows: i32,
    pub type_kind: i8,
    pub number_kind: i8,
    pub component_number_kind: i8,
    pub pad: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FfiIrVarDesc {
    pub name_ptr: *const u8,
    pub name_len: usize,
    pub pos_start_offset: i32,
    pub type_id: u32,
    pub builtin: i32,
    pub read_count: i32,
    pub write_count: i32,
    pub pos_valid: bool,
    pub is_uniform: bool,
    pub is_out: bool,
    pub is_inout: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FfiIrFuncDesc {
    pub name_ptr: *const u8,
    pub name_len: usize,
    pub desc_ptr: *const u8,
    pub desc_len: usize,
    pub pos_start_offset: i32,
    pub return_type_id: u32,
    pub main_coords_param: i32,
    pub main_input_color_param: i32,
    pub main_dest_color_param: i32,
    pub return_complexity: i32,
    pub body_stmt_id: u32,
    pub pos_valid: bool,
    pub is_main: bool,
    pub pad: [u8; 2],
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FfiIrStmtTag {
    Block = 0,
    Break = 1,
    Continue = 2,
    Do = 3,
    Expression = 4,
    For = 5,
    If = 6,
    Nop = 7,
    Return = 8,
    Switch = 9,
    VarDeclaration = 10,
    Unsupported = 11,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FfiIrSwitchCase {
    pub value: i32,
    pub stmt_id: u32,
    pub is_default: bool,
    pub pad: [u8; 3],
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FfiIrStmtDesc {
    pub pos_start_offset: i32,
    pub i0: i32,
    pub i1: i32,
    pub i2: i32,
    pub i3: i32,
    pub i4: i32,
    pub tag: u8,
    pub pos_valid: bool,
    pub flag0: bool,
    pub flag1: bool,
    pub flag2: bool,
    pub flag3: bool,
    pub pad: [u8; 2],
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FfiIrExprTag {
    Binary = 0,
    ChildCall = 1,
    ConstructorCompound = 2,
    ConstructorCast = 3,
    ConstructorDiagonalMatrix = 4,
    ConstructorMatrixResize = 5,
    ConstructorSplat = 6,
    Empty = 7,
    FieldAccess = 8,
    FunctionCall = 9,
    Index = 10,
    Literal = 11,
    Prefix = 12,
    Postfix = 13,
    Swizzle = 14,
    Ternary = 15,
    VariableReference = 16,
    Unsupported = 17,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FfiIrExprDesc {
    pub desc_ptr: *const u8,
    pub desc_len: usize,
    pub const_index: i64,
    pub pos_start_offset: i32,
    pub type_id: u32,
    pub i0: i32,
    pub i1: i32,
    pub i2: i32,
    pub tag: u8,
    pub pos_valid: bool,
    pub has_constant_value: bool,
    pub has_side_effects: bool,
    pub is_dynamically_uniform: bool,
    pub is_trivial: bool,
    pub has_immutable_bits: bool,
    pub flag0: bool,
    pub op_u8: u8,
    pub intrinsic_i8: i8,
    pub pad: [u8; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FfiCodegenResult {
    pub instrs_ptr: *const Instruction,
    pub instrs_len: usize,
    pub slot_info_ptr: *const FfiDumpSlotDebugInfo,
    pub slot_info_len: usize,
    pub uniform_info_ptr: *const FfiDumpSlotDebugInfo,
    pub uniform_info_len: usize,
    pub func_names_ptr: *const FfiStringView,
    pub func_names_len: usize,
    pub num_value_slots: i32,
    pub num_uniform_slots: i32,
    pub num_immutable_slots: i32,
    pub num_labels: i32,
}

pub type FfiCodegenResultCallback =
    Option<unsafe extern "C" fn(ctx: *mut c_void, result: *const FfiCodegenResult)>;

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_ir_new(
    source_ptr: *const u8,
    source_len: usize,
    has_debug_trace: bool,
    write_trace_ops: bool,
    trace_coord_x: i32,
    trace_coord_y: i32,
    use_rsqrt_in_normalize: bool,
) -> *mut c_void {
    let source = if has_debug_trace && write_trace_ops {
        str_from_raw(source_ptr, source_len).to_string()
    } else {
        String::new()
    };
    let ir = Box::new(IrProgram {
        source,
        has_debug_trace,
        write_trace_ops,
        trace_coord_x,
        trace_coord_y,
        use_rsqrt_in_normalize,
        ..IrProgram::default()
    });
    Box::into_raw(ir) as *mut c_void
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_ir_free(ir: *mut c_void) {
    if !ir.is_null() {
        drop(Box::from_raw(ir as *mut IrProgram));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_ir_add_type(
    ir_ptr: *mut c_void,
    desc_ptr: *const FfiIrTypeDesc,
    fields_ptr: *const FfiIrFieldDesc,
    fields_len: usize,
) -> u32 {
    let ir = &mut *(ir_ptr as *mut IrProgram);
    let d = *desc_ptr;
    let raw_fields = slice_from_raw(fields_ptr, fields_len);
    let keep_debug_names = ir.has_debug_trace;
    let fields = raw_fields
        .iter()
        .map(|f| IrField {
            name: if keep_debug_names {
                str_from_raw(f.name_ptr, f.name_len).to_string()
            } else {
                String::new()
            },
            type_id: f.type_id,
        })
        .collect();
    let id = ir.types.len() as u32;
    ir.types.push(IrType {
        type_kind: TypeKind::from_i8(d.type_kind).unwrap_or(TypeKind::Other),
        number_kind: NumberKind::from_i8(d.number_kind).unwrap_or(NumberKind::Nonnumeric),
        component_number_kind: NumberKind::from_i8(d.component_number_kind)
            .unwrap_or(NumberKind::Nonnumeric),
        component_type_id: d.component_type_id,
        columns: d.columns,
        rows: d.rows,
        slot_count: d.slot_count,
        fields,
        description: String::new(),
    });
    id
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_ir_set_type_component(
    ir_ptr: *mut c_void,
    type_id: u32,
    component_type_id: u32,
) {
    let ir = &mut *(ir_ptr as *mut IrProgram);
    ir.types[type_id as usize].component_type_id = component_type_id;
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_ir_add_var(
    ir_ptr: *mut c_void,
    desc_ptr: *const FfiIrVarDesc,
) -> u32 {
    let ir = &mut *(ir_ptr as *mut IrProgram);
    let d = *desc_ptr;
    let id = ir.vars.len() as u32;
    ir.vars.push(IrVariable {
        name: str_from_raw(d.name_ptr, d.name_len).to_string(),
        pos: IrPos {
            start_offset: d.pos_start_offset,
            valid: d.pos_valid,
        },
        type_id: d.type_id,
        is_uniform: d.is_uniform,
        is_out: d.is_out,
        is_inout: d.is_inout,
        builtin: d.builtin,
        read_count: d.read_count,
        write_count: d.write_count,
        initial_value: None,
    });
    id
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_ir_set_var_initial_value(
    ir_ptr: *mut c_void,
    var_id: u32,
    expr_id: u32,
) {
    let ir = &mut *(ir_ptr as *mut IrProgram);
    ir.vars[var_id as usize].initial_value = Some(expr_id);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_ir_add_global(
    ir_ptr: *mut c_void,
    var_id: u32,
    value_expr: i32,
    const_val_for_var: i32,
) {
    let ir = &mut *(ir_ptr as *mut IrProgram);
    ir.globals.push(IrGlobalVarDecl {
        var_id,
        value: if value_expr >= 0 {
            Some(value_expr as u32)
        } else {
            None
        },
        constant_value_for_var: if const_val_for_var >= 0 {
            Some(const_val_for_var as u32)
        } else {
            None
        },
    });
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_ir_reserve_func(ir_ptr: *mut c_void) -> u32 {
    let ir = &mut *(ir_ptr as *mut IrProgram);
    let id = ir.funcs.len() as u32;
    ir.funcs.push(IrFunction {
        name: String::new(),
        description: String::new(),
        pos: IrPos::default(),
        return_type_id: 0,
        params: Vec::new(),
        is_main: false,
        main_coords_param: None,
        main_input_color_param: None,
        main_dest_color_param: None,
        return_complexity: ReturnComplexity::SingleSafeReturn,
        body: 0,
    });
    id
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_ir_set_func(
    ir_ptr: *mut c_void,
    func_id: u32,
    desc_ptr: *const FfiIrFuncDesc,
    params_ptr: *const u32,
    params_len: usize,
) {
    let ir = &mut *(ir_ptr as *mut IrProgram);
    let d = *desc_ptr;
    let params = slice_from_raw(params_ptr, params_len).to_vec();
    ir.funcs[func_id as usize] = IrFunction {
        name: str_from_raw(d.name_ptr, d.name_len).to_string(),
        description: str_from_raw(d.desc_ptr, d.desc_len).to_string(),
        pos: IrPos {
            start_offset: d.pos_start_offset,
            valid: d.pos_valid,
        },
        return_type_id: d.return_type_id,
        params,
        is_main: d.is_main,
        main_coords_param: if d.main_coords_param >= 0 {
            Some(d.main_coords_param as u32)
        } else {
            None
        },
        main_input_color_param: if d.main_input_color_param >= 0 {
            Some(d.main_input_color_param as u32)
        } else {
            None
        },
        main_dest_color_param: if d.main_dest_color_param >= 0 {
            Some(d.main_dest_color_param as u32)
        } else {
            None
        },
        return_complexity: ReturnComplexity::from_i32(d.return_complexity)
            .unwrap_or(ReturnComplexity::EarlyReturns),
        body: d.body_stmt_id,
    };
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_ir_set_main(
    ir_ptr: *mut c_void,
    func_id: u32,
    call_site_id: u32,
) {
    let ir = &mut *(ir_ptr as *mut IrProgram);
    ir.main_func_id = func_id;
    ir.main_call_site_id = call_site_id;
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_ir_add_stmt(
    ir_ptr: *mut c_void,
    desc_ptr: *const FfiIrStmtDesc,
    children_ptr: *const u32,
    children_len: usize,
    cases_ptr: *const FfiIrSwitchCase,
    cases_len: usize,
) -> u32 {
    let ir = &mut *(ir_ptr as *mut IrProgram);
    let d = *desc_ptr;
    let opt_id = |v: i32| if v >= 0 { Some(v as u32) } else { None };
    let kind = match d.tag {
        0 => IrStmtKind::Block {
            block_kind: BlockKind::from_i32(d.i0).unwrap_or(BlockKind::BracedScope),
            children: slice_from_raw(children_ptr, children_len).to_vec(),
        },
        1 => IrStmtKind::Break,
        2 => IrStmtKind::Continue,
        3 => IrStmtKind::Do {
            stmt: d.i0 as u32,
            test: d.i1 as u32,
            has_continue: d.flag0,
        },
        4 => IrStmtKind::Expression { expr: d.i0 as u32 },
        5 => IrStmtKind::For {
            initializer: opt_id(d.i0),
            test: opt_id(d.i1),
            next: opt_id(d.i2),
            stmt: d.i3 as u32,
            unroll_count: if d.flag0 { Some(d.i4) } else { None },
            has_continue: d.flag1,
            has_break: d.flag2,
            has_return: d.flag3,
        },
        6 => IrStmtKind::If {
            test: d.i0 as u32,
            if_true: d.i1 as u32,
            if_false: opt_id(d.i2),
        },
        7 => IrStmtKind::Nop,
        8 => IrStmtKind::Return {
            expr: opt_id(d.i0),
        },
        9 => {
            let raw_cases = slice_from_raw(cases_ptr, cases_len);
            let cases = raw_cases
                .iter()
                .map(|c| IrSwitchCase {
                    is_default: c.is_default,
                    value: c.value,
                    stmt: c.stmt_id,
                })
                .collect();
            IrStmtKind::Switch {
                value: d.i0 as u32,
                cases,
            }
        }
        10 => IrStmtKind::VarDeclaration {
            var_id: d.i0 as u32,
            value: opt_id(d.i1),
            constant_value_for_var: opt_id(d.i2),
        },
        _ => IrStmtKind::Unsupported,
    };
    let id = ir.stmts.len() as u32;
    ir.stmts.push(IrStmt {
        pos: IrPos {
            start_offset: d.pos_start_offset,
            valid: d.pos_valid,
        },
        kind,
    });
    id
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_ir_add_expr(
    ir_ptr: *mut c_void,
    desc_ptr: *const FfiIrExprDesc,
    args_ptr: *const u32,
    args_len: usize,
    swizzle_ptr: *const i8,
    swizzle_len: usize,
    imm_bits_ptr: *const i32,
    imm_bits_len: usize,
) -> u32 {
    let ir = &mut *(ir_ptr as *mut IrProgram);
    let d = *desc_ptr;
    let opt_id = |v: i32| if v >= 0 { Some(v as u32) } else { None };
    let kind = match d.tag {
        0 => IrExprKind::Binary {
            left: d.i0 as u32,
            op: OperatorKind::from_u8(d.op_u8).unwrap_or(OperatorKind::PLUS),
            right: d.i1 as u32,
        },
        1 => IrExprKind::ChildCall {
            child_var_id: d.i0 as u32,
            args: slice_from_raw(args_ptr, args_len).to_vec(),
        },
        2 => IrExprKind::ConstructorCompound {
            args: slice_from_raw(args_ptr, args_len).to_vec(),
        },
        3 => IrExprKind::ConstructorCast { arg: d.i0 as u32 },
        4 => IrExprKind::ConstructorDiagonalMatrix { arg: d.i0 as u32 },
        5 => IrExprKind::ConstructorMatrixResize { arg: d.i0 as u32 },
        6 => IrExprKind::ConstructorSplat { arg: d.i0 as u32 },
        7 => IrExprKind::Empty,
        8 => IrExprKind::FieldAccess {
            base: d.i0 as u32,
            initial_slot: d.i1,
        },
        9 => IrExprKind::FunctionCall {
            is_intrinsic: d.flag0,
            intrinsic_kind: IntrinsicKind::from_i8(d.intrinsic_i8)
                .unwrap_or(IntrinsicKind::NotIntrinsic),
            func_id: opt_id(d.i0),
            call_site_id: d.i1 as u32,
            args: slice_from_raw(args_ptr, args_len).to_vec(),
        },
        10 => IrExprKind::Index {
            base: d.i0 as u32,
            index: d.i1 as u32,
            const_index: if d.flag0 { Some(d.const_index) } else { None },
            rewritten_swizzle: opt_id(d.i2),
        },
        11 => IrExprKind::Literal { value_bits: d.i0 },
        12 => IrExprKind::Prefix {
            op: OperatorKind::from_u8(d.op_u8).unwrap_or(OperatorKind::MINUS),
            operand: d.i0 as u32,
        },
        13 => IrExprKind::Postfix {
            op: OperatorKind::from_u8(d.op_u8).unwrap_or(OperatorKind::PLUSPLUS),
            operand: d.i0 as u32,
        },
        14 => IrExprKind::Swizzle {
            base: d.i0 as u32,
            components: slice_from_raw(swizzle_ptr, swizzle_len).to_vec(),
        },
        15 => IrExprKind::Ternary {
            test: d.i0 as u32,
            if_true: d.i1 as u32,
            if_false: d.i2 as u32,
        },
        16 => IrExprKind::VariableReference {
            var_id: d.i0 as u32,
            constant_value_expr: opt_id(d.i1),
        },
        _ => IrExprKind::Unsupported,
    };

    let immutable_bits = if d.has_immutable_bits {
        Some(slice_from_raw(imm_bits_ptr, imm_bits_len).to_vec())
    } else {
        None
    };

    let id = ir.exprs.len() as u32;
    ir.exprs.push(IrExpr {
        pos: IrPos {
            start_offset: d.pos_start_offset,
            valid: d.pos_valid,
        },
        type_id: d.type_id,
        has_constant_value: d.has_constant_value,
        has_side_effects: d.has_side_effects,
        is_dynamically_uniform: d.is_dynamically_uniform,
        is_trivial: d.is_trivial,
        immutable_bits,
        description: str_from_raw(d.desc_ptr, d.desc_len).to_string(),
        kind,
    });
    id
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_rp_codegen_run(
    ir_ptr: *mut c_void,
    result_cb: FfiCodegenResultCallback,
    cb_ctx: *mut c_void,
) -> bool {
    if ir_ptr.is_null() {
        return false;
    }
    let ir = std::mem::take(&mut *(ir_ptr as *mut IrProgram));
    let Some(out) = generate_raster_pipeline_program(ir) else {
        return false;
    };

    if let Some(cb) = result_cb {
        let slot_info_ffi: Vec<FfiDumpSlotDebugInfo> = out
            .slot_debug_info
            .iter()
            .map(|s| FfiDumpSlotDebugInfo {
                name_ptr: s.name.as_ptr(),
                name_len: s.name.len(),
                group_index: s.group_index,
                pos_start_offset: s.pos_start_offset,
                fn_return_value: s.fn_return_value,
                columns: s.columns,
                rows: s.rows,
                component_index: s.component_index,
                number_kind: s.number_kind as i8,
                pos_valid: s.pos_valid,
                pad: [0; 7],
            })
            .collect();

        let uniform_info_ffi: Vec<FfiDumpSlotDebugInfo> = out
            .uniform_debug_info
            .iter()
            .map(|s| FfiDumpSlotDebugInfo {
                name_ptr: s.name.as_ptr(),
                name_len: s.name.len(),
                group_index: s.group_index,
                pos_start_offset: s.pos_start_offset,
                fn_return_value: s.fn_return_value,
                columns: s.columns,
                rows: s.rows,
                component_index: s.component_index,
                number_kind: s.number_kind as i8,
                pos_valid: s.pos_valid,
                pad: [0; 7],
            })
            .collect();

        let func_names_ffi: Vec<FfiStringView> = out
            .func_debug_names
            .iter()
            .map(|n| FfiStringView {
                ptr: n.as_ptr(),
                len: n.len(),
            })
            .collect();

        let res = FfiCodegenResult {
            instrs_ptr: out.instructions.as_ptr(),
            instrs_len: out.instructions.len(),
            slot_info_ptr: slot_info_ffi.as_ptr(),
            slot_info_len: slot_info_ffi.len(),
            uniform_info_ptr: uniform_info_ffi.as_ptr(),
            uniform_info_len: uniform_info_ffi.len(),
            func_names_ptr: func_names_ffi.as_ptr(),
            func_names_len: func_names_ffi.len(),
            num_value_slots: out.num_value_slots,
            num_uniform_slots: out.num_uniform_slots,
            num_immutable_slots: out.num_immutable_slots,
            num_labels: out.num_labels,
        };
        cb(cb_ctx, &res);
    }

    true
}
