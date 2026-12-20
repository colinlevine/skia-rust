//! Expression, statement, and program analysis predicates:
//! - `HasSideEffects` (`SkSLHasSideEffects.cpp`)
//! - `IsCompileTimeConstant` (`SkSLAnalysis.cpp`)
//! - `IsConstantExpression` & `ValidateIndexingForES2` (`SkSLIsConstantExpression.cpp`)
//! - `IsDynamicallyUniformExpression` (`SkSLIsDynamicallyUniformExpression.cpp`)
//! - `IsSameExpressionTree` (`SkSLIsSameExpressionTree.cpp`)
//! - `IsTrivialExpression` (`SkSLIsTrivialExpression.cpp`)
//! - `ReturnsInputAlpha` (`SkSLReturnsInputAlpha.cpp`)
//! - `ReturnsOpaqueColor`, `GetSampleUsage`, `IsAssignable`, `UpdateVariableRefKind`,
//!   `DetectVarDeclarationWithoutScope`, `GetRootVariable`, `ContainsVariable`,
//!   `ContainsRTAdjust`, `StatementWritesToVariable`, `ReferencesBuiltin`,
//!   `CallsColorTransformIntrinsics` (`SkSLAnalysis.cpp`)

use crate::FxHashSet;

use crate::types::{
    intrinsic_kind, modifier_flag, ExpressionKind, OperatorKind, SampleUsageKind, StatementKind,
    TypeKey, VariableRefKind, VariableStorage, RTADJUST_NAME,
};

/// Compact flat-arena expression node for all expression predicates.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct ExprNode {
    pub literal_value: f64,
    pub type_key: TypeKey,
    pub var_id: usize,
    pub kind: i32,
    pub modifier_flags: i32,
    pub type_slot_count: u32,
    pub field_index: i32,
    pub first_child: u32,
    pub child_count: u32,
    pub pos_index: u32,
    pub op: u8,
    pub var_ref_kind: i8,
    pub var_storage: i8,
    pub is_int_literal: bool,
    pub type_is_float_comp: bool,
    pub swizzle_len: u8,
    pub swizzle_comps: [i8; 4],
    pub _pad: [u8; 2],
}

impl ExprNode {
    #[inline]
    pub fn children<'a>(&self, child_indices: &'a [u32]) -> &'a [u32] {
        let start = self.first_child as usize;
        let end = start
            .saturating_add(self.child_count as usize)
            .min(child_indices.len());
        if start <= end {
            &child_indices[start..end]
        } else {
            &[]
        }
    }
}

// ============================================================================
// 1. HasSideEffects
// ============================================================================

/// Exact port of `SkSL::Analysis::HasSideEffects`.
pub fn has_side_effects(nodes: &[ExprNode], child_indices: &[u32], root: u32) -> bool {
    let Some(node) = nodes.get(root as usize) else {
        return false;
    };
    match ExpressionKind::from_raw(node.kind) {
        Some(ExpressionKind::FunctionCall) => {
            if (node.modifier_flags & modifier_flag::PURE) == 0 {
                return true;
            }
        }
        Some(ExpressionKind::Prefix) => {
            if matches!(
                OperatorKind::from_raw(node.op),
                Some(OperatorKind::PlusPlus | OperatorKind::MinusMinus)
            ) {
                return true;
            }
        }
        Some(ExpressionKind::Binary) => {
            if OperatorKind::from_raw(node.op).map_or(false, OperatorKind::is_assignment) {
                return true;
            }
        }
        Some(ExpressionKind::Postfix) => {
            return true;
        }
        _ => {}
    }

    for &child in node.children(child_indices) {
        if has_side_effects(nodes, child_indices, child) {
            return true;
        }
    }
    false
}

// ============================================================================
// 2. IsCompileTimeConstant
// ============================================================================

/// Exact port of `SkSL::Analysis::IsCompileTimeConstant`.
pub fn is_compile_time_constant(nodes: &[ExprNode], child_indices: &[u32], root: u32) -> bool {
    let Some(node) = nodes.get(root as usize) else {
        return false;
    };
    match ExpressionKind::from_raw(node.kind) {
        Some(ExpressionKind::Literal) => true,
        Some(
            ExpressionKind::ConstructorArray
            | ExpressionKind::ConstructorCompound
            | ExpressionKind::ConstructorDiagonalMatrix
            | ExpressionKind::ConstructorMatrixResize
            | ExpressionKind::ConstructorSplat
            | ExpressionKind::ConstructorStruct,
        ) => node
            .children(child_indices)
            .iter()
            .all(|&c| is_compile_time_constant(nodes, child_indices, c)),
        _ => false,
    }
}

