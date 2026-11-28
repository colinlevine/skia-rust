//! Finalization checks (`SkSLFinalizationChecks.cpp`) and
//! symbol-table correctness checks (`SkSLCheckSymbolTableCorrectness.cpp`).

use std::collections::HashSet;

use crate::types::{modifier_flag, ExpressionKind, ProgramKind, VARIABLE_SLOT_LIMIT};

// ============================================================================
// 1. DoFinalizationChecks
// ============================================================================

/// Events collected in `ProgramVisitor` order over `program.fOwnedElements`.
#[derive(Clone, Debug)]
pub enum FinalizationEvent<'a> {
    GlobalVar {
        pos_index: u32,
        name: &'a str,
        slot_count: usize,
    },
    InterfaceBlock {
        pos_index: u32,
        set: i32,
        binding: i32,
    },
    FunctionOutParamCheck {
        pos_index: u32,
        func_name: &'a str,
        param_name: &'a str,
        modifier_flags: i32,
        write_count: i32,
    },
    ModifiersLocalSize {
        pos_index: u32,
        local_size_x: i32,
        local_size_y: i32,
        local_size_z: i32,
    },
    Expression {
        pos_index: u32,
        kind: i32,
        /// For `FunctionCall`: whether callee is builtin or has a definition.
        call_is_builtin_or_defined: bool,
        /// For `FunctionCall`: `decl.description()` when undefined & non-builtin.
        call_description: &'a str,
        /// Whether `expr.type().matches(*fContext.fTypes.fInvalid)`.
        type_is_invalid: bool,
    },
}

/// An error emitted by `do_finalization_checks`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinalizationError {
    /// Index into the C++ `Position` table, or `u32::MAX` for empty `Position()`.
    pub pos_index: u32,
    pub message: String,
}

/// Sentinel `pos_index` meaning empty `Position()`.
pub const EMPTY_POS_INDEX: u32 = u32::MAX;

