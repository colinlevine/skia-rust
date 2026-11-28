//! Control-flow analysis passes:
//! - `CanExitWithoutReturningValue` (`SkSLCanExitWithoutReturningValue.cpp`)
//! - `GetLoopControlFlowInfo` (`SkSLGetLoopControlFlowInfo.cpp`)
//! - `SwitchCaseContainsUnconditionalExit` / `SwitchCaseContainsConditionalExit`
//!   (`SkSLSwitchCaseContainsExit.cpp`)
//! - `GetReturnComplexity` (`SkSLGetReturnComplexity.cpp`)
//! - `SymbolTableStackBuilder` action classification (`SkSLSymbolTableStackBuilder.cpp`)

use crate::types::{LoopControlFlowInfo, ReturnComplexity, StatementKind};

/// Compact flat-arena node for statement control-flow analysis.
///
/// Child ordering matches `SkSL::TProgramVisitor::visitStatement`:
/// - `Block`: `block.children()`
/// - `SwitchCase`: `[sc.statement()]`
/// - `Do`: `[d.statement()]`
/// - `For`: `[f.initializer()?, f.statement()]` (body is always the last child)
/// - `If`: `[i.ifTrue(), i.ifFalse()?]` (ifTrue is child 0, optional ifFalse is child 1)
/// - `Switch`: `[sw.caseBlock()]` (where `caseBlock` is a `Block` of `SwitchCase`s)
/// - Leaf statements (`Break`, `Continue`, `Discard`, `Expression`, `Nop`, `Return`,
///   `VarDeclaration`): 0 statement children.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct StmtNode {
    pub kind: i32,
    pub is_scope: bool,
    pub is_default: bool,
    pub _pad: [u8; 2],
    pub first_child: u32,
    pub child_count: u32,
}

impl StmtNode {
    #[inline]
    fn children<'a>(&self, child_indices: &'a [u32]) -> &'a [u32] {
        let start = self.first_child as usize;
        let end = start.saturating_add(self.child_count as usize).min(child_indices.len());
        if start <= end {
            &child_indices[start..end]
        } else {
            &[]
        }
    }
}

// ============================================================================
// 1. CanExitWithoutReturningValue
// ============================================================================

#[derive(Default)]
struct ReturnsOnAllPathsState {
    found_return: bool,
    found_break: bool,
    found_continue: bool,
}

impl ReturnsOnAllPathsState {
    fn visit(&mut self, nodes: &[StmtNode], child_indices: &[u32], idx: u32) -> bool {
        let Some(node) = nodes.get(idx as usize) else {
            return false;
        };
        let Some(kind) = StatementKind::from_raw(node.kind) else {
            return false;
        };
        match kind {
            StatementKind::Return => {
                self.found_return = true;
                true
            }
            StatementKind::Break => {
                self.found_break = true;
                true
            }
            StatementKind::Continue => {
                self.found_continue = true;
                true
            }
            StatementKind::If => {
                let kids = node.children(child_indices);
                let mut true_state = ReturnsOnAllPathsState::default();
                let mut false_state = ReturnsOnAllPathsState::default();
                if let Some(&t) = kids.first() {
                    true_state.visit(nodes, child_indices, t);
                }
                if let Some(&f) = kids.get(1) {
                    false_state.visit(nodes, child_indices, f);
                }
                self.found_break = true_state.found_break || false_state.found_break;
                self.found_continue = true_state.found_continue || false_state.found_continue;
                self.found_return = true_state.found_return && false_state.found_return;
                self.found_break || self.found_continue || self.found_return
            }
            StatementKind::For => {
                // Visit only the loop body (the last child of `For`).
                let kids = node.children(child_indices);
                let mut for_state = ReturnsOnAllPathsState::default();
                if let Some(&body) = kids.last() {
                    for_state.visit(nodes, child_indices, body);
                }
                // Breaks/continues only exit the loop, not the function.
                self.found_return = for_state.found_return;
                self.found_return
            }
            StatementKind::Do => {
                let kids = node.children(child_indices);
                let mut do_state = ReturnsOnAllPathsState::default();
                if let Some(&body) = kids.first() {
                    do_state.visit(nodes, child_indices, body);
                }
                self.found_return = do_state.found_return;
                self.found_return
            }
            StatementKind::Block | StatementKind::SwitchCase => {
                for &child in node.children(child_indices) {
                    if self.visit(nodes, child_indices, child) {
                        return true;
                    }
                }
                false
            }
            StatementKind::Switch => {
                // Switch has its caseBlock (a Block containing SwitchCase children) as child 0.
                let mut found_default = false;
                let mut fell_through = false;
                let cases = node
                    .children(child_indices)
                    .first()
                    .and_then(|&cb| nodes.get(cb as usize))
                    .map(|cb_node| cb_node.children(child_indices))
                    .unwrap_or(&[]);

                for &case_idx in cases {
                    let Some(sc) = nodes.get(case_idx as usize) else {
                        continue;
                    };
                    if sc.is_default {
                        found_default = true;
                    }
                    let mut case_state = ReturnsOnAllPathsState::default();
                    case_state.visit(nodes, child_indices, case_idx);

                    if case_state.found_continue {
                        self.found_continue = true;
                        return false;
                    }
                    if case_state.found_break {
                        return false;
                    }
                    fell_through = !case_state.found_return;
                }

                if fell_through || !found_default {
                    return false;
                }

                self.found_return = true;
                true
            }
            StatementKind::Discard
            | StatementKind::Expression
            | StatementKind::Nop
            | StatementKind::VarDeclaration => false,
        }
    }
}

