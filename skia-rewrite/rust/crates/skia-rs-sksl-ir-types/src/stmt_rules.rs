//! SkSL IR statement validation, optimization planning, and description formatting
//! (`SkSLBlock.cpp`, `SkSLDoStatement.cpp`, `SkSLForStatement.cpp`, `SkSLIfStatement.cpp`,
//!  `SkSLSwitchCase.cpp`, `SkSLSwitchStatement.cpp`, `SkSLDiscardStatement.cpp`,
//!  `SkSLExpressionStatement.cpp`).

use crate::{FxBuildHasher, FxHashSet};

use crate::type_rules::ProgramKind;

/// Mirror of `SkSL::Block::Kind`.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockKind {
    UnbracedBlock = 0,
    BracedScope = 1,
    CompoundStatement = 2,
}

impl BlockKind {
    pub fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::UnbracedBlock),
            1 => Some(Self::BracedScope),
            2 => Some(Self::CompoundStatement),
            _ => None,
        }
    }
}

/// Simplification plan for `Block::Make`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockMakePlan {
    /// Keep as a Block preserving symbol table.
    KeepBlockWithSymbols,
    /// Keep as a Block with nullptr symbol table (multiple non-empty children).
    KeepBlockNoSymbols,
    /// Empty unscoped block -> synthesize `Nop::Make()`.
    SynthesizeNop,
    /// Unwrap and return child at `index`.
    UnwrapChild(usize),
}

/// Computes `Block::Make` simplification plan (`SkSLBlock.cpp`).
pub fn plan_block_make(
    kind: BlockKind,
    has_nonempty_symbols: bool,
    child_is_empty: &[bool],
) -> BlockMakePlan {
    if kind == BlockKind::BracedScope || has_nonempty_symbols {
        return BlockMakePlan::KeepBlockWithSymbols;
    }
    if child_is_empty.is_empty() {
        return BlockMakePlan::SynthesizeNop;
    }
    if child_is_empty.len() > 1 {
        let mut found_idx: Option<usize> = None;
        for (i, &empty) in child_is_empty.iter().enumerate() {
            if !empty {
                if found_idx.is_none() {
                    found_idx = Some(i);
                    continue;
                }
                return BlockMakePlan::KeepBlockNoSymbols;
            }
        }
        if let Some(idx) = found_idx {
            return BlockMakePlan::UnwrapChild(idx);
        }
        // All children empty: return first child (matches C++ fallthrough to statements.front()).
    }
    BlockMakePlan::UnwrapChild(0)
}

/// Plan for `Block::MakeCompoundStatement`.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompoundStatementPlan {
    ReturnAdditional = 0,
    ReturnExisting = 1,
    AppendToExistingCompound = 2,
    CreateNewCompound = 3,
}

/// Computes `Block::MakeCompoundStatement` plan.
pub fn plan_compound_statement(
    existing_present: bool,
    existing_empty: bool,
    existing_is_compound_block: bool,
    additional_present: bool,
    additional_empty: bool,
) -> CompoundStatementPlan {
    if !existing_present || existing_empty {
        return CompoundStatementPlan::ReturnAdditional;
    }
    if !additional_present || additional_empty {
        return CompoundStatementPlan::ReturnExisting;
    }
    if existing_is_compound_block {
        return CompoundStatementPlan::AppendToExistingCompound;
    }
    CompoundStatementPlan::CreateNewCompound
}

/// Formats `Block::description()` byte-for-byte.
pub fn format_block_description(is_scope: bool, is_empty: bool, child_descs: &[&str]) -> String {
    let mut result = String::new();
    let emit_braces = is_scope || is_empty;
    if emit_braces {
        result.push('{');
    }
    for desc in child_descs {
        result.push('\n');
        result.push_str(desc);
    }
    if emit_braces {
        result.push_str("\n}\n");
    } else {
        result.push('\n');
    }
    result
}

/// Validates `DoStatement::Convert` strict-ES2 rule.
pub fn validate_do_statement(strict_es2: bool) -> Result<(), &'static str> {
    if strict_es2 {
        Err("do-while loops are not supported")
    } else {
        Ok(())
    }
}

/// Formats `DoStatement::description()` byte-for-byte.
pub fn format_do_statement_description(stmt_desc: &str, test_desc: &str) -> String {
    format!("do {stmt_desc} while ({test_desc});")
}

/// Validates `ForStatement::ConvertWhile` strict-ES2 rule.
pub fn validate_while_statement(strict_es2: bool) -> Result<(), &'static str> {
    if strict_es2 {
        Err("while loops are not supported")
    } else {
        Ok(())
    }
}

