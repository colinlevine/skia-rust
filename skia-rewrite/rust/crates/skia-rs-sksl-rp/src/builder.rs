//! Complete safe Rust implementation of `SkSL::RP::Builder` and `SkSL::RP::Program`
//! (`src/sksl/codegen/SkSLRasterPipelineBuilder.cpp`).

use std::collections::HashMap;
use std::fmt::Write as _;

use crate::float_fmt::format_imm;
use crate::types::{
    convert_n_way_op_to_immediate, max_packed_nybble, pack_nybbles, slot_ranges_overlap,
    stack_usage_checked, unpack_nybbles_to_u16_4, unpack_nybbles_to_u16_8, unpack_nybbles_to_u8,
    BuilderOp, Instruction, NumberKind, ProgramOp, SkRPOffset, Slot, SlotRange, NA,
    NUM_RASTER_PIPELINE_HIGHP_OPS,
};

/// Abstraction over the instruction buffer so `RpBuilder` works identically on:
/// - `Vec<Instruction>` (pure Rust codegen & tests, zero overhead)
/// - C++ `skia_private::TArray<Instruction>` via FFI callbacks (O(1) per call, zero copying)
pub trait InstructionList {
    fn len(&self) -> usize;
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
    fn get(&self, index: usize) -> Instruction;
    fn set(&mut self, index: usize, inst: Instruction);
    fn push(&mut self, inst: Instruction);
    fn pop(&mut self) -> Option<Instruction>;
}

impl InstructionList for Vec<Instruction> {
    #[inline]
    fn len(&self) -> usize {
        Vec::len(self)
    }
    #[inline]
    fn get(&self, index: usize) -> Instruction {
        self[index]
    }
    #[inline]
    fn set(&mut self, index: usize, inst: Instruction) {
        self[index] = inst;
    }
    #[inline]
    fn push(&mut self, inst: Instruction) {
        Vec::push(self, inst);
    }
    #[inline]
    fn pop(&mut self) -> Option<Instruction> {
        Vec::pop(self)
    }
}

/// Guard peephole optimization arithmetic against `i32` overflow (matches `add_into`).
#[inline]
fn add_into(target: &mut i32, delta: i32) -> bool {
    if let Some(sum) = target.checked_add(delta) {
        *target = sum;
        true
    } else {
        false
    }
}

/// Complete safe Rust port of `SkSL::RP::Builder`.
pub struct RpBuilder<L: InstructionList = Vec<Instruction>> {
    pub instrs: L,
    pub num_labels: i32,
    pub execution_mask_writes_enabled: i32,
    pub current_stack_id: i32,
}

impl Default for RpBuilder<Vec<Instruction>> {
    fn default() -> Self {
        Self::new()
    }
}

impl RpBuilder<Vec<Instruction>> {
    pub fn new() -> Self {
        Self {
            instrs: Vec::new(),
            num_labels: 0,
            execution_mask_writes_enabled: 0,
            current_stack_id: 0,
        }
    }
}

impl<L: InstructionList> RpBuilder<L> {
    pub fn with_list(
        instrs: L,
        num_labels: i32,
        execution_mask_writes_enabled: i32,
        current_stack_id: i32,
    ) -> Self {
        Self {
            instrs,
            num_labels,
            execution_mask_writes_enabled,
            current_stack_id,
        }
    }

    #[inline]
    pub fn next_label_id(&mut self) -> i32 {
        let id = self.num_labels;
        self.num_labels += 1;
        id
    }

    #[inline]
    pub fn enable_execution_mask_writes(&mut self) {
        self.execution_mask_writes_enabled += 1;
    }

    #[inline]
    pub fn disable_execution_mask_writes(&mut self) {
        debug_assert!(self.execution_mask_writes_are_enabled());
        self.execution_mask_writes_enabled -= 1;
    }

    #[inline]
    pub fn execution_mask_writes_are_enabled(&self) -> bool {
        self.execution_mask_writes_enabled > 0
    }

    #[inline]
    pub fn set_current_stack(&mut self, stack_id: i32) {
        self.current_stack_id = stack_id;
    }

    #[inline]
    pub fn append_instruction(
        &mut self,
        op: BuilderOp,
        slot_a: Slot,
        slot_b: Slot,
        imm_a: i32,
        imm_b: i32,
        imm_c: i32,
        imm_d: i32,
    ) {
        self.instrs.push(Instruction::new(
            op,
            slot_a,
            slot_b,
            imm_a,
            imm_b,
            imm_c,
            imm_d,
            self.current_stack_id,
        ));
    }

    pub fn last_instruction(&self, from_back: usize) -> Option<(usize, Instruction)> {
        let len = self.instrs.len();
        if len <= from_back {
            return None;
        }
        let idx = len - 1 - from_back;
        let inst = self.instrs.get(idx);
        if inst.stack_id != self.current_stack_id {
            return None;
        }
        Some((idx, inst))
    }

    pub fn last_instruction_on_any_stack(&self, from_back: usize) -> Option<(usize, Instruction)> {
        let len = self.instrs.len();
        if len <= from_back {
            return None;
        }
        let idx = len - 1 - from_back;
        Some((idx, self.instrs.get(idx)))
    }

    // ---- Simple inline-header instructions ----

    pub fn init_lane_masks(&mut self) {
        self.append_instruction(BuilderOp::init_lane_masks, NA, NA, 0, 0, 0, 0);
    }

    pub fn store_src_rg(&mut self, slots: SlotRange) {
        debug_assert_eq!(slots.count, 2);
        self.append_instruction(BuilderOp::store_src_rg, slots.index, NA, 0, 0, 0, 0);
    }

    pub fn store_src(&mut self, slots: SlotRange) {
        debug_assert_eq!(slots.count, 4);
        self.append_instruction(BuilderOp::store_src, slots.index, NA, 0, 0, 0, 0);
    }

    pub fn store_dst(&mut self, slots: SlotRange) {
        debug_assert_eq!(slots.count, 4);
        self.append_instruction(BuilderOp::store_dst, slots.index, NA, 0, 0, 0, 0);
    }

    pub fn store_device_xy01(&mut self, slots: SlotRange) {
        debug_assert_eq!(slots.count, 4);
        self.append_instruction(BuilderOp::store_device_xy01, slots.index, NA, 0, 0, 0, 0);
    }

    pub fn load_src(&mut self, slots: SlotRange) {
        debug_assert_eq!(slots.count, 4);
        self.append_instruction(BuilderOp::load_src, slots.index, NA, 0, 0, 0, 0);
    }

    pub fn load_dst(&mut self, slots: SlotRange) {
        debug_assert_eq!(slots.count, 4);
        self.append_instruction(BuilderOp::load_dst, slots.index, NA, 0, 0, 0, 0);
    }

    pub fn push_zeros(&mut self, count: i32) {
        self.push_constant_i(0, count);
    }

    pub fn push_constant_f(&mut self, val: f32) {
        self.push_constant_i(val.to_bits() as i32, 1);
    }

    pub fn push_constant_u(&mut self, val: u32, count: i32) {
        self.push_constant_i(val as i32, count);
    }

    pub fn store_immutable_value_i(&mut self, slot: Slot, val: i32) {
        self.append_instruction(BuilderOp::store_immutable_value, slot, NA, val, 0, 0, 0);
    }

    pub fn push_slots(&mut self, src: SlotRange) {
        self.push_slots_or_immutable(src, BuilderOp::push_slots);
    }

    pub fn push_immutable(&mut self, src: SlotRange) {
        self.push_slots_or_immutable(src, BuilderOp::push_immutable);
    }

    pub fn push_slots_indirect(
        &mut self,
        fixed_range: SlotRange,
        dynamic_stack: i32,
        limit_range: SlotRange,
    ) {
        self.push_slots_or_immutable_indirect(
            fixed_range,
            dynamic_stack,
            limit_range,
            BuilderOp::push_slots_indirect,
        );
    }

    pub fn push_immutable_indirect(
        &mut self,
        fixed_range: SlotRange,
        dynamic_stack: i32,
        limit_range: SlotRange,
    ) {
        self.push_slots_or_immutable_indirect(
            fixed_range,
            dynamic_stack,
            limit_range,
            BuilderOp::push_immutable_indirect,
        );
    }

    pub fn case_op(&mut self, value: i32) {
        self.append_instruction(BuilderOp::case_op, NA, NA, value, 0, 0, 0);
    }

    pub fn continue_op(&mut self, continue_mask_stack_id: i32) {
        self.append_instruction(
            BuilderOp::continue_op,
            NA,
            NA,
            continue_mask_stack_id,
            0,
            0,
            0,
        );
    }

    pub fn select(&mut self, slots: i32) {
        debug_assert!(slots > 0);
        self.append_instruction(BuilderOp::select, NA, NA, slots, 0, 0, 0);
    }

    pub fn copy_slots_masked(&mut self, dst: SlotRange, src: SlotRange) {
        debug_assert_eq!(dst.count, src.count);
        self.append_instruction(
            BuilderOp::copy_slot_masked,
            dst.index,
            src.index,
            dst.count,
            0,
            0,
            0,
        );
    }

    pub fn pop_condition_mask(&mut self) {
        debug_assert!(self.execution_mask_writes_are_enabled());
        self.append_instruction(BuilderOp::pop_condition_mask, NA, NA, 0, 0, 0, 0);
    }

    pub fn merge_inv_condition_mask(&mut self) {
        debug_assert!(self.execution_mask_writes_are_enabled());
        self.append_instruction(BuilderOp::merge_inv_condition_mask, NA, NA, 0, 0, 0, 0);
    }

    pub fn push_loop_mask(&mut self) {
        debug_assert!(self.execution_mask_writes_are_enabled());
        self.append_instruction(BuilderOp::push_loop_mask, NA, NA, 0, 0, 0, 0);
    }

    pub fn pop_loop_mask(&mut self) {
        debug_assert!(self.execution_mask_writes_are_enabled());
        self.append_instruction(BuilderOp::pop_loop_mask, NA, NA, 0, 0, 0, 0);
    }

    pub fn push_src_rgba(&mut self) {
        self.append_instruction(BuilderOp::push_src_rgba, NA, NA, 0, 0, 0, 0);
    }

    pub fn push_dst_rgba(&mut self) {
        self.append_instruction(BuilderOp::push_dst_rgba, NA, NA, 0, 0, 0, 0);
    }

    pub fn push_device_xy01(&mut self) {
        self.append_instruction(BuilderOp::push_device_xy01, NA, NA, 0, 0, 0, 0);
    }

    pub fn pop_dst_rgba(&mut self) {
        self.append_instruction(BuilderOp::pop_dst_rgba, NA, NA, 0, 0, 0, 0);
    }

    pub fn mask_off_loop_mask(&mut self) {
        debug_assert!(self.execution_mask_writes_are_enabled());
        self.append_instruction(BuilderOp::mask_off_loop_mask, NA, NA, 0, 0, 0, 0);
    }

    pub fn reenable_loop_mask(&mut self, src: SlotRange) {
        debug_assert!(self.execution_mask_writes_are_enabled());
        debug_assert_eq!(src.count, 1);
        self.append_instruction(BuilderOp::reenable_loop_mask, src.index, NA, 0, 0, 0, 0);
    }

    pub fn pop_and_reenable_loop_mask(&mut self) {
        debug_assert!(self.execution_mask_writes_are_enabled());
        self.append_instruction(BuilderOp::pop_and_reenable_loop_mask, NA, NA, 0, 0, 0, 0);
    }

    pub fn merge_loop_mask(&mut self) {
        debug_assert!(self.execution_mask_writes_are_enabled());
        self.append_instruction(BuilderOp::merge_loop_mask, NA, NA, 0, 0, 0, 0);
    }

    pub fn push_return_mask(&mut self) {
        debug_assert!(self.execution_mask_writes_are_enabled());
        self.append_instruction(BuilderOp::push_return_mask, NA, NA, 0, 0, 0, 0);
    }

    pub fn mask_off_return_mask(&mut self) {
        debug_assert!(self.execution_mask_writes_are_enabled());
        self.append_instruction(BuilderOp::mask_off_return_mask, NA, NA, 0, 0, 0, 0);
    }

    pub fn trace_line(&mut self, trace_mask_stack_id: i32, line: i32) {
        self.append_instruction(
            BuilderOp::trace_line,
            NA,
            NA,
            trace_mask_stack_id,
            line,
            0,
            0,
        );
    }

    pub fn trace_var(&mut self, trace_mask_stack_id: i32, r: SlotRange) {
        self.append_instruction(
            BuilderOp::trace_var,
            r.index,
            NA,
            trace_mask_stack_id,
            r.count,
            0,
            0,
        );
    }

    pub fn trace_enter(&mut self, trace_mask_stack_id: i32, func_id: i32) {
        self.append_instruction(
            BuilderOp::trace_enter,
            NA,
            NA,
            trace_mask_stack_id,
            func_id,
            0,
            0,
        );
    }

    pub fn trace_exit(&mut self, trace_mask_stack_id: i32, func_id: i32) {
        self.append_instruction(
            BuilderOp::trace_exit,
            NA,
            NA,
            trace_mask_stack_id,
            func_id,
            0,
            0,
        );
    }

    pub fn trace_scope(&mut self, trace_mask_stack_id: i32, delta: i32) {
        self.append_instruction(
            BuilderOp::trace_scope,
            NA,
            NA,
            trace_mask_stack_id,
            delta,
            0,
            0,
        );
    }

    // ---- Substantive Builder methods & peepholes ----

    pub fn unary_op(&mut self, op: BuilderOp, slots: i32) {
        if op.is_single_slot_unary() || op.is_multi_slot_unary() {
            self.append_instruction(op, NA, NA, slots, 0, 0, 0);
        } else {
            debug_assert!(false, "not a unary op: {:?}", op);
        }
    }

    pub fn binary_op(&mut self, op: BuilderOp, slots: i32) {
        if let Some((_, last)) = self.last_instruction(0) {
            if last.op == BuilderOp::push_constant && last.imm_a >= slots {
                let mut constant_value = last.imm_b;
                let imm_op = convert_n_way_op_to_immediate(op, slots, &mut constant_value);
                if imm_op != op {
                    self.discard_stack_current(slots);
                    self.append_instruction(imm_op, NA, NA, slots, constant_value, 0, 0);
                    return;
                }
            }
        }

        if op.is_n_way_binary() || op.is_multi_slot_binary() {
            self.append_instruction(op, NA, NA, slots, 0, 0, 0);
        } else {
            debug_assert!(false, "not a binary op: {:?}", op);
        }
    }

    pub fn ternary_op(&mut self, op: BuilderOp, slots: i32) {
        if op.is_n_way_ternary() || op.is_multi_slot_ternary() {
            self.append_instruction(op, NA, NA, slots, 0, 0, 0);
        } else {
            debug_assert!(false, "not a ternary op: {:?}", op);
        }
    }

    pub fn dot_floats(&mut self, slots: i32) {
        match slots {
            1 => self.append_instruction(BuilderOp::mul_n_floats, NA, NA, slots, 0, 0, 0),
            2 => self.append_instruction(BuilderOp::dot_2_floats, NA, NA, slots, 0, 0, 0),
            3 => self.append_instruction(BuilderOp::dot_3_floats, NA, NA, slots, 0, 0, 0),
            4 => self.append_instruction(BuilderOp::dot_4_floats, NA, NA, slots, 0, 0, 0),
            _ => debug_assert!(false, "invalid number of slots"),
        }
    }

    pub fn refract_floats(&mut self) {
        self.append_instruction(BuilderOp::refract_4_floats, NA, NA, 0, 0, 0, 0);
    }

    pub fn inverse_matrix(&mut self, n: i32) {
        match n {
            2 => self.append_instruction(BuilderOp::inverse_mat2, NA, NA, 4, 0, 0, 0),
            3 => self.append_instruction(BuilderOp::inverse_mat3, NA, NA, 9, 0, 0, 0),
            4 => self.append_instruction(BuilderOp::inverse_mat4, NA, NA, 16, 0, 0, 0),
            _ => unreachable!("invalid matrix dimension"),
        }
    }

    pub fn pad_stack(&mut self, count: i32) {
        if count > 0 {
            self.append_instruction(BuilderOp::pad_stack, NA, NA, count, 0, 0, 0);
        }
    }

    pub fn simplify_immediate_unmasked_op(&mut self) -> bool {
        if self.instrs.len() < 3 {
            return false;
        }
        let Some((_, pop_inst)) = self.last_instruction(0) else {
            return false;
        };
        let Some((imm_idx, mut imm_inst)) = self.last_instruction(1) else {
            return false;
        };
        let Some((push_idx, mut push_inst)) = self.last_instruction(2) else {
            return false;
        };

        if pop_inst.op == BuilderOp::copy_stack_to_slots_unmasked
            && imm_inst.op.is_immediate_binary()
            && imm_inst.imm_a == pop_inst.imm_a
            && (imm_inst.imm_a == 1 || imm_inst.op.is_multi_slot_immediate_binary())
            && (push_inst.op == BuilderOp::push_slots || push_inst.op == BuilderOp::push_immutable)
            && push_inst.imm_a >= pop_inst.imm_a
        {
            let imm_slot = pop_inst.slot_a + pop_inst.imm_a;
            let push_slot = push_inst.slot_a + push_inst.imm_a;
            if imm_slot == push_slot {
                push_inst.imm_a -= imm_inst.imm_a;
                imm_inst.slot_a = imm_slot - imm_inst.imm_a;
                self.instrs.set(push_idx, push_inst);
                self.instrs.set(imm_idx, imm_inst);
                self.instrs.pop();
                return true;
            }
        }
        false
    }

    #[inline]
    pub fn discard_stack_current(&mut self, count: i32) {
        self.discard_stack(count, self.current_stack_id);
    }