// ============================================================================
// 3. IsConstantExpression & ValidateIndexingForES2
// ============================================================================

/// Exact port of `SkSL::Analysis::IsConstantExpression` (and constant-index-expression when
/// `loop_indices` is `Some`).
pub fn is_constant_expression(
    nodes: &[ExprNode],
    child_indices: &[u32],
    root: u32,
    loop_indices: Option<&FxHashSet<usize>>,
) -> bool {
    let Some(node) = nodes.get(root as usize) else {
        return false;
    };
    match ExpressionKind::from_raw(node.kind) {
        Some(ExpressionKind::Literal | ExpressionKind::Setting) => true,
        Some(ExpressionKind::VariableReference) => {
            let is_const = (node.modifier_flags & modifier_flag::CONST) != 0;
            let storage = VariableStorage::from_raw(node.var_storage);
            if is_const && matches!(storage, Some(VariableStorage::Global | VariableStorage::Local))
            {
                return true;
            }
            loop_indices.map_or(false, |set| set.contains(&node.var_id))
        }
        Some(ExpressionKind::Binary) => {
            if OperatorKind::from_raw(node.op) == Some(OperatorKind::Comma) {
                return false;
            }
            node.children(child_indices)
                .iter()
                .all(|&c| is_constant_expression(nodes, child_indices, c, loop_indices))
        }
        Some(
            ExpressionKind::ConstructorArray
            | ExpressionKind::ConstructorArrayCast
            | ExpressionKind::ConstructorCompound
            | ExpressionKind::ConstructorCompoundCast
            | ExpressionKind::ConstructorDiagonalMatrix
            | ExpressionKind::ConstructorMatrixResize
            | ExpressionKind::ConstructorScalarCast
            | ExpressionKind::ConstructorSplat
            | ExpressionKind::ConstructorStruct
            | ExpressionKind::FieldAccess
            | ExpressionKind::Index
            | ExpressionKind::Prefix
            | ExpressionKind::Postfix
            | ExpressionKind::Swizzle
            | ExpressionKind::Ternary,
        ) => node
            .children(child_indices)
            .iter()
            .all(|&c| is_constant_expression(nodes, child_indices, c, loop_indices)),
        _ => false,
    }
}

/// Event kind for `validate_indexing_for_es2`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Es2IndexEventKind {
    PushLoopVar = 0,
    PopLoopVar = 1,
    CheckIndexExpr = 2,
}

/// Flat event for `validate_indexing_for_es2`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct Es2IndexEvent {
    pub var_id: usize,
    pub kind: i32,
    pub expr_root: u32,
    pub pos_index: u32,
    pub _pad: u32,
}

/// Exact error string emitted by `ValidateIndexingForES2`.
pub const ES2_INDEX_ERROR_MSG: &str = "index expression must be constant";

/// Exact port of `SkSL::Analysis::ValidateIndexingForES2`.
///
/// Returns `Some(pos_index)` on the first non-constant index expression encountered,
/// or `None` if all index expressions are valid constant-index-expressions.
pub fn validate_indexing_for_es2(
    events: &[Es2IndexEvent],
    nodes: &[ExprNode],
    child_indices: &[u32],
) -> Option<u32> {
    let mut loop_indices: FxHashSet<usize> = FxHashSet::default();
    for ev in events {
        match ev.kind {
            x if x == Es2IndexEventKind::PushLoopVar as i32 => {
                loop_indices.insert(ev.var_id);
            }
            x if x == Es2IndexEventKind::PopLoopVar as i32 => {
                loop_indices.remove(&ev.var_id);
            }
            x if x == Es2IndexEventKind::CheckIndexExpr as i32 => {
                if !is_constant_expression(nodes, child_indices, ev.expr_root, Some(&loop_indices))
                {
                    return Some(ev.pos_index);
                }
            }
            _ => {}
        }
    }
    None
}

// ============================================================================
// 4. IsDynamicallyUniformExpression
// ============================================================================

