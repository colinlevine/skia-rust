//! Complete safe Rust implementation of `SkSLDebugTracePlayer`
//! (`src/sksl/tracing/SkSLDebugTracePlayer.cpp`).

use crate::{FxBuildHasher, FxHashMap, FxHashSet};

use crate::debug_trace::interpret_value_bits;
use crate::types::{TraceInfo, TraceOp};

// ============================================================================
// Shared #[repr(C)] ABI structs
// ============================================================================

/// Matches `SkSLDebugTracePlayer::Slot` layout identically.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerSlot {
    pub value: i32,
    pub scope: i32,
    pub write_time: usize,
}

/// Matches `SkSLDebugTracePlayer::VariableData` layout identically.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VariableData {
    pub slot_index: i32,
    pub dirty: bool,
    pub pad: [u8; 3],
    pub value: f64,
}

/// Compact metadata extracted from `SlotDebugInfo` needed by `TracePlayer`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlotMeta {
    pub group_index: i32,
    pub fn_return_value: i32,
    pub number_kind: i8,
    pub pad: [u8; 3],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StackFrameHeader {
    pub function: i32,
    pub line: i32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineCountEntry {
    pub line: i32,
    pub count: i32,
}

#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerStepMode {
    Step = 0,
    StepOver = 1,
    StepOut = 2,
    Run = 3,
    TidyOnly = 4,
    ExecuteSingle = 5,
}

// ============================================================================
// BitSet (matching SkBitSet semantics)
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BitSet {
    num_bits: usize,
    words: Vec<u32>,
}

impl BitSet {
    pub fn new(num_bits: usize) -> Self {
        let num_words = num_bits.div_ceil(32);
        Self {
            num_bits,
            words: vec![0u32; num_words],
        }
    }

    pub fn from_packed_bytes(num_bits: usize, bytes: &[u8]) -> Self {
        let mut bs = Self::new(num_bits);
        for i in 0..num_bits {
            let byte_idx = i / 8;
            let bit = 1u8 << (i % 8);
            if byte_idx < bytes.len() && (bytes[byte_idx] & bit) != 0 {
                bs.set(i);
            }
        }
        bs
    }

    pub fn to_packed_bytes(&self) -> Vec<u8> {
        let num_bytes = self.num_bits.div_ceil(8);
        let mut out = vec![0u8; num_bytes];
        for i in 0..self.num_bits {
            if self.test(i) {
                out[i / 8] |= 1u8 << (i % 8);
            }
        }
        out
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.num_bits
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.num_bits == 0
    }

    #[inline]
    pub fn set(&mut self, idx: usize) {
        if idx < self.num_bits {
            self.words[idx / 32] |= 1u32 << (idx % 32);
        }
    }

    #[inline]
    pub fn reset(&mut self, idx: usize) {
        if idx < self.num_bits {
            self.words[idx / 32] &= !(1u32 << (idx % 32));
        }
    }

    #[inline]
    pub fn reset_all(&mut self) {
        self.words.fill(0);
    }

    #[inline]
    pub fn test(&self, idx: usize) -> bool {
        if idx < self.num_bits {
            (self.words[idx / 32] & (1u32 << (idx % 32))) != 0
        } else {
            false
        }
    }