/// Fuzzer iteration limit matching `kFuzzerLoopIterationLimit` in `SkSLForStatement.cpp`.
pub const FUZZER_LOOP_ITERATION_LIMIT: i64 = 256;

/// Plan for `ForStatement::Convert` initializer classification.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForInitPlan {
    Invalid = 0,
    Simple = 1,
    HoistVardeclBlock = 2,
}

/// Classifies `ForStatement::Convert` initializer.
pub fn classify_for_initializer(is_simple: bool, is_vardecl_block: bool) -> ForInitPlan {
    if is_simple {
        ForInitPlan::Simple
    } else if is_vardecl_block {
        ForInitPlan::HoistVardeclBlock
    } else {
        ForInitPlan::Invalid
    }
}

/// Error string for invalid for-loop initializer.
pub const INVALID_FOR_INITIALIZER_ERROR: &str = "invalid for loop initializer";

/// Checks whether `ForStatement::Make` should replace an unrollable loop with `Nop`.
pub fn for_make_should_replace_with_nop(
    has_unroll_info: bool,
    unroll_count: i32,
    body_is_empty: bool,
) -> bool {
    has_unroll_info && (unroll_count <= 0 || body_is_empty)
}

/// Checks if a nested fuzzer loop exceeds `FUZZER_LOOP_ITERATION_LIMIT`.
pub fn format_fuzzer_loop_limit_error() -> String {
    format!("loop iteration count exceeds fuzzer limit of {FUZZER_LOOP_ITERATION_LIMIT}")
}

/// Formats `ForStatement::description()` byte-for-byte.
pub fn format_for_statement_description(
    init_desc: Option<&str>,
    test_desc: Option<&str>,
    next_desc: Option<&str>,
    body_desc: &str,
) -> String {
    let mut result = String::from("for (");
    match init_desc {
        Some(init) => result.push_str(init),
        None => result.push(';'),
    }
    result.push(' ');
    if let Some(test) = test_desc {
        result.push_str(test);
    }
    result.push_str("; ");
    if let Some(next) = next_desc {
        result.push_str(next);
    }
    result.push_str(") ");
    result.push_str(body_desc);
    result
}

/// Optimization plan for `IfStatement::Make`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IfMakePlan {
    /// Both branches are empty: replace with `ExpressionStatement::Make(test)`.
    ReduceToTestExpression,
    /// Constant true test: replace with true branch (or Nop if `replace_with_nop`).
    FoldTrueBranch { replace_with_nop: bool },
    /// Constant false test: replace with false branch (or Nop if `replace_with_nop`).
    FoldFalseBranch { replace_with_nop: bool },
    /// Keep `IfStatement`, optionally normalizing empty true/false branches.
    BuildIf {
        replace_true_with_nop: bool,
        drop_false: bool,
    },
}

/// Computes `IfStatement::Make` optimization plan (`SkSLIfStatement.cpp`).
pub fn plan_if_make(
    optimize: bool,
    true_is_empty: bool,
    true_is_nop: bool,
    false_present: bool,
    false_is_empty: bool,
    false_is_nop: bool,
    const_bool_test: Option<bool>,
) -> IfMakePlan {
    if !optimize {
        return IfMakePlan::BuildIf {
            replace_true_with_nop: false,
            drop_false: false,
        };
    }

    let eff_false_empty = !false_present || false_is_empty;
    if true_is_empty && eff_false_empty {
        return IfMakePlan::ReduceToTestExpression;
    }

    if let Some(val) = const_bool_test {
        if val {
            let replace_with_nop = true_is_empty && !true_is_nop;
            return IfMakePlan::FoldTrueBranch { replace_with_nop };
        } else {
            let replace_with_nop = !false_present || (eff_false_empty && !false_is_nop);
            return IfMakePlan::FoldFalseBranch { replace_with_nop };
        }
    }

    IfMakePlan::BuildIf {
        replace_true_with_nop: true_is_empty && !true_is_nop,
        drop_false: eff_false_empty,
    }
}

/// Formats `IfStatement::description()` byte-for-byte.
pub fn format_if_statement_description(
    test_desc: &str,
    true_desc: &str,
    false_desc: Option<&str>,
) -> String {
    let mut result = format!("if ({test_desc}) {true_desc}");
    if let Some(f) = false_desc {
        result.push_str(" else ");
        result.push_str(f);
    }
    result
}

/// Formats `SwitchCase::description()` byte-for-byte.
pub fn format_switch_case_description(is_default: bool, value: i64, stmt_desc: &str) -> String {
    if is_default {
        format!("default: \n{stmt_desc}")
    } else {
        format!("case {value}: \n{stmt_desc}")
    }
}