    pub fn discard_stack(&mut self, mut count: i32, stack_id: i32) {
        while count > 0 {
            let Some((last_idx, mut last_inst)) = self.last_instruction_on_any_stack(0) else {
                break;
            };
            if last_inst.stack_id != stack_id {
                break;
            }

            match last_inst.op {
                BuilderOp::discard_stack => {
                    if add_into(&mut last_inst.imm_a, count) {
                        self.instrs.set(last_idx, last_inst);
                        return;
                    }
                }
                BuilderOp::push_clone
                | BuilderOp::push_clone_from_stack
                | BuilderOp::push_clone_indirect_from_stack
                | BuilderOp::push_constant
                | BuilderOp::push_immutable
                | BuilderOp::push_immutable_indirect
                | BuilderOp::push_slots
                | BuilderOp::push_slots_indirect
                | BuilderOp::push_uniform
                | BuilderOp::push_uniform_indirect
                | BuilderOp::pad_stack => {
                    let cancel_out = count.min(last_inst.imm_a);
                    count -= cancel_out;
                    last_inst.imm_a -= cancel_out;
                    if last_inst.imm_a == 0 {
                        self.instrs.pop();
                    } else {
                        self.instrs.set(last_idx, last_inst);
                    }
                    continue;
                }
                BuilderOp::push_condition_mask
                | BuilderOp::push_loop_mask
                | BuilderOp::push_return_mask => {
                    count -= 1;
                    self.instrs.pop();
                    continue;
                }
                BuilderOp::copy_stack_to_slots_unmasked => {
                    if count == last_inst.imm_a {
                        if self.simplify_immediate_unmasked_op() {
                            return;
                        }
                    }
                    if count == last_inst.imm_a {
                        let mut dst = SlotRange::new(last_inst.slot_a, last_inst.imm_a);
                        self.instrs.pop();

                        self.simplify_pop_slots_unmasked(&mut dst);

                        if dst.count == 0 {
                            return;
                        }

                        self.copy_stack_to_slots_unmasked(dst, dst.count);
                        count = dst.count;
                    }
                }
                _ => {}
            }

            break;
        }

        if count > 0 {
            self.append_instruction(BuilderOp::discard_stack, NA, NA, count, 0, 0, 0);
        }
    }

    pub fn label(&mut self, label_id: i32) {
        debug_assert!(label_id >= 0 && label_id < self.num_labels);
        while let Some((_, last_inst)) = self.last_instruction_on_any_stack(0) {
            match last_inst.op {
                BuilderOp::jump
                | BuilderOp::branch_if_all_lanes_active
                | BuilderOp::branch_if_any_lanes_active
                | BuilderOp::branch_if_no_lanes_active
                | BuilderOp::branch_if_no_active_lanes_on_stack_top_equal => {
                    if last_inst.imm_a == label_id {
                        self.instrs.pop();
                        continue;
                    }
                }
                _ => {}
            }
            break;
        }
        self.append_instruction(BuilderOp::label, NA, NA, label_id, 0, 0, 0);
    }

    pub fn jump(&mut self, label_id: i32) {
        debug_assert!(label_id >= 0 && label_id < self.num_labels);
        if let Some((_, last_inst)) = self.last_instruction_on_any_stack(0) {
            if last_inst.op == BuilderOp::jump {
                return;
            }
        }
        self.append_instruction(BuilderOp::jump, NA, NA, label_id, 0, 0, 0);
    }

    pub fn branch_if_any_lanes_active(&mut self, label_id: i32) {
        if !self.execution_mask_writes_are_enabled() {
            self.jump(label_id);
            return;
        }
        debug_assert!(label_id >= 0 && label_id < self.num_labels);
        if let Some((_, last_inst)) = self.last_instruction_on_any_stack(0) {
            if last_inst.op == BuilderOp::branch_if_any_lanes_active
                || last_inst.op == BuilderOp::jump
            {
                return;
            }
        }
        self.append_instruction(
            BuilderOp::branch_if_any_lanes_active,
            NA,
            NA,
            label_id,
            0,
            0,
            0,
        );
    }

    pub fn branch_if_all_lanes_active(&mut self, label_id: i32) {
        if !self.execution_mask_writes_are_enabled() {
            self.jump(label_id);
            return;
        }
        debug_assert!(label_id >= 0 && label_id < self.num_labels);
        if let Some((_, last_inst)) = self.last_instruction_on_any_stack(0) {
            if last_inst.op == BuilderOp::branch_if_all_lanes_active
                || last_inst.op == BuilderOp::jump
            {
                return;
            }
        }
        self.append_instruction(
            BuilderOp::branch_if_all_lanes_active,
            NA,
            NA,
            label_id,
            0,
            0,
            0,
        );
    }

    pub fn branch_if_no_lanes_active(&mut self, label_id: i32) {
        if !self.execution_mask_writes_are_enabled() {
            return;
        }
        debug_assert!(label_id >= 0 && label_id < self.num_labels);
        if let Some((_, last_inst)) = self.last_instruction_on_any_stack(0) {
            if last_inst.op == BuilderOp::branch_if_no_lanes_active
                || last_inst.op == BuilderOp::jump
            {
                return;
            }
        }
        self.append_instruction(
            BuilderOp::branch_if_no_lanes_active,
            NA,
            NA,
            label_id,
            0,
            0,
            0,
        );
    }

    pub fn branch_if_no_active_lanes_on_stack_top_equal(&mut self, value: i32, label_id: i32) {
        debug_assert!(label_id >= 0 && label_id < self.num_labels);
        if let Some((_, last_inst)) = self.last_instruction_on_any_stack(0) {
            if last_inst.op == BuilderOp::jump
                || (last_inst.op == BuilderOp::branch_if_no_active_lanes_on_stack_top_equal
                    && last_inst.imm_b == value)
            {
                return;
            }
        }
        self.append_instruction(
            BuilderOp::branch_if_no_active_lanes_on_stack_top_equal,
            NA,
            NA,
            label_id,
            value,
            0,
            0,
        );
    }

    pub fn push_slots_or_immutable(&mut self, mut src: SlotRange, op: BuilderOp) {
        debug_assert!(src.count >= 0);
        if let Some((last_idx, mut last_inst)) = self.last_instruction(0) {
            if last_inst.op == op && last_inst.slot_a + last_inst.imm_a == src.index {
                last_inst.imm_a += src.count;
                self.instrs.set(last_idx, last_inst);
                src.count = 0;
            }
        }

        if src.count > 0 {
            self.append_instruction(op, src.index, NA, src.count, 0, 0, 0);
        }

        if self.instrs.len() >= 3 {
            if let (Some((_, push_inst)), Some((_, discard_inst)), Some((_, copy_inst))) = (
                self.last_instruction(0),
                self.last_instruction(1),
                self.last_instruction(2),
            ) {
                if push_inst.op == BuilderOp::push_slots {
                    let push_index = push_inst.slot_a;
                    let push_count = push_inst.imm_a;
                    if discard_inst.op == BuilderOp::discard_stack
                        && discard_inst.imm_a == push_count
                        && (copy_inst.op == BuilderOp::copy_stack_to_slots
                            || copy_inst.op == BuilderOp::copy_stack_to_slots_unmasked)
                        && copy_inst.slot_a == push_index
                        && copy_inst.imm_a == push_count
                    {
                        self.instrs.pop();
                        self.instrs.pop();
                    }
                }
            }
        }
    }

    pub fn push_slots_or_immutable_indirect(
        &mut self,
        fixed_range: SlotRange,
        dynamic_stack_id: i32,
        limit_range: SlotRange,
        op: BuilderOp,
    ) {
        self.append_instruction(
            op,
            fixed_range.index,
            limit_range.index + limit_range.count,
            fixed_range.count,
            dynamic_stack_id,
            0,
            0,
        );
    }

    pub fn push_uniform(&mut self, src: SlotRange) {
        debug_assert!(src.count >= 0);
        if let Some((last_idx, mut last_inst)) = self.last_instruction(0) {
            if last_inst.op == BuilderOp::push_uniform
                && last_inst.slot_a + last_inst.imm_a == src.index
            {
                last_inst.imm_a += src.count;
                self.instrs.set(last_idx, last_inst);
                return;
            }
        }
        if src.count > 0 {
            self.append_instruction(BuilderOp::push_uniform, src.index, NA, src.count, 0, 0, 0);
        }
    }

    pub fn push_uniform_indirect(
        &mut self,
        fixed_range: SlotRange,
        dynamic_stack_id: i32,
        limit_range: SlotRange,
    ) {
        self.append_instruction(
            BuilderOp::push_uniform_indirect,
            fixed_range.index,
            limit_range.index + limit_range.count,
            fixed_range.count,
            dynamic_stack_id,
            0,
            0,
        );
    }

    pub fn trace_var_indirect(
        &mut self,
        trace_mask_stack_id: i32,
        fixed_range: SlotRange,
        dynamic_stack_id: i32,
        limit_range: SlotRange,
    ) {
        self.append_instruction(
            BuilderOp::trace_var_indirect,
            fixed_range.index,
            limit_range.index + limit_range.count,
            trace_mask_stack_id,
            fixed_range.count,
            dynamic_stack_id,
            0,
        );
    }

    pub fn push_constant_i(&mut self, val: i32, count: i32) {
        debug_assert!(count >= 0);
        if count > 0 {
            if let Some((last_idx, mut last_inst)) = self.last_instruction(0) {
                if last_inst.op == BuilderOp::push_constant
                    && last_inst.imm_b == val
                    && add_into(&mut last_inst.imm_a, count)
                {
                    self.instrs.set(last_idx, last_inst);
                    return;
                }
            }
            self.append_instruction(BuilderOp::push_constant, NA, NA, count, val, 0, 0);
        }
    }

    pub fn push_duplicates(&mut self, mut count: i32) {
        if let Some((last_idx, mut last_inst)) = self.last_instruction(0) {
            if last_inst.op == BuilderOp::push_constant && add_into(&mut last_inst.imm_a, count) {
                self.instrs.set(last_idx, last_inst);
                return;
            }
        }
        debug_assert!(count >= 0);
        if count >= 3 {
            self.swizzle(1, &[0, 0, 0, 0]);
            count -= 3;
        }
        while count >= 4 {
            self.push_clone(4, 0);
            count -= 4;
        }
        match count {
            3 => self.swizzle(1, &[0, 0, 0, 0]),
            2 => self.swizzle(1, &[0, 0, 0]),
            1 => self.push_clone(1, 0),
            _ => {}
        }
    }

    pub fn push_clone(&mut self, num_slots: i32, offset_from_stack_top: i32) {
        if num_slots == 1 && offset_from_stack_top == 0 {
            if let Some((last_idx, mut last_inst)) = self.last_instruction(0) {
                if last_inst.op == BuilderOp::push_constant && add_into(&mut last_inst.imm_a, 1) {
                    self.instrs.set(last_idx, last_inst);
                    return;
                }
            }
        }
        self.append_instruction(
            BuilderOp::push_clone,
            NA,
            NA,
            num_slots,
            num_slots + offset_from_stack_top,
            0,
            0,
        );
    }

    pub fn push_clone_from_stack(
        &mut self,
        range: SlotRange,
        other_stack_id: i32,
        mut offset_from_stack_top: i32,
    ) {
        offset_from_stack_top -= range.index;
        if let Some((last_idx, mut last_inst)) = self.last_instruction(0) {
            if last_inst.op == BuilderOp::push_clone_from_stack
                && last_inst.imm_b == other_stack_id
                && last_inst.imm_c - last_inst.imm_a == offset_from_stack_top
            {
                last_inst.imm_a += range.count;
                self.instrs.set(last_idx, last_inst);
                return;
            }
        }
        self.append_instruction(
            BuilderOp::push_clone_from_stack,
            NA,
            NA,
            range.count,
            other_stack_id,
            offset_from_stack_top,
            0,
        );
    }

    pub fn push_clone_indirect_from_stack(
        &mut self,
        fixed_offset: SlotRange,
        dynamic_stack_id: i32,
        other_stack_id: i32,
        mut offset_from_stack_top: i32,
    ) {
        offset_from_stack_top -= fixed_offset.index;
        self.append_instruction(
            BuilderOp::push_clone_indirect_from_stack,
            NA,
            NA,
            fixed_offset.count,
            other_stack_id,
            offset_from_stack_top,
            dynamic_stack_id,
        );
    }

    pub fn pop_slots(&mut self, dst: SlotRange) {
        if !self.execution_mask_writes_are_enabled() {
            self.pop_slots_unmasked(dst);
            return;
        }
        self.copy_stack_to_slots(dst, dst.count);
        self.discard_stack_current(dst.count);
    }

    pub fn simplify_pop_slots_unmasked(&mut self, dst: &mut SlotRange) {
        if dst.count == 0 {
            return;
        }
        let Some((last_idx, mut last_inst)) = self.last_instruction(0) else {
            return;
        };
        let last_op = last_inst.op;

        if last_op == BuilderOp::push_constant {
            let value = last_inst.imm_b;
            last_inst.imm_a -= 1;
            if last_inst.imm_a == 0 {
                self.instrs.pop();
            } else {
                self.instrs.set(last_idx, last_inst);
            }

            dst.count -= 1;
            let destination_slot = dst.index + dst.count;
            self.simplify_pop_slots_unmasked(dst);
            self.copy_constant(destination_slot, value);
            return;
        }

        if last_op == BuilderOp::push_uniform {
            let source_slot = last_inst.slot_a + last_inst.imm_a - 1;
            last_inst.imm_a -= 1;
            if last_inst.imm_a == 0 {
                self.instrs.pop();
            } else {
                self.instrs.set(last_idx, last_inst);
            }

            dst.count -= 1;
            let destination_slot = dst.index + dst.count;
            self.simplify_pop_slots_unmasked(dst);
            self.copy_uniform_to_slots_unmasked(
                SlotRange::new(destination_slot, 1),
                SlotRange::new(source_slot, 1),
            );
            return;
        }

        if last_op == BuilderOp::push_slots || last_op == BuilderOp::push_immutable {
            let source_slot = last_inst.slot_a + last_inst.imm_a - 1;
            last_inst.imm_a -= 1;
            if last_inst.imm_a == 0 {
                self.instrs.pop();
            } else {
                self.instrs.set(last_idx, last_inst);
            }

            dst.count -= 1;
            let destination_slot = dst.index + dst.count;
            self.simplify_pop_slots_unmasked(dst);

            if last_op == BuilderOp::push_slots {
                if destination_slot != source_slot {
                    self.copy_slots_unmasked(
                        SlotRange::new(destination_slot, 1),
                        SlotRange::new(source_slot, 1),
                    );
                }
            } else {
                self.copy_immutable_unmasked(
                    SlotRange::new(destination_slot, 1),
                    SlotRange::new(source_slot, 1),
                );
            }
        }
    }

    pub fn pop_slots_unmasked(&mut self, dst: SlotRange) {
        debug_assert!(dst.count >= 0);
        self.copy_stack_to_slots_unmasked(dst, dst.count);
        self.discard_stack_current(dst.count);
    }

    pub fn exchange_src(&mut self) {
        if let Some((_, last_inst)) = self.last_instruction(0) {
            if last_inst.op == BuilderOp::exchange_src {
                self.instrs.pop();
                return;
            }
        }
        self.append_instruction(BuilderOp::exchange_src, NA, NA, 0, 0, 0, 0);
    }

    pub fn pop_src_rgba(&mut self) {
        if let Some((_, last_inst)) = self.last_instruction(0) {
            if last_inst.op == BuilderOp::exchange_src {
                self.instrs.pop();
                self.discard_stack_current(4);
                return;
            }
        }
        self.append_instruction(BuilderOp::pop_src_rgba, NA, NA, 0, 0, 0, 0);
    }

    pub fn copy_stack_to_slots(&mut self, dst: SlotRange, offset_from_stack_top: i32) {
        if !self.execution_mask_writes_are_enabled() {
            self.copy_stack_to_slots_unmasked(dst, offset_from_stack_top);
            return;
        }
        if let Some((last_idx, mut last_inst)) = self.last_instruction(0) {
            if last_inst.op == BuilderOp::copy_stack_to_slots
                && last_inst.slot_a + last_inst.imm_a == dst.index
                && last_inst.imm_b - last_inst.imm_a == offset_from_stack_top
            {
                last_inst.imm_a += dst.count;
                self.instrs.set(last_idx, last_inst);
                return;
            }
        }
        self.append_instruction(
            BuilderOp::copy_stack_to_slots,
            dst.index,
            NA,
            dst.count,
            offset_from_stack_top,
            0,
            0,
        );
    }

    pub fn copy_stack_to_slots_indirect(
        &mut self,
        fixed_range: SlotRange,
        dynamic_stack_id: i32,
        limit_range: SlotRange,
    ) {
        self.append_instruction(
            BuilderOp::copy_stack_to_slots_indirect,
            fixed_range.index,
            limit_range.index + limit_range.count,
            fixed_range.count,
            dynamic_stack_id,
            0,
            0,
        );
    }

    pub fn copy_constant(&mut self, slot: Slot, constant_value: i32) {
        if let Some((last_idx, mut last_inst)) = self.last_instruction(0) {
            if last_inst.op == BuilderOp::copy_constant
                && last_inst.imm_b == constant_value
                && last_inst.slot_a + last_inst.imm_a == slot
            {
                last_inst.imm_a += 1;
                self.instrs.set(last_idx, last_inst);
                return;
            }
        }
        self.append_instruction(
            BuilderOp::copy_constant,
            slot,
            NA,
            1,
            constant_value,
            0,
            0,
        );
    }

    pub fn copy_slots_unmasked(&mut self, dst: SlotRange, src: SlotRange) {
        if let Some((last_idx, mut last_inst)) = self.last_instruction(0) {
            if last_inst.op == BuilderOp::copy_slot_unmasked
                && last_inst.slot_a + last_inst.imm_a == dst.index
                && last_inst.slot_b + last_inst.imm_a == src.index
                && !slot_ranges_overlap(
                    SlotRange::new(last_inst.slot_b, last_inst.imm_a + dst.count),
                    SlotRange::new(last_inst.slot_a, last_inst.imm_a + dst.count),
                )
            {
                last_inst.imm_a += dst.count;
                self.instrs.set(last_idx, last_inst);
                return;
            }
        }
        debug_assert_eq!(dst.count, src.count);
        self.append_instruction(
            BuilderOp::copy_slot_unmasked,
            dst.index,
            src.index,
            dst.count,
            0,
            0,
            0,
        );
    }

    pub fn copy_immutable_unmasked(&mut self, dst: SlotRange, src: SlotRange) {
        if let Some((last_idx, mut last_inst)) = self.last_instruction(0) {
            if last_inst.op == BuilderOp::copy_immutable_unmasked
                && last_inst.slot_a + last_inst.imm_a == dst.index
                && last_inst.slot_b + last_inst.imm_a == src.index
            {
                last_inst.imm_a += dst.count;
                self.instrs.set(last_idx, last_inst);
                return;
            }
        }
        debug_assert_eq!(dst.count, src.count);
        self.append_instruction(
            BuilderOp::copy_immutable_unmasked,
            dst.index,
            src.index,
            dst.count,
            0,
            0,
            0,
        );
    }

