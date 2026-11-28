//! `ProgramUsage` tracking, delta updates, dead-variable detection, and equality
//! (`SkSLProgramUsage.cpp`).

use std::collections::HashMap;

use crate::types::{modifier_flag, VariableCounts, VariableRefKind};

/// Kind of usage event gathered from an IR subtree.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum UsageEventKind {
    /// Function parameter declaration: `fVarExists += delta`.
    ParamDecl = 0,
    /// Interface block variable: ensure entry exists in `fVariableCounts` (no count change).
    InterfaceBlockVar = 1,
    /// `VarDeclaration`: `fVarExists += delta`; if `has_init_value`, `fWrite += delta`.
    VarDecl = 2,
    /// `FunctionCall`: `fCallCounts[id] += delta`.
    FunctionCall = 3,
    /// `VariableReference`: read/write delta according to `ref_kind`.
    VariableRef = 4,
    /// Struct type usage: `fStructCounts[id] += delta`.
    StructUse = 5,
}

/// Flat POD event emitted while traversing an IR node for `ProgramUsage`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct UsageEvent {
    /// Pointer-derived ID of the `Variable*`, `FunctionDeclaration*`, or `Type*`.
    pub id: usize,
    pub kind: i32,
    pub ref_kind: i8,
    pub has_init_value: bool,
    pub _pad: [u8; 2],
}

/// Aggregated delta for a single variable entry in `ProgramUsage::fVariableCounts`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct VarUsageDelta {
    pub var_id: usize,
    pub var_exists_delta: i32,
    pub read_delta: i32,
    pub write_delta: i32,
    pub _pad: i32,
}

/// Aggregated delta for a single symbol entry (`fCallCounts` or `fStructCounts`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct SymbolCountDelta {
    pub symbol_id: usize,
    pub count_delta: i32,
    pub _pad: i32,
}

/// Aggregated output of `compute_usage_deltas`.
#[derive(Clone, Debug, Default)]
pub struct UsageDeltas {
    pub vars: Vec<VarUsageDelta>,
    pub calls: Vec<SymbolCountDelta>,
    pub structs: Vec<SymbolCountDelta>,
}

/// Standalone safe-Rust representation of `SkSL::ProgramUsage`.
#[derive(Clone, Debug, Default)]
pub struct ProgramUsageState {
    pub struct_counts: HashMap<usize, i32>,
    pub call_counts: HashMap<usize, i32>,
    pub variable_counts: HashMap<usize, VariableCounts>,
}

impl ProgramUsageState {
    pub fn apply_events(&mut self, events: &[UsageEvent], delta: i32) {
        for ev in events {
            match ev.kind {
                x if x == UsageEventKind::ParamDecl as i32 => {
                    let counts = self.variable_counts.entry(ev.id).or_default();
                    counts.var_exists += delta;
                }
                x if x == UsageEventKind::InterfaceBlockVar as i32 => {
                    self.variable_counts.entry(ev.id).or_default();
                }
                x if x == UsageEventKind::VarDecl as i32 => {
                    let counts = self.variable_counts.entry(ev.id).or_default();
                    counts.var_exists += delta;
                    if ev.has_init_value {
                        counts.write += delta;
                    }
                }
                x if x == UsageEventKind::FunctionCall as i32 => {
                    *self.call_counts.entry(ev.id).or_default() += delta;
                }
                x if x == UsageEventKind::VariableRef as i32 => {
                    let counts = self.variable_counts.entry(ev.id).or_default();
                    match VariableRefKind::from_raw(ev.ref_kind) {
                        Some(VariableRefKind::Read) => {
                            counts.read += delta;
                        }
                        Some(VariableRefKind::Write) => {
                            counts.write += delta;
                        }
                        Some(VariableRefKind::ReadWrite | VariableRefKind::Pointer) => {
                            counts.read += delta;
                            counts.write += delta;
                        }
                        None => {}
                    }
                }
                x if x == UsageEventKind::StructUse as i32 => {
                    *self.struct_counts.entry(ev.id).or_default() += delta;
                }
                _ => {}
            }
        }
    }

    pub fn get_var(&self, var_id: usize) -> Option<VariableCounts> {
        self.variable_counts.get(&var_id).copied()
    }

    pub fn get_call(&self, func_id: usize) -> i32 {
        self.call_counts.get(&func_id).copied().unwrap_or(0)
    }

