//! C++/Rust FFI exports for Phase 3 Module P3.5 (`skia-rs-sksl-analysis`).
//!
//! Thin `extern "C"` wrappers delegating all analysis logic to `#![forbid(unsafe_code)]`
//! crate `skia_rs_sksl_analysis`.

use std::ffi::c_void;
use std::slice;

use skia_rs_sksl_analysis::control_flow::{
    can_exit_without_returning_value, get_loop_control_flow_info, get_return_complexity,
    switch_case_contains_exit, symbol_table_stack_action, StmtNode,
};
use skia_rs_sksl_analysis::expr_predicates::{
    analyze_is_assignable, calls_color_transform_intrinsics, clamp_node_count,
    compute_sample_usage, contains_variable, detect_var_declaration_without_scope,
    format_assignable_error, format_update_var_ref_kind_error, format_var_decl_without_scope_error,
    get_root_variable, has_side_effects, is_compile_time_constant, is_constant_expression,
    is_dynamically_uniform_expression, is_rtadjust_name, is_same_expression_tree,
    is_trivial_expression, references_builtin, returns_input_alpha, returns_opaque_color,
    statement_writes_to_variable, validate_indexing_for_es2, AssignableError, AssignableErrorKind,
    BuiltinVarEntry, Es2IndexEvent, ExprNode, IntrinsicCallCount, ReturnOpaqueSite,
    SampleUsageEvent, SampleUsageResult, VarRefEntry, ES2_INDEX_ERROR_MSG,
};
use skia_rs_sksl_analysis::finalization::{
    check_symbol_table_correctness, do_finalization_checks, FinalizationEvent,
    SymbolTableCheckEvent,
};
use skia_rs_sksl_analysis::loop_unroll::{
    analyze_loop_unroll, LoopUnrollErrorCode, LoopUnrollInput, LoopUnrollResult,
};
use skia_rs_sksl_analysis::program_structure::{check_program_structure, CallGraphFunction};
use skia_rs_sksl_analysis::program_usage::{
    compute_usage_deltas_with, is_variable_dead, program_usage_equals, SymbolCountDelta,
    SymbolCountEntry, UsageEvent, VarCountEntry, VarUsageDelta,
};
use skia_rs_sksl_analysis::specialization::{
    find_functions_to_specialize, find_specialization_index_for_call,
    find_specialized_parameters_for_function, get_parameter_mappings_for_function, SpecCallArg,
    SpecCallMapEntry, SpecCallSite, SpecFunction, SpecMapEntry,
};
use skia_rs_sksl_analysis::types::{LoopControlFlowInfo, ProgramKind, VariableCounts};

// ============================================================================
// Helpers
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
unsafe fn str_from_raw<'a>(ptr: *const u8, len: usize) -> &'a str {
    if ptr.is_null() || len == 0 {
        ""
    } else {
        std::str::from_utf8_unchecked(slice::from_raw_parts(ptr, len))
    }
}

pub type FfiIndexedErrorCallback =
    Option<unsafe extern "C" fn(ctx: *mut c_void, index: u32, msg_ptr: *const u8, msg_len: usize)>;

pub type FfiStringCallback =
    Option<unsafe extern "C" fn(ctx: *mut c_void, ptr: *const u8, len: usize)>;