/// Exact port of `SkSL::Analysis::DoFinalizationChecks`.
pub fn do_finalization_checks(
    program_kind: ProgramKind,
    events: &[FinalizationEvent<'_>],
) -> Vec<FinalizationError> {
    let mut errors = Vec::new();
    let mut global_slots_used: usize = 0;
    let mut bindings: HashSet<u64> = HashSet::new();
    let mut local_size_x: i32 = -1;
    let mut local_size_y: i32 = -1;
    let mut local_size_z: i32 = -1;

    let is_runtime_effect = program_kind.is_runtime_effect();

    for event in events {
        match *event {
            FinalizationEvent::GlobalVar {
                pos_index,
                name,
                slot_count,
            } => {
                if !is_runtime_effect {
                    continue;
                }
                let prev = global_slots_used;
                global_slots_used = global_slots_used.saturating_add(slot_count);
                if prev < VARIABLE_SLOT_LIMIT && global_slots_used >= VARIABLE_SLOT_LIMIT {
                    errors.push(FinalizationError {
                        pos_index,
                        message: format!("global variable '{}' exceeds the size limit", name),
                    });
                }
            }
            FinalizationEvent::InterfaceBlock {
                pos_index,
                set,
                binding,
            } => {
                if binding != -1 {
                    let key = ((set as i64 as u64).wrapping_shl(32))
                        .wrapping_add(binding as i64 as u64);
                    if !bindings.insert(key) {
                        let message = if set != -1 {
                            format!(
                                "layout(set={}, binding={}) has already been defined",
                                set, binding
                            )
                        } else {
                            format!("layout(binding={}) has already been defined", binding)
                        };
                        errors.push(FinalizationError { pos_index, message });
                    }
                }
            }
            FinalizationEvent::FunctionOutParamCheck {
                pos_index,
                func_name,
                param_name,
                modifier_flags,
                write_count,
            } => {
                let param_inout = modifier_flags & (modifier_flag::IN | modifier_flag::OUT);
                if param_inout == modifier_flag::OUT && write_count <= 0 {
                    errors.push(FinalizationError {
                        pos_index,
                        message: format!(
                            "function '{}' never assigns a value to out parameter '{}'",
                            func_name, param_name
                        ),
                    });
                }
            }
            FinalizationEvent::ModifiersLocalSize {
                pos_index,
                local_size_x: lx,
                local_size_y: ly,
                local_size_z: lz,
            } => {
                if lx >= 0 {
                    if local_size_x >= 0 {
                        errors.push(FinalizationError {
                            pos_index,
                            message: "'local_size_x' was specified more than once".to_string(),
                        });
                    } else {
                        local_size_x = lx;
                    }
                }
                if ly >= 0 {
                    if local_size_y >= 0 {
                        errors.push(FinalizationError {
                            pos_index,
                            message: "'local_size_y' was specified more than once".to_string(),
                        });
                    } else {
                        local_size_y = ly;
                    }
                }
                if lz >= 0 {
                    if local_size_z >= 0 {
                        errors.push(FinalizationError {
                            pos_index,
                            message: "'local_size_z' was specified more than once".to_string(),
                        });
                    } else {
                        local_size_z = lz;
                    }
                }
            }
            FinalizationEvent::Expression {
                pos_index,
                kind,
                call_is_builtin_or_defined,
                call_description,
                type_is_invalid,
            } => match ExpressionKind::from_raw(kind) {
                Some(ExpressionKind::FunctionCall) => {
                    if !call_is_builtin_or_defined {
                        errors.push(FinalizationError {
                            pos_index,
                            message: format!("function '{}' is not defined", call_description),
                        });
                    }
                }
                Some(
                    ExpressionKind::FunctionReference
                    | ExpressionKind::MethodReference
                    | ExpressionKind::TypeReference,
                ) => {
                    errors.push(FinalizationError {
                        pos_index,
                        message: "invalid expression".to_string(),
                    });
                }
                _ => {
                    if type_is_invalid {
                        errors.push(FinalizationError {
                            pos_index,
                            message: "invalid expression".to_string(),
                        });
                    }
                }
            },
        }
    }

    let defines_local_size = local_size_x >= 0 || local_size_y >= 0 || local_size_z >= 0;
    if program_kind.is_compute() && !defines_local_size {
        errors.push(FinalizationError {
            pos_index: EMPTY_POS_INDEX,
            message: "compute programs must specify a workgroup size".to_string(),
        });
    }

    errors
}

// ============================================================================
// 2. CheckSymbolTableCorrectness
// ============================================================================

/// Events for symbol-table scope correctness checking.
#[derive(Clone, Debug)]
pub enum SymbolTableCheckEvent<'a> {
    /// Push a symbol table whose directly-owned `Symbol*` pointers are `symbol_ids`.
    PushScope { symbol_ids: &'a [usize] },
    /// Verify `var_id` exists in the top-of-stack symbol table (exact pointer match, no parent walk).
    CheckVarDecl {
        pos_index: u32,
        var_id: usize,
        var_name: &'a str,
    },
    /// Pop the top symbol table.
    PopScope,
}

/// Exact port of `SkSL::Analysis::CheckSymbolTableCorrectness`.
pub fn check_symbol_table_correctness(
    root_symbols: &[usize],
    events: &[SymbolTableCheckEvent<'_>],
) -> Vec<FinalizationError> {
    let mut stack: Vec<&[usize]> = vec![root_symbols];
    let mut errors = Vec::new();

    for event in events {
        match *event {
            SymbolTableCheckEvent::PushScope { symbol_ids } => {
                stack.push(symbol_ids);
            }
            SymbolTableCheckEvent::PopScope => {
                if stack.len() > 1 {
                    stack.pop();
                }
            }
            SymbolTableCheckEvent::CheckVarDecl {
                pos_index,
                var_id,
                var_name,
            } => {
                let contains = stack
                    .last()
                    .map(|top| top.iter().any(|&sym| sym == var_id))
                    .unwrap_or(false);
                if !contains {
                    errors.push(FinalizationError {
                        pos_index,
                        message: format!(
                            "internal error (variable '{}' is incorrectly scoped)",
                            var_name
                        ),
                    });
                }
            }
        }
    }

    errors
}
