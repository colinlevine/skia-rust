//! Complete SkSL function inliner decision, cost calculation, return-rewriting,
//! scoping, and candidate filtering engine (`SkSLInliner.cpp`) in safe Rust.

use std::collections::HashMap;

use crate::types::{
    ExpressionKind, OperatorKind, ReturnComplexity, StatementKind, INLINED_STATEMENT_LIMIT,
};

/// Parameter info used by `is_safe_to_inline`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParamInlineInfo {
    pub write_count: i32,
    pub is_out: bool,
    pub is_array: bool,
    pub is_struct: bool,
    pub pad: u8,
}

/// Argument info used by `argument_needs_scratch_variable` and opaque-argument filtering.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArgScratchInfo {
    pub param_read_count: i32,
    pub param_write_count: i32,
    pub arg_is_trivial: bool,
    pub arg_has_side_effects: bool,
    pub pad: [u8; 2],
}

/// Per-candidate cost record used by `filter_candidates_by_cost`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CandidateCostInfo {
    pub func_decl_id: u64,
    pub func_size: i32,
    pub func_usage_count: i32,
    pub is_inline_modifier: bool,
    pub pad: [u8; 7],
}

/// How `inlineStatement` should rewrite a `ReturnStatement`.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReturnInlineAction {
    /// Void return -> replace with `Nop`.
    EmitNop = 0,
    /// `returnComplexity <= kSingleSafeReturn` -> inline return expr into `*resultExpr`, emit `Nop`.
    ReplaceResultExpr = 1,
    /// Assign inlined return expr into `*resultExpr` scratch variable.
    AssignToResultVar = 2,
}

/// How `inlineCall` finalizes `fReplacementExpr`.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallReplacementAction {
    UseResultExpr = 0,
    MakeEmptyExpression = 1,
    ErrorNoReturnValue = 2,
}

/// Exact port of `Inliner::overInlineStatementLimit`.
pub fn over_inline_statement_limit(is_builtin_code: bool, inlined_statement_counter: i32) -> bool {
    !is_builtin_code && inlined_statement_counter >= INLINED_STATEMENT_LIMIT
}

/// Exact port of `Inliner::isSafeToInline`.
pub fn is_safe_to_inline(
    inline_threshold: i32,
    is_builtin_code: bool,
    inlined_statement_counter: i32,
    has_definition: bool,
    is_no_inline: bool,
    return_complexity: ReturnComplexity,
    params: &[ParamInlineInfo],
) -> bool {
    if inline_threshold <= 0 {
        return false;
    }
    if over_inline_statement_limit(is_builtin_code, inlined_statement_counter) {
        return false;
    }
    if !has_definition {
        return false;
    }
    if is_no_inline {
        return false;
    }
    for param in params {
        if (param.is_out || param.is_array || param.is_struct) && param.write_count > 0 {
            return false;
        }
    }
    return_complexity < ReturnComplexity::EarlyReturns
}

/// Exact port of `argument_needs_scratch_variable`.
pub fn argument_needs_scratch_variable(info: &ArgScratchInfo) -> bool {
    if info.param_write_count == 0 {
        let can_inline_directly = if info.param_read_count > 1 {
            info.arg_is_trivial
        } else {
            !info.arg_has_side_effects
        };
        if can_inline_directly {
            return false;
        }
    }
    true
}

/// Exact port of `Inliner::candidateCanBeInlined` (assuming `func_inlinable` was checked/cached).
pub fn candidate_can_be_inlined(func_inlinable: bool, opaque_args: &[ArgScratchInfo]) -> bool {
    if !func_inlinable {
        return false;
    }
    for arg in opaque_args {
        if argument_needs_scratch_variable(arg) {
            return false;
        }
    }
    true
}

/// Exact port of the per-function total-cost filter in `Inliner::buildCandidateList`.
///
/// Writes `true` into `keep_out[i]` if candidate `i` should be kept (inlined), `false` to drop.
pub fn filter_candidates_by_cost(
    candidates: &[CandidateCostInfo],
    inline_threshold: i32,
    keep_out: &mut [bool],
) {
    let n = candidates.len().min(keep_out.len());
    if n == 0 {
        return;
    }
    if inline_threshold == i32::MAX {
        for slot in &mut keep_out[..n] {
            *slot = true;
        }
        return;
    }

    let mut total_cost: HashMap<u64, i32> = HashMap::new();
    for c in &candidates[..n] {
        let entry = total_cost.entry(c.func_decl_id).or_insert(0);
        *entry = entry.saturating_add(c.func_size);
    }

    for i in 0..n {
        let c = &candidates[i];
        let keep = c.is_inline_modifier
            || c.func_usage_count == 1
            || total_cost.get(&c.func_decl_id).copied().unwrap_or(0) <= inline_threshold;
        keep_out[i] = keep;
    }
}

/// Exact port of `inlineCall` return-scratch-variable predicate.
pub fn needs_result_scratch_variable(
    return_complexity: ReturnComplexity,
    return_is_void: bool,
) -> bool {
    return_complexity > ReturnComplexity::SingleSafeReturn && !return_is_void
}

/// Exact port of `inlineStatement` `Statement::Kind::kReturn` action classification.
pub fn classify_return_action(
    has_return_expr: bool,
    return_complexity: ReturnComplexity,
) -> ReturnInlineAction {
    if !has_return_expr {
        ReturnInlineAction::EmitNop
    } else if return_complexity <= ReturnComplexity::SingleSafeReturn {
        ReturnInlineAction::ReplaceResultExpr
    } else {
        ReturnInlineAction::AssignToResultVar
    }
}

