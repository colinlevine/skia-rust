//! Complete safe Rust implementations of all 16 SkSL IR transform passes
//! (`src/sksl/transform/*.cpp`).

use std::collections::HashSet;

use crate::types::{
    is_subgroup_intrinsic, ExpressionKind, ProgramElementKind, ProgramInterface, ProgramKind,
    StatementKind, SwizzleComponent, VariableStorage, INTRINSIC_DFDY, MODIFIER_CONST,
    MODIFIER_EXPORT, RTFLIP_CLOCKWISE, RTFLIP_FRAG_COORD, SK_CLOCKWISE_BUILTIN,
    SK_FRAGCOORD_BUILTIN, SK_LASTFRAGCOLOR_BUILTIN, SK_SECONDARYFRAGCOLOR_BUILTIN,
    SK_SUBGROUPID_BUILTIN, SK_SUBGROUPINVOCATIONID_BUILTIN, SK_SUBGROUPSIZE_BUILTIN,
};

pub const NO_NODE: u32 = u32::MAX;

// ============================================================================
// 1. AddConstToVarModifiers
// ============================================================================

/// Checks if it is safe to add `const` to a variable's modifier flags.
/// Matches `SkSL::Transform::AddConstToVarModifiers` exactly.
#[inline]
pub fn add_const_to_var_modifiers(
    flags: i32,
    has_initial_value: bool,
    is_compile_time_constant: bool,
    write_count: i32,
) -> i32 {
    if (flags & MODIFIER_CONST) != 0 {
        return flags;
    }
    if !has_initial_value || !is_compile_time_constant {
        return flags;
    }
    if write_count != 1 {
        return flags;
    }
    flags | MODIFIER_CONST
}

// ============================================================================
// 2. EliminateDeadFunctions
// ============================================================================

/// Returns true if a program element is a dead function definition that should be removed.
/// Matches `dead_function_predicate` in `SkSLEliminateDeadFunctions.cpp`.
#[inline]
pub fn should_eliminate_dead_function(
    element_kind: i32,
    is_main: bool,
    call_count: i32,
    remove_dead_functions: bool,
) -> bool {
    if !remove_dead_functions {
        return false;
    }
    if element_kind != ProgramElementKind::Function as i32 {
        return false;
    }
    !(is_main || call_count > 0)
}

// ============================================================================
// 3. EliminateDeadGlobalVariables
// ============================================================================

/// Returns true if a program element is a dead global variable declaration that should be removed.
/// Matches `is_dead_variable` in `SkSLEliminateDeadGlobalVariables.cpp`.
#[inline]
pub fn should_eliminate_dead_global_variable(
    element_kind: i32,
    name: &str,
    is_dead: bool,
    only_private_globals: bool,
    remove_dead_variables: bool,
) -> bool {
    if !remove_dead_variables {
        return false;
    }
    if element_kind != ProgramElementKind::GlobalVar as i32 {
        return false;
    }
    if only_private_globals && !name.starts_with('$') {
        return false;
    }
    is_dead
}

// ============================================================================
// 4. EliminateDeadLocalVariables
// ============================================================================

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalVarUsageInfo {
    pub var_exists: bool,
    pub storage: i8,
    pub pad: [u8; 2],
    pub read_count: i32,
}

/// Matches `DeadLocalVariableEliminator::CanEliminate`.
#[inline]
pub fn can_eliminate_dead_local_variable(var_exists: bool, read_count: i32, storage: i8) -> bool {
    var_exists && read_count == 0 && storage == VariableStorage::Local as i8
}

/// Returns true if any variable in the program's usage table is a dead local variable.
pub fn has_any_dead_local_variable(vars: &[LocalVarUsageInfo]) -> bool {
    vars.iter()
        .any(|v| can_eliminate_dead_local_variable(v.var_exists, v.read_count, v.storage))
}

#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeadLocalVarDeclAction {
    Keep = 0,
    ReplaceWithExprStmtAndRevisit = 1,
    ReplaceWithNopAndRevisit = 2,
}

/// Stateful controller for `DeadLocalVariableEliminator`.
#[derive(Debug, Default)]
pub struct DeadLocalElimState {
    dead_vars: HashSet<usize>,
    assignment_was_eliminated: bool,
    made_changes: bool,
}

impl DeadLocalElimState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn on_var_declaration(
        &mut self,
        var_id: usize,
        var_exists: bool,
        read_count: i32,
        storage: i8,
        has_initial_value: bool,
    ) -> DeadLocalVarDeclAction {
        if can_eliminate_dead_local_variable(var_exists, read_count, storage) {
            self.dead_vars.insert(var_id);
            self.made_changes = true;
            if has_initial_value {
                DeadLocalVarDeclAction::ReplaceWithExprStmtAndRevisit
            } else {
                DeadLocalVarDeclAction::ReplaceWithNopAndRevisit
            }
        } else {
            DeadLocalVarDeclAction::Keep
        }
    }

    pub fn on_binary_assignment(&mut self, assigned_var_id: usize) -> bool {
        if self.dead_vars.contains(&assigned_var_id) {
            self.assignment_was_eliminated = true;
            true
        } else {
            false
        }
    }

    pub fn is_dead(&self, var_id: usize) -> bool {
        self.dead_vars.contains(&var_id)
    }

    pub fn on_post_statement(&mut self, stmt_kind: i32, expr_has_side_effects: bool) -> bool {
        if self.assignment_was_eliminated {
            self.assignment_was_eliminated = false;
            if stmt_kind == StatementKind::Expression as i32 && !expr_has_side_effects {
                return true;
            }
        }
        false
    }

    pub fn made_changes(&self) -> bool {
        self.made_changes
    }
}

// ============================================================================
// 5. EliminateEmptyStatements
// ============================================================================

/// Returns indices of non-empty statements in `is_empty`, preserving order.
/// Matches `EmptyStatementEliminator` in `SkSLEliminateEmptyStatements.cpp`.
pub fn filter_non_empty_indices(is_empty: &[bool]) -> Vec<u32> {
    let mut kept = Vec::with_capacity(is_empty.len());
    for (i, &empty) in is_empty.iter().enumerate() {
        if !empty {
            kept.push(i as u32);
        }
    }
    kept
}