// ============================================================================
// 1. Control Flow
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_analysis_can_exit_without_returning_value(
    return_type_is_void: bool,
    nodes: *const StmtNode,
    node_count: usize,
    child_indices: *const u32,
    child_count: usize,
    root: u32,
) -> bool {
    can_exit_without_returning_value(
        return_type_is_void,
        slice_from_raw(nodes, node_count),
        slice_from_raw(child_indices, child_count),
        root,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_analysis_get_loop_control_flow_info(
    nodes: *const StmtNode,
    node_count: usize,
    child_indices: *const u32,
    child_count: usize,
    root: u32,
) -> LoopControlFlowInfo {
    get_loop_control_flow_info(
        slice_from_raw(nodes, node_count),
        slice_from_raw(child_indices, child_count),
        root,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_analysis_switch_case_contains_exit(
    nodes: *const StmtNode,
    node_count: usize,
    child_indices: *const u32,
    child_count: usize,
    root: u32,
    conditional_exits: bool,
) -> bool {
    switch_case_contains_exit(
        slice_from_raw(nodes, node_count),
        slice_from_raw(child_indices, child_count),
        root,
        conditional_exits,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_analysis_get_return_complexity(
    nodes: *const StmtNode,
    node_count: usize,
    child_indices: *const u32,
    child_count: usize,
    root: u32,
) -> i32 {
    get_return_complexity(
        slice_from_raw(nodes, node_count),
        slice_from_raw(child_indices, child_count),
        root,
    ) as i32
}

#[no_mangle]
pub extern "C" fn skia_rs_sksl_analysis_symbol_table_stack_action(stmt_kind: i32) -> i32 {
    symbol_table_stack_action(stmt_kind) as i32
}

// ============================================================================
// 2. Loop Unroll
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_analysis_get_loop_unroll_info(
    input: *const LoopUnrollInput,
) -> LoopUnrollResult {
    if input.is_null() {
        return LoopUnrollResult::default();
    }
    analyze_loop_unroll(&*input)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_analysis_loop_unroll_error_message(
    error_code: i32,
    out_len: *mut usize,
) -> *const u8 {
    let msg = LoopUnrollErrorCode::from_raw(error_code)
        .map(LoopUnrollErrorCode::message)
        .unwrap_or("");
    if !out_len.is_null() {
        *out_len = msg.len();
    }
    msg.as_ptr()
}

// ============================================================================
// 3. Program Structure (Call-graph cycle & stack depth)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiCallGraphFunc {
    pub desc_ptr: *const u8,
    pub desc_len: usize,
    pub first_callee: u32,
    pub callee_count: u32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_analysis_check_program_structure(
    funcs: *const FfiCallGraphFunc,
    func_count: usize,
    callees: *const u32,
    callee_count: usize,
    owned_roots: *const u32,
    root_count: usize,
    err_cb: FfiIndexedErrorCallback,
    ctx: *mut c_void,
) {
    let raw_funcs = slice_from_raw(funcs, func_count);
    let raw_callees = slice_from_raw(callees, callee_count);
    let raw_roots = slice_from_raw(owned_roots, root_count);

    let mut cg_funcs = Vec::with_capacity(raw_funcs.len());
    for f in raw_funcs {
        let start = f.first_callee as usize;
        let end = start
            .saturating_add(f.callee_count as usize)
            .min(raw_callees.len());
        let slice = if start <= end {
            &raw_callees[start..end]
        } else {
            &[]
        };
        cg_funcs.push(CallGraphFunction {
            description: str_from_raw(f.desc_ptr, f.desc_len),
            callees: slice,
        });
    }

    let errors = check_program_structure(&cg_funcs, raw_roots);
    if let Some(cb) = err_cb {
        for err in errors {
            cb(ctx, err.func_index, err.message.as_ptr(), err.message.len());
        }
    }
}

// ============================================================================
// 4. Finalization Checks & Symbol Table Correctness
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiFinalizationEvent {
    /// 0 = GlobalVar, 1 = InterfaceBlock, 2 = FunctionOutParamCheck,
    /// 3 = ModifiersLocalSize, 4 = Expression
    pub event_kind: i32,
    pub pos_index: u32,
    pub str1_ptr: *const u8,
    pub str1_len: usize,
    pub str2_ptr: *const u8,
    pub str2_len: usize,
    pub slot_count: usize,
    pub i0: i32,
    pub i1: i32,
    pub i2: i32,
    pub flag0: bool,
    pub flag1: bool,
    pub _pad: [u8; 2],
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_analysis_do_finalization_checks(
    program_kind: i8,
    events: *const FfiFinalizationEvent,
    event_count: usize,
    err_cb: FfiIndexedErrorCallback,
    ctx: *mut c_void,
) {
    let Some(pk) = ProgramKind::from_raw(program_kind) else {
        return;
    };
    let raw_events = slice_from_raw(events, event_count);
    let mut parsed = Vec::with_capacity(raw_events.len());
    for ev in raw_events {
        match ev.event_kind {
            0 => parsed.push(FinalizationEvent::GlobalVar {
                pos_index: ev.pos_index,
                name: str_from_raw(ev.str1_ptr, ev.str1_len),
                slot_count: ev.slot_count,
            }),
            1 => parsed.push(FinalizationEvent::InterfaceBlock {
                pos_index: ev.pos_index,
                set: ev.i0,
                binding: ev.i1,
            }),
            2 => parsed.push(FinalizationEvent::FunctionOutParamCheck {
                pos_index: ev.pos_index,
                func_name: str_from_raw(ev.str1_ptr, ev.str1_len),
                param_name: str_from_raw(ev.str2_ptr, ev.str2_len),
                modifier_flags: ev.i0,
                write_count: ev.i1,
            }),
            3 => parsed.push(FinalizationEvent::ModifiersLocalSize {
                pos_index: ev.pos_index,
                local_size_x: ev.i0,
                local_size_y: ev.i1,
                local_size_z: ev.i2,
            }),
            4 => parsed.push(FinalizationEvent::Expression {
                pos_index: ev.pos_index,
                kind: ev.i0,
                call_is_builtin_or_defined: ev.flag0,
                call_description: str_from_raw(ev.str1_ptr, ev.str1_len),
                type_is_invalid: ev.flag1,
            }),
            _ => {}
        }
    }

    let errors = do_finalization_checks(pk, &parsed);
    if let Some(cb) = err_cb {
        for err in errors {
            cb(ctx, err.pos_index, err.message.as_ptr(), err.message.len());
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiSymTableEvent {
    /// 0 = PushScope, 1 = CheckVarDecl, 2 = PopScope
    pub event_kind: i32,
    pub pos_index: u32,
    pub var_id: usize,
    pub first_sym: u32,
    pub sym_count: u32,
    pub name_ptr: *const u8,
    pub name_len: usize,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_analysis_check_symbol_table_correctness(
    root_syms: *const usize,
    root_sym_count: usize,
    events: *const FfiSymTableEvent,
    event_count: usize,
    scope_syms: *const usize,
    scope_sym_count: usize,
    err_cb: FfiIndexedErrorCallback,
    ctx: *mut c_void,
) {
    let roots = slice_from_raw(root_syms, root_sym_count);
    let raw_events = slice_from_raw(events, event_count);
    let all_scope_syms = slice_from_raw(scope_syms, scope_sym_count);

    let mut parsed = Vec::with_capacity(raw_events.len());
    for ev in raw_events {
        match ev.event_kind {
            0 => {
                let start = ev.first_sym as usize;
                let end = start
                    .saturating_add(ev.sym_count as usize)
                    .min(all_scope_syms.len());
                let slice = if start <= end {
                    &all_scope_syms[start..end]
                } else {
                    &[]
                };
                parsed.push(SymbolTableCheckEvent::PushScope { symbol_ids: slice });
            }
            1 => parsed.push(SymbolTableCheckEvent::CheckVarDecl {
                pos_index: ev.pos_index,
                var_id: ev.var_id,
                var_name: str_from_raw(ev.name_ptr, ev.name_len),
            }),
            2 => parsed.push(SymbolTableCheckEvent::PopScope),
            _ => {}
        }
    }

    let errors = check_symbol_table_correctness(roots, &parsed);
    if let Some(cb) = err_cb {
        for err in errors {
            cb(ctx, err.pos_index, err.message.as_ptr(), err.message.len());
        }
    }
}

// ============================================================================
// 5. Expression & Program Predicates
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_analysis_has_side_effects(
    nodes: *const ExprNode,
    node_count: usize,
    child_indices: *const u32,
    child_count: usize,
    root: u32,
) -> bool {
    has_side_effects(
        slice_from_raw(nodes, node_count),
        slice_from_raw(child_indices, child_count),
        root,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_analysis_is_compile_time_constant(
    nodes: *const ExprNode,
    node_count: usize,
    child_indices: *const u32,
    child_count: usize,
    root: u32,
) -> bool {
    is_compile_time_constant(
        slice_from_raw(nodes, node_count),
        slice_from_raw(child_indices, child_count),
        root,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_analysis_is_constant_expression(
    nodes: *const ExprNode,
    node_count: usize,
    child_indices: *const u32,
    child_count: usize,
    root: u32,
) -> bool {
    is_constant_expression(
        slice_from_raw(nodes, node_count),
        slice_from_raw(child_indices, child_count),
        root,
        None,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_analysis_validate_indexing_for_es2(
    events: *const Es2IndexEvent,
    event_count: usize,
    nodes: *const ExprNode,
    node_count: usize,
    child_indices: *const u32,
    child_count: usize,
    out_pos_index: *mut u32,
    out_msg_ptr: *mut *const u8,
    out_msg_len: *mut usize,
) -> bool {
    if let Some(pos_idx) = validate_indexing_for_es2(
        slice_from_raw(events, event_count),
        slice_from_raw(nodes, node_count),
        slice_from_raw(child_indices, child_count),
    ) {
        if !out_pos_index.is_null() {
            *out_pos_index = pos_idx;
        }
        if !out_msg_ptr.is_null() {
            *out_msg_ptr = ES2_INDEX_ERROR_MSG.as_ptr();
        }
        if !out_msg_len.is_null() {
            *out_msg_len = ES2_INDEX_ERROR_MSG.len();
        }
        true
    } else {
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_analysis_is_dynamically_uniform_expression(
    nodes: *const ExprNode,
    node_count: usize,
    child_indices: *const u32,
    child_count: usize,
    root: u32,
) -> bool {
    is_dynamically_uniform_expression(
        slice_from_raw(nodes, node_count),
        slice_from_raw(child_indices, child_count),
        root,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_analysis_is_same_expression_tree(
    left_nodes: *const ExprNode,
    left_node_count: usize,
    left_children: *const u32,
    left_child_count: usize,
    left_root: u32,
    right_nodes: *const ExprNode,
    right_node_count: usize,
    right_children: *const u32,
    right_child_count: usize,
    right_root: u32,
) -> bool {
    is_same_expression_tree(
        slice_from_raw(left_nodes, left_node_count),
        slice_from_raw(left_children, left_child_count),
        left_root,
        slice_from_raw(right_nodes, right_node_count),
        slice_from_raw(right_children, right_child_count),
        right_root,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_analysis_is_trivial_expression(
    nodes: *const ExprNode,
    node_count: usize,
    child_indices: *const u32,
    child_count: usize,
    root: u32,
) -> bool {
    is_trivial_expression(
        slice_from_raw(nodes, node_count),
        slice_from_raw(child_indices, child_count),
        root,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_analysis_get_root_variable(
    nodes: *const ExprNode,
    node_count: usize,
    child_indices: *const u32,
    child_count: usize,
    root: u32,
) -> usize {
    get_root_variable(
        slice_from_raw(nodes, node_count),
        slice_from_raw(child_indices, child_count),
        root,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_analysis_contains_variable(
    nodes: *const ExprNode,
    node_count: usize,
    child_indices: *const u32,
    child_count: usize,
    root: u32,
    target_var_id: usize,
) -> bool {
    contains_variable(
        slice_from_raw(nodes, node_count),
        slice_from_raw(child_indices, child_count),
        root,
        target_var_id,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_analysis_is_rtadjust_name(
    ptr: *const u8,
    len: usize,
) -> bool {
    is_rtadjust_name(str_from_raw(ptr, len))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_analysis_statement_writes_to_variable(
    refs: *const VarRefEntry,
    ref_count: usize,
    target_var_id: usize,
) -> bool {
    statement_writes_to_variable(slice_from_raw(refs, ref_count), target_var_id)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_analysis_returns_input_alpha(
    param_count: usize,
    param0_columns: i32,
    param0_component_is_float: bool,
    param0_write_count: i32,
    input_var_id: usize,
    return_roots: *const u32,
    return_root_count: usize,
    nodes: *const ExprNode,
    node_count: usize,
    child_indices: *const u32,
    child_count: usize,
) -> bool {
    returns_input_alpha(
        param_count,
        param0_columns,
        param0_component_is_float,
        param0_write_count,
        input_var_id,
        slice_from_raw(return_roots, return_root_count),
        slice_from_raw(nodes, node_count),
        slice_from_raw(child_indices, child_count),
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_analysis_returns_opaque_color(
    sites: *const ReturnOpaqueSite,
    site_count: usize,
) -> bool {
    returns_opaque_color(slice_from_raw(sites, site_count))
}

pub type FfiAssignableErrorCallback =
    Option<unsafe extern "C" fn(ctx: *mut c_void, errors: *const AssignableError, count: usize)>;

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_analysis_is_assignable(
    nodes: *const ExprNode,
    node_count: usize,
    child_indices: *const u32,
    child_count: usize,
    root: u32,
    out_assigned_var_node: *mut u32,
    err_cb: FfiAssignableErrorCallback,
    ctx: *mut c_void,
) -> bool {
    let res = analyze_is_assignable(
        slice_from_raw(nodes, node_count),
        slice_from_raw(child_indices, child_count),
        root,
    );
    if !out_assigned_var_node.is_null() {
        *out_assigned_var_node = res.assigned_var_node_idx.unwrap_or(u32::MAX);
    }
    if let Some(cb) = err_cb {
        if !res.errors.is_empty() {
            cb(ctx, res.errors.as_ptr(), res.errors.len());
        }
    }
    res.ok
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_analysis_format_assignable_error(
    kind: i32,
    name_ptr: *const u8,
    name_len: usize,
    cb: FfiStringCallback,
    ctx: *mut c_void,
) {
    let err_kind = match kind {
        1 => AssignableErrorKind::SwizzleDuplicate,
        2 => AssignableErrorKind::ImmutableVariable,
        3 => AssignableErrorKind::PipelineInputVariable,
        _ => AssignableErrorKind::CannotAssignToExpression,
    };
    let msg = format_assignable_error(err_kind, str_from_raw(name_ptr, name_len));
    if let Some(f) = cb {
        f(ctx, msg.as_ptr(), msg.len());
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_analysis_format_update_var_ref_kind_error(
    desc_ptr: *const u8,
    desc_len: usize,
    cb: FfiStringCallback,
    ctx: *mut c_void,
) {
    let msg = format_update_var_ref_kind_error(str_from_raw(desc_ptr, desc_len));
    if let Some(f) = cb {
        f(ctx, msg.as_ptr(), msg.len());
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_sksl_analysis_detect_var_decl_without_scope(
    stmt_kind: i32,
    block_is_scope: bool,
    block_is_empty: bool,
    first_child_is_var_decl: bool,
) -> bool {
    detect_var_declaration_without_scope(
        stmt_kind,
        block_is_scope,
        block_is_empty,
        first_child_is_var_decl,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_analysis_format_var_decl_without_scope_error(
    name_ptr: *const u8,
    name_len: usize,
    cb: FfiStringCallback,
    ctx: *mut c_void,
) {
    let msg = format_var_decl_without_scope_error(str_from_raw(name_ptr, name_len));
    if let Some(f) = cb {
        f(ctx, msg.as_ptr(), msg.len());
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_analysis_compute_sample_usage(
    events: *const SampleUsageEvent,
    event_count: usize,
    writes_to_sample_coords: bool,
) -> SampleUsageResult {
    compute_sample_usage(slice_from_raw(events, event_count), writes_to_sample_coords)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_analysis_references_builtin(
    entries: *const BuiltinVarEntry,
    count: usize,
    target_builtin: i32,
) -> bool {
    references_builtin(slice_from_raw(entries, count), target_builtin)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_analysis_calls_color_transform_intrinsics(
    entries: *const IntrinsicCallCount,
    count: usize,
) -> bool {
    calls_color_transform_intrinsics(slice_from_raw(entries, count))
}

#[no_mangle]
pub extern "C" fn skia_rs_sksl_analysis_clamp_node_count(visited: i32, limit: i32) -> i32 {
    clamp_node_count(visited, limit)
}

// ============================================================================
// 6. ProgramUsage
// ============================================================================

pub type FfiUsageDeltasCallback = Option<
    unsafe extern "C" fn(
        ctx: *mut c_void,
        vars: *const VarUsageDelta,
        var_count: usize,
        calls: *const SymbolCountDelta,
        call_count: usize,
        structs: *const SymbolCountDelta,
        struct_count: usize,
    ),
>;

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_analysis_compute_usage_deltas(
    events: *const UsageEvent,
    event_count: usize,
    delta: i32,
    cb: FfiUsageDeltasCallback,
    ctx: *mut c_void,
) {
    if let Some(f) = cb {
        compute_usage_deltas_with(
            slice_from_raw(events, event_count),
            delta,
            |vars, calls, structs| {
                f(
                    ctx,
                    vars.as_ptr(),
                    vars.len(),
                    calls.as_ptr(),
                    calls.len(),
                    structs.as_ptr(),
                    structs.len(),
                );
            },
        );
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_sksl_analysis_program_usage_is_dead(
    modifier_flags: i32,
    component_type_is_opaque: bool,
    has_initial_value: bool,
    counts: VariableCounts,
) -> bool {
    is_variable_dead(
        modifier_flags,
        component_type_is_opaque,
        has_initial_value,
        counts,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_analysis_program_usage_equals(
    a_vars: *const VarCountEntry,
    a_var_count: usize,
    a_calls: *const SymbolCountEntry,
    a_call_count: usize,
    a_structs: *const SymbolCountEntry,
    a_struct_count: usize,
    b_vars: *const VarCountEntry,
    b_var_count: usize,
    b_calls: *const SymbolCountEntry,
    b_call_count: usize,
    b_structs: *const SymbolCountEntry,
    b_struct_count: usize,
) -> bool {
    program_usage_equals(
        slice_from_raw(a_vars, a_var_count),
        slice_from_raw(a_calls, a_call_count),
        slice_from_raw(a_structs, a_struct_count),
        slice_from_raw(b_vars, b_var_count),
        slice_from_raw(b_calls, b_call_count),
        slice_from_raw(b_structs, b_struct_count),
    )
}

// ============================================================================
// 7. Specialization
// ============================================================================

pub type FfiSpecializationCallback = Option<
    unsafe extern "C" fn(
        ctx: *mut c_void,
        map_func_decls: *const usize,
        map_func_spec_counts: *const u32,
        map_func_count: usize,
        map_entries: *const SpecMapEntry,
        map_entry_count: usize,
        call_map_entries: *const SpecCallMapEntry,
        call_map_entry_count: usize,
    ),
>;

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_analysis_find_functions_to_specialize(
    functions: *const SpecFunction,
    func_count: usize,
    call_sites: *const SpecCallSite,
    call_site_count: usize,
    call_args: *const SpecCallArg,
    call_arg_count: usize,
    out_cb: FfiSpecializationCallback,
    ctx: *mut c_void,
) -> bool {
    match find_functions_to_specialize(
        slice_from_raw(functions, func_count),
        slice_from_raw(call_sites, call_site_count),
        slice_from_raw(call_args, call_arg_count),
    ) {
        Ok(out) => {
            if let Some(f) = out_cb {
                f(
                    ctx,
                    out.map_func_decls.as_ptr(),
                    out.map_func_spec_counts.as_ptr(),
                    out.map_func_decls.len(),
                    out.map_entries.as_ptr(),
                    out.map_entries.len(),
                    out.call_map_entries.as_ptr(),
                    out.call_map_entries.len(),
                );
            }
            true
        }
        Err(_) => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_analysis_find_specialization_index_for_call(
    entries: *const SpecCallMapEntry,
    count: usize,
    call_stable_ptr: usize,
    parent_spec_index: i32,
) -> i32 {
    find_specialization_index_for_call(
        slice_from_raw(entries, count),
        call_stable_ptr,
        parent_spec_index,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_analysis_find_specialized_parameters_for_function(
    func_param_ids: *const usize,
    func_param_count: usize,
    first_spec_param_ids: *const usize,
    first_spec_param_count: usize,
    out_bits: *mut bool,
) {
    if out_bits.is_null() || func_param_count == 0 {
        return;
    }
    let out_slice = slice::from_raw_parts_mut(out_bits, func_param_count);
    find_specialized_parameters_for_function(
        slice_from_raw(func_param_ids, func_param_count),
        slice_from_raw(first_spec_param_ids, first_spec_param_count),
        out_slice,
    );
}

pub type FfiParamMappingCallback = Option<
    unsafe extern "C" fn(ctx: *mut c_void, param_index: i32, param_var_id: usize, expr_ptr: usize),
>;

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_analysis_get_parameter_mappings_for_function(
    spec_index: i32,
    func_param_ids: *const usize,
    func_param_count: usize,
    binding_params: *const usize,
    binding_exprs: *const usize,
    binding_count: usize,
    cb: FfiParamMappingCallback,
    ctx: *mut c_void,
) {
    let params = slice_from_raw(func_param_ids, func_param_count);
    let b_params = slice_from_raw(binding_params, binding_count);
    let b_exprs = slice_from_raw(binding_exprs, binding_count);
    let bindings: Vec<(usize, usize)> = b_params
        .iter()
        .copied()
        .zip(b_exprs.iter().copied())
        .collect();
    if let Some(f) = cb {
        get_parameter_mappings_for_function(spec_index, params, &bindings, |idx, p, e| {
            f(ctx, idx, p, e);
        });
    }
}