/// Exact port of `SkSL::Analysis::IsDynamicallyUniformExpression`.
pub fn is_dynamically_uniform_expression(
    nodes: &[ExprNode],
    child_indices: &[u32],
    root: u32,
) -> bool {
    let Some(node) = nodes.get(root as usize) else {
        return false;
    };
    match ExpressionKind::from_raw(node.kind) {
        Some(ExpressionKind::Literal) => true,
        Some(ExpressionKind::VariableReference) => {
            node.var_id != 0
                && (node.modifier_flags & (modifier_flag::CONST | modifier_flag::UNIFORM)) != 0
        }
        Some(ExpressionKind::FunctionCall) => {
            if (node.modifier_flags & modifier_flag::PURE) == 0 {
                return false;
            }
            node.children(child_indices)
                .iter()
                .all(|&c| is_dynamically_uniform_expression(nodes, child_indices, c))
        }
        Some(
            ExpressionKind::Binary
            | ExpressionKind::ConstructorArray
            | ExpressionKind::ConstructorArrayCast
            | ExpressionKind::ConstructorCompound
            | ExpressionKind::ConstructorCompoundCast
            | ExpressionKind::ConstructorDiagonalMatrix
            | ExpressionKind::ConstructorMatrixResize
            | ExpressionKind::ConstructorScalarCast
            | ExpressionKind::ConstructorSplat
            | ExpressionKind::ConstructorStruct
            | ExpressionKind::FieldAccess
            | ExpressionKind::Index
            | ExpressionKind::Postfix
            | ExpressionKind::Prefix
            | ExpressionKind::Swizzle
            | ExpressionKind::Ternary,
        ) => node
            .children(child_indices)
            .iter()
            .all(|&c| is_dynamically_uniform_expression(nodes, child_indices, c)),
        _ => false,
    }
}

// ============================================================================
// 5. IsSameExpressionTree
// ============================================================================

/// Exact port of `SkSL::Analysis::IsSameExpressionTree`.
pub fn is_same_expression_tree(
    left_nodes: &[ExprNode],
    left_children: &[u32],
    left_root: u32,
    right_nodes: &[ExprNode],
    right_children: &[u32],
    right_root: u32,
) -> bool {
    let (Some(l), Some(r)) = (
        left_nodes.get(left_root as usize),
        right_nodes.get(right_root as usize),
    ) else {
        return false;
    };
    if l.kind != r.kind || l.type_key != r.type_key {
        return false;
    }

    match ExpressionKind::from_raw(l.kind) {
        Some(ExpressionKind::Literal) => l.literal_value == r.literal_value,
        Some(
            ExpressionKind::ConstructorArray
            | ExpressionKind::ConstructorArrayCast
            | ExpressionKind::ConstructorCompound
            | ExpressionKind::ConstructorCompoundCast
            | ExpressionKind::ConstructorDiagonalMatrix
            | ExpressionKind::ConstructorMatrixResize
            | ExpressionKind::ConstructorScalarCast
            | ExpressionKind::ConstructorStruct
            | ExpressionKind::ConstructorSplat,
        ) => {
            let lk = l.children(left_children);
            let rk = r.children(right_children);
            if lk.len() != rk.len() {
                return false;
            }
            for (&lc, &rc) in lk.iter().zip(rk.iter()) {
                if !is_same_expression_tree(
                    left_nodes,
                    left_children,
                    lc,
                    right_nodes,
                    right_children,
                    rc,
                ) {
                    return false;
                }
            }
            true
        }
        Some(ExpressionKind::FieldAccess) => {
            let lk = l.children(left_children);
            let rk = r.children(right_children);
            l.field_index == r.field_index
                && !lk.is_empty()
                && !rk.is_empty()
                && is_same_expression_tree(
                    left_nodes,
                    left_children,
                    lk[0],
                    right_nodes,
                    right_children,
                    rk[0],
                )
        }
        Some(ExpressionKind::Index) => {
            let lk = l.children(left_children);
            let rk = r.children(right_children);
            // Child 0 = base, child 1 = index.
            lk.len() >= 2
                && rk.len() >= 2
                && is_same_expression_tree(
                    left_nodes,
                    left_children,
                    lk[1],
                    right_nodes,
                    right_children,
                    rk[1],
                )
                && is_same_expression_tree(
                    left_nodes,
                    left_children,
                    lk[0],
                    right_nodes,
                    right_children,
                    rk[0],
                )
        }
        Some(ExpressionKind::Prefix) => {
            let lk = l.children(left_children);
            let rk = r.children(right_children);
            l.op == r.op
                && !lk.is_empty()
                && !rk.is_empty()
                && is_same_expression_tree(
                    left_nodes,
                    left_children,
                    lk[0],
                    right_nodes,
                    right_children,
                    rk[0],
                )
        }
        Some(ExpressionKind::Swizzle) => {
            let lk = l.children(left_children);
            let rk = r.children(right_children);
            let len = (l.swizzle_len as usize).min(4);
            l.swizzle_len == r.swizzle_len
                && l.swizzle_comps[..len] == r.swizzle_comps[..len]
                && !lk.is_empty()
                && !rk.is_empty()
                && is_same_expression_tree(
                    left_nodes,
                    left_children,
                    lk[0],
                    right_nodes,
                    right_children,
                    rk[0],
                )
        }
        Some(ExpressionKind::VariableReference) => l.var_id == r.var_id,
        _ => false,
    }
}