/// Port of `SkSL::Analysis::CanExitWithoutReturningValue`.
pub fn can_exit_without_returning_value(
    return_type_is_void: bool,
    nodes: &[StmtNode],
    child_indices: &[u32],
    root: u32,
) -> bool {
    if return_type_is_void {
        return false;
    }
    let mut state = ReturnsOnAllPathsState::default();
    state.visit(nodes, child_indices, root);
    !state.found_return
}

// ============================================================================
// 2. GetLoopControlFlowInfo
// ============================================================================

struct LoopControlFlowVisitor {
    result: LoopControlFlowInfo,
    depth: i32,
}

impl LoopControlFlowVisitor {
    fn visit(&mut self, nodes: &[StmtNode], child_indices: &[u32], idx: u32) -> bool {
        let Some(node) = nodes.get(idx as usize) else {
            return false;
        };
        let Some(kind) = StatementKind::from_raw(node.kind) else {
            return false;
        };
        match kind {
            StatementKind::Continue => {
                self.result.has_continue |= self.depth == 0;
            }
            StatementKind::Break => {
                self.result.has_break |= self.depth == 0;
            }
            StatementKind::Return => {
                self.result.has_return = true;
            }
            StatementKind::For | StatementKind::Do | StatementKind::Switch => {
                self.depth += 1;
                let done = self.visit_children(nodes, child_indices, node);
                self.depth -= 1;
                return done;
            }
            _ => {
                return self.visit_children(nodes, child_indices, node);
            }
        }
        self.result.has_continue && self.result.has_break && self.result.has_return
    }

    fn visit_children(&mut self, nodes: &[StmtNode], child_indices: &[u32], node: &StmtNode) -> bool {
        for &child in node.children(child_indices) {
            if self.visit(nodes, child_indices, child) {
                return true;
            }
        }
        false
    }
}

/// Port of `SkSL::Analysis::GetLoopControlFlowInfo`.
pub fn get_loop_control_flow_info(
    nodes: &[StmtNode],
    child_indices: &[u32],
    root: u32,
) -> LoopControlFlowInfo {
    let mut visitor = LoopControlFlowVisitor {
        result: LoopControlFlowInfo::default(),
        depth: 0,
    };
    visitor.visit(nodes, child_indices, root);
    visitor.result
}

// ============================================================================
// 3. SwitchCaseContainsUnconditionalExit / SwitchCaseContainsConditionalExit
// ============================================================================

struct SwitchCaseExitVisitor {
    conditional_exits: bool,
    in_conditional: i32,
    in_loop: i32,
    in_switch: i32,
}

impl SwitchCaseExitVisitor {
    fn visit(&mut self, nodes: &[StmtNode], child_indices: &[u32], idx: u32) -> bool {
        let Some(node) = nodes.get(idx as usize) else {
            return false;
        };
        let Some(kind) = StatementKind::from_raw(node.kind) else {
            return false;
        };
        match kind {
            StatementKind::Block | StatementKind::SwitchCase => {
                self.visit_children(nodes, child_indices, node)
            }
            StatementKind::Return => {
                if self.conditional_exits {
                    self.in_conditional != 0
                } else {
                    self.in_conditional == 0
                }
            }
            StatementKind::Continue => {
                self.in_loop == 0
                    && if self.conditional_exits {
                        self.in_conditional != 0
                    } else {
                        self.in_conditional == 0
                    }
            }
            StatementKind::Break => {
                self.in_loop == 0
                    && self.in_switch == 0
                    && if self.conditional_exits {
                        self.in_conditional != 0
                    } else {
                        self.in_conditional == 0
                    }
            }
            StatementKind::If => {
                self.in_conditional += 1;
                let res = self.visit_children(nodes, child_indices, node);
                self.in_conditional -= 1;
                res
            }
            StatementKind::For | StatementKind::Do => {
                self.in_conditional += 1;
                self.in_loop += 1;
                let res = self.visit_children(nodes, child_indices, node);
                self.in_loop -= 1;
                self.in_conditional -= 1;
                res
            }
            StatementKind::Switch => {
                self.in_switch += 1;
                let res = self.visit_children(nodes, child_indices, node);
                self.in_switch -= 1;
                res
            }
            _ => false,
        }
    }

    fn visit_children(&mut self, nodes: &[StmtNode], child_indices: &[u32], node: &StmtNode) -> bool {
        for &child in node.children(child_indices) {
            if self.visit(nodes, child_indices, child) {
                return true;
            }
        }
        false
    }
}