/// Formats `SwitchStatement::description()` byte-for-byte.
pub fn format_switch_statement_description(value_desc: &str, case_block_desc: &str) -> String {
    format!("switch ({value_desc}) {case_block_desc}")
}

/// Descriptor for a switch case label.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SwitchCaseLabel {
    pub is_default: bool,
    pub value: i64,
}

/// Finds indices of all duplicate switch cases in exact source order
/// (`find_duplicate_case_values` in `SkSLSwitchStatement.cpp`).
pub fn find_duplicate_switch_cases(cases: &[SwitchCaseLabel]) -> Vec<usize> {
    let mut duplicates = Vec::new();
    let mut seen_values =
        FxHashSet::with_capacity_and_hasher(cases.len(), FxBuildHasher::default());
    let mut found_default = false;

    for (idx, c) in cases.iter().enumerate() {
        if c.is_default {
            if found_default {
                duplicates.push(idx);
            } else {
                found_default = true;
            }
        } else if !seen_values.insert(c.value) {
            duplicates.push(idx);
        }
    }
    duplicates
}

/// Formats duplicate case error message for `SwitchStatement::Convert`.
pub fn format_duplicate_switch_case_error(is_default: bool, value: i64) -> String {
    if is_default {
        "duplicate default case".to_string()
    } else {
        format!("duplicate case value '{value}'")
    }
}

/// Error string when a switch case value is not a constant integer.
pub const NON_CONSTANT_CASE_ERROR: &str = "case value must be a constant integer";

/// Match result for static switch folding in `SwitchStatement::Make`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwitchStaticMatch {
    /// No case matches and no default case exists: clear case block and return it.
    NoMatchNoDefault,
    /// Matched the case at `index` (either explicit value match or fallback to default).
    MatchedCase(usize),
}

/// Determines which case a constant `switch_value` matches (`SwitchStatement::Make`).
pub fn match_static_switch_case(
    cases: &[SwitchCaseLabel],
    switch_value: i64,
) -> SwitchStaticMatch {
    let mut default_idx: Option<usize> = None;
    for (idx, c) in cases.iter().enumerate() {
        if c.is_default {
            default_idx = Some(idx);
            continue;
        }
        if c.value == switch_value {
            return SwitchStaticMatch::MatchedCase(idx);
        }
    }
    match default_idx {
        Some(idx) => SwitchStaticMatch::MatchedCase(idx),
        None => SwitchStaticMatch::NoMatchNoDefault,
    }
}

/// Computes the fallthrough capture range for `block_for_case` in `SkSLSwitchStatement.cpp`.
/// `conditional_exits[i]` and `unconditional_exits[i]` correspond to cases from `start_index..`.
/// Returns `Some((end_exclusive, remove_break_statements))` or `None` if a conditional exit blocks
/// simplification.
pub fn compute_switch_capture_range(
    start_index: usize,
    conditional_exits: &[bool],
    unconditional_exits: &[bool],
) -> Option<(usize, bool)> {
    debug_assert_eq!(conditional_exits.len(), unconditional_exits.len());
    let mut remove_breaks = false;
    let mut end = start_index;
    for i in start_index..conditional_exits.len() {
        if conditional_exits[i] {
            return None;
        }
        end = i + 1;
        if unconditional_exits[i] {
            remove_breaks = true;
            break;
        }
    }
    Some((end, remove_breaks))
}

/// Validates `DiscardStatement::Convert` (`SkSLDiscardStatement.cpp`).
pub fn validate_discard_statement(program_kind: ProgramKind) -> Result<(), &'static str> {
    if !program_kind.is_fragment() {
        Err("discard statement is only permitted in fragment shaders")
    } else {
        Ok(())
    }
}

/// Plan for `ExpressionStatement::Make`.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExpressionStatementPlan {
    Keep = 0,
    ReturnNop = 1,
    DemoteAssignReadWriteToWrite = 2,
}

/// Computes `ExpressionStatement::Make` optimization plan (`SkSLExpressionStatement.cpp`).
pub fn plan_expression_statement_make(
    optimize: bool,
    has_side_effects: bool,
    is_assign_var_read_write: bool,
) -> ExpressionStatementPlan {
    if !optimize {
        return ExpressionStatementPlan::Keep;
    }
    if !has_side_effects {
        return ExpressionStatementPlan::ReturnNop;
    }
    if is_assign_var_read_write {
        return ExpressionStatementPlan::DemoteAssignReadWriteToWrite;
    }
    ExpressionStatementPlan::Keep
}

/// Formats `ExpressionStatement::description()` byte-for-byte.
pub fn format_expression_statement_description(expr_desc: &str) -> String {
    format!("{expr_desc};")
}