    pub fn copy_uniform_to_slots_unmasked(&mut self, dst: SlotRange, src: SlotRange) {
        if let Some((last_idx, mut last_inst)) = self.last_instruction(0) {
            if last_inst.op == BuilderOp::copy_uniform_to_slots_unmasked
                && last_inst.slot_b + last_inst.imm_a == dst.index
                && last_inst.slot_a + last_inst.imm_a == src.index
            {
                last_inst.imm_a += dst.count;
                self.instrs.set(last_idx, last_inst);
                return;
            }
        }
        debug_assert_eq!(dst.count, src.count);
        // Note: SlotA is src.index, SlotB is dst.index (matches C++ SkSLRasterPipelineBuilder.cpp).
        self.append_instruction(
            BuilderOp::copy_uniform_to_slots_unmasked,
            src.index,
            dst.index,
            dst.count,
            0,
            0,
            0,
        );
    }

    pub fn copy_stack_to_slots_unmasked(&mut self, dst: SlotRange, offset_from_stack_top: i32) {
        if let Some((last_idx, mut last_inst)) = self.last_instruction(0) {
            if last_inst.op == BuilderOp::copy_stack_to_slots_unmasked
                && last_inst.slot_a + last_inst.imm_a == dst.index
                && last_inst.imm_b - last_inst.imm_a == offset_from_stack_top
            {
                last_inst.imm_a += dst.count;
                self.instrs.set(last_idx, last_inst);
                return;
            }
        }
        self.append_instruction(
            BuilderOp::copy_stack_to_slots_unmasked,
            dst.index,
            NA,
            dst.count,
            offset_from_stack_top,
            0,
            0,
        );
    }

    pub fn pop_return_mask(&mut self) {
        debug_assert!(self.execution_mask_writes_are_enabled());
        if let Some((_, last_inst)) = self.last_instruction_on_any_stack(0) {
            if last_inst.op == BuilderOp::mask_off_return_mask {
                self.instrs.pop();
            }
        }
        self.append_instruction(BuilderOp::pop_return_mask, NA, NA, 0, 0, 0, 0);
    }

    pub fn push_condition_mask(&mut self) {
        debug_assert!(self.execution_mask_writes_are_enabled());
        if let Some((_, last_inst)) = self.last_instruction(0) {
            if last_inst.op == BuilderOp::pop_condition_mask {
                self.pad_stack(1);
                return;
            }
        }
        self.append_instruction(BuilderOp::push_condition_mask, NA, NA, 0, 0, 0, 0);
    }

    pub fn merge_condition_mask(&mut self) {
        debug_assert!(self.execution_mask_writes_are_enabled());
        if let Some((_, last_inst)) = self.last_instruction_on_any_stack(0) {
            if last_inst.op == BuilderOp::pop_condition_mask {
                let stack_id = last_inst.stack_id;
                self.instrs.pop();
                self.discard_stack(1, stack_id);
            }
        }
        self.append_instruction(BuilderOp::merge_condition_mask, NA, NA, 0, 0, 0, 0);
    }

    pub fn zero_slots_unmasked(&mut self, dst: SlotRange) {
        if let Some((last_idx, mut last_inst)) = self.last_instruction(0) {
            if last_inst.op == BuilderOp::copy_constant && last_inst.imm_b == 0 {
                if last_inst.slot_a + last_inst.imm_a == dst.index {
                    last_inst.imm_a += dst.count;
                    self.instrs.set(last_idx, last_inst);
                    return;
                }
                if last_inst.slot_a == dst.index + dst.count {
                    last_inst.slot_a = dst.index;
                    last_inst.imm_a += dst.count;
                    self.instrs.set(last_idx, last_inst);
                    return;
                }
            }
        }
        self.append_instruction(BuilderOp::copy_constant, dst.index, NA, dst.count, 0, 0, 0);
    }

    pub fn swizzle_copy_stack_to_slots(
        &mut self,
        dst: SlotRange,
        components: &[i8],
        offset_from_stack_top: i32,
    ) {
        self.append_instruction(
            BuilderOp::swizzle_copy_stack_to_slots,
            dst.index,
            NA,
            components.len() as i32,
            pack_nybbles(components),
            offset_from_stack_top,
            0,
        );
    }

    pub fn swizzle_copy_stack_to_slots_indirect(
        &mut self,
        fixed_range: SlotRange,
        dynamic_stack_id: i32,
        limit_range: SlotRange,
        components: &[i8],
        offset_from_stack_top: i32,
    ) {
        self.append_instruction(
            BuilderOp::swizzle_copy_stack_to_slots_indirect,
            fixed_range.index,
            limit_range.index + limit_range.count,
            components.len() as i32,
            pack_nybbles(components),
            offset_from_stack_top,
            dynamic_stack_id,
        );
    }

    pub fn swizzle(&mut self, mut consumed_slots: i32, components: &[i8]) {
        debug_assert!(consumed_slots >= 0);
        let mut num_elements = components.len();
        assert!(num_elements <= 16);
        debug_assert!(components.iter().all(|&e| (0..=0xF).contains(&e)));

        let mut elements = [0i8; 16];
        elements[..num_elements].copy_from_slice(components);

        while num_elements > 0 {
            if elements[0] != 0 {
                break;
            }
            if elements[1..num_elements].contains(&0) {
                break;
            }
            for i in 1..num_elements {
                elements[i - 1] = elements[i] - 1;
            }
            elements[num_elements - 1] = 0;
            consumed_slots -= 1;
            num_elements -= 1;
        }

        if num_elements == 0 {
            self.discard_stack_current(consumed_slots);
            return;
        }

        if consumed_slots <= 4 && num_elements <= 4 {
            let op = BuilderOp::swizzle_1.offset((num_elements as i32) - 1);
            self.append_instruction(
                op,
                NA,
                NA,
                consumed_slots,
                pack_nybbles(&elements[..num_elements]),
                0,
                0,
            );
            return;
        }

        self.append_instruction(
            BuilderOp::shuffle,
            NA,
            NA,
            consumed_slots,
            num_elements as i32,
            pack_nybbles(&elements[..8]),
            pack_nybbles(&elements[8..16]),
        );
    }

    pub fn transpose(&mut self, columns: i32, rows: i32) {
        let mut elements = [0i8; 16];
        let mut idx = 0;
        for r in 0..rows {
            for c in 0..columns {
                elements[idx] = ((c * rows) + r) as i8;
                idx += 1;
            }
        }
        self.swizzle(columns * rows, &elements[..idx]);
    }

    pub fn diagonal_matrix(&mut self, columns: i32, rows: i32) {
        let mut elements = [0i8; 16];
        let mut idx = 0;
        for c in 0..columns {
            for r in 0..rows {
                elements[idx] = if c == r { 1 } else { 0 };
                idx += 1;
            }
        }
        self.swizzle(2, &elements[..idx]);
    }

    pub fn matrix_resize(&mut self, orig_cols: i32, orig_rows: i32, new_cols: i32, new_rows: i32) {
        let mut elements = [0i8; 16];
        let mut idx = 0usize;
        let mut consumed_slots = (orig_cols * orig_rows) as usize;
        let mut zero_offset = 0usize;
        let mut one_offset = 0usize;

        for c in 0..new_cols {
            for r in 0..new_rows {
                if c < orig_cols && r < orig_rows {
                    elements[idx] = ((c * orig_rows) + r) as i8;
                    idx += 1;
                } else if c == r {
                    if one_offset == 0 {
                        self.push_constant_f(1.0);
                        one_offset = consumed_slots;
                        consumed_slots += 1;
                    }
                    elements[idx] = one_offset as i8;
                    idx += 1;
                } else {
                    if zero_offset == 0 {
                        self.push_constant_f(0.0);
                        zero_offset = consumed_slots;
                        consumed_slots += 1;
                    }
                    elements[idx] = zero_offset as i8;
                    idx += 1;
                }
            }
        }
        self.swizzle(consumed_slots as i32, &elements[..idx]);
    }

    pub fn matrix_multiply(
        &mut self,
        left_cols: i32,
        left_rows: i32,
        right_cols: i32,
        right_rows: i32,
    ) {
        let op = match left_cols {
            2 => BuilderOp::matrix_multiply_2,
            3 => BuilderOp::matrix_multiply_3,
            4 => BuilderOp::matrix_multiply_4,
            _ => {
                debug_assert!(false, "unsupported matrix dimensions");
                return;
            }
        };
        self.append_instruction(op, NA, NA, left_cols, left_rows, right_cols, right_rows);
    }

    pub fn invoke_shader(&mut self, child_idx: i32) {
        self.append_instruction(BuilderOp::invoke_shader, NA, NA, child_idx, 0, 0, 0);
    }

    pub fn invoke_color_filter(&mut self, child_idx: i32) {
        self.append_instruction(BuilderOp::invoke_color_filter, NA, NA, child_idx, 0, 0, 0);
    }

    pub fn invoke_blender(&mut self, child_idx: i32) {
        self.append_instruction(BuilderOp::invoke_blender, NA, NA, child_idx, 0, 0, 0);
    }

    pub fn invoke_to_linear_srgb(&mut self) {
        self.pad_stack(1);
        self.append_instruction(BuilderOp::invoke_to_linear_srgb, NA, NA, 0, 0, 0, 0);
        self.discard_stack_current(1);
    }

    pub fn invoke_from_linear_srgb(&mut self) {
        self.pad_stack(1);
        self.append_instruction(BuilderOp::invoke_from_linear_srgb, NA, NA, 0, 0, 0, 0);
        self.discard_stack_current(1);
    }
}

// ============================================================================
// Program: stack depth analysis, slot allocation, makeStages, branch patching, dump
// ============================================================================

/// Result of `temp_stack_max_depths`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StackDepthResult {
    pub depths: Vec<i32>,
    pub total_temp_stack_slots: i32,
    pub underflow: bool,
}

/// Exact port of `Program::tempStackMaxDepths` + `Program::Program` total-slot summation.
pub fn temp_stack_max_depths(instrs: &[Instruction]) -> StackDepthResult {
    let mut num_stacks = 1i32;
    for inst in instrs {
        num_stacks = num_stacks.max(inst.stack_id + 1);
    }

    let n = num_stacks as usize;
    let mut largest = vec![0i32; n];
    let mut current = vec![0i32; n];
    let mut underflow = false;

    for inst in instrs {
        let stack_id = inst.stack_id as usize;
        let Some(delta) = stack_usage_checked(inst) else {
            largest[stack_id] = -1;
            return StackDepthResult {
                depths: largest,
                total_temp_stack_slots: -1,
                underflow: false,
            };
        };
        let Some(next) = current[stack_id].checked_add(delta) else {
            largest[stack_id] = -1;
            return StackDepthResult {
                depths: largest,
                total_temp_stack_slots: -1,
                underflow: false,
            };
        };
        current[stack_id] = next;
        largest[stack_id] = largest[stack_id].max(next);
        if current[stack_id] < 0 {
            underflow = true;
            break;
        }
    }

    let mut total = 0i32;
    for &depth in &largest {
        if depth < 0 {
            total = -1;
            break;
        }
        match total.checked_add(depth) {
            Some(sum) => total = sum,
            None => {
                total = -1;
                break;
            }
        }
    }

    StackDepthResult {
        depths: largest,
        total_temp_stack_slots: total,
        underflow,
    }
}

/// Layout of the contiguous slot allocation slab (`Program::allocateSlotData`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SlotLayout {
    pub alloc_size: usize,
    pub alignment: usize,
    pub values_float_count: usize,
    pub stack_float_count: usize,
    pub immutable_float_count: usize,
}

/// Exact port of `Program::allocateSlotData` overflow and size calculations.
pub fn compute_slot_layout(
    num_value_slots: i32,
    num_uniform_slots: i32,
    num_temp_stack_slots: i32,
    num_immutable_slots: i32,
    num_labels: i32,
    stride_n: usize,
) -> Option<SlotLayout> {
    if num_value_slots < 0
        || num_uniform_slots < 0
        || num_temp_stack_slots < 0
        || num_immutable_slots < 0
        || num_labels < 0
    {
        return None;
    }

    let scalar_width = 4usize;
    let vector_width = stride_n.checked_mul(4)?;
    let value_plus_stack = (num_value_slots as usize).checked_add(num_temp_stack_slots as usize)?;
    let vec_bytes = vector_width.checked_mul(value_plus_stack)?;
    let imm_bytes = scalar_width.checked_mul(num_immutable_slots as usize)?;
    let alloc_size = vec_bytes.checked_add(imm_bytes)?;
    if alloc_size > i32::MAX as usize {
        return None;
    }

    Some(SlotLayout {
        alloc_size,
        alignment: vector_width,
        values_float_count: stride_n * (num_value_slots as usize),
        stack_float_count: stride_n * (num_temp_stack_slots as usize),
        immutable_float_count: num_immutable_slots as usize,
    })
}

/// Context payload for a lowered `RpStage`.
/// Every pointer into the value/stack/immutable slab is expressed as a byte offset from `basePtr`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StageContext {
    None,
    /// `context_bit_pun(val)` (`label`, `invoke_shader`, `invoke_color_filter`, `invoke_blender`)
    BitPunInt(i32),
    /// `InitLaneMasksCtx{}`
    InitLaneMasks,
    /// `BranchCtx { offset: label_id }`
    Branch(i32),
    /// `BranchIfAllLanesActiveCtx { offset: label_id, tail: nullptr }`
    BranchIfAllLanesActive(i32),
    /// `BranchIfEqualCtx { offset: label_id, value, ptr: basePtr + ptr_offset }`
    BranchIfEqual {
        label_id: i32,
        value: i32,
        ptr_offset: SkRPOffset,
    },
    /// Raw pointer `basePtr + offset`
    PtrOffset(SkRPOffset),
    /// `ConstantCtx { value, dst }` (packed via `SkRPCtxUtils::Pack`)
    Constant {
        dst: SkRPOffset,
        value: i32,
    },
    /// `BinaryOpCtx { dst, src }` (packed via `SkRPCtxUtils::Pack`)
    BinaryOp {
        dst: SkRPOffset,
        src: SkRPOffset,
    },
    /// `TernaryOpCtx { dst, delta }` (packed via `SkRPCtxUtils::Pack`)
    TernaryOp {
        dst: SkRPOffset,
        delta: SkRPOffset,
    },
    /// `SwizzleCtx { dst, offsets }` (packed via `SkRPCtxUtils::Pack`)
    Swizzle {
        dst: SkRPOffset,
        offsets: [u8; 4],
    },
    /// `ShuffleCtx { ptr: basePtr + ptr_offset, count, offsets }`
    Shuffle {
        ptr_offset: SkRPOffset,
        count: i32,
        offsets: [u16; 16],
    },
    /// `MatrixMultiplyCtx` (packed via `SkRPCtxUtils::Pack`)
    MatrixMultiply {
        dst: SkRPOffset,
        left_cols: u8,
        left_rows: u8,
        right_cols: u8,
        right_rows: u8,
    },
    /// `UniformCtx { dst: basePtr + dst_offset, src: &uniforms[uniform_slot] }`
    Uniform {
        dst_offset: SkRPOffset,
        uniform_slot: u32,
    },
    /// `SwizzleCopyCtx`
    SwizzleCopy {
        dst_offset: SkRPOffset,
        src_offset: SkRPOffset,
        offsets: [u16; 4],
    },
    /// `CopyIndirectCtx` (`src_is_uniform` selects `&uniforms[src]` vs `basePtr + src`)
    CopyIndirect {
        dst_offset: SkRPOffset,
        src_is_uniform: bool,
        src_offset_or_uniform: u32,
        indirect_offset: SkRPOffset,
        indirect_limit: u32,
        slots: u32,
    },
    /// `SwizzleCopyIndirectCtx`
    SwizzleCopyIndirect {
        dst_offset: SkRPOffset,
        src_offset: SkRPOffset,
        indirect_offset: SkRPOffset,
        indirect_limit: u32,
        slots: u32,
        offsets: [u16; 4],
    },
    /// `CaseOpCtx` (packed via `SkRPCtxUtils::Pack`)
    CaseOp {
        expected_value: i32,
        offset: SkRPOffset,
    },
    /// `TraceLineCtx`
    TraceLine {
        trace_mask_offset: SkRPOffset,
        line_number: i32,
    },
    /// `TraceScopeCtx`
    TraceScope {
        trace_mask_offset: SkRPOffset,
        delta: i32,
    },
    /// `TraceFuncCtx` (`trace_enter`, `trace_exit`)
    TraceFunc {
        trace_mask_offset: SkRPOffset,
        func_idx: i32,
    },
    /// `TraceVarCtx`
    TraceVar {
        trace_mask_offset: SkRPOffset,
        slot_idx: i32,
        num_slots: i32,
        data_offset: SkRPOffset,
        has_indirect: bool,
        indirect_offset: SkRPOffset,
        indirect_limit: u32,
    },
}

/// Lowered stage produced by `make_stages`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RpStage {
    pub op: ProgramOp,
    pub ctx: StageContext,
}

/// Output of `make_stages`: the populated immutable data array plus the lowered stages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoweredProgram {
    pub immutable_bits: Vec<i32>,
    pub stages: Vec<RpStage>,
}

/// Parameters controlling `make_stages`.
#[derive(Clone, Copy, Debug)]
pub struct MakeStagesConfig {
    pub num_value_slots: i32,
    pub num_uniform_slots: i32,
    pub num_immutable_slots: i32,
    pub num_labels: i32,
    pub stride_n: usize,
    pub emit_non_tailcall_rewinds: bool,
}

fn immutable_data_is_splattable(immutable_bits: &[i32], start: usize, num_slots: usize) -> bool {
    if num_slots <= 1 {
        return true;
    }
    let first = immutable_bits[start];
    for &val in &immutable_bits[start + 1..start + num_slots] {
        if val != first {
            return false;
        }
    }
    true
}