/// Exact port of `inlineCall` replacement expression decision.
pub fn classify_call_replacement(
    has_result_expr: bool,
    return_is_void: bool,
) -> CallReplacementAction {
    if has_result_expr {
        CallReplacementAction::UseResultExpr
    } else if return_is_void {
        CallReplacementAction::MakeEmptyExpression
    } else {
        CallReplacementAction::ErrorNoReturnValue
    }
}

/// Exact error message emitted when a non-void inlined function fails to return a value.
pub fn format_missing_return_error(func_name: &str) -> String {
    format!("inliner found non-void function '{func_name}' that fails to return a value on any path")
}

/// Exact port of `expectedStmtCount` in `Inliner::inlineCall`.
pub fn expected_inlined_stmt_count(arg_count: i32, body_child_count: i32) -> i32 {
    1 + arg_count + body_child_count
}

/// Exact port of `Inliner::ensureScopedBlocks` parent eligibility check.
pub fn parent_requires_scoped_block(
    inlined_is_block: bool,
    has_parent: bool,
    parent_stmt_kind: i32,
    parent_is_scopeless_block: bool,
) -> bool {
    if !inlined_is_block || !has_parent {
        return false;
    }
    if parent_is_scopeless_block {
        return true;
    }
    matches!(
        StatementKind::from_i32(parent_stmt_kind),
        Some(StatementKind::If | StatementKind::For | StatementKind::Do)
    )
}

/// Exact port of `find_parent_statement` in `SkSLInliner.cpp`.
///
/// Given a boolean slice where `stack_is_scopeless_block[i]` is true iff stack entry `i`
/// is an unscoped `Block`, returns the index of the nearest parent statement (ignoring the
/// last element which is the enclosing statement itself), or `-1` if none exists.
pub fn find_parent_statement_index(stack_is_scopeless_block: &[bool]) -> i32 {
    if stack_is_scopeless_block.len() < 2 {
        return -1;
    }
    let mut i = stack_is_scopeless_block.len() - 2;
    loop {
        if !stack_is_scopeless_block[i] {
            return i as i32;
        }
        if i == 0 {
            return -1;
        }
        i -= 1;
    }
}

/// Exact port of the short-circuit check in `InlineCandidateAnalyzer::visitExpression` for `kBinary`.
pub fn should_visit_binary_rhs(op: OperatorKind) -> bool {
    op != OperatorKind::LogicalAnd && op != OperatorKind::LogicalOr
}

/// Resolves a statement pointer ID through the inliner's statement-remapping chain.
pub fn resolve_statement_remap(start: u64, keys: &[u64], values: &[u64]) -> u64 {
    let len = keys.len().min(values.len());
    let mut cur = start;
    // Bound iterations to prevent infinite loops on malformed tables.
    for _ in 0..=len {
        let mut found = None;
        for i in 0..len {
            if keys[i] == cur {
                found = Some(values[i]);
                break;
            }
        }
        match found {
            Some(next) if next != cur => cur = next,
            _ => break,
        }
    }
    cur
}

/// Classifies how `InlineCandidateAnalyzer::visitExpression` handles an `ExpressionKind`.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExprCandidateVisitMode {
    Skip = 0,
    Binary = 1,
    ChildCall = 2,
    AnyConstructor = 3,
    FunctionCall = 4,
    Index = 5,
    Postfix = 6,
    Prefix = 7,
    Swizzle = 8,
    Ternary = 9,
    Invalid = 10,
}

pub fn classify_expr_candidate_visit(kind: i32) -> ExprCandidateVisitMode {
    match ExpressionKind::from_i32(kind) {
        Some(
            ExpressionKind::FieldAccess
            | ExpressionKind::FunctionReference
            | ExpressionKind::Literal
            | ExpressionKind::MethodReference
            | ExpressionKind::Setting
            | ExpressionKind::TypeReference
            | ExpressionKind::VariableReference,
        ) => ExprCandidateVisitMode::Skip,
        Some(ExpressionKind::Binary) => ExprCandidateVisitMode::Binary,
        Some(ExpressionKind::ChildCall) => ExprCandidateVisitMode::ChildCall,
        Some(
            ExpressionKind::ConstructorArray
            | ExpressionKind::ConstructorArrayCast
            | ExpressionKind::ConstructorCompound
            | ExpressionKind::ConstructorCompoundCast
            | ExpressionKind::ConstructorDiagonalMatrix
            | ExpressionKind::ConstructorMatrixResize
            | ExpressionKind::ConstructorScalarCast
            | ExpressionKind::ConstructorSplat
            | ExpressionKind::ConstructorStruct,
        ) => ExprCandidateVisitMode::AnyConstructor,
        Some(ExpressionKind::FunctionCall) => ExprCandidateVisitMode::FunctionCall,
        Some(ExpressionKind::Index) => ExprCandidateVisitMode::Index,
        Some(ExpressionKind::Postfix) => ExprCandidateVisitMode::Postfix,
        Some(ExpressionKind::Prefix) => ExprCandidateVisitMode::Prefix,
        Some(ExpressionKind::Swizzle) => ExprCandidateVisitMode::Swizzle,
        Some(ExpressionKind::Ternary) => ExprCandidateVisitMode::Ternary,
        _ => ExprCandidateVisitMode::Invalid,
    }
}