// ============================================================================
// 6. IsTrivialExpression
// ============================================================================

/// Exact port of `SkSL::Analysis::IsTrivialExpression`.
pub fn is_trivial_expression(nodes: &[ExprNode], child_indices: &[u32], root: u32) -> bool {
    let Some(node) = nodes.get(root as usize) else {
        return false;
    };
    let kids = node.children(child_indices);
    match ExpressionKind::from_raw(node.kind) {
        Some(ExpressionKind::Literal | ExpressionKind::VariableReference) => true,
        Some(ExpressionKind::Swizzle | ExpressionKind::FieldAccess) => {
            !kids.is_empty() && is_trivial_expression(nodes, child_indices, kids[0])
        }
        Some(ExpressionKind::Prefix) => {
            matches!(
                OperatorKind::from_raw(node.op),
                Some(
                    OperatorKind::Plus
                        | OperatorKind::Minus
                        | OperatorKind::LogicalNot
                        | OperatorKind::BitwiseNot
                )
            ) && !kids.is_empty()
                && is_trivial_expression(nodes, child_indices, kids[0])
        }
        Some(ExpressionKind::Index) => {
            // Child 0 = base, child 1 = index.
            kids.len() >= 2
                && nodes.get(kids[1] as usize).map_or(false, |idx| idx.is_int_literal)
                && is_trivial_expression(nodes, child_indices, kids[0])
        }
        Some(ExpressionKind::ConstructorArray | ExpressionKind::ConstructorStruct) => {
            node.type_slot_count <= 4 && is_compile_time_constant(nodes, child_indices, root)
        }
        Some(ExpressionKind::ConstructorArrayCast | ExpressionKind::ConstructorMatrixResize) => {
            false
        }
        Some(ExpressionKind::ConstructorCompound) => {
            is_compile_time_constant(nodes, child_indices, root)
        }
        Some(
            ExpressionKind::ConstructorCompoundCast
            | ExpressionKind::ConstructorScalarCast
            | ExpressionKind::ConstructorSplat
            | ExpressionKind::ConstructorDiagonalMatrix,
        ) => !kids.is_empty() && is_trivial_expression(nodes, child_indices, kids[0]),
        _ => false,
    }
}

// ============================================================================
// 7. GetRootVariable / ContainsVariable / ContainsRTAdjust / WritesToVar
// ============================================================================

/// Exact port of `SkSL::Analysis::GetRootVariable`. Returns `0` if none.
pub fn get_root_variable(nodes: &[ExprNode], child_indices: &[u32], root: u32) -> usize {
    let mut curr = Some(root);
    while let Some(idx) = curr {
        let Some(node) = nodes.get(idx as usize) else {
            break;
        };
        match ExpressionKind::from_raw(node.kind) {
            Some(ExpressionKind::VariableReference) => return node.var_id,
            Some(
                ExpressionKind::Index | ExpressionKind::FieldAccess | ExpressionKind::Swizzle,
            ) => {
                curr = node.children(child_indices).first().copied();
            }
            _ => break,
        }
    }
    0
}

/// Exact port of `SkSL::Analysis::ContainsVariable`.
pub fn contains_variable(
    nodes: &[ExprNode],
    child_indices: &[u32],
    root: u32,
    target_var_id: usize,
) -> bool {
    let Some(node) = nodes.get(root as usize) else {
        return false;
    };
    if node.kind == ExpressionKind::VariableReference as i32 && node.var_id == target_var_id {
        return true;
    }
    node.children(child_indices)
        .iter()
        .any(|&c| contains_variable(nodes, child_indices, c, target_var_id))
}