fn append_copy(
    pipeline: &mut Vec<RpStage>,
    immutable_info: Option<(&[i32], SkRPOffset)>,
    base_stage: ProgramOp,
    mut dst: SkRPOffset,
    dst_stride: usize,
    mut src: SkRPOffset,
    src_stride: usize,
    mut num_slots: i32,
) {
    debug_assert!(num_slots >= 0);
    while num_slots > 4 {
        append_copy(
            pipeline,
            immutable_info,
            base_stage,
            dst,
            dst_stride,
            src,
            src_stride,
            4,
        );
        dst += (4 * dst_stride * 4) as u32;
        src += (4 * src_stride * 4) as u32;
        num_slots -= 4;
    }

    if num_slots > 0 {
        if let Some((immutable_bits, immutable_base_offset)) = immutable_info {
            debug_assert_eq!(src_stride, 1);
            let imm_slot_idx = ((src - immutable_base_offset) / 4) as usize;
            if immutable_data_is_splattable(immutable_bits, imm_slot_idx, num_slots as usize) {
                let stage = ProgramOp::copy_constant.offset(num_slots - 1);
                pipeline.push(RpStage {
                    op: stage,
                    ctx: StageContext::Constant {
                        dst,
                        value: immutable_bits[imm_slot_idx],
                    },
                });
                return;
            }
        }

        let stage = base_stage.offset(num_slots - 1);
        pipeline.push(RpStage {
            op: stage,
            ctx: StageContext::BinaryOp { dst, src },
        });
    }
}

fn append_copy_slots_unmasked(
    pipeline: &mut Vec<RpStage>,
    stride_n: usize,
    dst: SkRPOffset,
    src: SkRPOffset,
    num_slots: i32,
) {
    append_copy(
        pipeline,
        None,
        ProgramOp::copy_slot_unmasked,
        dst,
        stride_n,
        src,
        stride_n,
        num_slots,
    );
}

fn append_copy_immutable_unmasked(
    pipeline: &mut Vec<RpStage>,
    stride_n: usize,
    immutable_bits: &[i32],
    immutable_base_offset: SkRPOffset,
    dst: SkRPOffset,
    src: SkRPOffset,
    num_slots: i32,
) {
    append_copy(
        pipeline,
        Some((immutable_bits, immutable_base_offset)),
        ProgramOp::copy_immutable_unmasked,
        dst,
        stride_n,
        src,
        1,
        num_slots,
    );
}

fn append_copy_slots_masked(
    pipeline: &mut Vec<RpStage>,
    stride_n: usize,
    dst: SkRPOffset,
    src: SkRPOffset,
    num_slots: i32,
) {
    append_copy(
        pipeline,
        None,
        ProgramOp::copy_slot_masked,
        dst,
        stride_n,
        src,
        stride_n,
        num_slots,
    );
}

fn append_single_slot_unary_op(
    pipeline: &mut Vec<RpStage>,
    stride_n: usize,
    stage: ProgramOp,
    mut dst: SkRPOffset,
    mut num_slots: i32,
) {
    debug_assert!(num_slots >= 0);
    let slot_bytes = (stride_n * 4) as u32;
    while num_slots > 0 {
        pipeline.push(RpStage {
            op: stage,
            ctx: StageContext::PtrOffset(dst),
        });
        dst += slot_bytes;
        num_slots -= 1;
    }
}

fn append_multi_slot_unary_op(
    pipeline: &mut Vec<RpStage>,
    stride_n: usize,
    base_stage: ProgramOp,
    mut dst: SkRPOffset,
    mut num_slots: i32,
) {
    debug_assert!(num_slots >= 0);
    let four_slot_bytes = (4 * stride_n * 4) as u32;
    while num_slots > 0 {
        let current_slots = num_slots.min(4);
        let stage = base_stage.offset(current_slots - 1);
        pipeline.push(RpStage {
            op: stage,
            ctx: StageContext::PtrOffset(dst),
        });
        dst += four_slot_bytes;
        num_slots -= 4;
    }
}

fn append_immediate_binary_op(
    pipeline: &mut Vec<RpStage>,
    stride_n: usize,
    base_stage: ProgramOp,
    mut dst: SkRPOffset,
    value: i32,
    mut num_slots: i32,
) {
    debug_assert!(base_stage.is_immediate_binary());
    let slots_per_stage = if base_stage.is_multi_slot_immediate_binary() {
        4
    } else {
        1
    };
    let step_bytes = (slots_per_stage as usize * stride_n * 4) as u32;
    debug_assert!(num_slots >= 0);
    while num_slots > 0 {
        let current_slots = num_slots.min(slots_per_stage);
        let stage = base_stage.offset(-(current_slots - 1));
        pipeline.push(RpStage {
            op: stage,
            ctx: StageContext::Constant { dst, value },
        });
        dst += step_bytes;
        num_slots -= slots_per_stage;
    }
}

fn append_adjacent_n_way_binary_op(
    pipeline: &mut Vec<RpStage>,
    stage: ProgramOp,
    dst: SkRPOffset,
    src: SkRPOffset,
    num_slots: i32,
) {
    debug_assert!(num_slots >= 0);
    if num_slots > 0 {
        pipeline.push(RpStage {
            op: stage,
            ctx: StageContext::BinaryOp { dst, src },
        });
    }
}

fn append_adjacent_multi_slot_binary_op(
    pipeline: &mut Vec<RpStage>,
    base_stage: ProgramOp,
    dst: SkRPOffset,
    src: SkRPOffset,
    num_slots: i32,
) {
    debug_assert!(num_slots >= 0);
    if num_slots > 4 {
        append_adjacent_n_way_binary_op(pipeline, base_stage, dst, src, num_slots);
        return;
    }
    if num_slots > 0 {
        let specialized = base_stage.offset(num_slots);
        pipeline.push(RpStage {
            op: specialized,
            ctx: StageContext::PtrOffset(dst),
        });
    }
}

fn append_adjacent_n_way_ternary_op(
    pipeline: &mut Vec<RpStage>,
    stage: ProgramOp,
    dst: SkRPOffset,
    src0: SkRPOffset,
    num_slots: i32,
) {
    debug_assert!(num_slots >= 0);
    if num_slots > 0 {
        pipeline.push(RpStage {
            op: stage,
            ctx: StageContext::TernaryOp {
                dst,
                delta: src0 - dst,
            },
        });
    }
}

fn append_adjacent_multi_slot_ternary_op(
    pipeline: &mut Vec<RpStage>,
    base_stage: ProgramOp,
    dst: SkRPOffset,
    src0: SkRPOffset,
    num_slots: i32,
) {
    debug_assert!(num_slots >= 0);
    if num_slots > 4 {
        append_adjacent_n_way_ternary_op(pipeline, base_stage, dst, src0, num_slots);
        return;
    }
    if num_slots > 0 {
        let specialized = base_stage.offset(num_slots);
        pipeline.push(RpStage {
            op: specialized,
            ctx: StageContext::PtrOffset(dst),
        });
    }
}