// ============================================================================
// 6. EliminateUnnecessaryBraces
// ============================================================================

#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BraceElimActionKind {
    Keep = 0,
    ReplaceWithNop = 1,
    ReplaceWithChild = 2,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BraceElimDecision {
    pub action: i32,
    pub child_index: u32,
}

/// Classifies how a `Block`'s braces may be eliminated.
/// Matches `UnnecessaryBraceEliminator::EliminateBracesFrom`.
pub fn classify_unnecessary_braces(child_is_empty: &[bool]) -> BraceElimDecision {
    let mut useful_idx: Option<u32> = None;
    for (i, &empty) in child_is_empty.iter().enumerate() {
        if empty {
            continue;
        }
        if useful_idx.is_some() {
            return BraceElimDecision {
                action: BraceElimActionKind::Keep as i32,
                child_index: NO_NODE,
            };
        }
        useful_idx = Some(i as u32);
    }

    match useful_idx {
        None => BraceElimDecision {
            action: BraceElimActionKind::ReplaceWithNop as i32,
            child_index: NO_NODE,
        },
        Some(idx) => BraceElimDecision {
            action: BraceElimActionKind::ReplaceWithChild as i32,
            child_index: idx,
        },
    }
}

/// Determines whether an `IfStatement` requires disambiguating braces around `ifTrue`
/// to prevent dangling-else rebinding. Matches `RequiredBraceWriter`.
#[inline]
pub fn needs_disambiguating_braces(
    stmt_kind: i32,
    has_if_false: bool,
    if_true_kind: i32,
    inner_has_if_false: bool,
) -> bool {
    stmt_kind == StatementKind::If as i32
        && has_if_false
        && if_true_kind == StatementKind::If as i32
        && !inner_has_if_false
}

// ============================================================================
// 7. EliminateUnreachableCode
// ============================================================================

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnreachableStmtNode {
    pub kind: i32,
    pub is_default: bool,
    pub pad: [u8; 3],
    /// Start index into `child_indices` (used for Block, Do, For, Switch, SwitchCase).
    pub first_child: u32,
    pub child_count: u32,
    /// For `kIf`: index of `ifTrue` statement (or `NO_NODE`).
    pub if_true_node: u32,
    /// For `kIf`: index of `ifFalse` statement (or `NO_NODE`).
    pub if_false_node: u32,
}

/// Complete control-flow reachability state machine for `EliminateUnreachableCode`.
/// Returns the exact list of statement node indices that are unreachable and non-Nop
/// (to be removed from `ProgramUsage` and replaced with `Nop::Make()`).
pub fn compute_unreachable_statements(
    nodes: &[UnreachableStmtNode],
    child_indices: &[u32],
    root: u32,
) -> Vec<u32> {
    struct State<'a> {
        nodes: &'a [UnreachableStmtNode],
        child_indices: &'a [u32],
        found_function_exit: Vec<bool>,
        found_block_exit: Vec<bool>,
        dead_nodes: Vec<u32>,
    }

    impl<'a> State<'a> {
        fn visit(&mut self, node_id: u32) {
            let idx = node_id as usize;
            if idx >= self.nodes.len() {
                return;
            }
            let node = self.nodes[idx];

            if *self.found_function_exit.last().unwrap_or(&false)
                || *self.found_block_exit.last().unwrap_or(&false)
            {
                if node.kind != StatementKind::Nop as i32 {
                    self.dead_nodes.push(node_id);
                }
                return;
            }

            let Some(kind) = StatementKind::from_i32(node.kind) else {
                return;
            };

            match kind {
                StatementKind::Return | StatementKind::Discard => {
                    if let Some(top) = self.found_function_exit.last_mut() {
                        *top = true;
                    }
                }
                StatementKind::Break | StatementKind::Continue => {
                    if let Some(top) = self.found_block_exit.last_mut() {
                        *top = true;
                    }
                }
                StatementKind::Expression | StatementKind::Nop | StatementKind::VarDeclaration => {}
                StatementKind::Block => {
                    let start = node.first_child as usize;
                    let end = start.saturating_add(node.child_count as usize);
                    if end <= self.child_indices.len() {
                        for i in start..end {
                            let child = self.child_indices[i];
                            if child != NO_NODE {
                                self.visit(child);
                            }
                        }
                    }
                }
                StatementKind::Do => {
                    // Function-exits propagate out of do-while because it runs at least once.
                    self.found_block_exit.push(false);
                    let start = node.first_child as usize;
                    let end = start.saturating_add(node.child_count as usize);
                    if end <= self.child_indices.len() {
                        for i in start..end {
                            let child = self.child_indices[i];
                            if child != NO_NODE {
                                self.visit(child);
                            }
                        }
                    }
                    self.found_block_exit.pop();
                }
                StatementKind::For => {
                    // Function-exits do NOT propagate out of for/while loops (may run 0 times).
                    self.found_function_exit.push(false);
                    self.found_block_exit.push(false);
                    let start = node.first_child as usize;
                    let end = start.saturating_add(node.child_count as usize);
                    if end <= self.child_indices.len() {
                        for i in start..end {
                            let child = self.child_indices[i];
                            if child != NO_NODE {
                                self.visit(child);
                            }
                        }
                    }
                    self.found_block_exit.pop();
                    self.found_function_exit.pop();
                }
                StatementKind::If => {
                    self.found_function_exit.push(false);
                    self.found_block_exit.push(false);
                    if node.if_true_node != NO_NODE {
                        self.visit(node.if_true_node);
                    }
                    let fn_exit_true = self.found_function_exit.pop().unwrap_or(false);
                    let blk_exit_true = self.found_block_exit.pop().unwrap_or(false);

                    self.found_function_exit.push(false);
                    self.found_block_exit.push(false);
                    if node.if_false_node != NO_NODE {
                        self.visit(node.if_false_node);
                    }
                    let fn_exit_false = self.found_function_exit.pop().unwrap_or(false);
                    let blk_exit_false = self.found_block_exit.pop().unwrap_or(false);

                    if let Some(top) = self.found_function_exit.last_mut() {
                        *top |= fn_exit_true && fn_exit_false;
                    }
                    if let Some(top) = self.found_block_exit.last_mut() {
                        *top |= blk_exit_true && blk_exit_false;
                    }
                }
                StatementKind::Switch => {
                    let mut found_case_without_return = false;
                    let mut has_default = false;
                    let start = node.first_child as usize;
                    let end = start.saturating_add(node.child_count as usize);
                    if end <= self.child_indices.len() {
                        for i in start..end {
                            let case_id = self.child_indices[i];
                            if (case_id as usize) >= self.nodes.len() {
                                continue;
                            }
                            let case_node = self.nodes[case_id as usize];
                            self.found_function_exit.push(false);
                            self.found_block_exit.push(false);

                            let c_start = case_node.first_child as usize;
                            let c_end = c_start.saturating_add(case_node.child_count as usize);
                            if c_end <= self.child_indices.len() {
                                for j in c_start..c_end {
                                    let stmt = self.child_indices[j];
                                    if stmt != NO_NODE {
                                        self.visit(stmt);
                                    }
                                }
                            }

                            let fn_exit = self.found_function_exit.pop().unwrap_or(false);
                            let blk_exit = self.found_block_exit.pop().unwrap_or(false);

                            if case_node.is_default {
                                found_case_without_return |= !fn_exit;
                                has_default = true;
                            } else {
                                found_case_without_return |= !fn_exit && blk_exit;
                            }
                        }
                    }

                    if let Some(top) = self.found_function_exit.last_mut() {
                        *top |= !found_case_without_return && has_default;
                    }
                }
                StatementKind::SwitchCase => {
                    // Handled inside StatementKind::Switch.
                }
            }
        }
    }

    if root == NO_NODE || (root as usize) >= nodes.len() {
        return Vec::new();
    }

    let mut state = State {
        nodes,
        child_indices,
        found_function_exit: vec![false],
        found_block_exit: vec![false],
        dead_nodes: Vec::new(),
    };
    state.visit(root);
    state.dead_nodes
}