/// Exact port of `SkSL::Analysis::ContainsRTAdjust` name check.
#[inline]
pub fn is_rtadjust_name(name: &str) -> bool {
    name == RTADJUST_NAME
}

/// Exact port of `VariableWriteVisitor` (`SkSL::Analysis::StatementWritesToVariable`).
#[inline]
pub fn is_variable_write_ref(ref_kind: i8) -> bool {
    matches!(
        VariableRefKind::from_raw(ref_kind),
        Some(VariableRefKind::Write | VariableRefKind::ReadWrite | VariableRefKind::Pointer)
    )
}

/// Checks a slice of `(var_id, ref_kind)` variable references for any write to `target_var_id`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct VarRefEntry {
    pub var_id: usize,
    pub ref_kind: i8,
    pub _pad: [u8; 7],
}

pub fn statement_writes_to_variable(refs: &[VarRefEntry], target_var_id: usize) -> bool {
    refs.iter()
        .any(|r| r.var_id == target_var_id && is_variable_write_ref(r.ref_kind))
}

// ============================================================================
// 8. ReturnsInputAlpha & ReturnsOpaqueColor
// ============================================================================

fn expr_returns_input_alpha(
    nodes: &[ExprNode],
    child_indices: &[u32],
    root: u32,
    input_var_id: usize,
) -> bool {
    let Some(node) = nodes.get(root as usize) else {
        return false;
    };
    let kids = node.children(child_indices);
    match ExpressionKind::from_raw(node.kind) {
        Some(ExpressionKind::VariableReference) => node.var_id == input_var_id,
        Some(ExpressionKind::Swizzle) => {
            if kids.is_empty() || node.swizzle_len == 0 {
                return false;
            }
            let base = match nodes.get(kids[0] as usize) {
                Some(b) => b,
                None => return false,
            };
            let last_comp = node.swizzle_comps[(node.swizzle_len as usize).min(4) - 1];
            base.kind == ExpressionKind::VariableReference as i32
                && base.var_id == input_var_id
                && last_comp == 3
        }
        Some(ExpressionKind::ConstructorSplat | ExpressionKind::ConstructorCompound) => {
            match kids.last() {
                Some(&last) => expr_returns_input_alpha(nodes, child_indices, last, input_var_id),
                None => false,
            }
        }
        Some(ExpressionKind::ConstructorCompoundCast) => {
            if let Some(&arg_idx) = kids.first() {
                if let Some(arg) = nodes.get(arg_idx as usize) {
                    return arg.type_is_float_comp
                        && expr_returns_input_alpha(nodes, child_indices, arg_idx, input_var_id);
                }
            }
            false
        }
        Some(ExpressionKind::Ternary) => {
            // Child 0 = test, child 1 = ifTrue, child 2 = ifFalse.
            kids.len() >= 3
                && expr_returns_input_alpha(nodes, child_indices, kids[1], input_var_id)
                && expr_returns_input_alpha(nodes, child_indices, kids[2], input_var_id)
        }
        _ => false,
    }
}

/// Exact port of `SkSL::Analysis::ReturnsInputAlpha`.
pub fn returns_input_alpha(
    param_count: usize,
    param0_columns: i32,
    param0_component_is_float: bool,
    param0_write_count: i32,
    input_var_id: usize,
    return_expr_roots: &[u32],
    nodes: &[ExprNode],
    child_indices: &[u32],
) -> bool {
    if param_count != 1 || param0_columns != 4 || !param0_component_is_float {
        return false;
    }
    if param0_write_count != 0 {
        return false;
    }
    return_expr_roots
        .iter()
        .all(|&root| expr_returns_input_alpha(nodes, child_indices, root, input_var_id))
}

/// Info for a single `ReturnStatement` in `ReturnsOpaqueColor`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct ReturnOpaqueSite {
    pub const_val3: f64,
    pub slot_count: u32,
    pub has_expr: bool,
    pub has_const_val3: bool,
    pub _pad: [u8; 2],
}

/// Exact port of `SkSL::Analysis::ReturnsOpaqueColor`.
pub fn returns_opaque_color(sites: &[ReturnOpaqueSite]) -> bool {
    sites
        .iter()
        .all(|s| s.has_expr && s.slot_count == 4 && s.has_const_val3 && s.const_val3 == 1.0)
}