/// Exact port of `SkSL::RP::Program::makeStages`.
pub fn make_stages(
    instrs: &[Instruction],
    temp_stack_max_depths: &[i32],
    cfg: MakeStagesConfig,
) -> LoweredProgram {
    let n = cfg.stride_n;
    let slot_bytes = (n * 4) as u32;
    let values_bytes = (cfg.num_value_slots as u32) * slot_bytes;
    let total_temp_slots: i32 = temp_stack_max_depths.iter().copied().sum();
    let immutable_base_offset = values_bytes + (total_temp_slots as u32) * slot_bytes;

    // Populate immutable values first.
    let mut immutable_bits = vec![0i32; cfg.num_immutable_slots.max(0) as usize];
    for inst in instrs {
        if inst.op == BuilderOp::store_immutable_value {
            immutable_bits[inst.slot_a as usize] = inst.imm_a;
        }
    }

    // Build per-stack byte-offset cursor map.
    let mut pos = 0i32;
    let mut temp_stack_map = Vec::with_capacity(temp_stack_max_depths.len());
    for &depth in temp_stack_max_depths {
        temp_stack_map.push(values_bytes + (pos as u32) * slot_bytes);
        pos += depth;
    }

    let mut label_to_instruction_idx = vec![-1i32; cfg.num_labels.max(0) as usize];
    let mut most_recent_invocation_idx: i32 = 0;
    let mut most_recent_rewind: i32 = 0;

    let mut pipeline = Vec::with_capacity(instrs.len());

    let slot_a_off = |inst: &Instruction| -> SkRPOffset { (inst.slot_a as u32) * slot_bytes };
    let slot_b_off = |inst: &Instruction| -> SkRPOffset { (inst.slot_b as u32) * slot_bytes };
    let imm_a_off =
        |inst: &Instruction| -> SkRPOffset { immutable_base_offset + (inst.slot_a as u32) * 4 };
    let imm_b_off =
        |inst: &Instruction| -> SkRPOffset { immutable_base_offset + (inst.slot_b as u32) * 4 };

    for (instruction_idx, inst) in instrs.iter().enumerate() {
        let instruction_idx_i32 = instruction_idx as i32;
        let temp_stack_ptr = temp_stack_map[inst.stack_id as usize];

        let emit_rewind_for_backwards_branch =
            |label_id: i32,
             pipeline: &mut Vec<RpStage>,
             most_recent_rewind: &mut i32,
             most_recent_invocation_idx: i32| {
                let label_inst_idx = label_to_instruction_idx[label_id as usize];
                if label_inst_idx >= 0 {
                    if most_recent_invocation_idx > label_inst_idx || cfg.emit_non_tailcall_rewinds
                    {
                        pipeline.push(RpStage {
                            op: ProgramOp::stack_rewind,
                            ctx: StageContext::None,
                        });
                    }
                    *most_recent_rewind = pipeline.len() as i32;
                }
            };

        match inst.op {
            BuilderOp::label => {
                let label_id = inst.imm_a;
                debug_assert!(label_id >= 0 && label_id < cfg.num_labels);
                debug_assert_eq!(label_to_instruction_idx[label_id as usize], -1);
                label_to_instruction_idx[label_id as usize] = instruction_idx_i32;
                pipeline.push(RpStage {
                    op: ProgramOp::label,
                    ctx: StageContext::BitPunInt(label_id),
                });
            }
            BuilderOp::jump
            | BuilderOp::branch_if_any_lanes_active
            | BuilderOp::branch_if_no_lanes_active => {
                debug_assert!(inst.imm_a >= 0 && inst.imm_a < cfg.num_labels);
                emit_rewind_for_backwards_branch(
                    inst.imm_a,
                    &mut pipeline,
                    &mut most_recent_rewind,
                    most_recent_invocation_idx,
                );
                pipeline.push(RpStage {
                    op: inst.op,
                    ctx: StageContext::Branch(inst.imm_a),
                });
            }
            BuilderOp::branch_if_all_lanes_active => {
                debug_assert!(inst.imm_a >= 0 && inst.imm_a < cfg.num_labels);
                emit_rewind_for_backwards_branch(
                    inst.imm_a,
                    &mut pipeline,
                    &mut most_recent_rewind,
                    most_recent_invocation_idx,
                );
                pipeline.push(RpStage {
                    op: ProgramOp::branch_if_all_lanes_active,
                    ctx: StageContext::BranchIfAllLanesActive(inst.imm_a),
                });
            }
            BuilderOp::branch_if_no_active_lanes_on_stack_top_equal => {
                debug_assert!(inst.imm_a >= 0 && inst.imm_a < cfg.num_labels);
                emit_rewind_for_backwards_branch(
                    inst.imm_a,
                    &mut pipeline,
                    &mut most_recent_rewind,
                    most_recent_invocation_idx,
                );
                pipeline.push(RpStage {
                    op: ProgramOp::branch_if_no_active_lanes_eq,
                    ctx: StageContext::BranchIfEqual {
                        label_id: inst.imm_a,
                        value: inst.imm_b,
                        ptr_offset: temp_stack_ptr - slot_bytes,
                    },
                });
            }
            BuilderOp::init_lane_masks => {
                pipeline.push(RpStage {
                    op: ProgramOp::init_lane_masks,
                    ctx: StageContext::InitLaneMasks,
                });
            }
            BuilderOp::store_src_rg => pipeline.push(RpStage {
                op: ProgramOp::store_src_rg,
                ctx: StageContext::PtrOffset(slot_a_off(inst)),
            }),
            BuilderOp::store_src => pipeline.push(RpStage {
                op: ProgramOp::store_src,
                ctx: StageContext::PtrOffset(slot_a_off(inst)),
            }),
            BuilderOp::store_dst => pipeline.push(RpStage {
                op: ProgramOp::store_dst,
                ctx: StageContext::PtrOffset(slot_a_off(inst)),
            }),
            BuilderOp::store_device_xy01 => pipeline.push(RpStage {
                op: ProgramOp::store_device_xy01,
                ctx: StageContext::PtrOffset(slot_a_off(inst)),
            }),
            BuilderOp::store_immutable_value => {}
            BuilderOp::load_src => pipeline.push(RpStage {
                op: ProgramOp::load_src,
                ctx: StageContext::PtrOffset(slot_a_off(inst)),
            }),
            BuilderOp::load_dst => pipeline.push(RpStage {
                op: ProgramOp::load_dst,
                ctx: StageContext::PtrOffset(slot_a_off(inst)),
            }),
            op if op.is_single_slot_unary() => {
                let dst = temp_stack_ptr - (inst.imm_a as u32) * slot_bytes;
                append_single_slot_unary_op(&mut pipeline, n, op, dst, inst.imm_a);
            }
            op if op.is_multi_slot_unary() => {
                let dst = temp_stack_ptr - (inst.imm_a as u32) * slot_bytes;
                append_multi_slot_unary_op(&mut pipeline, n, op, dst, inst.imm_a);
            }
            op if op.is_immediate_binary() => {
                let dst = if inst.slot_a == NA {
                    temp_stack_ptr - (inst.imm_a as u32) * slot_bytes
                } else {
                    slot_a_off(inst)
                };
                append_immediate_binary_op(&mut pipeline, n, op, dst, inst.imm_b, inst.imm_a);
            }
            op if op.is_n_way_binary() => {
                let src = temp_stack_ptr - (inst.imm_a as u32) * slot_bytes;
                let dst = temp_stack_ptr - (inst.imm_a as u32) * 2 * slot_bytes;
                append_adjacent_n_way_binary_op(&mut pipeline, op, dst, src, inst.imm_a);
            }
            op if op.is_multi_slot_binary() => {
                let src = temp_stack_ptr - (inst.imm_a as u32) * slot_bytes;
                let dst = temp_stack_ptr - (inst.imm_a as u32) * 2 * slot_bytes;
                append_adjacent_multi_slot_binary_op(&mut pipeline, op, dst, src, inst.imm_a);
            }
            op if op.is_n_way_ternary() => {
                let src0 = temp_stack_ptr - (inst.imm_a as u32) * 2 * slot_bytes;
                let dst = temp_stack_ptr - (inst.imm_a as u32) * 3 * slot_bytes;
                append_adjacent_n_way_ternary_op(&mut pipeline, op, dst, src0, inst.imm_a);
            }
            op if op.is_multi_slot_ternary() => {
                let src0 = temp_stack_ptr - (inst.imm_a as u32) * 2 * slot_bytes;
                let dst = temp_stack_ptr - (inst.imm_a as u32) * 3 * slot_bytes;
                append_adjacent_multi_slot_ternary_op(&mut pipeline, op, dst, src0, inst.imm_a);
            }
            BuilderOp::select => {
                let src = temp_stack_ptr - (inst.imm_a as u32) * slot_bytes;
                let dst = temp_stack_ptr - (inst.imm_a as u32) * 2 * slot_bytes;
                append_copy_slots_masked(&mut pipeline, n, dst, src, inst.imm_a);
            }
            BuilderOp::copy_slot_masked => {
                append_copy_slots_masked(
                    &mut pipeline,
                    n,
                    slot_a_off(inst),
                    slot_b_off(inst),
                    inst.imm_a,
                );
            }
            BuilderOp::copy_slot_unmasked => {
                append_copy_slots_unmasked(
                    &mut pipeline,
                    n,
                    slot_a_off(inst),
                    slot_b_off(inst),
                    inst.imm_a,
                );
            }
            BuilderOp::copy_immutable_unmasked => {
                append_copy_immutable_unmasked(
                    &mut pipeline,
                    n,
                    &immutable_bits,
                    immutable_base_offset,
                    slot_a_off(inst),
                    imm_b_off(inst),
                    inst.imm_a,
                );
            }
            BuilderOp::refract_4_floats => {
                let dst = temp_stack_ptr - 9 * slot_bytes;
                pipeline.push(RpStage {
                    op: ProgramOp::refract_4_floats,
                    ctx: StageContext::PtrOffset(dst),
                });
            }
            BuilderOp::inverse_mat2 | BuilderOp::inverse_mat3 | BuilderOp::inverse_mat4 => {
                let dst = temp_stack_ptr - (inst.imm_a as u32) * slot_bytes;
                pipeline.push(RpStage {
                    op: inst.op,
                    ctx: StageContext::PtrOffset(dst),
                });
            }
            BuilderOp::dot_2_floats | BuilderOp::dot_3_floats | BuilderOp::dot_4_floats => {
                let dst = temp_stack_ptr - (inst.imm_a as u32) * 2 * slot_bytes;
                pipeline.push(RpStage {
                    op: inst.op,
                    ctx: StageContext::PtrOffset(dst),
                });
            }
            BuilderOp::swizzle_1 => {
                let offset = inst.imm_b;
                debug_assert!((0..=15).contains(&offset));
                let dst = temp_stack_ptr - (inst.imm_a as u32) * slot_bytes;
                let src = dst + (offset as u32) * slot_bytes;
                if src != dst {
                    append_copy_slots_unmasked(&mut pipeline, n, dst, src, 1);
                }
            }
            BuilderOp::swizzle_2 | BuilderOp::swizzle_3 | BuilderOp::swizzle_4 => {
                let dst = temp_stack_ptr - (inst.imm_a as u32) * slot_bytes;
                let offsets = unpack_nybbles_to_u8(inst.imm_b as u32, n);
                pipeline.push(RpStage {
                    op: inst.op,
                    ctx: StageContext::Swizzle { dst, offsets },
                });
            }
            BuilderOp::shuffle => {
                let consumed = inst.imm_a;
                let generated = inst.imm_b;
                let ptr_offset = temp_stack_ptr - (consumed as u32) * slot_bytes;
                let lo = unpack_nybbles_to_u16_8(inst.imm_c as u32, n);
                let hi = unpack_nybbles_to_u16_8(inst.imm_d as u32, n);
                let mut offsets = [0u16; 16];
                offsets[..8].copy_from_slice(&lo);
                offsets[8..16].copy_from_slice(&hi);
                pipeline.push(RpStage {
                    op: ProgramOp::shuffle,
                    ctx: StageContext::Shuffle {
                        ptr_offset,
                        count: generated,
                        offsets,
                    },
                });
            }
            BuilderOp::matrix_multiply_2
            | BuilderOp::matrix_multiply_3
            | BuilderOp::matrix_multiply_4 => {
                let consumed =
                    (inst.imm_b * inst.imm_c) + (inst.imm_a * inst.imm_b) + (inst.imm_c * inst.imm_d);
                let dst = temp_stack_ptr - (consumed as u32) * slot_bytes;
                pipeline.push(RpStage {
                    op: inst.op,
                    ctx: StageContext::MatrixMultiply {
                        dst,
                        left_cols: inst.imm_a as u8,
                        left_rows: inst.imm_b as u8,
                        right_cols: inst.imm_c as u8,
                        right_rows: inst.imm_d as u8,
                    },
                });
            }
            BuilderOp::exchange_src => {
                pipeline.push(RpStage {
                    op: ProgramOp::exchange_src,
                    ctx: StageContext::PtrOffset(temp_stack_ptr - 4 * slot_bytes),
                });
            }
            BuilderOp::push_src_rgba => {
                pipeline.push(RpStage {
                    op: ProgramOp::store_src,
                    ctx: StageContext::PtrOffset(temp_stack_ptr),
                });
            }
            BuilderOp::push_dst_rgba => {
                pipeline.push(RpStage {
                    op: ProgramOp::store_dst,
                    ctx: StageContext::PtrOffset(temp_stack_ptr),
                });
            }
            BuilderOp::push_device_xy01 => {
                pipeline.push(RpStage {
                    op: ProgramOp::store_device_xy01,
                    ctx: StageContext::PtrOffset(temp_stack_ptr),
                });
            }
            BuilderOp::pop_src_rgba => {
                pipeline.push(RpStage {
                    op: ProgramOp::load_src,
                    ctx: StageContext::PtrOffset(temp_stack_ptr - 4 * slot_bytes),
                });
            }
            BuilderOp::pop_dst_rgba => {
                pipeline.push(RpStage {
                    op: ProgramOp::load_dst,
                    ctx: StageContext::PtrOffset(temp_stack_ptr - 4 * slot_bytes),
                });
            }
            BuilderOp::push_slots => {
                append_copy_slots_unmasked(
                    &mut pipeline,
                    n,
                    temp_stack_ptr,
                    slot_a_off(inst),
                    inst.imm_a,
                );
            }
            BuilderOp::push_immutable => {
                append_copy_immutable_unmasked(
                    &mut pipeline,
                    n,
                    &immutable_bits,
                    immutable_base_offset,
                    temp_stack_ptr,
                    imm_a_off(inst),
                    inst.imm_a,
                );
            }
            BuilderOp::copy_stack_to_slots_indirect
            | BuilderOp::push_immutable_indirect
            | BuilderOp::push_slots_indirect
            | BuilderOp::push_uniform_indirect => {
                let indirect_offset = temp_stack_map[inst.imm_b as usize] - slot_bytes;
                let indirect_limit = (inst.slot_b - inst.slot_a - inst.imm_a) as u32;
                let slots = inst.imm_a as u32;
                let (op, dst_offset, src_is_uniform, src_offset_or_uniform) = match inst.op {
                    BuilderOp::push_slots_indirect => (
                        ProgramOp::copy_from_indirect_unmasked,
                        temp_stack_ptr,
                        false,
                        slot_a_off(inst),
                    ),
                    BuilderOp::push_immutable_indirect => (
                        ProgramOp::copy_from_indirect_uniform_unmasked,
                        temp_stack_ptr,
                        false,
                        imm_a_off(inst),
                    ),
                    BuilderOp::push_uniform_indirect => (
                        ProgramOp::copy_from_indirect_uniform_unmasked,
                        temp_stack_ptr,
                        true,
                        inst.slot_a as u32,
                    ),
                    _ => (
                        ProgramOp::copy_to_indirect_masked,
                        slot_a_off(inst),
                        false,
                        temp_stack_ptr - slots * slot_bytes,
                    ),
                };
                pipeline.push(RpStage {
                    op,
                    ctx: StageContext::CopyIndirect {
                        dst_offset,
                        src_is_uniform,
                        src_offset_or_uniform,
                        indirect_offset,
                        indirect_limit,
                        slots,
                    },
                });
            }
            BuilderOp::push_uniform | BuilderOp::copy_uniform_to_slots_unmasked => {
                let mut src_slot = inst.slot_a as u32;
                let mut dst = if inst.op == BuilderOp::push_uniform {
                    temp_stack_ptr
                } else {
                    slot_b_off(inst)
                };
                let mut remaining = inst.imm_a;
                while remaining > 0 {
                    let op = match remaining {
                        1 => ProgramOp::copy_uniform,
                        2 => ProgramOp::copy_2_uniforms,
                        3 => ProgramOp::copy_3_uniforms,
                        _ => ProgramOp::copy_4_uniforms,
                    };
                    pipeline.push(RpStage {
                        op,
                        ctx: StageContext::Uniform {
                            dst_offset: dst,
                            uniform_slot: src_slot,
                        },
                    });
                    dst += 4 * slot_bytes;
                    src_slot += 4;
                    remaining -= 4;
                }
            }
            BuilderOp::push_condition_mask => {
                pipeline.push(RpStage {
                    op: ProgramOp::store_condition_mask,
                    ctx: StageContext::PtrOffset(temp_stack_ptr),
                });
            }
            BuilderOp::pop_condition_mask => {
                pipeline.push(RpStage {
                    op: ProgramOp::load_condition_mask,
                    ctx: StageContext::PtrOffset(temp_stack_ptr - slot_bytes),
                });
            }
            BuilderOp::merge_condition_mask | BuilderOp::merge_inv_condition_mask => {
                pipeline.push(RpStage {
                    op: inst.op,
                    ctx: StageContext::PtrOffset(temp_stack_ptr - 2 * slot_bytes),
                });
            }
            BuilderOp::push_loop_mask => {
                pipeline.push(RpStage {
                    op: ProgramOp::store_loop_mask,
                    ctx: StageContext::PtrOffset(temp_stack_ptr),
                });
            }
            BuilderOp::pop_loop_mask => {
                pipeline.push(RpStage {
                    op: ProgramOp::load_loop_mask,
                    ctx: StageContext::PtrOffset(temp_stack_ptr - slot_bytes),
                });
            }
            BuilderOp::pop_and_reenable_loop_mask => {
                pipeline.push(RpStage {
                    op: ProgramOp::reenable_loop_mask,
                    ctx: StageContext::PtrOffset(temp_stack_ptr - slot_bytes),
                });
            }
            BuilderOp::reenable_loop_mask => {
                pipeline.push(RpStage {
                    op: ProgramOp::reenable_loop_mask,
                    ctx: StageContext::PtrOffset(slot_a_off(inst)),
                });
            }
            BuilderOp::mask_off_loop_mask => {
                pipeline.push(RpStage {
                    op: ProgramOp::mask_off_loop_mask,
                    ctx: StageContext::None,
                });
            }
            BuilderOp::merge_loop_mask => {
                pipeline.push(RpStage {
                    op: ProgramOp::merge_loop_mask,
                    ctx: StageContext::PtrOffset(temp_stack_ptr - slot_bytes),
                });
            }
            BuilderOp::push_return_mask => {
                pipeline.push(RpStage {
                    op: ProgramOp::store_return_mask,
                    ctx: StageContext::PtrOffset(temp_stack_ptr),
                });
            }
            BuilderOp::pop_return_mask => {
                pipeline.push(RpStage {
                    op: ProgramOp::load_return_mask,
                    ctx: StageContext::PtrOffset(temp_stack_ptr - slot_bytes),
                });
            }
            BuilderOp::mask_off_return_mask => {
                pipeline.push(RpStage {
                    op: ProgramOp::mask_off_return_mask,
                    ctx: StageContext::None,
                });
            }
            BuilderOp::copy_constant | BuilderOp::push_constant => {
                let mut dst = if inst.op == BuilderOp::copy_constant {
                    slot_a_off(inst)
                } else {
                    temp_stack_ptr
                };
                let mut remaining = inst.imm_a;
                while remaining > 0 {
                    let op = match remaining {
                        1 => ProgramOp::copy_constant,
                        2 => ProgramOp::splat_2_constants,
                        3 => ProgramOp::splat_3_constants,
                        _ => ProgramOp::splat_4_constants,
                    };
                    pipeline.push(RpStage {
                        op,
                        ctx: StageContext::Constant {
                            dst,
                            value: inst.imm_b,
                        },
                    });
                    dst += 4 * slot_bytes;
                    remaining -= 4;
                }
            }
            BuilderOp::copy_stack_to_slots => {
                let src = temp_stack_ptr - (inst.imm_b as u32) * slot_bytes;
                append_copy_slots_masked(&mut pipeline, n, slot_a_off(inst), src, inst.imm_a);
            }
            BuilderOp::copy_stack_to_slots_unmasked => {
                let src = temp_stack_ptr - (inst.imm_b as u32) * slot_bytes;
                append_copy_slots_unmasked(&mut pipeline, n, slot_a_off(inst), src, inst.imm_a);
            }
            BuilderOp::swizzle_copy_stack_to_slots => {
                let stage = ProgramOp::swizzle_copy_slot_masked.offset(inst.imm_a - 1);
                let src_offset = temp_stack_ptr - (inst.imm_c as u32) * slot_bytes;
                let dst_offset = slot_a_off(inst);
                let offsets = unpack_nybbles_to_u16_4(inst.imm_b as u32, n);
                pipeline.push(RpStage {
                    op: stage,
                    ctx: StageContext::SwizzleCopy {
                        dst_offset,
                        src_offset,
                        offsets,
                    },
                });
            }
            BuilderOp::push_clone => {
                let src = temp_stack_ptr - (inst.imm_b as u32) * slot_bytes;
                append_copy_slots_unmasked(&mut pipeline, n, temp_stack_ptr, src, inst.imm_a);
            }
            BuilderOp::push_clone_from_stack => {
                let source_stack_ptr = temp_stack_map[inst.imm_b as usize];
                let src = source_stack_ptr - (inst.imm_c as u32) * slot_bytes;
                append_copy_slots_unmasked(&mut pipeline, n, temp_stack_ptr, src, inst.imm_a);
            }
            BuilderOp::push_clone_indirect_from_stack => {
                let source_stack_ptr = temp_stack_map[inst.imm_b as usize];
                let src_offset = source_stack_ptr - (inst.imm_c as u32) * slot_bytes;
                let indirect_offset = temp_stack_map[inst.imm_d as usize] - slot_bytes;
                let indirect_limit = (inst.imm_c - inst.imm_a) as u32;
                pipeline.push(RpStage {
                    op: ProgramOp::copy_from_indirect_unmasked,
                    ctx: StageContext::CopyIndirect {
                        dst_offset: temp_stack_ptr,
                        src_is_uniform: false,
                        src_offset_or_uniform: src_offset,
                        indirect_offset,
                        indirect_limit,
                        slots: inst.imm_a as u32,
                    },
                });
            }
            BuilderOp::swizzle_copy_stack_to_slots_indirect => {
                let src_offset = temp_stack_ptr - (inst.imm_c as u32) * slot_bytes;
                let dst_offset = slot_a_off(inst);
                let indirect_offset = temp_stack_map[inst.imm_d as usize] - slot_bytes;
                let indirect_limit = (inst.slot_b
                    - inst.slot_a
                    - (max_packed_nybble(inst.imm_b as u32, inst.imm_a as usize) + 1))
                    as u32;
                let offsets = unpack_nybbles_to_u16_4(inst.imm_b as u32, n);
                pipeline.push(RpStage {
                    op: ProgramOp::swizzle_copy_to_indirect_masked,
                    ctx: StageContext::SwizzleCopyIndirect {
                        dst_offset,
                        src_offset,
                        indirect_offset,
                        indirect_limit,
                        slots: inst.imm_a as u32,
                        offsets,
                    },
                });
            }
            BuilderOp::case_op => {
                pipeline.push(RpStage {
                    op: ProgramOp::case_op,
                    ctx: StageContext::CaseOp {
                        expected_value: inst.imm_a,
                        offset: temp_stack_ptr - 2 * slot_bytes,
                    },
                });
            }
            BuilderOp::continue_op => {
                let ptr_offset = temp_stack_map[inst.imm_a as usize] - slot_bytes;
                pipeline.push(RpStage {
                    op: ProgramOp::continue_op,
                    ctx: StageContext::PtrOffset(ptr_offset),
                });
            }
            BuilderOp::pad_stack | BuilderOp::discard_stack => {}
            BuilderOp::invoke_shader
            | BuilderOp::invoke_color_filter
            | BuilderOp::invoke_blender => {
                pipeline.push(RpStage {
                    op: inst.op,
                    ctx: StageContext::BitPunInt(inst.imm_a),
                });
                most_recent_invocation_idx = instruction_idx_i32;
            }
            BuilderOp::invoke_to_linear_srgb | BuilderOp::invoke_from_linear_srgb => {
                let ptr_offset = temp_stack_map[inst.imm_a as usize] - 4 * slot_bytes;
                pipeline.push(RpStage {
                    op: inst.op,
                    ctx: StageContext::PtrOffset(ptr_offset),
                });
                most_recent_invocation_idx = instruction_idx_i32;
            }
            BuilderOp::trace_line => {
                let trace_mask_offset = temp_stack_map[inst.imm_a as usize] - slot_bytes;
                pipeline.push(RpStage {
                    op: ProgramOp::trace_line,
                    ctx: StageContext::TraceLine {
                        trace_mask_offset,
                        line_number: inst.imm_b,
                    },
                });
            }
            BuilderOp::trace_scope => {
                let trace_mask_offset = temp_stack_map[inst.imm_a as usize] - slot_bytes;
                pipeline.push(RpStage {
                    op: ProgramOp::trace_scope,
                    ctx: StageContext::TraceScope {
                        trace_mask_offset,
                        delta: inst.imm_b,
                    },
                });
            }
            BuilderOp::trace_enter | BuilderOp::trace_exit => {
                let trace_mask_offset = temp_stack_map[inst.imm_a as usize] - slot_bytes;
                pipeline.push(RpStage {
                    op: inst.op,
                    ctx: StageContext::TraceFunc {
                        trace_mask_offset,
                        func_idx: inst.imm_b,
                    },
                });
            }
            BuilderOp::trace_var | BuilderOp::trace_var_indirect => {
                let trace_mask_offset = temp_stack_map[inst.imm_a as usize] - slot_bytes;
                let (has_indirect, indirect_offset, indirect_limit) =
                    if inst.op == BuilderOp::trace_var_indirect {
                        (
                            true,
                            temp_stack_map[inst.imm_c as usize] - slot_bytes,
                            (inst.slot_b - inst.slot_a - inst.imm_b) as u32,
                        )
                    } else {
                        (false, 0, 0)
                    };
                pipeline.push(RpStage {
                    op: ProgramOp::trace_var,
                    ctx: StageContext::TraceVar {
                        trace_mask_offset,
                        slot_idx: inst.slot_a,
                        num_slots: inst.imm_b,
                        data_offset: slot_a_off(inst),
                        has_indirect,
                        indirect_offset,
                        indirect_limit,
                    },
                });
            }
            _ => {
                debug_assert!(false, "Raster Pipeline: unsupported instruction {:?}", inst.op);
            }
        }

        let usage = stack_usage_checked(inst).unwrap_or(0);
        if usage != 0 {
            let cur = temp_stack_map[inst.stack_id as usize] as i64;
            let next = cur + (usage as i64) * (slot_bytes as i64);
            debug_assert!(next >= values_bytes as i64);
            debug_assert!(next <= immutable_base_offset as i64);
            temp_stack_map[inst.stack_id as usize] = next as u32;
        }

        let num_pipeline_stages = pipeline.len() as i32;
        if num_pipeline_stages - most_recent_rewind > 500 {
            if cfg.emit_non_tailcall_rewinds {
                pipeline.push(RpStage {
                    op: ProgramOp::stack_rewind,
                    ctx: StageContext::None,
                });
            }
            most_recent_rewind = num_pipeline_stages;
        }
    }

    LoweredProgram {
        immutable_bits,
        stages: pipeline,
    }
}

/// Computes relative branch offsets from absolute branch positions and label positions.
pub fn resolve_branch_offsets(
    branch_from_indices: &[i32],
    branch_to_labels: &[i32],
    label_offsets: &[i32],
) -> Vec<i32> {
    debug_assert_eq!(branch_from_indices.len(), branch_to_labels.len());
    let mut out = Vec::with_capacity(branch_from_indices.len());
    for (&from_idx, &label_id) in branch_from_indices.iter().zip(branch_to_labels.iter()) {
        let to_idx = label_offsets[label_id as usize];
        out.push(to_idx - from_idx);
    }
    out
}

/// Returns true if `op` is a native `SkRasterPipelineOp` (not an extended `ProgramOp`).
#[inline]
pub const fn is_native_pipeline_op(op: ProgramOp) -> bool {
    op.as_i32() >= 0 && op.as_i32() < NUM_RASTER_PIPELINE_HIGHP_OPS
}

// ============================================================================
// Program::dump() — byte-exact .skrp disassembler
// ============================================================================

/// Debug info for a single value or uniform slot, used by `dump_program`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DumpSlotDebugInfo {
    pub name: String,
    pub columns: u8,
    pub rows: u8,
    pub component_index: u8,
    pub group_index: i32,
    pub number_kind: NumberKind,
    pub pos_start_offset: i32,
    pub pos_valid: bool,
    pub fn_return_value: i32,
}

/// Optional debug trace metadata passed to `dump_program`.
#[derive(Clone, Debug, Default)]
pub struct DumpDebugTrace {
    pub slot_info: Vec<DumpSlotDebugInfo>,
    pub uniform_info: Vec<DumpSlotDebugInfo>,
    pub func_names: Vec<String>,
}

fn as_range(first: i32, count: i32) -> String {
    if count > 1 {
        format!("{}..{}", first, first + count - 1)
    } else {
        first.to_string()
    }
}