    pub fn equals(&self, other: &Self) -> bool {
        fn half_eq(a: &ProgramUsageState, b: &ProgramUsageState) -> bool {
            for (&var_id, &ca) in &a.variable_counts {
                if ca.var_exists == 0 && ca.read == 0 && ca.write == 0 {
                    continue;
                }
                if b.variable_counts.get(&var_id) != Some(&ca) {
                    return false;
                }
            }
            for (&call_id, &ca) in &a.call_counts {
                if ca == 0 {
                    continue;
                }
                if b.call_counts.get(&call_id) != Some(&ca) {
                    return false;
                }
            }
            for (&struct_id, &sa) in &a.struct_counts {
                if sa == 0 {
                    continue;
                }
                if b.struct_counts.get(&struct_id) != Some(&sa) {
                    return false;
                }
            }
            true
        }
        half_eq(self, other) && half_eq(other, self)
    }
}

/// Computes deduplicated per-variable, per-function, and per-struct deltas for a batch of
/// `UsageEvent`s with the given `delta` (`+1` for `add`/`GetUsage`, `-1` for `remove`).
pub fn compute_usage_deltas(events: &[UsageEvent], delta: i32) -> UsageDeltas {
    let mut state = ProgramUsageState::default();
    state.apply_events(events, delta);

    let vars = state
        .variable_counts
        .into_iter()
        .map(|(var_id, c)| VarUsageDelta {
            var_id,
            var_exists_delta: c.var_exists,
            read_delta: c.read,
            write_delta: c.write,
            _pad: 0,
        })
        .collect();

    let calls = state
        .call_counts
        .into_iter()
        .map(|(symbol_id, count_delta)| SymbolCountDelta {
            symbol_id,
            count_delta,
            _pad: 0,
        })
        .collect();

    let structs = state
        .struct_counts
        .into_iter()
        .map(|(symbol_id, count_delta)| SymbolCountDelta {
            symbol_id,
            count_delta,
            _pad: 0,
        })
        .collect();

    UsageDeltas {
        vars,
        calls,
        structs,
    }
}

/// Exact port of `SkSL::ProgramUsage::isDead`.
pub fn is_variable_dead(
    modifier_flags: i32,
    component_type_is_opaque: bool,
    has_initial_value: bool,
    counts: VariableCounts,
) -> bool {
    if (modifier_flags & (modifier_flag::IN | modifier_flag::OUT | modifier_flag::UNIFORM)) != 0 {
        return false;
    }
    if component_type_is_opaque {
        return false;
    }
    counts.read == 0 && counts.write <= if has_initial_value { 1 } else { 0 }
}

/// Snapshot entry for comparing `ProgramUsage::fVariableCounts` across FFI.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct VarCountEntry {
    pub var_id: usize,
    pub counts: VariableCounts,
    pub _pad: i32,
}

/// Snapshot entry for comparing `ProgramUsage::fCallCounts` / `fStructCounts` across FFI.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct SymbolCountEntry {
    pub symbol_id: usize,
    pub count: i32,
    pub _pad: i32,
}

/// Exact port of `SkSL::ProgramUsage::operator==` (bidirectional zero-skipping comparison).
pub fn program_usage_equals(
    a_vars: &[VarCountEntry],
    a_calls: &[SymbolCountEntry],
    a_structs: &[SymbolCountEntry],
    b_vars: &[VarCountEntry],
    b_calls: &[SymbolCountEntry],
    b_structs: &[SymbolCountEntry],
) -> bool {
    let mut state_a = ProgramUsageState {
        variable_counts: HashMap::with_capacity(a_vars.len()),
        call_counts: HashMap::with_capacity(a_calls.len()),
        struct_counts: HashMap::with_capacity(a_structs.len()),
    };
    for e in a_vars {
        state_a.variable_counts.insert(e.var_id, e.counts);
    }
    for e in a_calls {
        state_a.call_counts.insert(e.symbol_id, e.count);
    }
    for e in a_structs {
        state_a.struct_counts.insert(e.symbol_id, e.count);
    }

    let mut state_b = ProgramUsageState {
        variable_counts: HashMap::with_capacity(b_vars.len()),
        call_counts: HashMap::with_capacity(b_calls.len()),
        struct_counts: HashMap::with_capacity(b_structs.len()),
    };
    for e in b_vars {
        state_b.variable_counts.insert(e.var_id, e.counts);
    }
    for e in b_calls {
        state_b.call_counts.insert(e.symbol_id, e.count);
    }
    for e in b_structs {
        state_b.struct_counts.insert(e.symbol_id, e.count);
    }

    state_a.equals(&state_b)
}