/// Port of `SkSL::Analysis::SwitchCaseContainsUnconditionalExit` (`conditional_exits = false`)
/// and `SkSL::Analysis::SwitchCaseContainsConditionalExit` (`conditional_exits = true`).
pub fn switch_case_contains_exit(
    nodes: &[StmtNode],
    child_indices: &[u32],
    root: u32,
    conditional_exits: bool,
) -> bool {
    let mut visitor = SwitchCaseExitVisitor {
        conditional_exits,
        in_conditional: 0,
        in_loop: 0,
        in_switch: 0,
    };
    visitor.visit(nodes, child_indices, root)
}

// ============================================================================
// 4. GetReturnComplexity
// ============================================================================

fn count_returns_at_end_of_control_flow(
    nodes: &[StmtNode],
    child_indices: &[u32],
    root: u32,
) -> i32 {
    fn visit(nodes: &[StmtNode], child_indices: &[u32], idx: u32, num_returns: &mut i32) -> bool {
        let Some(node) = nodes.get(idx as usize) else {
            return false;
        };
        let Some(kind) = StatementKind::from_raw(node.kind) else {
            return false;
        };
        match kind {
            StatementKind::Block => {
                // Check only the last statement of a block.
                match node.children(child_indices).last() {
                    Some(&last) => visit(nodes, child_indices, last, num_returns),
                    None => false,
                }
            }
            StatementKind::Switch | StatementKind::Do | StatementKind::For => {
                // Don't introspect switches or loop structures at all.
                false
            }
            StatementKind::Return => {
                *num_returns += 1;
                false
            }
            _ => {
                for &child in node.children(child_indices) {
                    if visit(nodes, child_indices, child, num_returns) {
                        return true;
                    }
                }
                false
            }
        }
    }

    let mut num_returns = 0;
    visit(nodes, child_indices, root, &mut num_returns);
    num_returns
}

struct CountReturnsWithLimit {
    num_returns: i32,
    deepest_return: i32,
    limit: i32,
    scoped_block_depth: i32,
    variables_in_blocks: bool,
}

impl CountReturnsWithLimit {
    fn visit(&mut self, nodes: &[StmtNode], child_indices: &[u32], idx: u32) -> bool {
        let Some(node) = nodes.get(idx as usize) else {
            return false;
        };
        let Some(kind) = StatementKind::from_raw(node.kind) else {
            return false;
        };
        match kind {
            StatementKind::Return => {
                self.num_returns += 1;
                if self.scoped_block_depth > self.deepest_return {
                    self.deepest_return = self.scoped_block_depth;
                }
                self.num_returns >= self.limit
            }
            StatementKind::VarDeclaration => {
                if self.scoped_block_depth > 1 {
                    self.variables_in_blocks = true;
                }
                false
            }
            StatementKind::Block => {
                let depth_inc = if node.is_scope { 1 } else { 0 };
                self.scoped_block_depth += depth_inc;
                let mut result = false;
                for &child in node.children(child_indices) {
                    if self.visit(nodes, child_indices, child) {
                        result = true;
                        break;
                    }
                }
                self.scoped_block_depth -= depth_inc;
                if self.num_returns == 0 && self.scoped_block_depth <= 1 {
                    self.variables_in_blocks = false;
                }
                result
            }
            _ => {
                for &child in node.children(child_indices) {
                    if self.visit(nodes, child_indices, child) {
                        return true;
                    }
                }
                false
            }
        }
    }
}

/// Port of `SkSL::Analysis::GetReturnComplexity`.
pub fn get_return_complexity(
    nodes: &[StmtNode],
    child_indices: &[u32],
    root: u32,
) -> ReturnComplexity {
    let returns_at_end = count_returns_at_end_of_control_flow(nodes, child_indices, root);
    let mut counter = CountReturnsWithLimit {
        num_returns: 0,
        deepest_return: 0,
        limit: returns_at_end + 1,
        scoped_block_depth: 0,
        variables_in_blocks: false,
    };
    counter.visit(nodes, child_indices, root);

    if counter.num_returns > returns_at_end {
        return ReturnComplexity::EarlyReturns;
    }
    if counter.num_returns > 1 {
        return ReturnComplexity::ScopedReturns;
    }
    if counter.variables_in_blocks && counter.deepest_return > 1 {
        return ReturnComplexity::ScopedReturns;
    }
    ReturnComplexity::SingleSafeReturn
}

// ============================================================================
// 5. SymbolTableStackBuilder action
// ============================================================================

/// Which symbol table source a statement provides for `SymbolTableStackBuilder`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SymbolTableStackAction {
    None = 0,
    PushBlock = 1,
    PushFor = 2,
}

/// Port of `SymbolTableStackBuilder` statement classification.
pub fn symbol_table_stack_action(stmt_kind: i32) -> SymbolTableStackAction {
    match StatementKind::from_raw(stmt_kind) {
        Some(StatementKind::Block) => SymbolTableStackAction::PushBlock,
        Some(StatementKind::For) => SymbolTableStackAction::PushFor,
        _ => SymbolTableStackAction::None,
    }
}