fn build_unique_slot_names(debug_trace: Option<&DumpDebugTrace>) -> Vec<String> {
    let Some(dt) = debug_trace else {
        return Vec::new();
    };
    let mut result = Vec::with_capacity(dt.slot_info.len());
    let mut unique_name_map: HashMap<&str, HashMap<i32, String>> = HashMap::new();

    for slot_info in &dt.slot_info {
        let pos = if slot_info.pos_valid {
            slot_info.pos_start_offset
        } else {
            0
        };
        let pos_map = unique_name_map.entry(slot_info.name.as_str()).or_default();
        let unique_name = if let Some(existing) = pos_map.get(&pos) {
            existing.clone()
        } else {
            let subscript = pos_map.len();
            let mut name = slot_info.name.clone();
            if subscript > 0 {
                for ch in subscript.to_string().chars() {
                    // U+2080..U+2089 (₀₁₂₃₄₅₆₇₈₉)
                    let digit = (ch as u32) - ('0' as u32);
                    if let Some(sub_ch) = char::from_u32(0x2080 + digit) {
                        name.push(sub_ch);
                    }
                }
            }
            pos_map.insert(pos, name.clone());
            name
        };
        result.push(unique_name);
    }

    result
}

fn slot_or_uniform_name(
    debug_info: &[DumpSlotDebugInfo],
    names: &[String],
    mut range: SlotRange,
) -> String {
    debug_assert!(range.index >= 0 && (range.index + range.count) <= debug_info.len() as i32);
    let mut text = String::new();
    let mut first = true;
    while range.count > 0 {
        let info = &debug_info[range.index as usize];
        if !first {
            text.push_str(", ");
        }
        first = false;
        if names.is_empty() {
            text.push_str(&info.name);
        } else {
            text.push_str(&names[range.index as usize]);
        }

        let entire_variable = (info.columns as i32) * (info.rows as i32);
        let slots_to_chomp = range.count.min(entire_variable - (info.component_index as i32));
        if slots_to_chomp != entire_variable {
            let _ = write!(
                text,
                "({})",
                as_range(info.component_index as i32, slots_to_chomp)
            );
        }
        range.index += slots_to_chomp;
        range.count -= slots_to_chomp;
    }
    text
}

struct Dumper<'a> {
    n: usize,
    slot_bytes: u32,
    values_bytes: u32,
    stack_end_bytes: u32,
    immutable_end_bytes: u32,
    num_uniform_slots: i32,
    immutable_bits: &'a [i32],
    debug_trace: Option<&'a DumpDebugTrace>,
    slot_name_list: Vec<String>,
    label_to_stage: HashMap<i32, usize>,
}

impl<'a> Dumper<'a> {
    fn branch_offset(&self, label_id: i32, index: usize) -> String {
        let target_index = *self
            .label_to_stage
            .get(&label_id)
            .expect("branch references missing label");
        let delta = (target_index as isize) - (index as isize);
        format!(
            "{:+} (label {} at #{})",
            delta,
            label_id,
            target_index + 1
        )
    }

    fn uniform_slot_ctx(&self, uniform_idx: u32, num_slots: i32) -> String {
        let end = (uniform_idx as i32) + num_slots;
        if end <= self.num_uniform_slots {
            if let Some(dt) = self.debug_trace {
                let name = slot_or_uniform_name(
                    &dt.uniform_info,
                    &[],
                    SlotRange::new(uniform_idx as i32, num_slots),
                );
                if !name.is_empty() {
                    return name;
                }
            }
            return format!("u{}", as_range(uniform_idx as i32, num_slots));
        }
        format!("ExternalPtr({})", as_range(0, num_slots))
    }

    fn multi_imm_from_slice(&self, start_slot: usize, count: i32) -> String {
        if count == 1 {
            return format!("[{}]", format_imm(self.immutable_bits[start_slot] as u32, true));
        }
        let mut text = String::from("[");
        for i in 0..count as usize {
            if i > 0 {
                text.push_str(", ");
            }
            text.push_str(&format_imm(
                self.immutable_bits[start_slot + i] as u32,
                true,
            ));
        }
        text.push(']');
        text
    }

    fn offset_ctx(&self, offset: SkRPOffset, num_slots: i32) -> String {
        // Check value slots: [0, values_bytes]
        let vec_end = offset + (num_slots as u32) * self.slot_bytes;
        if vec_end <= self.values_bytes {
            debug_assert_eq!(offset % self.slot_bytes, 0);
            let value_idx = (offset / self.slot_bytes) as i32;
            if let Some(dt) = self.debug_trace {
                let name = slot_or_uniform_name(
                    &dt.slot_info,
                    &self.slot_name_list,
                    SlotRange::new(value_idx, num_slots),
                );
                if !name.is_empty() {
                    return name;
                }
            }
            return format!("v{}", as_range(value_idx, num_slots));
        }

        // Check immutable slots: [stack_end_bytes, immutable_end_bytes]
        let imm_end = offset + (num_slots as u32) * 4;
        if offset >= self.stack_end_bytes && imm_end <= self.immutable_end_bytes {
            let idx = ((offset - self.stack_end_bytes) / 4) as i32;
            return format!(
                "i{} {}",
                as_range(idx, num_slots),
                self.multi_imm_from_slice(idx as usize, num_slots)
            );
        }

        // Check temp stack slots: [values_bytes, stack_end_bytes)
        if offset >= self.values_bytes && offset < self.stack_end_bytes {
            let stack_byte = offset - self.values_bytes;
            debug_assert_eq!(stack_byte % self.slot_bytes, 0);
            let stack_idx = (stack_byte / self.slot_bytes) as i32;
            return format!("${}", as_range(stack_idx, num_slots));
        }

        format!("ExternalPtr({})", as_range(0, num_slots))
    }

    fn adjacent_offset_ctx(&self, offset: SkRPOffset, num_slots: i32) -> (String, String) {
        let a = self.offset_ctx(offset, num_slots);
        let b = self.offset_ctx(offset + (num_slots as u32) * self.slot_bytes, num_slots);
        (a, b)
    }

    fn adjacent3_offset_ctx(
        &self,
        offset: SkRPOffset,
        num_slots: i32,
    ) -> (String, String, String) {
        let step = (num_slots as u32) * self.slot_bytes;
        let a = self.offset_ctx(offset, num_slots);
        let b = self.offset_ctx(offset + step, num_slots);
        let c = self.offset_ctx(offset + 2 * step, num_slots);
        (a, b, c)
    }

    fn swizzle_offset_span(&self, offsets: &[u16]) -> String {
        let mut s = String::with_capacity(offsets.len());
        let sb = self.slot_bytes as u16;
        for &off in offsets {
            if off == 0 {
                s.push('x');
            } else if off == sb {
                s.push('y');
            } else if off == 2 * sb {
                s.push('z');
            } else if off == 3 * sb {
                s.push('w');
            } else {
                s.push('?');
            }
        }
        s
    }

    fn swizzle_width(&self, offsets: &[u16]) -> i32 {
        let max_off = offsets.iter().copied().max().unwrap_or(0) as usize;
        let highest_component = max_off / (self.n * 4);
        offsets.len().max(highest_component + 1) as i32
    }

    fn swizzle_ptr(&self, offset: SkRPOffset, offsets: &[u16]) -> String {
        format!(
            "({}).{}",
            self.offset_ctx(offset, self.swizzle_width(offsets)),
            self.swizzle_offset_span(offsets)
        )
    }
}