    pub fn for_each_set_index<F: FnMut(usize)>(&self, mut f: F) {
        for (word_idx, &word_val) in self.words.iter().enumerate() {
            let mut w = word_val;
            while w != 0 {
                let tz = w.trailing_zeros() as usize;
                let idx = word_idx * 32 + tz;
                if idx < self.num_bits {
                    f(idx);
                }
                w &= w - 1;
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct StackFrame {
    pub function: i32,
    pub line: i32,
    pub display_mask: BitSet,
}

// ============================================================================
// TracePlayer
// ============================================================================

#[derive(Debug, Clone)]
pub struct TracePlayer {
    pub has_trace: bool,
    pub slot_meta: Vec<SlotMeta>,
    pub trace_info: Vec<TraceInfo>,
    pub cursor: usize,
    pub scope: i32,
    pub slots: Vec<PlayerSlot>,
    pub stack: Vec<StackFrame>,
    pub dirty_mask: BitSet,
    pub return_values: BitSet,
    pub line_numbers: FxHashMap<i32, i32>,
    pub breakpoints: FxHashSet<i32>,
}

impl Default for TracePlayer {
    fn default() -> Self {
        Self {
            has_trace: false,
            slot_meta: Vec::new(),
            trace_info: Vec::new(),
            cursor: 0,
            scope: 0,
            slots: Vec::new(),
            stack: Vec::new(),
            dirty_mask: BitSet::new(0),
            return_values: BitSet::new(0),
            line_numbers: FxHashMap::default(),
            breakpoints: FxHashSet::default(),
        }
    }
}

impl TracePlayer {
    pub fn new() -> Self {
        Self::default()
    }

    /// Resets playback to the start of `trace_info` / `slot_meta`.
    /// Preserves `breakpoints` and accumulates `line_numbers` identically to C++ `reset()`.
    pub fn reset(&mut self, has_trace: bool, slot_meta: Vec<SlotMeta>, trace_info: Vec<TraceInfo>) {
        let nslots = if has_trace { slot_meta.len() } else { 0 };
        self.has_trace = has_trace;
        self.slot_meta = if has_trace { slot_meta } else { Vec::new() };
        self.trace_info = if has_trace { trace_info } else { Vec::new() };
        self.cursor = 0;
        self.scope = 0;
        self.slots.clear();
        self.slots.resize(
            nslots,
            PlayerSlot {
                value: 0,
                scope: i32::MAX,
                write_time: 0,
            },
        );
        self.stack.clear();
        self.stack.push(StackFrame {
            function: -1,
            line: -1,
            display_mask: BitSet::new(nslots),
        });
        self.dirty_mask = BitSet::new(nslots);
        self.return_values = BitSet::new(nslots);

        if self.has_trace {
            for (slot_idx, meta) in self.slot_meta.iter().enumerate() {
                if meta.fn_return_value >= 0 {
                    self.return_values.set(slot_idx);
                }
            }
            for trace in &self.trace_info {
                if trace.op == TraceOp::Line as i32 {
                    *self.line_numbers.entry(trace.data[0]).or_insert(0) += 1;
                }
            }
        }
    }

    /// Constructs a `TracePlayer` from flat state slices (for FFI bridge synchronization).
    #[allow(clippy::too_many_arguments)]
    pub fn from_snapshot(
        has_trace: bool,
        slot_meta: &[SlotMeta],
        trace_info: &[TraceInfo],
        cursor: usize,
        scope: i32,
        slots: &[PlayerSlot],
        stack_headers: &[StackFrameHeader],
        stack_masks_packed: &[u8],
        dirty_mask_packed: &[u8],
        return_values_packed: &[u8],
        line_numbers: &[LineCountEntry],
        breakpoints: &[i32],
    ) -> Self {
        let nslots = slots.len();
        let mask_bytes = nslots.div_ceil(8);
        let mut stack = Vec::with_capacity(stack_headers.len());
        for (i, hdr) in stack_headers.iter().enumerate() {
            let start = i * mask_bytes;
            let end = (start + mask_bytes).min(stack_masks_packed.len());
            let slice = if start <= end {
                &stack_masks_packed[start..end]
            } else {
                &[]
            };
            stack.push(StackFrame {
                function: hdr.function,
                line: hdr.line,
                display_mask: BitSet::from_packed_bytes(nslots, slice),
            });
        }
        let mut line_map =
            FxHashMap::with_capacity_and_hasher(line_numbers.len(), FxBuildHasher::default());
        for entry in line_numbers {
            line_map.insert(entry.line, entry.count);
        }
        let bp_set: FxHashSet<i32> = breakpoints.iter().copied().collect();

        Self {
            has_trace,
            slot_meta: slot_meta.to_vec(),
            trace_info: trace_info.to_vec(),
            cursor,
            scope,
            slots: slots.to_vec(),
            stack,
            dirty_mask: BitSet::from_packed_bytes(nslots, dirty_mask_packed),
            return_values: BitSet::from_packed_bytes(nslots, return_values_packed),
            line_numbers: line_map,
            breakpoints: bp_set,
        }
    }

    pub fn set_breakpoints(&mut self, lines: impl IntoIterator<Item = i32>) {
        self.breakpoints = lines.into_iter().collect();
    }

    pub fn add_breakpoint(&mut self, line: i32) {
        self.breakpoints.insert(line);
    }

    pub fn remove_breakpoint(&mut self, line: i32) {
        self.breakpoints.remove(&line);
    }

    pub fn tidy_state(&mut self) {
        self.dirty_mask.reset_all();
        if let Some(top) = self.stack.last_mut() {
            self.return_values.for_each_set_index(|slot| {
                top.display_mask.reset(slot);
            });
        }
    }

    #[inline]
    pub fn trace_has_completed(&self) -> bool {
        !self.has_trace || self.cursor >= self.trace_info.len()
    }

    #[inline]
    pub fn get_current_line(&self) -> i32 {
        self.stack.last().map_or(-1, |f| f.line)
    }

    #[inline]
    pub fn get_current_line_in_stack_frame(&self, stack_frame_index: i32) -> i32 {
        let idx = stack_frame_index + 1;
        if idx <= 0 || (idx as usize) >= self.stack.len() {
            return -1;
        }
        self.stack[idx as usize].line
    }

    #[inline]
    pub fn at_breakpoint(&self) -> bool {
        self.breakpoints.contains(&self.get_current_line())
    }

    pub fn get_call_stack(&self) -> Vec<i32> {
        if self.stack.len() <= 1 {
            return Vec::new();
        }
        self.stack[1..].iter().map(|f| f.function).collect()
    }

    #[inline]
    pub fn get_stack_depth(&self) -> i32 {
        if self.stack.is_empty() {
            0
        } else {
            (self.stack.len() - 1) as i32
        }
    }

    pub fn update_variable_write_time(&mut self, slot_idx: i32, write_time: usize) {
        if slot_idx < 0 || (slot_idx as usize) >= self.slot_meta.len() {
            return;
        }
        let changed = self.slot_meta[slot_idx as usize];
        let start = slot_idx - changed.group_index;
        if start < 0 || (start as usize) >= self.slot_meta.len() {
            return;
        }
        let mut idx = start as usize;
        loop {
            if idx < self.slots.len() {
                self.slots[idx].write_time = write_time;
            }
            idx += 1;
            if idx >= self.slot_meta.len() {
                break;
            }
            if self.slot_meta[idx].group_index == 0 {
                break;
            }
        }
    }

    pub fn execute(&mut self, position: usize) -> bool {
        if position >= self.trace_info.len() {
            return true;
        }
        let trace = self.trace_info[position];
        match TraceOp::from_i32(trace.op) {
            Some(TraceOp::Line) => {
                let line_number = trace.data[0];
                if let Some(top) = self.stack.last_mut() {
                    top.line = line_number;
                }
                *self.line_numbers.entry(line_number).or_insert(0) -= 1;
                true
            }
            Some(TraceOp::Var) => {
                let slot_idx = trace.data[0];
                let value = trace.data[1];
                if slot_idx >= 0 && (slot_idx as usize) < self.slots.len() {
                    let s = slot_idx as usize;
                    self.slots[s].value = value;
                    self.slots[s].scope = self.slots[s].scope.min(self.scope);
                    self.update_variable_write_time(slot_idx, position);
                    if s < self.slot_meta.len() && self.slot_meta[s].fn_return_value < 0 {
                        if let Some(top) = self.stack.last_mut() {
                            top.display_mask.set(s);
                        }
                    } else if self.stack.len() > 1 {
                        let parent = self.stack.len() - 2;
                        self.stack[parent].display_mask.set(s);
                    }
                    self.dirty_mask.set(s);
                }
                false
            }
            Some(TraceOp::Enter) => {
                let fn_idx = trace.data[0];
                self.stack.push(StackFrame {
                    function: fn_idx,
                    line: -1,
                    display_mask: BitSet::new(self.slot_meta.len()),
                });
                false
            }
            Some(TraceOp::Exit) => {
                if !self.stack.is_empty() {
                    self.stack.pop();
                }
                true
            }
            Some(TraceOp::Scope) => {
                self.scope += trace.data[0];
                if trace.data[0] < 0 {
                    let current_scope = self.scope;
                    for slot_idx in 0..self.slots.len() {
                        if current_scope < self.slots[slot_idx].scope {
                            self.slots[slot_idx].scope = i32::MAX;
                            if let Some(top) = self.stack.last_mut() {
                                top.display_mask.reset(slot_idx);
                            }
                        }
                    }
                }
                false
            }
            None => false,
        }
    }

    pub fn step(&mut self) {
        self.tidy_state();
        while !self.trace_has_completed() {
            let pos = self.cursor;
            self.cursor += 1;
            if self.execute(pos) {
                break;
            }
        }
    }

    pub fn step_over(&mut self) {
        self.tidy_state();
        let initial_stack_depth = self.stack.len();
        while !self.trace_has_completed() {
            let can_escape = self.stack.len() <= initial_stack_depth;
            let pos = self.cursor;
            self.cursor += 1;
            if self.execute(pos) && (can_escape || self.at_breakpoint()) {
                break;
            }
        }
    }

    pub fn step_out(&mut self) {
        self.tidy_state();
        let initial_stack_depth = self.stack.len();
        while !self.trace_has_completed() {
            let pos = self.cursor;
            self.cursor += 1;
            if self.execute(pos) {
                let has_escaped = self.stack.len() < initial_stack_depth;
                if has_escaped || self.at_breakpoint() {
                    break;
                }
            }
        }
    }

    pub fn run(&mut self) {
        self.tidy_state();
        while !self.trace_has_completed() {
            let pos = self.cursor;
            self.cursor += 1;
            if self.execute(pos) && self.at_breakpoint() {
                break;
            }
        }
    }

    pub fn get_variables_for_display_mask(&self, display_mask: &BitSet) -> Vec<VariableData> {
        let mut vars = Vec::new();
        display_mask.for_each_set_index(|slot| {
            if slot < self.slots.len() && slot < self.slot_meta.len() {
                let typed_value =
                    interpret_value_bits(self.slot_meta[slot].number_kind, self.slots[slot].value);
                vars.push(VariableData {
                    slot_index: slot as i32,
                    dirty: self.dirty_mask.test(slot),
                    pad: [0; 3],
                    value: typed_value,
                });
            }
        });
        // Order most-recently-written variables first using stable sort.
        vars.sort_by(|a, b| {
            self.slots[b.slot_index as usize]
                .write_time
                .cmp(&self.slots[a.slot_index as usize].write_time)
        });
        vars
    }

    pub fn get_local_variables(&self, stack_frame_index: i32) -> Vec<VariableData> {
        let idx = stack_frame_index + 1;
        if idx <= 0 || (idx as usize) >= self.stack.len() {
            return Vec::new();
        }
        self.get_variables_for_display_mask(&self.stack[idx as usize].display_mask)
    }

    pub fn get_global_variables(&self) -> Vec<VariableData> {
        if self.stack.is_empty() {
            return Vec::new();
        }
        self.get_variables_for_display_mask(&self.stack[0].display_mask)
    }
}

/// Stateless helper matching `getVariablesForDisplayMask` directly from borrowed slices.
pub fn compute_variables_for_display_mask(
    slot_meta: &[SlotMeta],
    slots: &[PlayerSlot],
    display_mask_packed: &[u8],
    dirty_mask_packed: &[u8],
) -> Vec<VariableData> {
    let nslots = slots.len();
    let display_mask = BitSet::from_packed_bytes(nslots, display_mask_packed);
    let dirty_mask = BitSet::from_packed_bytes(nslots, dirty_mask_packed);
    let mut vars = Vec::new();
    display_mask.for_each_set_index(|slot| {
        if slot < slots.len() && slot < slot_meta.len() {
            let typed_value = interpret_value_bits(slot_meta[slot].number_kind, slots[slot].value);
            vars.push(VariableData {
                slot_index: slot as i32,
                dirty: dirty_mask.test(slot),
                pad: [0; 3],
                value: typed_value,
            });
        }
    });
    vars.sort_by(|a, b| {
        slots[b.slot_index as usize]
            .write_time
            .cmp(&slots[a.slot_index as usize].write_time)
    });
    vars
}

/// Stateless helper matching `updateVariableWriteTime` directly on mutable slot slice.
pub fn update_variable_write_time_in_place(
    slot_meta: &[SlotMeta],
    slots: &mut [PlayerSlot],
    slot_idx: i32,
    write_time: usize,
) {
    if slot_idx < 0 || (slot_idx as usize) >= slot_meta.len() {
        return;
    }
    let changed = slot_meta[slot_idx as usize];
    let start = slot_idx - changed.group_index;
    if start < 0 || (start as usize) >= slot_meta.len() {
        return;
    }
    let mut idx = start as usize;
    loop {
        if idx < slots.len() {
            slots[idx].write_time = write_time;
        }
        idx += 1;
        if idx >= slot_meta.len() || slot_meta[idx].group_index == 0 {
            break;
        }
    }
}

// ============================================================================
// Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::debug_trace::{
        make_enter_op, make_exit_op, make_line_op, make_scope_op, make_var_op,
    };
    use crate::types::NumberKind;

    fn make_sample_trace() -> (Vec<SlotMeta>, Vec<TraceInfo>) {
        // Slot 0: xy.x (float), Slot 1: xy.y (float) [group 0, 1]
        // Slot 2: innerVar (int) [group 0]
        // Slot 3: [fnA].result (int, retval = 1)
        // Slot 4: [main].result (float, retval = 1)
        let slots = vec![
            SlotMeta {
                group_index: 0,
                fn_return_value: -1,
                number_kind: NumberKind::Float as i8,
                pad: [0; 3],
            },
            SlotMeta {
                group_index: 1,
                fn_return_value: -1,
                number_kind: NumberKind::Float as i8,
                pad: [0; 3],
            },
            SlotMeta {
                group_index: 0,
                fn_return_value: -1,
                number_kind: NumberKind::Signed as i8,
                pad: [0; 3],
            },
            SlotMeta {
                group_index: 0,
                fn_return_value: 1,
                number_kind: NumberKind::Signed as i8,
                pad: [0; 3],
            },
            SlotMeta {
                group_index: 0,
                fn_return_value: 1,
                number_kind: NumberKind::Float as i8,
                pad: [0; 3],
            },
        ];
        let trace = vec![
            make_enter_op(0),                                  // main
            make_var_op(0, 0.5f32.to_bits() as i32),           // xy.x = 0.5
            make_var_op(1, 0.5f32.to_bits() as i32),           // xy.y = 0.5
            make_line_op(9),                                   // main line 9
            make_enter_op(1),                                  // fnA
            make_scope_op(1),                                  // inner scope
            make_line_op(6),                                   // fnA line 6
            make_var_op(2, 99),                                // innerVar = 99
            make_line_op(7),                                   // fnA line 7
            make_scope_op(-1),                                 // exit inner scope -> innerVar gone
            make_var_op(3, 42),                                // [fnA].result = 42
            make_exit_op(1),                                   // exit fnA
            make_line_op(10),                                  // main line 10
            make_var_op(4, 4.0f32.to_bits() as i32),           // [main].result = 4
            make_exit_op(0),                                   // exit main
        ];
        (slots, trace)
    }

    #[test]
    fn test_player_null_reset() {
        let mut p = TracePlayer::new();
        p.reset(false, vec![], vec![]);
        assert_eq!(p.cursor, 0);
        assert_eq!(p.get_current_line(), -1);
        assert!(p.trace_has_completed());
        assert!(p.get_call_stack().is_empty());
        assert!(p.get_global_variables().is_empty());
        assert!(p.line_numbers.is_empty());
    }

    #[test]
    fn test_player_step_scopes_and_return_values() {
        let (slots, trace) = make_sample_trace();
        let mut p = TracePlayer::new();
        p.reset(true, slots, trace);

        assert_eq!(p.line_numbers.get(&9), Some(&1));
        assert_eq!(p.line_numbers.get(&6), Some(&1));
        assert_eq!(p.line_numbers.get(&7), Some(&1));
        assert_eq!(p.line_numbers.get(&10), Some(&1));

        // Step 1 -> main line 9
        p.step();
        assert_eq!(p.get_current_line(), 9);
        assert_eq!(p.get_call_stack(), vec![0]);
        assert_eq!(p.get_local_variables(0).len(), 2);

        // Step 2 -> fnA line 6
        p.step();
        assert_eq!(p.get_current_line(), 6);
        assert_eq!(p.get_call_stack(), vec![0, 1]);
        assert_eq!(p.get_current_line_in_stack_frame(0), 9);
        assert_eq!(p.get_current_line_in_stack_frame(1), 6);

        // Step 3 -> fnA line 7 (innerVar = 99 is visible & dirty)
        p.step();
        assert_eq!(p.get_current_line(), 7);
        let locals = p.get_local_variables(1);
        assert_eq!(locals.len(), 1);
        assert_eq!(locals[0].slot_index, 2);
        assert!(locals[0].dirty);
        assert_eq!(locals[0].value, 99.0);

        // Step 4 -> exit fnA; [fnA].result appears in main's locals as most-recent & dirty!
        p.step();
        assert_eq!(p.get_call_stack(), vec![0]);
        let main_locals = p.get_local_variables(0);
        assert_eq!(main_locals.len(), 3);
        assert_eq!(main_locals[0].slot_index, 3);
        assert!(main_locals[0].dirty);
        assert_eq!(main_locals[0].value, 42.0);

        // Step 5 -> main line 10; tidyState clears [fnA].result from display mask!
        p.step();
        assert_eq!(p.get_current_line(), 10);
        assert_eq!(p.get_local_variables(0).len(), 2);

        // Step 6 -> exit main; [main].result appears in globals
        p.step();
        assert!(p.trace_has_completed());
        assert_eq!(p.get_current_line(), -1);
        let globals = p.get_global_variables();
        assert_eq!(globals.len(), 1);
        assert_eq!(globals[0].slot_index, 4);
        assert_eq!(globals[0].value, 4.0);
    }

    #[test]
    fn test_player_step_over_step_out_and_breakpoints() {
        let (slots, trace) = make_sample_trace();
        let mut p = TracePlayer::new();

        // stepOver skips fnA and lands on exit fnA -> wait: stepOver from line 9 stops on line 10?
        // Trace: line 9 -> enter fnA -> line 6 -> line 7 -> exit fnA (stack drops to 2 <= 2? Before exit fnA, stack is 3 > 2, so canEscape = false!) -> line 10 (stack is 2 <= 2, stops!)
        p.reset(true, slots.clone(), trace.clone());
        p.step();
        assert_eq!(p.get_current_line(), 9);
        p.step_over();
        assert_eq!(p.get_current_line(), 10);

        // stepOver with breakpoint at line 7 stops inside fnA
        p.reset(true, slots.clone(), trace.clone());
        p.set_breakpoints([7]);
        p.step();
        assert_eq!(p.get_current_line(), 9);
        p.step_over();
        assert_eq!(p.get_current_line(), 7);

        // stepOut without breakpoint exits fnA to line 9 (parent frame line)
        p.reset(true, slots.clone(), trace.clone());
        p.set_breakpoints([]);
        p.step(); // line 9
        p.step(); // line 6 (in fnA)
        p.step_out(); // exits fnA
        assert_eq!(p.get_call_stack(), vec![0]);
        assert_eq!(p.get_current_line(), 9);

        // run with breakpoint at line 10
        p.reset(true, slots, trace);
        p.add_breakpoint(10);
        p.run();
        assert_eq!(p.get_current_line(), 10);
        p.remove_breakpoint(10);
        p.run();
        assert!(p.trace_has_completed());
    }

    #[test]
    fn test_update_variable_write_time_group() {
        let meta = vec![
            SlotMeta { group_index: 0, fn_return_value: -1, number_kind: NumberKind::Float as i8, pad: [0; 3] },
            SlotMeta { group_index: 1, fn_return_value: -1, number_kind: NumberKind::Float as i8, pad: [0; 3] },
            SlotMeta { group_index: 2, fn_return_value: -1, number_kind: NumberKind::Float as i8, pad: [0; 3] },
            SlotMeta { group_index: 0, fn_return_value: -1, number_kind: NumberKind::Signed as i8, pad: [0; 3] },
        ];
        let mut slots = vec![
            PlayerSlot { value: 0, scope: i32::MAX, write_time: 1 },
            PlayerSlot { value: 0, scope: i32::MAX, write_time: 1 },
            PlayerSlot { value: 0, scope: i32::MAX, write_time: 1 },
            PlayerSlot { value: 0, scope: i32::MAX, write_time: 2 },
        ];
        // Updating slot 2 (group_index = 2) updates slots 0, 1, 2 but stops at slot 3 (group_index = 0)
        update_variable_write_time_in_place(&meta, &mut slots, 2, 42);
        assert_eq!(slots[0].write_time, 42);
        assert_eq!(slots[1].write_time, 42);
        assert_eq!(slots[2].write_time, 42);
        assert_eq!(slots[3].write_time, 2);
    }
}