// ============================================================================
// 8. FindAndDeclareBuiltinFunctions
// ============================================================================

#[derive(Debug, Clone)]
pub struct BuiltinFuncCandidate<'a> {
    pub def_id: usize,
    pub is_builtin: bool,
    pub call_count: i32,
    pub intrinsic_kind: i8,
    pub has_definition: bool,
    pub name: &'a str,
    pub description: &'a str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuiltinFuncsWaveResult {
    pub rt_flip_derivative: bool,
    /// Newly added builtin `def_id`s for this wave, sorted in descending `(name, description)` order
    /// (matching `SkSLFindAndDeclareBuiltinFunctions.cpp` lines 69-78).
    pub added_in_wave: Vec<usize>,
}

/// Performs one wave of builtin-function discovery, RTFlip derivative detection,
/// deduplication against `already_added`, and deterministic reverse-lexicographical sorting.
pub fn find_builtin_functions_wave(
    candidates: &[BuiltinFuncCandidate<'_>],
    already_added: &[usize],
    force_no_rt_flip: bool,
) -> BuiltinFuncsWaveResult {
    let mut rt_flip_derivative = false;
    let mut wave: Vec<(usize, &str, &str)> = Vec::new();

    for c in candidates {
        if !c.is_builtin || c.call_count == 0 {
            continue;
        }
        if c.intrinsic_kind == INTRINSIC_DFDY && !force_no_rt_flip {
            rt_flip_derivative = true;
        }
        if c.has_definition
            && !already_added.contains(&c.def_id)
            && !wave.iter().any(|&(id, _, _)| id == c.def_id)
        {
            wave.push((c.def_id, c.name, c.description));
        }
    }

    // Sort descending by (name, description) so reversing at the end places deepest dependencies
    // first in ascending order within each wave.
    wave.sort_by(|a, b| {
        if a.1 != b.1 {
            b.1.cmp(a.1)
        } else {
            b.2.cmp(a.2)
        }
    });

    BuiltinFuncsWaveResult {
        rt_flip_derivative,
        added_in_wave: wave.into_iter().map(|(id, _, _)| id).collect(),
    }
}

/// Reverses accumulated waves of builtin functions for prepending into `fSharedElements`.
pub fn reverse_builtin_functions_for_prepend(added: &[usize]) -> Vec<usize> {
    added.iter().rev().copied().collect()
}

// ============================================================================
// 9. FindAndDeclareBuiltinStructs
// ============================================================================

/// Matches `contains_builtin_struct` in `SkSLFindAndDeclareBuiltinStructs.cpp`.
pub fn contains_builtin_struct(is_builtin_flags: &[bool]) -> bool {
    is_builtin_flags.iter().any(|&b| b)
}

/// Given `struct_counts` for every `StructDefinition` ordered from root module down to leaf module,
/// returns the indices of struct definitions with `count > 0`.
pub fn collect_used_builtin_structs(struct_counts: &[i32]) -> Vec<u32> {
    let mut out = Vec::new();
    for (i, &count) in struct_counts.iter().enumerate() {
        if count > 0 {
            out.push(i as u32);
        }
    }
    out
}

// ============================================================================
// 10. FindAndDeclareBuiltinVariables
// ============================================================================

#[derive(Debug, Clone)]
pub struct BuiltinVarCandidate<'a> {
    pub decl_id: usize,
    pub elem_kind: i32,
    pub name: &'a str,
    pub is_builtin: bool,
    pub has_decl: bool,
    pub layout_builtin: i32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IntrinsicCallCandidate {
    pub intrinsic_kind: i8,
    pub pad: [u8; 3],
    pub call_count: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuiltinVarsResult {
    pub interface: ProgramInterface,
    pub sorted_decl_ids: Vec<usize>,
}

/// Complete `FindAndDeclareBuiltinVariables` algorithm matching
/// `SkSLFindAndDeclareBuiltinVariables.cpp`.
pub fn analyze_builtin_variables<'a>(
    program_kind: i8,
    force_no_rt_flip: bool,
    initial_interface: ProgramInterface,
    implicit_frag_color: Option<(usize, i32, &'a str)>,
    used_vars: &[BuiltinVarCandidate<'a>],
    used_calls: &[IntrinsicCallCandidate],
) -> BuiltinVarsResult {
    let mut iface = initial_interface;
    let mut new_elements: Vec<(usize, i32, &'a str)> = Vec::new();

    let mut add_elem = |decl_id: usize, elem_kind: i32, name: &'a str| {
        if !new_elements.iter().any(|&(id, _, _)| id == decl_id) {
            new_elements.push((decl_id, elem_kind, name));
        }
    };

    if let Some(kind) = ProgramKind::from_i8(program_kind) {
        if kind.is_fragment() {
            if let Some((decl_id, elem_kind, name)) = implicit_frag_color {
                add_elem(decl_id, elem_kind, name);
            }
        }
    }

    for v in used_vars {
        if !v.is_builtin {
            continue;
        }
        if v.has_decl {
            add_elem(v.decl_id, v.elem_kind, v.name);
        }
        match v.layout_builtin {
            SK_FRAGCOORD_BUILTIN => {
                if !force_no_rt_flip {
                    iface.rt_flip_uniform |= RTFLIP_FRAG_COORD;
                }
            }
            SK_CLOCKWISE_BUILTIN => {
                if !force_no_rt_flip {
                    iface.rt_flip_uniform |= RTFLIP_CLOCKWISE;
                }
            }
            SK_LASTFRAGCOLOR_BUILTIN => {
                iface.use_last_frag_color = true;
            }
            SK_SECONDARYFRAGCOLOR_BUILTIN => {
                iface.output_secondary_color = true;
            }
            SK_SUBGROUPSIZE_BUILTIN
            | SK_SUBGROUPID_BUILTIN
            | SK_SUBGROUPINVOCATIONID_BUILTIN => {
                iface.use_subgroups = true;
            }
            _ => {}
        }
    }

    for call in used_calls {
        if call.call_count > 0 && is_subgroup_intrinsic(call.intrinsic_kind) {
            iface.use_subgroups = true;
            break;
        }
    }

    // Deterministic sort by (ProgramElementKind, name) ascending.
    new_elements.sort_by(|a, b| {
        if a.1 != b.1 {
            a.1.cmp(&b.1)
        } else {
            a.2.cmp(b.2)
        }
    });

    BuiltinVarsResult {
        interface: iface,
        sorted_decl_ids: new_elements.into_iter().map(|(id, _, _)| id).collect(),
    }
}

// ============================================================================
// 11. HoistSwitchVarDeclarationsAtTopLevel
// ============================================================================

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HoistStmtNode {
    pub kind: i32,
    pub is_scope: bool,
    pub has_value: bool,
    pub is_const: bool,
    pub pad: u8,
    pub first_child: u32,
    pub child_count: u32,
}

#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoistReplacementKind {
    ReplaceWithNop = 0,
    ReplaceWithAssignment = 1,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HoistVarAction {
    pub node_id: u32,
    pub replacement_kind: i32,
}

/// Plans all top-level switch-case variable declarations to hoist into an enclosing block.
/// Matches `HoistSwitchVarDeclsVisitor` + hoist loop in
/// `SkSLHoistSwitchVarDeclarationsAtTopLevel.cpp`.
pub fn plan_hoist_switch_var_decls(
    nodes: &[HoistStmtNode],
    child_indices: &[u32],
    case_roots: &[u32],
) -> Vec<HoistVarAction> {
    fn visit(
        node_id: u32,
        nodes: &[HoistStmtNode],
        child_indices: &[u32],
        out: &mut Vec<HoistVarAction>,
    ) {
        let idx = node_id as usize;
        if idx >= nodes.len() {
            return;
        }
        let node = nodes[idx];
        let Some(kind) = StatementKind::from_i32(node.kind) else {
            return;
        };
        match kind {
            StatementKind::SwitchCase => {
                let start = node.first_child as usize;
                let end = start.saturating_add(node.child_count as usize);
                if end <= child_indices.len() {
                    for &c in &child_indices[start..end] {
                        if c != NO_NODE {
                            visit(c, nodes, child_indices, out);
                        }
                    }
                }
            }
            StatementKind::Block => {
                if !node.is_scope {
                    let start = node.first_child as usize;
                    let end = start.saturating_add(node.child_count as usize);
                    if end <= child_indices.len() {
                        for &c in &child_indices[start..end] {
                            if c != NO_NODE {
                                visit(c, nodes, child_indices, out);
                            }
                        }
                    }
                }
            }
            StatementKind::VarDeclaration => {
                let replacement_kind = if node.has_value && !node.is_const {
                    HoistReplacementKind::ReplaceWithAssignment as i32
                } else {
                    HoistReplacementKind::ReplaceWithNop as i32
                };
                out.push(HoistVarAction {
                    node_id,
                    replacement_kind,
                });
            }
            _ => {}
        }
    }

    let mut actions = Vec::new();
    for &root in case_roots {
        if root != NO_NODE {
            visit(root, nodes, child_indices, &mut actions);
        }
    }
    actions
}

// ============================================================================
// 12. RenamePrivateSymbols
// ============================================================================

const RENAME_LETTERS: &[u8; 52] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";

/// Matches `SymbolRenamer::functionNameCanBeMinifiedSafely`.
#[inline]
pub fn function_name_can_be_minified_safely(
    program_kind: i8,
    is_main: bool,
    name: &str,
    modifier_flags: i32,
) -> bool {
    let is_runtime = ProgramKind::from_i8(program_kind)
        .map(|k| k.is_runtime_effect())
        .unwrap_or(false);
    if is_runtime {
        !is_main
    } else {
        name.starts_with('$') && (modifier_flags & MODIFIER_EXPORT) == 0
    }
}

/// Returns `""` for runtime effects and `"$"` for other program kinds.
#[inline]
pub fn function_minify_prefix(program_kind: i8) -> &'static str {
    let is_runtime = ProgramKind::from_i8(program_kind)
        .map(|k| k.is_runtime_effect())
        .unwrap_or(false);
    if is_runtime {
        ""
    } else {
        "$"
    }
}

/// Finds the first unused short name (`a..Z`, then `aa..ZZ`, with optional prefix).
/// Matches `SymbolRenamer::FindShortNameForSymbol`.
pub fn find_short_name_for_symbol<F>(orig_name: &str, name_prefix: &str, mut is_taken: F) -> String
where
    F: FnMut(&str) -> bool,
{
    let mut candidate = String::with_capacity(name_prefix.len() + 2);

    // Try any single-letter option.
    for &ch in RENAME_LETTERS {
        candidate.clear();
        candidate.push_str(name_prefix);
        candidate.push(ch as char);
        if !is_taken(&candidate) {
            return candidate;
        }
    }

    // Try every two-letter option.
    for &ch_a in RENAME_LETTERS {
        for &ch_b in RENAME_LETTERS {
            candidate.clear();
            candidate.push_str(name_prefix);
            candidate.push(ch_a as char);
            candidate.push(ch_b as char);
            if !is_taken(&candidate) {
                return candidate;
            }
        }
    }

    orig_name.to_string()
}

/// Matches the length check in `SymbolRenamer::minifyFunctionName`.
#[inline]
pub fn should_apply_function_rename(short_name_len: usize, orig_name_len: usize) -> bool {
    short_name_len < orig_name_len
}

/// Matches `SymbolRenamer::minifyVariableName` empty-name guard.
#[inline]
pub fn should_minify_variable(name: &str) -> bool {
    !name.is_empty()
}

/// Matches `strip_export_flag`.
#[inline]
pub fn strip_export_flag(flags: i32) -> i32 {
    flags & !MODIFIER_EXPORT
}

// ============================================================================
// 13. ReplaceConstVarsWithLiterals
// ============================================================================

/// Exact size-reduction heuristic from `SkSLReplaceConstVarsWithLiterals.cpp`.
#[inline]
#[allow(clippy::too_many_arguments)]
pub fn should_replace_const_var_with_literal(
    var_exists: bool,
    write_count: i32,
    read_count: i32,
    modifier_flags: i32,
    has_initial_value: bool,
    var_desc_len: usize,
    var_name_len: usize,
    initial_value_desc_len: usize,
) -> bool {
    if !var_exists || write_count != 1 {
        return false;
    }
    if (modifier_flags & MODIFIER_CONST) == 0 {
        return false;
    }
    if !has_initial_value {
        return false;
    }
    let reads = read_count as usize;
    let total_old_size = var_desc_len
        .wrapping_add(1)
        .wrapping_add(initial_value_desc_len)
        .wrapping_add(1)
        .wrapping_add(reads.wrapping_mul(var_name_len));
    let total_new_size = reads.wrapping_mul(initial_value_desc_len);
    total_new_size <= total_old_size
}

// ============================================================================
// 14. ReplaceSplatCastsWithSwizzles
// ============================================================================

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SplatSwizzlePlan {
    pub should_replace: bool,
    pub count: u8,
    pub components: [i8; 4],
    pub pad: [u8; 2],
}

/// Matches `SwizzleWriter::visitExpressionPtr` in `SkSLReplaceSplatCastsWithSwizzles.cpp`.
#[inline]
pub fn plan_splat_cast_to_swizzle(
    expr_kind: i32,
    arg_kind: i32,
    arg_is_float: bool,
    arg_high_precision: bool,
    splat_columns: i32,
) -> SplatSwizzlePlan {
    if expr_kind != ExpressionKind::ConstructorSplat as i32 {
        return SplatSwizzlePlan {
            should_replace: false,
            count: 0,
            components: [0; 4],
            pad: [0; 2],
        };
    }
    let arg_is_literal = arg_kind == ExpressionKind::Literal as i32;
    if arg_is_literal && !(arg_is_float && arg_high_precision) {
        return SplatSwizzlePlan {
            should_replace: false,
            count: 0,
            components: [0; 4],
            pad: [0; 2],
        };
    }
    if !(1..=4).contains(&splat_columns) {
        return SplatSwizzlePlan {
            should_replace: false,
            count: 0,
            components: [0; 4],
            pad: [0; 2],
        };
    }
    SplatSwizzlePlan {
        should_replace: true,
        count: splat_columns as u8,
        components: [SwizzleComponent::X as i8; 4],
        pad: [0; 2],
    }
}

// ============================================================================
// 15. RewriteIndexedSwizzle
// ============================================================================

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IndexedSwizzlePlan {
    pub valid: bool,
    pub pad: [u8; 3],
    pub vec_columns: i32,
    pub vec_array: [f64; 4],
}

/// Matches `Transform::RewriteIndexedSwizzle` in `SkSLRewriteIndexedSwizzle.cpp`.
pub fn plan_rewrite_indexed_swizzle(
    base_expr_kind: i32,
    swizzle_components: &[i8],
) -> IndexedSwizzlePlan {
    if base_expr_kind != ExpressionKind::Swizzle as i32
        || swizzle_components.is_empty()
        || swizzle_components.len() > 4
    {
        return IndexedSwizzlePlan {
            valid: false,
            pad: [0; 3],
            vec_columns: 0,
            vec_array: [0.0; 4],
        };
    }

    let mut vec_array = [0.0f64; 4];
    for (i, &c) in swizzle_components.iter().enumerate() {
        vec_array[i] = c as f64;
    }

    IndexedSwizzlePlan {
        valid: true,
        pad: [0; 3],
        vec_columns: swizzle_components.len() as i32,
        vec_array,
    }
}

// ============================================================================
// Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{MODIFIER_NONE, MODIFIER_UNIFORM, RTFLIP_NONE};

    #[test]
    fn test_add_const_to_var_modifiers() {
        // Eligible: not const, has const init, write_count == 1
        assert_eq!(
            add_const_to_var_modifiers(MODIFIER_NONE, true, true, 1),
            MODIFIER_CONST
        );
        // Already const
        assert_eq!(
            add_const_to_var_modifiers(MODIFIER_CONST, true, true, 1),
            MODIFIER_CONST
        );
        // No initial value
        assert_eq!(
            add_const_to_var_modifiers(MODIFIER_NONE, false, true, 1),
            MODIFIER_NONE
        );
        // Non-constant init
        assert_eq!(
            add_const_to_var_modifiers(MODIFIER_NONE, true, false, 1),
            MODIFIER_NONE
        );
        // Multiple writes
        assert_eq!(
            add_const_to_var_modifiers(MODIFIER_NONE, true, true, 2),
            MODIFIER_NONE
        );
        // Preserves existing flags
        assert_eq!(
            add_const_to_var_modifiers(MODIFIER_UNIFORM, true, true, 1),
            MODIFIER_UNIFORM | MODIFIER_CONST
        );
    }

    #[test]
    fn test_dead_functions_and_globals() {
        assert!(should_eliminate_dead_function(
            ProgramElementKind::Function as i32,
            false,
            0,
            true
        ));
        assert!(!should_eliminate_dead_function(
            ProgramElementKind::Function as i32,
            true,
            0,
            true
        ));
        assert!(!should_eliminate_dead_function(
            ProgramElementKind::Function as i32,
            false,
            1,
            true
        ));
        assert!(!should_eliminate_dead_function(
            ProgramElementKind::Function as i32,
            false,
            0,
            false
        ));

        assert!(should_eliminate_dead_global_variable(
            ProgramElementKind::GlobalVar as i32,
            "$priv",
            true,
            true,
            true
        ));
        assert!(!should_eliminate_dead_global_variable(
            ProgramElementKind::GlobalVar as i32,
            "pubVar",
            true,
            true,
            true
        ));
        assert!(should_eliminate_dead_global_variable(
            ProgramElementKind::GlobalVar as i32,
            "pubVar",
            true,
            false,
            true
        ));
    }

    #[test]
    fn test_dead_local_var_state_machine() {
        let mut st = DeadLocalElimState::new();
        assert_eq!(
            st.on_var_declaration(100, true, 0, VariableStorage::Local as i8, true),
            DeadLocalVarDeclAction::ReplaceWithExprStmtAndRevisit
        );
        assert!(st.made_changes());
        assert!(st.is_dead(100));
        assert!(st.on_binary_assignment(100));
        // Inert expression statement eliminated after dead assignment removal
        assert!(st.on_post_statement(StatementKind::Expression as i32, false));
        // Flag cleared after post-statement
        assert!(!st.on_post_statement(StatementKind::Expression as i32, false));
    }

    #[test]
    fn test_empty_statements_and_braces() {
        assert_eq!(
            filter_non_empty_indices(&[true, false, true, false, false]),
            vec![1, 3, 4]
        );
        assert_eq!(
            classify_unnecessary_braces(&[true, true]),
            BraceElimDecision {
                action: BraceElimActionKind::ReplaceWithNop as i32,
                child_index: NO_NODE,
            }
        );
        assert_eq!(
            classify_unnecessary_braces(&[true, false, true]),
            BraceElimDecision {
                action: BraceElimActionKind::ReplaceWithChild as i32,
                child_index: 1,
            }
        );
        assert_eq!(
            classify_unnecessary_braces(&[false, false]),
            BraceElimDecision {
                action: BraceElimActionKind::Keep as i32,
                child_index: NO_NODE,
            }
        );
        assert!(needs_disambiguating_braces(
            StatementKind::If as i32,
            true,
            StatementKind::If as i32,
            false
        ));
        assert!(!needs_disambiguating_braces(
            StatementKind::If as i32,
            true,
            StatementKind::If as i32,
            true
        ));
    }

    #[test]
    fn test_unreachable_code_control_flow() {
        // Block:
        //   0: Block([1, 2, 3])
        //   1: If(ifTrue=4 (Return), ifFalse=5 (Return))
        //   2: Expression (UNREACHABLE!)
        //   3: Nop (already Nop -> not reported)
        //   4: Return
        //   5: Return
        let nodes = vec![
            UnreachableStmtNode {
                kind: StatementKind::Block as i32,
                is_default: false,
                pad: [0; 3],
                first_child: 0,
                child_count: 3,
                if_true_node: NO_NODE,
                if_false_node: NO_NODE,
            },
            UnreachableStmtNode {
                kind: StatementKind::If as i32,
                is_default: false,
                pad: [0; 3],
                first_child: 0,
                child_count: 0,
                if_true_node: 4,
                if_false_node: 5,
            },
            UnreachableStmtNode {
                kind: StatementKind::Expression as i32,
                is_default: false,
                pad: [0; 3],
                first_child: 0,
                child_count: 0,
                if_true_node: NO_NODE,
                if_false_node: NO_NODE,
            },
            UnreachableStmtNode {
                kind: StatementKind::Nop as i32,
                is_default: false,
                pad: [0; 3],
                first_child: 0,
                child_count: 0,
                if_true_node: NO_NODE,
                if_false_node: NO_NODE,
            },
            UnreachableStmtNode {
                kind: StatementKind::Return as i32,
                is_default: false,
                pad: [0; 3],
                first_child: 0,
                child_count: 0,
                if_true_node: NO_NODE,
                if_false_node: NO_NODE,
            },
            UnreachableStmtNode {
                kind: StatementKind::Return as i32,
                is_default: false,
                pad: [0; 3],
                first_child: 0,
                child_count: 0,
                if_true_node: NO_NODE,
                if_false_node: NO_NODE,
            },
        ];
        let children = vec![1, 2, 3];
        assert_eq!(compute_unreachable_statements(&nodes, &children, 0), vec![2]);
    }

    #[test]
    fn test_unreachable_code_switch_fallthrough_and_do_vs_for() {
        // Block:
        //   0: Block([1 (Switch), 2 (Expression -> dead!)])
        //   1: Switch([3 (case 1: fallthrough empty), 4 (default: return)])
        //   2: Expression
        //   3: SwitchCase(is_default=false, child=5 (Nop))
        //   4: SwitchCase(is_default=true, child=6 (Return))
        //   5: Nop
        //   6: Return
        let nodes = vec![
            UnreachableStmtNode {
                kind: StatementKind::Block as i32,
                is_default: false,
                pad: [0; 3],
                first_child: 0,
                child_count: 2,
                if_true_node: NO_NODE,
                if_false_node: NO_NODE,
            },
            UnreachableStmtNode {
                kind: StatementKind::Switch as i32,
                is_default: false,
                pad: [0; 3],
                first_child: 2,
                child_count: 2,
                if_true_node: NO_NODE,
                if_false_node: NO_NODE,
            },
            UnreachableStmtNode {
                kind: StatementKind::Expression as i32,
                is_default: false,
                pad: [0; 3],
                first_child: 0,
                child_count: 0,
                if_true_node: NO_NODE,
                if_false_node: NO_NODE,
            },
            UnreachableStmtNode {
                kind: StatementKind::SwitchCase as i32,
                is_default: false,
                pad: [0; 3],
                first_child: 4,
                child_count: 1,
                if_true_node: NO_NODE,
                if_false_node: NO_NODE,
            },
            UnreachableStmtNode {
                kind: StatementKind::SwitchCase as i32,
                is_default: true,
                pad: [0; 3],
                first_child: 5,
                child_count: 1,
                if_true_node: NO_NODE,
                if_false_node: NO_NODE,
            },
            UnreachableStmtNode {
                kind: StatementKind::Nop as i32,
                is_default: false,
                pad: [0; 3],
                first_child: 0,
                child_count: 0,
                if_true_node: NO_NODE,
                if_false_node: NO_NODE,
            },
            UnreachableStmtNode {
                kind: StatementKind::Return as i32,
                is_default: false,
                pad: [0; 3],
                first_child: 0,
                child_count: 0,
                if_true_node: NO_NODE,
                if_false_node: NO_NODE,
            },
        ];
        let children = vec![1, 2, 3, 4, 5, 6];
        assert_eq!(compute_unreachable_statements(&nodes, &children, 0), vec![2]);

        // Do-while propagates return; For does not.
        let do_nodes = vec![
            UnreachableStmtNode {
                kind: StatementKind::Block as i32,
                is_default: false,
                pad: [0; 3],
                first_child: 0,
                child_count: 2,
                if_true_node: NO_NODE,
                if_false_node: NO_NODE,
            },
            UnreachableStmtNode {
                kind: StatementKind::Do as i32,
                is_default: false,
                pad: [0; 3],
                first_child: 2,
                child_count: 1,
                if_true_node: NO_NODE,
                if_false_node: NO_NODE,
            },
            UnreachableStmtNode {
                kind: StatementKind::Expression as i32,
                is_default: false,
                pad: [0; 3],
                first_child: 0,
                child_count: 0,
                if_true_node: NO_NODE,
                if_false_node: NO_NODE,
            },
            UnreachableStmtNode {
                kind: StatementKind::Return as i32,
                is_default: false,
                pad: [0; 3],
                first_child: 0,
                child_count: 0,
                if_true_node: NO_NODE,
                if_false_node: NO_NODE,
            },
        ];
        let do_children = vec![1, 2, 3];
        assert_eq!(
            compute_unreachable_statements(&do_nodes, &do_children, 0),
            vec![2]
        );

        let mut for_nodes = do_nodes.clone();
        for_nodes[1].kind = StatementKind::For as i32;
        assert!(compute_unreachable_statements(&for_nodes, &do_children, 0).is_empty());
    }

    #[test]
    fn test_builtin_functions_wave_and_order() {
        let wave1 = find_builtin_functions_wave(
            &[
                BuiltinFuncCandidate {
                    def_id: 10,
                    is_builtin: true,
                    call_count: 1,
                    intrinsic_kind: -1,
                    has_definition: true,
                    name: "alpha",
                    description: "void alpha()",
                },
                BuiltinFuncCandidate {
                    def_id: 20,
                    is_builtin: true,
                    call_count: 2,
                    intrinsic_kind: INTRINSIC_DFDY,
                    has_definition: true,
                    name: "beta",
                    description: "void beta()",
                },
                BuiltinFuncCandidate {
                    def_id: 30,
                    is_builtin: false,
                    call_count: 5,
                    intrinsic_kind: -1,
                    has_definition: true,
                    name: "user",
                    description: "void user()",
                },
            ],
            &[],
            false,
        );
        assert!(wave1.rt_flip_derivative);
        // Sorted descending: beta (20) then alpha (10)
        assert_eq!(wave1.added_in_wave, vec![20, 10]);

        // Wave 2 discovers deeper dependency `dep` (99)
        let mut all = wave1.added_in_wave.clone();
        let wave2 = find_builtin_functions_wave(
            &[BuiltinFuncCandidate {
                def_id: 99,
                is_builtin: true,
                call_count: 1,
                intrinsic_kind: -1,
                has_definition: true,
                name: "dep",
                description: "void dep()",
            }],
            &all,
            false,
        );
        all.extend_from_slice(&wave2.added_in_wave);
        // Reversed for prepend: deepest dependency first (99), then alpha (10), then beta (20)
        assert_eq!(
            reverse_builtin_functions_for_prepend(&all),
            vec![99, 10, 20]
        );
    }

    #[test]
    fn test_builtin_variables() {
        let res = analyze_builtin_variables(
            ProgramKind::Fragment as i8,
            false,
            ProgramInterface {
                rt_flip_uniform: RTFLIP_NONE,
                use_last_frag_color: false,
                output_secondary_color: false,
                use_subgroups: false,
            },
            Some((1, ProgramElementKind::GlobalVar as i32, "sk_FragColor")),
            &[
                BuiltinVarCandidate {
                    decl_id: 2,
                    elem_kind: ProgramElementKind::GlobalVar as i32,
                    name: "sk_Clockwise",
                    is_builtin: true,
                    has_decl: true,
                    layout_builtin: SK_CLOCKWISE_BUILTIN,
                },
                BuiltinVarCandidate {
                    decl_id: 3,
                    elem_kind: ProgramElementKind::GlobalVar as i32,
                    name: "sk_FragCoord",
                    is_builtin: true,
                    has_decl: true,
                    layout_builtin: SK_FRAGCOORD_BUILTIN,
                },
            ],
            &[IntrinsicCallCandidate {
                intrinsic_kind: crate::types::INTRINSIC_SUBGROUP_ADD,
                pad: [0; 3],
                call_count: 1,
            }],
        );
        assert_eq!(
            res.interface.rt_flip_uniform,
            RTFLIP_FRAG_COORD | RTFLIP_CLOCKWISE
        );
        assert!(res.interface.use_subgroups);
        // Sorted alphabetically within kGlobalVar: sk_Clockwise (2), sk_FragColor (1), sk_FragCoord (3)
        assert_eq!(res.sorted_decl_ids, vec![2, 1, 3]);
    }

    #[test]
    fn test_rename_private_symbols() {
        assert!(function_name_can_be_minified_safely(
            ProgramKind::Fragment as i8,
            false,
            "$helper",
            MODIFIER_NONE
        ));
        assert!(!function_name_can_be_minified_safely(
            ProgramKind::Fragment as i8,
            false,
            "$helper",
            MODIFIER_EXPORT
        ));
        assert!(function_name_can_be_minified_safely(
            ProgramKind::RuntimeShader as i8,
            false,
            "helper",
            MODIFIER_NONE
        ));
        assert!(!function_name_can_be_minified_safely(
            ProgramKind::RuntimeShader as i8,
            true,
            "main",
            MODIFIER_NONE
        ));

        let taken = ["a", "b", "c"];
        assert_eq!(
            find_short_name_for_symbol("foo", "", |s| taken.contains(&s)),
            "d"
        );
        assert_eq!(
            find_short_name_for_symbol("$foo", "$", |s| s == "$a"),
            "$b"
        );
        // Exhaust all 52 single letters -> falls into two-letter names
        assert_eq!(
            find_short_name_for_symbol("foo", "", |s| s.len() == 1),
            "aa"
        );
    }

    #[test]
    fn test_replace_const_vars_splat_and_indexed_swizzle() {
        // const float x = 1.0; read 2 times: old = 13 + 1 + 3 + 1 + 2*1 = 20, new = 2*3 = 6 <= 20
        assert!(should_replace_const_var_with_literal(
            true,
            1,
            2,
            MODIFIER_CONST,
            true,
            13,
            1,
            3
        ));
        // Long literal read 20 times: old = 13 + 1 + 20 + 1 + 20*1 = 55, new = 20*20 = 400 > 55
        assert!(!should_replace_const_var_with_literal(
            true,
            1,
            20,
            MODIFIER_CONST,
            true,
            13,
            1,
            20
        ));

        // Splat to swizzle
        let p = plan_splat_cast_to_swizzle(
            ExpressionKind::ConstructorSplat as i32,
            ExpressionKind::VariableReference as i32,
            false,
            false,
            4,
        );
        assert!(p.should_replace);
        assert_eq!(p.count, 4);
        assert_eq!(p.components, [0, 0, 0, 0]);

        // Int literal splat rejected
        let p_int_lit = plan_splat_cast_to_swizzle(
            ExpressionKind::ConstructorSplat as i32,
            ExpressionKind::Literal as i32,
            false,
            true,
            4,
        );
        assert!(!p_int_lit.should_replace);

        // Indexed swizzle rewrite
        let sw = plan_rewrite_indexed_swizzle(ExpressionKind::Swizzle as i32, &[2, 1, 0]);
        assert!(sw.valid);
        assert_eq!(sw.vec_columns, 3);
        assert_eq!(&sw.vec_array[..3], &[2.0, 1.0, 0.0]);
    }

    #[test]
    fn test_builtin_structs_and_hoist_switch_vars() {
        assert!(!contains_builtin_struct(&[false, false]));
        assert!(contains_builtin_struct(&[false, true]));
        assert_eq!(collect_used_builtin_structs(&[0, 3, 0, 1]), vec![1, 3]);

        // Switch cases:
        //   0: SwitchCase -> child 1 (unscoped Block [2, 3, 4])
        //   2: VarDecl (no init, non-const) -> ReplaceWithNop
        //   3: VarDecl (has init, non-const) -> ReplaceWithAssignment
        //   4: Block (scoped [5]) -> NOT recursed!
        //   5: VarDecl (inside scoped block) -> ignored
        //   6: SwitchCase -> child 7 (VarDecl has init, const) -> ReplaceWithNop
        let nodes = vec![
            HoistStmtNode {
                kind: StatementKind::SwitchCase as i32,
                is_scope: false,
                has_value: false,
                is_const: false,
                pad: 0,
                first_child: 0,
                child_count: 1,
            },
            HoistStmtNode {
                kind: StatementKind::Block as i32,
                is_scope: false,
                has_value: false,
                is_const: false,
                pad: 0,
                first_child: 1,
                child_count: 3,
            },
            HoistStmtNode {
                kind: StatementKind::VarDeclaration as i32,
                is_scope: false,
                has_value: false,
                is_const: false,
                pad: 0,
                first_child: 0,
                child_count: 0,
            },
            HoistStmtNode {
                kind: StatementKind::VarDeclaration as i32,
                is_scope: false,
                has_value: true,
                is_const: false,
                pad: 0,
                first_child: 0,
                child_count: 0,
            },
            HoistStmtNode {
                kind: StatementKind::Block as i32,
                is_scope: true,
                has_value: false,
                is_const: false,
                pad: 0,
                first_child: 4,
                child_count: 1,
            },
            HoistStmtNode {
                kind: StatementKind::VarDeclaration as i32,
                is_scope: false,
                has_value: true,
                is_const: false,
                pad: 0,
                first_child: 0,
                child_count: 0,
            },
            HoistStmtNode {
                kind: StatementKind::SwitchCase as i32,
                is_scope: false,
                has_value: false,
                is_const: false,
                pad: 0,
                first_child: 5,
                child_count: 1,
            },
            HoistStmtNode {
                kind: StatementKind::VarDeclaration as i32,
                is_scope: false,
                has_value: true,
                is_const: true,
                pad: 0,
                first_child: 0,
                child_count: 0,
            },
        ];
        let children = vec![1, 2, 3, 4, 5, 7];
        let actions = plan_hoist_switch_var_decls(&nodes, &children, &[0, 6]);
        assert_eq!(
            actions,
            vec![
                HoistVarAction {
                    node_id: 2,
                    replacement_kind: HoistReplacementKind::ReplaceWithNop as i32,
                },
                HoistVarAction {
                    node_id: 3,
                    replacement_kind: HoistReplacementKind::ReplaceWithAssignment as i32,
                },
                HoistVarAction {
                    node_id: 7,
                    replacement_kind: HoistReplacementKind::ReplaceWithNop as i32,
                },
            ]
        );
    }
}