/// Exact port of `SkSL::RP::Program::dump(SkWStream*, bool writeInstructionCount)`.
pub fn dump_program(
    instrs: &[Instruction],
    temp_stack_max_depths: &[i32],
    cfg: MakeStagesConfig,
    debug_trace: Option<&DumpDebugTrace>,
    write_instruction_count: bool,
) -> String {
    let lowered = make_stages(instrs, temp_stack_max_depths, cfg);
    let stages = &lowered.stages;

    let mut label_to_stage = HashMap::new();
    for (index, stage) in stages.iter().enumerate() {
        if stage.op == ProgramOp::label {
            if let StageContext::BitPunInt(label_id) = stage.ctx {
                label_to_stage.insert(label_id, index);
            }
        }
    }

    let slot_bytes = (cfg.stride_n * 4) as u32;
    let values_bytes = (cfg.num_value_slots as u32) * slot_bytes;
    let total_temp_slots: i32 = temp_stack_max_depths.iter().copied().sum();
    let stack_end_bytes = values_bytes + (total_temp_slots as u32) * slot_bytes;
    let immutable_end_bytes = stack_end_bytes + (cfg.num_immutable_slots as u32) * 4;

    let dumper = Dumper {
        n: cfg.stride_n,
        slot_bytes,
        values_bytes,
        stack_end_bytes,
        immutable_end_bytes,
        num_uniform_slots: cfg.num_uniform_slots,
        immutable_bits: &lowered.immutable_bits,
        debug_trace,
        slot_name_list: build_unique_slot_names(debug_trace),
        label_to_stage,
    };

    let mut out = String::new();

    if write_instruction_count {
        let mut invocation_count = 0i32;
        let mut instruction_count = 0i32;
        for stage in stages {
            match stage.op {
                ProgramOp::label => {}
                ProgramOp::invoke_shader
                | ProgramOp::invoke_color_filter
                | ProgramOp::invoke_blender
                | ProgramOp::invoke_to_linear_srgb
                | ProgramOp::invoke_from_linear_srgb => invocation_count += 1,
                _ => instruction_count += 1,
            }
        }
        let _ = write!(out, "{} instructions", instruction_count);
        if invocation_count > 0 {
            let _ = write!(out, ", {} invocations", invocation_count);
        }
        out.push_str("\n\n");
    }

    let mut header = "[immutable slots]\n";
    let mut footer = "";
    for inst in instrs {
        if inst.op == BuilderOp::store_immutable_value {
            out.push_str(header);
            let _ = writeln!(
                out,
                "i{} = {}",
                inst.slot_a,
                format_imm(inst.imm_a as u32, true)
            );
            header = "";
            footer = "\n";
        }
    }
    out.push_str(footer);

    for (index, stage) in stages.iter().enumerate() {
        let mut op_arg1 = String::new();
        let mut op_arg2 = String::new();
        let mut op_arg3 = String::new();
        let mut op_swizzle = String::new();

        match stage.op {
            ProgramOp::label
            | ProgramOp::invoke_shader
            | ProgramOp::invoke_color_filter
            | ProgramOp::invoke_blender => {
                if let StageContext::BitPunInt(v) = stage.ctx {
                    op_arg1 = format_imm(v as u32, false);
                }
            }
            ProgramOp::case_op => {
                if let StageContext::CaseOp {
                    expected_value,
                    offset,
                } = stage.ctx
                {
                    op_arg1 = dumper.offset_ctx(offset, 1);
                    op_arg2 = dumper.offset_ctx(offset + slot_bytes, 1);
                    op_arg3 = format_imm(expected_value as u32, false);
                }
            }
            ProgramOp::swizzle_1
            | ProgramOp::swizzle_2
            | ProgramOp::swizzle_3
            | ProgramOp::swizzle_4 => {
                if let StageContext::Swizzle { dst, offsets } = stage.ctx {
                    let dest_slots = (stage.op.as_i32() - ProgramOp::swizzle_1.as_i32() + 1) as usize;
                    let u16_offs: Vec<u16> = offsets[..dest_slots].iter().map(|&x| x as u16).collect();
                    op_arg1 = dumper.offset_ctx(dst, dest_slots as i32);
                    op_arg2 = dumper.swizzle_ptr(dst, &u16_offs);
                }
            }
            ProgramOp::swizzle_copy_slot_masked
            | ProgramOp::swizzle_copy_2_slots_masked
            | ProgramOp::swizzle_copy_3_slots_masked
            | ProgramOp::swizzle_copy_4_slots_masked => {
                if let StageContext::SwizzleCopy {
                    dst_offset,
                    src_offset,
                    offsets,
                } = stage.ctx
                {
                    let dest_slots = (stage.op.as_i32()
                        - ProgramOp::swizzle_copy_slot_masked.as_i32()
                        + 1) as usize;
                    op_arg1 = dumper.swizzle_ptr(dst_offset, &offsets[..dest_slots]);
                    op_arg2 = dumper.offset_ctx(src_offset, dest_slots as i32);
                }
            }
            ProgramOp::refract_4_floats => {
                if let StageContext::PtrOffset(off) = stage.ctx {
                    (op_arg1, op_arg2) = dumper.adjacent_offset_ctx(off, 4);
                    op_arg3 = dumper.offset_ctx(off + 8 * slot_bytes, 1);
                }
            }
            ProgramOp::dot_2_floats => {
                if let StageContext::PtrOffset(off) = stage.ctx {
                    op_arg1 = dumper.offset_ctx(off, 1);
                    (op_arg2, op_arg3) = dumper.adjacent_offset_ctx(off, 2);
                }
            }
            ProgramOp::dot_3_floats => {
                if let StageContext::PtrOffset(off) = stage.ctx {
                    op_arg1 = dumper.offset_ctx(off, 1);
                    (op_arg2, op_arg3) = dumper.adjacent_offset_ctx(off, 3);
                }
            }
            ProgramOp::dot_4_floats => {
                if let StageContext::PtrOffset(off) = stage.ctx {
                    op_arg1 = dumper.offset_ctx(off, 1);
                    (op_arg2, op_arg3) = dumper.adjacent_offset_ctx(off, 4);
                }
            }
            ProgramOp::shuffle => {
                if let StageContext::Shuffle {
                    ptr_offset,
                    count,
                    offsets,
                } = stage.ctx
                {
                    let dst = dumper.offset_ctx(ptr_offset, count);
                    let mut src = format!("({})[", dst);
                    for i in 0..count as usize {
                        let off = offsets[i] as u32;
                        if off % slot_bytes != 0 {
                            src.push('?');
                        } else {
                            let _ = write!(src, "{}", off / slot_bytes);
                        }
                        src.push(' ');
                    }
                    if src.ends_with(' ') {
                        src.pop();
                        src.push(']');
                    }
                    op_arg1 = dst;
                    op_arg2 = src;
                }
            }
            ProgramOp::matrix_multiply_2
            | ProgramOp::matrix_multiply_3
            | ProgramOp::matrix_multiply_4 => {
                if let StageContext::MatrixMultiply {
                    dst,
                    left_cols,
                    left_rows,
                    right_cols,
                    right_rows,
                } = stage.ctx
                {
                    let left_mat = (left_cols as i32) * (left_rows as i32);
                    let right_mat = (right_cols as i32) * (right_rows as i32);
                    let res_mat = (right_cols as i32) * (left_rows as i32);
                    let left_off = dst + (res_mat as u32) * slot_bytes;
                    let right_off = left_off + (left_mat as u32) * slot_bytes;
                    op_arg1 = format!(
                        "mat{}x{}({})",
                        right_cols,
                        left_rows,
                        dumper.offset_ctx(dst, res_mat)
                    );
                    op_arg2 = format!(
                        "mat{}x{}({})",
                        left_cols,
                        left_rows,
                        dumper.offset_ctx(left_off, left_mat)
                    );
                    op_arg3 = format!(
                        "mat{}x{}({})",
                        right_cols,
                        right_rows,
                        dumper.offset_ctx(right_off, right_mat)
                    );
                }
            }
            ProgramOp::load_condition_mask
            | ProgramOp::store_condition_mask
            | ProgramOp::load_loop_mask
            | ProgramOp::store_loop_mask
            | ProgramOp::merge_loop_mask
            | ProgramOp::reenable_loop_mask
            | ProgramOp::load_return_mask
            | ProgramOp::store_return_mask
            | ProgramOp::continue_op
            | ProgramOp::cast_to_float_from_int
            | ProgramOp::cast_to_float_from_uint
            | ProgramOp::cast_to_int_from_float
            | ProgramOp::cast_to_uint_from_float
            | ProgramOp::abs_int
            | ProgramOp::acos_float
            | ProgramOp::asin_float
            | ProgramOp::atan_float
            | ProgramOp::ceil_float
            | ProgramOp::cos_float
            | ProgramOp::exp_float
            | ProgramOp::exp2_float
            | ProgramOp::log_float
            | ProgramOp::log2_float
            | ProgramOp::floor_float
            | ProgramOp::invsqrt_float
            | ProgramOp::sin_float
            | ProgramOp::sqrt_float
            | ProgramOp::tan_float => {
                if let StageContext::PtrOffset(off) = stage.ctx {
                    op_arg1 = dumper.offset_ctx(off, 1);
                }
            }
            ProgramOp::store_src_rg
            | ProgramOp::cast_to_float_from_2_ints
            | ProgramOp::cast_to_float_from_2_uints
            | ProgramOp::cast_to_int_from_2_floats
            | ProgramOp::cast_to_uint_from_2_floats
            | ProgramOp::abs_2_ints
            | ProgramOp::ceil_2_floats
            | ProgramOp::floor_2_floats
            | ProgramOp::invsqrt_2_floats => {
                if let StageContext::PtrOffset(off) = stage.ctx {
                    op_arg1 = dumper.offset_ctx(off, 2);
                }
            }
            ProgramOp::cast_to_float_from_3_ints
            | ProgramOp::cast_to_float_from_3_uints
            | ProgramOp::cast_to_int_from_3_floats
            | ProgramOp::cast_to_uint_from_3_floats
            | ProgramOp::abs_3_ints
            | ProgramOp::ceil_3_floats
            | ProgramOp::floor_3_floats
            | ProgramOp::invsqrt_3_floats => {
                if let StageContext::PtrOffset(off) = stage.ctx {
                    op_arg1 = dumper.offset_ctx(off, 3);
                }
            }
            ProgramOp::load_src
            | ProgramOp::load_dst
            | ProgramOp::exchange_src
            | ProgramOp::store_src
            | ProgramOp::store_dst
            | ProgramOp::store_device_xy01
            | ProgramOp::invoke_to_linear_srgb
            | ProgramOp::invoke_from_linear_srgb
            | ProgramOp::cast_to_float_from_4_ints
            | ProgramOp::cast_to_float_from_4_uints
            | ProgramOp::cast_to_int_from_4_floats
            | ProgramOp::cast_to_uint_from_4_floats
            | ProgramOp::abs_4_ints
            | ProgramOp::ceil_4_floats
            | ProgramOp::floor_4_floats
            | ProgramOp::invsqrt_4_floats
            | ProgramOp::inverse_mat2 => {
                if let StageContext::PtrOffset(off) = stage.ctx {
                    op_arg1 = dumper.offset_ctx(off, 4);
                }
            }
            ProgramOp::inverse_mat3 => {
                if let StageContext::PtrOffset(off) = stage.ctx {
                    op_arg1 = dumper.offset_ctx(off, 9);
                }
            }
            ProgramOp::inverse_mat4 => {
                if let StageContext::PtrOffset(off) = stage.ctx {
                    op_arg1 = dumper.offset_ctx(off, 16);
                }
            }
            ProgramOp::copy_constant
            | ProgramOp::add_imm_float
            | ProgramOp::mul_imm_float
            | ProgramOp::cmple_imm_float
            | ProgramOp::cmplt_imm_float
            | ProgramOp::cmpeq_imm_float
            | ProgramOp::cmpne_imm_float
            | ProgramOp::min_imm_float
            | ProgramOp::max_imm_float => {
                if let StageContext::Constant { dst, value } = stage.ctx {
                    op_arg1 = dumper.offset_ctx(dst, 1);
                    op_arg2 = format_imm(value as u32, true);
                }
            }
            ProgramOp::add_imm_int
            | ProgramOp::mul_imm_int
            | ProgramOp::bitwise_and_imm_int
            | ProgramOp::bitwise_xor_imm_int
            | ProgramOp::cmple_imm_int
            | ProgramOp::cmple_imm_uint
            | ProgramOp::cmplt_imm_int
            | ProgramOp::cmplt_imm_uint
            | ProgramOp::cmpeq_imm_int
            | ProgramOp::cmpne_imm_int => {
                if let StageContext::Constant { dst, value } = stage.ctx {
                    op_arg1 = dumper.offset_ctx(dst, 1);
                    op_arg2 = format_imm(value as u32, false);
                }
            }
            ProgramOp::splat_2_constants | ProgramOp::bitwise_and_imm_2_ints => {
                if let StageContext::Constant { dst, value } = stage.ctx {
                    op_arg1 = dumper.offset_ctx(dst, 2);
                    op_arg2 = format_imm(value as u32, true);
                }
            }
            ProgramOp::splat_3_constants | ProgramOp::bitwise_and_imm_3_ints => {
                if let StageContext::Constant { dst, value } = stage.ctx {
                    op_arg1 = dumper.offset_ctx(dst, 3);
                    op_arg2 = format_imm(value as u32, true);
                }
            }
            ProgramOp::splat_4_constants | ProgramOp::bitwise_and_imm_4_ints => {
                if let StageContext::Constant { dst, value } = stage.ctx {
                    op_arg1 = dumper.offset_ctx(dst, 4);
                    op_arg2 = format_imm(value as u32, true);
                }
            }
            ProgramOp::copy_uniform => {
                if let StageContext::Uniform {
                    dst_offset,
                    uniform_slot,
                } = stage.ctx
                {
                    op_arg1 = dumper.offset_ctx(dst_offset, 1);
                    op_arg2 = dumper.uniform_slot_ctx(uniform_slot, 1);
                }
            }
            ProgramOp::copy_2_uniforms => {
                if let StageContext::Uniform {
                    dst_offset,
                    uniform_slot,
                } = stage.ctx
                {
                    op_arg1 = dumper.offset_ctx(dst_offset, 2);
                    op_arg2 = dumper.uniform_slot_ctx(uniform_slot, 2);
                }
            }
            ProgramOp::copy_3_uniforms => {
                if let StageContext::Uniform {
                    dst_offset,
                    uniform_slot,
                } = stage.ctx
                {
                    op_arg1 = dumper.offset_ctx(dst_offset, 3);
                    op_arg2 = dumper.uniform_slot_ctx(uniform_slot, 3);
                }
            }
            ProgramOp::copy_4_uniforms => {
                if let StageContext::Uniform {
                    dst_offset,
                    uniform_slot,
                } = stage.ctx
                {
                    op_arg1 = dumper.offset_ctx(dst_offset, 4);
                    op_arg2 = dumper.uniform_slot_ctx(uniform_slot, 4);
                }
            }
            ProgramOp::copy_slot_masked
            | ProgramOp::copy_slot_unmasked
            | ProgramOp::copy_immutable_unmasked => {
                if let StageContext::BinaryOp { dst, src } = stage.ctx {
                    op_arg1 = dumper.offset_ctx(dst, 1);
                    op_arg2 = dumper.offset_ctx(src, 1);
                }
            }
            ProgramOp::copy_2_slots_masked
            | ProgramOp::copy_2_slots_unmasked
            | ProgramOp::copy_2_immutables_unmasked => {
                if let StageContext::BinaryOp { dst, src } = stage.ctx {
                    op_arg1 = dumper.offset_ctx(dst, 2);
                    op_arg2 = dumper.offset_ctx(src, 2);
                }
            }
            ProgramOp::copy_3_slots_masked
            | ProgramOp::copy_3_slots_unmasked
            | ProgramOp::copy_3_immutables_unmasked => {
                if let StageContext::BinaryOp { dst, src } = stage.ctx {
                    op_arg1 = dumper.offset_ctx(dst, 3);
                    op_arg2 = dumper.offset_ctx(src, 3);
                }
            }
            ProgramOp::copy_4_slots_masked
            | ProgramOp::copy_4_slots_unmasked
            | ProgramOp::copy_4_immutables_unmasked => {
                if let StageContext::BinaryOp { dst, src } = stage.ctx {
                    op_arg1 = dumper.offset_ctx(dst, 4);
                    op_arg2 = dumper.offset_ctx(src, 4);
                }
            }
            ProgramOp::copy_from_indirect_uniform_unmasked
            | ProgramOp::copy_from_indirect_unmasked
            | ProgramOp::copy_to_indirect_masked => {
                if let StageContext::CopyIndirect {
                    dst_offset,
                    src_is_uniform,
                    src_offset_or_uniform,
                    indirect_offset,
                    slots,
                    ..
                } = stage.ctx
                {
                    op_arg1 = dumper.offset_ctx(dst_offset, slots as i32);
                    op_arg2 = if src_is_uniform {
                        dumper.uniform_slot_ctx(src_offset_or_uniform, slots as i32)
                    } else {
                        dumper.offset_ctx(src_offset_or_uniform, slots as i32)
                    };
                    op_arg3 = dumper.offset_ctx(indirect_offset, 1);
                }
            }
            ProgramOp::swizzle_copy_to_indirect_masked => {
                if let StageContext::SwizzleCopyIndirect {
                    dst_offset,
                    src_offset,
                    indirect_offset,
                    slots,
                    offsets,
                    ..
                } = stage.ctx
                {
                    let slice = &offsets[..slots as usize];
                    op_arg1 = dumper.offset_ctx(dst_offset, dumper.swizzle_width(slice));
                    op_arg2 = dumper.offset_ctx(src_offset, slots as i32);
                    op_arg3 = dumper.offset_ctx(indirect_offset, 1);
                    op_swizzle = dumper.swizzle_offset_span(slice);
                }
            }
            ProgramOp::merge_condition_mask
            | ProgramOp::merge_inv_condition_mask
            | ProgramOp::add_float
            | ProgramOp::add_int
            | ProgramOp::sub_float
            | ProgramOp::sub_int
            | ProgramOp::mul_float
            | ProgramOp::mul_int
            | ProgramOp::div_float
            | ProgramOp::div_int
            | ProgramOp::div_uint
            | ProgramOp::bitwise_and_int
            | ProgramOp::bitwise_or_int
            | ProgramOp::bitwise_xor_int
            | ProgramOp::mod_float
            | ProgramOp::min_float
            | ProgramOp::min_int
            | ProgramOp::min_uint
            | ProgramOp::max_float
            | ProgramOp::max_int
            | ProgramOp::max_uint
            | ProgramOp::cmplt_float
            | ProgramOp::cmplt_int
            | ProgramOp::cmplt_uint
            | ProgramOp::cmple_float
            | ProgramOp::cmple_int
            | ProgramOp::cmple_uint
            | ProgramOp::cmpeq_float
            | ProgramOp::cmpeq_int
            | ProgramOp::cmpne_float
            | ProgramOp::cmpne_int => {
                if let StageContext::PtrOffset(off) = stage.ctx {
                    (op_arg1, op_arg2) = dumper.adjacent_offset_ctx(off, 1);
                }
            }
            ProgramOp::mix_float | ProgramOp::mix_int => {
                if let StageContext::PtrOffset(off) = stage.ctx {
                    (op_arg1, op_arg2, op_arg3) = dumper.adjacent3_offset_ctx(off, 1);
                }
            }
            ProgramOp::add_2_floats
            | ProgramOp::add_2_ints
            | ProgramOp::sub_2_floats
            | ProgramOp::sub_2_ints
            | ProgramOp::mul_2_floats
            | ProgramOp::mul_2_ints
            | ProgramOp::div_2_floats
            | ProgramOp::div_2_ints
            | ProgramOp::div_2_uints
            | ProgramOp::bitwise_and_2_ints
            | ProgramOp::bitwise_or_2_ints
            | ProgramOp::bitwise_xor_2_ints
            | ProgramOp::mod_2_floats
            | ProgramOp::min_2_floats
            | ProgramOp::min_2_ints
            | ProgramOp::min_2_uints
            | ProgramOp::max_2_floats
            | ProgramOp::max_2_ints
            | ProgramOp::max_2_uints
            | ProgramOp::cmplt_2_floats
            | ProgramOp::cmplt_2_ints
            | ProgramOp::cmplt_2_uints
            | ProgramOp::cmple_2_floats
            | ProgramOp::cmple_2_ints
            | ProgramOp::cmple_2_uints
            | ProgramOp::cmpeq_2_floats
            | ProgramOp::cmpeq_2_ints
            | ProgramOp::cmpne_2_floats
            | ProgramOp::cmpne_2_ints => {
                if let StageContext::PtrOffset(off) = stage.ctx {
                    (op_arg1, op_arg2) = dumper.adjacent_offset_ctx(off, 2);
                }
            }
            ProgramOp::mix_2_floats | ProgramOp::mix_2_ints => {
                if let StageContext::PtrOffset(off) = stage.ctx {
                    (op_arg1, op_arg2, op_arg3) = dumper.adjacent3_offset_ctx(off, 2);
                }
            }
            ProgramOp::add_3_floats
            | ProgramOp::add_3_ints
            | ProgramOp::sub_3_floats
            | ProgramOp::sub_3_ints
            | ProgramOp::mul_3_floats
            | ProgramOp::mul_3_ints
            | ProgramOp::div_3_floats
            | ProgramOp::div_3_ints
            | ProgramOp::div_3_uints
            | ProgramOp::bitwise_and_3_ints
            | ProgramOp::bitwise_or_3_ints
            | ProgramOp::bitwise_xor_3_ints
            | ProgramOp::mod_3_floats
            | ProgramOp::min_3_floats
            | ProgramOp::min_3_ints
            | ProgramOp::min_3_uints
            | ProgramOp::max_3_floats
            | ProgramOp::max_3_ints
            | ProgramOp::max_3_uints
            | ProgramOp::cmplt_3_floats
            | ProgramOp::cmplt_3_ints
            | ProgramOp::cmplt_3_uints
            | ProgramOp::cmple_3_floats
            | ProgramOp::cmple_3_ints
            | ProgramOp::cmple_3_uints
            | ProgramOp::cmpeq_3_floats
            | ProgramOp::cmpeq_3_ints
            | ProgramOp::cmpne_3_floats
            | ProgramOp::cmpne_3_ints => {
                if let StageContext::PtrOffset(off) = stage.ctx {
                    (op_arg1, op_arg2) = dumper.adjacent_offset_ctx(off, 3);
                }
            }
            ProgramOp::mix_3_floats | ProgramOp::mix_3_ints => {
                if let StageContext::PtrOffset(off) = stage.ctx {
                    (op_arg1, op_arg2, op_arg3) = dumper.adjacent3_offset_ctx(off, 3);
                }
            }
            ProgramOp::add_4_floats
            | ProgramOp::add_4_ints
            | ProgramOp::sub_4_floats
            | ProgramOp::sub_4_ints
            | ProgramOp::mul_4_floats
            | ProgramOp::mul_4_ints
            | ProgramOp::div_4_floats
            | ProgramOp::div_4_ints
            | ProgramOp::div_4_uints
            | ProgramOp::bitwise_and_4_ints
            | ProgramOp::bitwise_or_4_ints
            | ProgramOp::bitwise_xor_4_ints
            | ProgramOp::mod_4_floats
            | ProgramOp::min_4_floats
            | ProgramOp::min_4_ints
            | ProgramOp::min_4_uints
            | ProgramOp::max_4_floats
            | ProgramOp::max_4_ints
            | ProgramOp::max_4_uints
            | ProgramOp::cmplt_4_floats
            | ProgramOp::cmplt_4_ints
            | ProgramOp::cmplt_4_uints
            | ProgramOp::cmple_4_floats
            | ProgramOp::cmple_4_ints
            | ProgramOp::cmple_4_uints
            | ProgramOp::cmpeq_4_floats
            | ProgramOp::cmpeq_4_ints
            | ProgramOp::cmpne_4_floats
            | ProgramOp::cmpne_4_ints => {
                if let StageContext::PtrOffset(off) = stage.ctx {
                    (op_arg1, op_arg2) = dumper.adjacent_offset_ctx(off, 4);
                }
            }
            ProgramOp::mix_4_floats | ProgramOp::mix_4_ints => {
                if let StageContext::PtrOffset(off) = stage.ctx {
                    (op_arg1, op_arg2, op_arg3) = dumper.adjacent3_offset_ctx(off, 4);
                }
            }
            ProgramOp::add_n_floats
            | ProgramOp::add_n_ints
            | ProgramOp::sub_n_floats
            | ProgramOp::sub_n_ints
            | ProgramOp::mul_n_floats
            | ProgramOp::mul_n_ints
            | ProgramOp::div_n_floats
            | ProgramOp::div_n_ints
            | ProgramOp::div_n_uints
            | ProgramOp::bitwise_and_n_ints
            | ProgramOp::bitwise_or_n_ints
            | ProgramOp::bitwise_xor_n_ints
            | ProgramOp::mod_n_floats
            | ProgramOp::min_n_floats
            | ProgramOp::min_n_ints
            | ProgramOp::min_n_uints
            | ProgramOp::max_n_floats
            | ProgramOp::max_n_ints
            | ProgramOp::max_n_uints
            | ProgramOp::cmplt_n_floats
            | ProgramOp::cmplt_n_ints
            | ProgramOp::cmplt_n_uints
            | ProgramOp::cmple_n_floats
            | ProgramOp::cmple_n_ints
            | ProgramOp::cmple_n_uints
            | ProgramOp::cmpeq_n_floats
            | ProgramOp::cmpeq_n_ints
            | ProgramOp::cmpne_n_floats
            | ProgramOp::cmpne_n_ints
            | ProgramOp::atan2_n_floats
            | ProgramOp::pow_n_floats => {
                if let StageContext::BinaryOp { dst, src } = stage.ctx {
                    let num_slots = ((src - dst) / slot_bytes) as i32;
                    (op_arg1, op_arg2) = dumper.adjacent_offset_ctx(dst, num_slots);
                }
            }
            ProgramOp::mix_n_floats | ProgramOp::mix_n_ints | ProgramOp::smoothstep_n_floats => {
                if let StageContext::TernaryOp { dst, delta } = stage.ctx {
                    let num_slots = (delta / slot_bytes) as i32;
                    (op_arg1, op_arg2, op_arg3) = dumper.adjacent3_offset_ctx(dst, num_slots);
                }
            }
            ProgramOp::jump
            | ProgramOp::branch_if_all_lanes_active
            | ProgramOp::branch_if_any_lanes_active
            | ProgramOp::branch_if_no_lanes_active => match stage.ctx {
                StageContext::Branch(label_id)
                | StageContext::BranchIfAllLanesActive(label_id) => {
                    op_arg1 = dumper.branch_offset(label_id, index);
                }
                _ => {}
            },
            ProgramOp::branch_if_no_active_lanes_eq => {
                if let StageContext::BranchIfEqual {
                    label_id,
                    value,
                    ptr_offset,
                } = stage.ctx
                {
                    op_arg1 = dumper.branch_offset(label_id, index);
                    op_arg2 = dumper.offset_ctx(ptr_offset, 1);
                    op_arg3 = format_imm(value as u32, true);
                }
            }
            ProgramOp::trace_var => {
                if let StageContext::TraceVar {
                    trace_mask_offset,
                    num_slots,
                    data_offset,
                    has_indirect,
                    indirect_offset,
                    ..
                } = stage.ctx
                {
                    op_arg1 = dumper.offset_ctx(trace_mask_offset, 1);
                    op_arg2 = dumper.offset_ctx(data_offset, num_slots);
                    if has_indirect {
                        op_arg3 = format!(" + {}", dumper.offset_ctx(indirect_offset, 1));
                    }
                }
            }
            ProgramOp::trace_line => {
                if let StageContext::TraceLine {
                    trace_mask_offset,
                    line_number,
                } = stage.ctx
                {
                    op_arg1 = dumper.offset_ctx(trace_mask_offset, 1);
                    op_arg2 = line_number.to_string();
                }
            }
            ProgramOp::trace_enter | ProgramOp::trace_exit => {
                if let StageContext::TraceFunc {
                    trace_mask_offset,
                    func_idx,
                } = stage.ctx
                {
                    op_arg1 = dumper.offset_ctx(trace_mask_offset, 1);
                    op_arg2 = dumper
                        .debug_trace
                        .and_then(|dt| {
                            if func_idx >= 0 {
                                dt.func_names.get(func_idx as usize)
                            } else {
                                None
                            }
                        })
                        .cloned()
                        .unwrap_or_else(|| String::from("???"));
                }
            }
            ProgramOp::trace_scope => {
                if let StageContext::TraceScope {
                    trace_mask_offset,
                    delta,
                } = stage.ctx
                {
                    op_arg1 = dumper.offset_ctx(trace_mask_offset, 1);
                    op_arg2 = format!("{:+}", delta);
                }
            }
            _ => {}
        }

        let op_name_full = stage.op.program_op_name();
        let op_text = match stage.op {
            ProgramOp::trace_var => {
                format!("TraceVar({}{}) when {} is true", op_arg2, op_arg3, op_arg1)
            }
            ProgramOp::trace_line => format!("TraceLine({}) when {} is true", op_arg2, op_arg1),
            ProgramOp::trace_enter => format!("TraceEnter({}) when {} is true", op_arg2, op_arg1),
            ProgramOp::trace_exit => format!("TraceExit({}) when {} is true", op_arg2, op_arg1),
            ProgramOp::trace_scope => format!("TraceScope({}) when {} is true", op_arg2, op_arg1),
            ProgramOp::init_lane_masks => String::from("CondMask = LoopMask = RetMask = true"),
            ProgramOp::load_condition_mask => format!("CondMask = {}", op_arg1),
            ProgramOp::store_condition_mask => format!("{} = CondMask", op_arg1),
            ProgramOp::merge_condition_mask => format!("CondMask = {} & {}", op_arg1, op_arg2),
            ProgramOp::merge_inv_condition_mask => {
                format!("CondMask = {} & ~{}", op_arg1, op_arg2)
            }
            ProgramOp::load_loop_mask => format!("LoopMask = {}", op_arg1),
            ProgramOp::store_loop_mask => format!("{} = LoopMask", op_arg1),
            ProgramOp::mask_off_loop_mask => {
                String::from("LoopMask &= ~(CondMask & LoopMask & RetMask)")
            }
            ProgramOp::reenable_loop_mask => format!("LoopMask |= {}", op_arg1),
            ProgramOp::merge_loop_mask => format!("LoopMask &= {}", op_arg1),
            ProgramOp::load_return_mask => format!("RetMask = {}", op_arg1),
            ProgramOp::store_return_mask => format!("{} = RetMask", op_arg1),
            ProgramOp::mask_off_return_mask => {
                String::from("RetMask &= ~(CondMask & LoopMask & RetMask)")
            }
            ProgramOp::store_src_rg => format!("{} = src.rg", op_arg1),
            ProgramOp::exchange_src => format!("swap(src.rgba, {})", op_arg1),
            ProgramOp::store_src => format!("{} = src.rgba", op_arg1),
            ProgramOp::store_dst => format!("{} = dst.rgba", op_arg1),
            ProgramOp::store_device_xy01 => format!("{} = DeviceCoords.xy01", op_arg1),
            ProgramOp::load_src => format!("src.rgba = {}", op_arg1),
            ProgramOp::load_dst => format!("dst.rgba = {}", op_arg1),

            ProgramOp::bitwise_and_int
            | ProgramOp::bitwise_and_2_ints
            | ProgramOp::bitwise_and_3_ints
            | ProgramOp::bitwise_and_4_ints
            | ProgramOp::bitwise_and_n_ints
            | ProgramOp::bitwise_and_imm_int
            | ProgramOp::bitwise_and_imm_2_ints
            | ProgramOp::bitwise_and_imm_3_ints
            | ProgramOp::bitwise_and_imm_4_ints => format!("{} &= {}", op_arg1, op_arg2),

            ProgramOp::bitwise_or_int
            | ProgramOp::bitwise_or_2_ints
            | ProgramOp::bitwise_or_3_ints
            | ProgramOp::bitwise_or_4_ints
            | ProgramOp::bitwise_or_n_ints => format!("{} |= {}", op_arg1, op_arg2),

            ProgramOp::bitwise_xor_int
            | ProgramOp::bitwise_xor_2_ints
            | ProgramOp::bitwise_xor_3_ints
            | ProgramOp::bitwise_xor_4_ints
            | ProgramOp::bitwise_xor_n_ints
            | ProgramOp::bitwise_xor_imm_int => format!("{} ^= {}", op_arg1, op_arg2),

            ProgramOp::cast_to_float_from_int
            | ProgramOp::cast_to_float_from_2_ints
            | ProgramOp::cast_to_float_from_3_ints
            | ProgramOp::cast_to_float_from_4_ints => {
                format!("{} = IntToFloat({})", op_arg1, op_arg1)
            }
            ProgramOp::cast_to_float_from_uint
            | ProgramOp::cast_to_float_from_2_uints
            | ProgramOp::cast_to_float_from_3_uints
            | ProgramOp::cast_to_float_from_4_uints => {
                format!("{} = UintToFloat({})", op_arg1, op_arg1)
            }
            ProgramOp::cast_to_int_from_float
            | ProgramOp::cast_to_int_from_2_floats
            | ProgramOp::cast_to_int_from_3_floats
            | ProgramOp::cast_to_int_from_4_floats => {
                format!("{} = FloatToInt({})", op_arg1, op_arg1)
            }
            ProgramOp::cast_to_uint_from_float
            | ProgramOp::cast_to_uint_from_2_floats
            | ProgramOp::cast_to_uint_from_3_floats
            | ProgramOp::cast_to_uint_from_4_floats => {
                format!("{} = FloatToUint({})", op_arg1, op_arg1)
            }

            ProgramOp::copy_slot_masked
            | ProgramOp::copy_2_slots_masked
            | ProgramOp::copy_3_slots_masked
            | ProgramOp::copy_4_slots_masked
            | ProgramOp::swizzle_copy_slot_masked
            | ProgramOp::swizzle_copy_2_slots_masked
            | ProgramOp::swizzle_copy_3_slots_masked
            | ProgramOp::swizzle_copy_4_slots_masked => format!("{} = Mask({})", op_arg1, op_arg2),

            ProgramOp::copy_uniform
            | ProgramOp::copy_2_uniforms
            | ProgramOp::copy_3_uniforms
            | ProgramOp::copy_4_uniforms
            | ProgramOp::copy_slot_unmasked
            | ProgramOp::copy_2_slots_unmasked
            | ProgramOp::copy_3_slots_unmasked
            | ProgramOp::copy_4_slots_unmasked
            | ProgramOp::copy_immutable_unmasked
            | ProgramOp::copy_2_immutables_unmasked
            | ProgramOp::copy_3_immutables_unmasked
            | ProgramOp::copy_4_immutables_unmasked
            | ProgramOp::copy_constant
            | ProgramOp::splat_2_constants
            | ProgramOp::splat_3_constants
            | ProgramOp::splat_4_constants
            | ProgramOp::swizzle_1
            | ProgramOp::swizzle_2
            | ProgramOp::swizzle_3
            | ProgramOp::swizzle_4
            | ProgramOp::shuffle => format!("{} = {}", op_arg1, op_arg2),

            ProgramOp::copy_from_indirect_unmasked
            | ProgramOp::copy_from_indirect_uniform_unmasked => {
                format!("{} = Indirect({} + {})", op_arg1, op_arg2, op_arg3)
            }
            ProgramOp::copy_to_indirect_masked => {
                format!("Indirect({} + {}) = Mask({})", op_arg1, op_arg3, op_arg2)
            }
            ProgramOp::swizzle_copy_to_indirect_masked => {
                format!(
                    "Indirect({} + {}).{} = Mask({})",
                    op_arg1, op_arg3, op_swizzle, op_arg2
                )
            }

            ProgramOp::abs_int
            | ProgramOp::abs_2_ints
            | ProgramOp::abs_3_ints
            | ProgramOp::abs_4_ints => format!("{} = abs({})", op_arg1, op_arg1),
            ProgramOp::acos_float => format!("{} = acos({})", op_arg1, op_arg1),
            ProgramOp::asin_float => format!("{} = asin({})", op_arg1, op_arg1),
            ProgramOp::atan_float => format!("{} = atan({})", op_arg1, op_arg1),
            ProgramOp::atan2_n_floats => format!("{} = atan2({}, {})", op_arg1, op_arg1, op_arg2),
            ProgramOp::ceil_float
            | ProgramOp::ceil_2_floats
            | ProgramOp::ceil_3_floats
            | ProgramOp::ceil_4_floats => format!("{} = ceil({})", op_arg1, op_arg1),
            ProgramOp::cos_float => format!("{} = cos({})", op_arg1, op_arg1),
            ProgramOp::refract_4_floats => {
                format!("{} = refract({}, {}, {})", op_arg1, op_arg1, op_arg2, op_arg3)
            }
            ProgramOp::dot_2_floats | ProgramOp::dot_3_floats | ProgramOp::dot_4_floats => {
                format!("{} = dot({}, {})", op_arg1, op_arg2, op_arg3)
            }
            ProgramOp::exp_float => format!("{} = exp({})", op_arg1, op_arg1),
            ProgramOp::exp2_float => format!("{} = exp2({})", op_arg1, op_arg1),
            ProgramOp::log_float => format!("{} = log({})", op_arg1, op_arg1),
            ProgramOp::log2_float => format!("{} = log2({})", op_arg1, op_arg1),
            ProgramOp::pow_n_floats => format!("{} = pow({}, {})", op_arg1, op_arg1, op_arg2),
            ProgramOp::sin_float => format!("{} = sin({})", op_arg1, op_arg1),
            ProgramOp::sqrt_float => format!("{} = sqrt({})", op_arg1, op_arg1),
            ProgramOp::tan_float => format!("{} = tan({})", op_arg1, op_arg1),
            ProgramOp::floor_float
            | ProgramOp::floor_2_floats
            | ProgramOp::floor_3_floats
            | ProgramOp::floor_4_floats => format!("{} = floor({})", op_arg1, op_arg1),
            ProgramOp::invsqrt_float
            | ProgramOp::invsqrt_2_floats
            | ProgramOp::invsqrt_3_floats
            | ProgramOp::invsqrt_4_floats => format!("{} = inversesqrt({})", op_arg1, op_arg1),
            ProgramOp::inverse_mat2 | ProgramOp::inverse_mat3 | ProgramOp::inverse_mat4 => {
                format!("{} = inverse({})", op_arg1, op_arg1)
            }

            ProgramOp::add_float
            | ProgramOp::add_int
            | ProgramOp::add_2_floats
            | ProgramOp::add_2_ints
            | ProgramOp::add_3_floats
            | ProgramOp::add_3_ints
            | ProgramOp::add_4_floats
            | ProgramOp::add_4_ints
            | ProgramOp::add_n_floats
            | ProgramOp::add_n_ints
            | ProgramOp::add_imm_float
            | ProgramOp::add_imm_int => format!("{} += {}", op_arg1, op_arg2),

            ProgramOp::sub_float
            | ProgramOp::sub_int
            | ProgramOp::sub_2_floats
            | ProgramOp::sub_2_ints
            | ProgramOp::sub_3_floats
            | ProgramOp::sub_3_ints
            | ProgramOp::sub_4_floats
            | ProgramOp::sub_4_ints
            | ProgramOp::sub_n_floats
            | ProgramOp::sub_n_ints => format!("{} -= {}", op_arg1, op_arg2),

            ProgramOp::mul_float
            | ProgramOp::mul_int
            | ProgramOp::mul_2_floats
            | ProgramOp::mul_2_ints
            | ProgramOp::mul_3_floats
            | ProgramOp::mul_3_ints
            | ProgramOp::mul_4_floats
            | ProgramOp::mul_4_ints
            | ProgramOp::mul_n_floats
            | ProgramOp::mul_n_ints
            | ProgramOp::mul_imm_float
            | ProgramOp::mul_imm_int => format!("{} *= {}", op_arg1, op_arg2),

            ProgramOp::div_float
            | ProgramOp::div_int
            | ProgramOp::div_uint
            | ProgramOp::div_2_floats
            | ProgramOp::div_2_ints
            | ProgramOp::div_2_uints
            | ProgramOp::div_3_floats
            | ProgramOp::div_3_ints
            | ProgramOp::div_3_uints
            | ProgramOp::div_4_floats
            | ProgramOp::div_4_ints
            | ProgramOp::div_4_uints
            | ProgramOp::div_n_floats
            | ProgramOp::div_n_ints
            | ProgramOp::div_n_uints => format!("{} /= {}", op_arg1, op_arg2),

            ProgramOp::matrix_multiply_2
            | ProgramOp::matrix_multiply_3
            | ProgramOp::matrix_multiply_4 => {
                format!("{} = {} * {}", op_arg1, op_arg2, op_arg3)
            }

            ProgramOp::mod_float
            | ProgramOp::mod_2_floats
            | ProgramOp::mod_3_floats
            | ProgramOp::mod_4_floats
            | ProgramOp::mod_n_floats => format!("{} = mod({}, {})", op_arg1, op_arg1, op_arg2),

            ProgramOp::min_float
            | ProgramOp::min_int
            | ProgramOp::min_uint
            | ProgramOp::min_2_floats
            | ProgramOp::min_2_ints
            | ProgramOp::min_2_uints
            | ProgramOp::min_3_floats
            | ProgramOp::min_3_ints
            | ProgramOp::min_3_uints
            | ProgramOp::min_4_floats
            | ProgramOp::min_4_ints
            | ProgramOp::min_4_uints
            | ProgramOp::min_n_floats
            | ProgramOp::min_n_ints
            | ProgramOp::min_n_uints
            | ProgramOp::min_imm_float => format!("{} = min({}, {})", op_arg1, op_arg1, op_arg2),

            ProgramOp::max_float
            | ProgramOp::max_int
            | ProgramOp::max_uint
            | ProgramOp::max_2_floats
            | ProgramOp::max_2_ints
            | ProgramOp::max_2_uints
            | ProgramOp::max_3_floats
            | ProgramOp::max_3_ints
            | ProgramOp::max_3_uints
            | ProgramOp::max_4_floats
            | ProgramOp::max_4_ints
            | ProgramOp::max_4_uints
            | ProgramOp::max_n_floats
            | ProgramOp::max_n_ints
            | ProgramOp::max_n_uints
            | ProgramOp::max_imm_float => format!("{} = max({}, {})", op_arg1, op_arg1, op_arg2),

            ProgramOp::cmplt_float
            | ProgramOp::cmplt_int
            | ProgramOp::cmplt_uint
            | ProgramOp::cmplt_2_floats
            | ProgramOp::cmplt_2_ints
            | ProgramOp::cmplt_2_uints
            | ProgramOp::cmplt_3_floats
            | ProgramOp::cmplt_3_ints
            | ProgramOp::cmplt_3_uints
            | ProgramOp::cmplt_4_floats
            | ProgramOp::cmplt_4_ints
            | ProgramOp::cmplt_4_uints
            | ProgramOp::cmplt_n_floats
            | ProgramOp::cmplt_n_ints
            | ProgramOp::cmplt_n_uints
            | ProgramOp::cmplt_imm_float
            | ProgramOp::cmplt_imm_int
            | ProgramOp::cmplt_imm_uint => {
                format!("{} = lessThan({}, {})", op_arg1, op_arg1, op_arg2)
            }

            ProgramOp::cmple_float
            | ProgramOp::cmple_int
            | ProgramOp::cmple_uint
            | ProgramOp::cmple_2_floats
            | ProgramOp::cmple_2_ints
            | ProgramOp::cmple_2_uints
            | ProgramOp::cmple_3_floats
            | ProgramOp::cmple_3_ints
            | ProgramOp::cmple_3_uints
            | ProgramOp::cmple_4_floats
            | ProgramOp::cmple_4_ints
            | ProgramOp::cmple_4_uints
            | ProgramOp::cmple_n_floats
            | ProgramOp::cmple_n_ints
            | ProgramOp::cmple_n_uints
            | ProgramOp::cmple_imm_float
            | ProgramOp::cmple_imm_int
            | ProgramOp::cmple_imm_uint => {
                format!("{} = lessThanEqual({}, {})", op_arg1, op_arg1, op_arg2)
            }

            ProgramOp::cmpeq_float
            | ProgramOp::cmpeq_int
            | ProgramOp::cmpeq_2_floats
            | ProgramOp::cmpeq_2_ints
            | ProgramOp::cmpeq_3_floats
            | ProgramOp::cmpeq_3_ints
            | ProgramOp::cmpeq_4_floats
            | ProgramOp::cmpeq_4_ints
            | ProgramOp::cmpeq_n_floats
            | ProgramOp::cmpeq_n_ints
            | ProgramOp::cmpeq_imm_float
            | ProgramOp::cmpeq_imm_int => format!("{} = equal({}, {})", op_arg1, op_arg1, op_arg2),

            ProgramOp::cmpne_float
            | ProgramOp::cmpne_int
            | ProgramOp::cmpne_2_floats
            | ProgramOp::cmpne_2_ints
            | ProgramOp::cmpne_3_floats
            | ProgramOp::cmpne_3_ints
            | ProgramOp::cmpne_4_floats
            | ProgramOp::cmpne_4_ints
            | ProgramOp::cmpne_n_floats
            | ProgramOp::cmpne_n_ints
            | ProgramOp::cmpne_imm_float
            | ProgramOp::cmpne_imm_int => {
                format!("{} = notEqual({}, {})", op_arg1, op_arg1, op_arg2)
            }

            ProgramOp::mix_float
            | ProgramOp::mix_int
            | ProgramOp::mix_2_floats
            | ProgramOp::mix_2_ints
            | ProgramOp::mix_3_floats
            | ProgramOp::mix_3_ints
            | ProgramOp::mix_4_floats
            | ProgramOp::mix_4_ints
            | ProgramOp::mix_n_floats
            | ProgramOp::mix_n_ints => {
                format!("{} = mix({}, {}, {})", op_arg1, op_arg2, op_arg3, op_arg1)
            }

            ProgramOp::smoothstep_n_floats => {
                format!(
                    "{} = smoothstep({}, {}, {})",
                    op_arg1, op_arg1, op_arg2, op_arg3
                )
            }

            ProgramOp::jump
            | ProgramOp::branch_if_all_lanes_active
            | ProgramOp::branch_if_any_lanes_active
            | ProgramOp::branch_if_no_lanes_active
            | ProgramOp::invoke_shader
            | ProgramOp::invoke_color_filter
            | ProgramOp::invoke_blender => format!("{} {}", op_name_full, op_arg1),

            ProgramOp::invoke_to_linear_srgb => {
                format!("{} = toLinearSrgb({})", op_arg1, op_arg1)
            }
            ProgramOp::invoke_from_linear_srgb => {
                format!("{} = fromLinearSrgb({})", op_arg1, op_arg1)
            }
            ProgramOp::branch_if_no_active_lanes_eq => {
                format!(
                    "branch {} if no lanes of {} == {}",
                    op_arg1, op_arg2, op_arg3
                )
            }
            ProgramOp::label => format!("label {}", op_arg1),
            ProgramOp::case_op => format!(
                "if ({} == {}) {{ LoopMask = true; {} = false; }}",
                op_arg1, op_arg3, op_arg2
            ),
            ProgramOp::continue_op => format!(
                "{} |= Mask(0xFFFFFFFF); LoopMask &= ~(CondMask & LoopMask & RetMask)",
                op_arg1
            ),
            _ => String::new(),
        };

        let op_name = &op_name_full[..op_name_full.len().min(30)];
        if !op_text.is_empty() {
            let _ = writeln!(out, "{:<30} {}", op_name, op_text);
        } else {
            let _ = writeln!(out, "{}", op_name);
        }
    }

    out
}