// ============================================================================
// 9. IsAssignable & UpdateVariableRefKind
// ============================================================================

/// Error kind produced by `analyze_is_assignable`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum AssignableErrorKind {
    SwizzleDuplicate = 1,
    ImmutableVariable = 2,
    PipelineInputVariable = 3,
    CannotAssignToExpression = 4,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct AssignableError {
    pub kind: i32,
    pub node_idx: u32,
    /// `u32::MAX` if no enclosing `FieldAccess`.
    pub field_access_node_idx: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssignableResult {
    pub ok: bool,
    pub assigned_var_node_idx: Option<u32>,
    pub errors: Vec<AssignableError>,
}

/// Formats the exact error string for an `AssignableErrorKind`.
pub fn format_assignable_error(kind: AssignableErrorKind, name: &str) -> String {
    match kind {
        AssignableErrorKind::SwizzleDuplicate => {
            "cannot write to the same swizzle field more than once".to_string()
        }
        AssignableErrorKind::ImmutableVariable => {
            format!("cannot modify immutable variable '{}'", name)
        }
        AssignableErrorKind::PipelineInputVariable => {
            format!("cannot modify pipeline input variable '{}'", name)
        }
        AssignableErrorKind::CannotAssignToExpression => {
            "cannot assign to this expression".to_string()
        }
    }
}

/// Formats the exact error string emitted by `UpdateVariableRefKind` when `fAssignedVar == nullptr`.
pub fn format_update_var_ref_kind_error(expr_desc: &str) -> String {
    format!("can't assign to expression '{}'", expr_desc)
}

/// Exact port of `IsAssignableVisitor` (`SkSL::Analysis::IsAssignable`).
pub fn analyze_is_assignable(
    nodes: &[ExprNode],
    child_indices: &[u32],
    root: u32,
) -> AssignableResult {
    fn visit(
        nodes: &[ExprNode],
        child_indices: &[u32],
        idx: u32,
        field_access_idx: Option<u32>,
        assigned_var: &mut Option<u32>,
        errors: &mut Vec<AssignableError>,
    ) {
        let Some(node) = nodes.get(idx as usize) else {
            return;
        };
        let kids = node.children(child_indices);
        match ExpressionKind::from_raw(node.kind) {
            Some(ExpressionKind::VariableReference) => {
                let is_const = (node.modifier_flags & modifier_flag::CONST) != 0;
                let is_uniform = (node.modifier_flags & modifier_flag::UNIFORM) != 0;
                let is_global_in = VariableStorage::from_raw(node.var_storage)
                    == Some(VariableStorage::Global)
                    && (node.modifier_flags & modifier_flag::IN) != 0;
                if is_const || is_uniform {
                    errors.push(AssignableError {
                        kind: AssignableErrorKind::ImmutableVariable as i32,
                        node_idx: idx,
                        field_access_node_idx: field_access_idx.unwrap_or(u32::MAX),
                    });
                } else if is_global_in {
                    errors.push(AssignableError {
                        kind: AssignableErrorKind::PipelineInputVariable as i32,
                        node_idx: idx,
                        field_access_node_idx: field_access_idx.unwrap_or(u32::MAX),
                    });
                } else {
                    *assigned_var = Some(idx);
                }
            }
            Some(ExpressionKind::FieldAccess) => {
                if let Some(&base) = kids.first() {
                    visit(nodes, child_indices, base, Some(idx), assigned_var, errors);
                }
            }
            Some(ExpressionKind::Swizzle) => {
                let mut bits: u32 = 0;
                let len = (node.swizzle_len as usize).min(4);
                for &comp in &node.swizzle_comps[..len] {
                    if (0..=3).contains(&comp) {
                        let bit = 1u32 << (comp as u32);
                        if (bits & bit) != 0 {
                            errors.push(AssignableError {
                                kind: AssignableErrorKind::SwizzleDuplicate as i32,
                                node_idx: idx,
                                field_access_node_idx: u32::MAX,
                            });
                            break;
                        }
                        bits |= bit;
                    }
                }
                if let Some(&base) = kids.first() {
                    visit(
                        nodes,
                        child_indices,
                        base,
                        field_access_idx,
                        assigned_var,
                        errors,
                    );
                }
            }
            Some(ExpressionKind::Index) => {
                if let Some(&base) = kids.first() {
                    visit(
                        nodes,
                        child_indices,
                        base,
                        field_access_idx,
                        assigned_var,
                        errors,
                    );
                }
            }
            Some(ExpressionKind::Poison) => {}
            _ => {
                errors.push(AssignableError {
                    kind: AssignableErrorKind::CannotAssignToExpression as i32,
                    node_idx: idx,
                    field_access_node_idx: u32::MAX,
                });
            }
        }
    }

    let mut assigned_var = None;
    let mut errors = Vec::new();
    visit(nodes, child_indices, root, None, &mut assigned_var, &mut errors);
    AssignableResult {
        ok: errors.is_empty(),
        assigned_var_node_idx: assigned_var,
        errors,
    }
}

// ============================================================================
// 10. DetectVarDeclarationWithoutScope
// ============================================================================

/// Exact port of `SkSL::Analysis::DetectVarDeclarationWithoutScope`.
pub fn detect_var_declaration_without_scope(
    stmt_kind: i32,
    block_is_scope: bool,
    block_is_empty: bool,
    first_child_is_var_decl: bool,
) -> bool {
    match StatementKind::from_raw(stmt_kind) {
        Some(StatementKind::VarDeclaration) => true,
        Some(StatementKind::Block) => !block_is_scope && !block_is_empty && first_child_is_var_decl,
        _ => false,
    }
}

pub fn format_var_decl_without_scope_error(var_name: &str) -> String {
    format!("variable '{}' must be created in a scope", var_name)
}

// ============================================================================
// 11. GetSampleUsage / SampleUsage merge
// ============================================================================

#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SampleUsageEventKind {
    ChildCall = 0,
    PassedToFunctionCall = 1,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct SampleUsageEvent {
    pub kind: i32,
    pub first_arg_is_float2: bool,
    pub first_arg_is_main_coords: bool,
    pub _pad: [u8; 2],
}

#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct SampleUsageResult {
    pub kind: i32,
    pub elided_sample_coord_count: i32,
}

/// Exact port of `MergeSampleUsageVisitor` (`SkSL::Analysis::GetSampleUsage`).
pub fn compute_sample_usage(
    events: &[SampleUsageEvent],
    writes_to_sample_coords: bool,
) -> SampleUsageResult {
    let mut usage = SampleUsageKind::None;
    let mut elided: i32 = 0;

    for ev in events {
        if ev.kind == SampleUsageEventKind::ChildCall as i32 {
            if ev.first_arg_is_float2 {
                if !writes_to_sample_coords && ev.first_arg_is_main_coords {
                    usage = usage.max(SampleUsageKind::PassThrough);
                    elided += 1;
                } else {
                    usage = usage.max(SampleUsageKind::Explicit);
                }
            } else {
                usage = usage.max(SampleUsageKind::PassThrough);
            }
        } else if ev.kind == SampleUsageEventKind::PassedToFunctionCall as i32 {
            usage = usage.max(SampleUsageKind::Explicit);
        }
    }

    SampleUsageResult {
        kind: usage as i32,
        elided_sample_coord_count: elided,
    }
}

// ============================================================================
// 12. Program-level helper predicates
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct BuiltinVarEntry {
    pub builtin: i32,
    pub read_count: i32,
}

/// Exact port of `SkSL::Analysis::ReferencesBuiltin`.
pub fn references_builtin(entries: &[BuiltinVarEntry], target_builtin: i32) -> bool {
    entries
        .iter()
        .any(|e| e.read_count > 0 && e.builtin == target_builtin)
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct IntrinsicCallCount {
    pub count: i32,
    pub intrinsic_kind: i8,
    pub _pad: [u8; 3],
}

/// Exact port of `SkSL::Analysis::CallsColorTransformIntrinsics`.
pub fn calls_color_transform_intrinsics(entries: &[IntrinsicCallCount]) -> bool {
    entries.iter().any(|e| {
        e.count != 0
            && (e.intrinsic_kind == intrinsic_kind::TO_LINEAR_SRGB
                || e.intrinsic_kind == intrinsic_kind::FROM_LINEAR_SRGB)
    })
}

/// Exact port of `NodeCountVisitor` counter step (`SkSL::Analysis::NodeCountUpToLimit`).
pub fn clamp_node_count(visited: i32, limit: i32) -> i32 {
    if visited >= limit {
        limit
    } else {
        visited
    }
}
