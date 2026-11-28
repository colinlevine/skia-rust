//! C++/Rust FFI exports for Phase 3 Module P3.6 (`skia-rs-sksl-transform`).
//!
//! Thin `extern "C"` wrappers delegating all transform and debug tracing logic
//! to `#![forbid(unsafe_code)]` crate `skia_rs_sksl_transform`.

use std::ffi::c_void;
use std::slice;

use skia_rs_sksl_transform::debug_trace::{
    dump_trace, get_slot_component_suffix, get_slot_value, interpret_value_bits, make_enter_op,
    make_exit_op, make_line_op, make_scope_op, make_var_op, slot_value_to_string,
    split_source_lines, FunctionDebugInfo, SlotDebugInfo,
};
use skia_rs_sksl_transform::trace_player::{
    compute_variables_for_display_mask, update_variable_write_time_in_place, LineCountEntry,
    PlayerSlot, PlayerStepMode, SlotMeta, StackFrameHeader, TracePlayer, VariableData,
};
use skia_rs_sksl_transform::transform::{
    add_const_to_var_modifiers, analyze_builtin_variables, can_eliminate_dead_local_variable,
    classify_unnecessary_braces, collect_used_builtin_structs, compute_unreachable_statements,
    contains_builtin_struct, filter_non_empty_indices, find_builtin_functions_wave,
    find_short_name_for_symbol, function_minify_prefix, function_name_can_be_minified_safely,
    has_any_dead_local_variable, needs_disambiguating_braces, plan_hoist_switch_var_decls,
    plan_rewrite_indexed_swizzle, plan_splat_cast_to_swizzle,
    reverse_builtin_functions_for_prepend, should_apply_function_rename,
    should_eliminate_dead_function, should_eliminate_dead_global_variable, should_minify_variable,
    should_replace_const_var_with_literal, strip_export_flag, BraceElimDecision,
    BuiltinFuncCandidate, BuiltinVarCandidate, DeadLocalElimState, HoistStmtNode, HoistVarAction,
    IndexedSwizzlePlan, IntrinsicCallCandidate, LocalVarUsageInfo, SplatSwizzlePlan,
    UnreachableStmtNode,
};
use skia_rs_sksl_transform::types::{ProgramInterface, TraceInfo, TraceOp};

// ============================================================================
// Helpers & Callback Types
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
unsafe fn slice_from_raw_mut<'a, T>(ptr: *mut T, len: usize) -> &'a mut [T] {
    if ptr.is_null() || len == 0 {
        &mut []
    } else {
        slice::from_raw_parts_mut(ptr, len)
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

pub type FfiStringCallback =
    Option<unsafe extern "C" fn(ctx: *mut c_void, ptr: *const u8, len: usize)>;
pub type FfiU32SliceCallback =
    Option<unsafe extern "C" fn(ctx: *mut c_void, ptr: *const u32, len: usize)>;
pub type FfiI32SliceCallback =
    Option<unsafe extern "C" fn(ctx: *mut c_void, ptr: *const i32, len: usize)>;
pub type FfiUsizeSliceCallback =
    Option<unsafe extern "C" fn(ctx: *mut c_void, ptr: *const usize, len: usize)>;
pub type FfiHoistActionSliceCallback =
    Option<unsafe extern "C" fn(ctx: *mut c_void, ptr: *const HoistVarAction, len: usize)>;
pub type FfiVarDataSliceCallback =
    Option<unsafe extern "C" fn(ctx: *mut c_void, ptr: *const VariableData, len: usize)>;
pub type FfiIsTakenCallback =
    Option<unsafe extern "C" fn(ctx: *mut c_void, ptr: *const u8, len: usize) -> bool>;

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FfiBuiltinFuncCandidate {
    pub def_id: usize,
    pub name_ptr: *const u8,
    pub name_len: usize,
    pub desc_ptr: *const u8,
    pub desc_len: usize,
    pub call_count: i32,
    pub is_builtin: bool,
    pub intrinsic_kind: i8,
    pub has_definition: bool,
    pub pad: u8,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FfiBuiltinVarCandidate {
    pub decl_id: usize,
    pub name_ptr: *const u8,
    pub name_len: usize,
    pub elem_kind: i32,
    pub layout_builtin: i32,
    pub is_builtin: bool,
    pub has_decl: bool,
    pub pad: [u8; 6],
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FfiSlotDebugInfo {
    pub name_ptr: *const u8,
    pub name_len: usize,
    pub columns: u8,
    pub rows: u8,
    pub component_index: u8,
    pub number_kind: i8,
    pub group_index: i32,
    pub line: i32,
    pub fn_return_value: i32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FfiStringSlice {
    pub ptr: *const u8,
    pub len: usize,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FfiPlayerStateOut {
    pub cursor: usize,
    pub scope: i32,
    pub pad: i32,
    pub slots_ptr: *const PlayerSlot,
    pub slots_len: usize,
    pub stack_headers_ptr: *const StackFrameHeader,
    pub stack_headers_len: usize,
    pub stack_masks_ptr: *const u8,
    pub stack_masks_len: usize,
    pub dirty_mask_ptr: *const u8,
    pub dirty_mask_len: usize,
    pub return_values_ptr: *const u8,
    pub return_values_len: usize,
    pub line_numbers_ptr: *const LineCountEntry,
    pub line_numbers_len: usize,
}

pub type FfiPlayerStateCallback =
    Option<unsafe extern "C" fn(ctx: *mut c_void, state: *const FfiPlayerStateOut)>;

unsafe fn emit_player_state(
    player: &TracePlayer,
    cb: FfiPlayerStateCallback,
    ctx: *mut c_void,
) {
    let Some(f) = cb else {
        return;
    };
    let stack_headers: Vec<StackFrameHeader> = player
        .stack
        .iter()
        .map(|sf| StackFrameHeader {
            function: sf.function,
            line: sf.line,
        })
        .collect();
    let mask_bytes = player.slots.len().div_ceil(8);
    let mut stack_masks = Vec::with_capacity(player.stack.len() * mask_bytes);
    for sf in &player.stack {
        stack_masks.extend_from_slice(&sf.display_mask.to_packed_bytes());
    }
    let dirty_bytes = player.dirty_mask.to_packed_bytes();
    let retval_bytes = player.return_values.to_packed_bytes();
    let line_entries: Vec<LineCountEntry> = player
        .line_numbers
        .iter()
        .map(|(&line, &count)| LineCountEntry { line, count })
        .collect();

    let out = FfiPlayerStateOut {
        cursor: player.cursor,
        scope: player.scope,
        pad: 0,
        slots_ptr: player.slots.as_ptr(),
        slots_len: player.slots.len(),
        stack_headers_ptr: stack_headers.as_ptr(),
        stack_headers_len: stack_headers.len(),
        stack_masks_ptr: stack_masks.as_ptr(),
        stack_masks_len: stack_masks.len(),
        dirty_mask_ptr: dirty_bytes.as_ptr(),
        dirty_mask_len: dirty_bytes.len(),
        return_values_ptr: retval_bytes.as_ptr(),
        return_values_len: retval_bytes.len(),
        line_numbers_ptr: line_entries.as_ptr(),
        line_numbers_len: line_entries.len(),
    };
    f(ctx, &out);
}

// ============================================================================
// 1. AddConstToVarModifiers
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_transform_add_const_to_var_modifiers(
    flags: i32,
    has_initial_value: bool,
    is_compile_time_constant: bool,
    write_count: i32,
) -> i32 {
    add_const_to_var_modifiers(flags, has_initial_value, is_compile_time_constant, write_count)
}

// ============================================================================
// 2. EliminateDeadFunctions
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_transform_should_eliminate_dead_function(
    element_kind: i32,
    is_main: bool,
    call_count: i32,
    remove_dead_functions: bool,
) -> bool {
    should_eliminate_dead_function(element_kind, is_main, call_count, remove_dead_functions)
}

// ============================================================================
// 3. EliminateDeadGlobalVariables
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_transform_should_eliminate_dead_global_variable(
    element_kind: i32,
    name_ptr: *const u8,
    name_len: usize,
    is_dead: bool,
    only_private_globals: bool,
    remove_dead_variables: bool,
) -> bool {
    should_eliminate_dead_global_variable(
        element_kind,
        str_from_raw(name_ptr, name_len),
        is_dead,
        only_private_globals,
        remove_dead_variables,
    )
}

// ============================================================================
// 4. EliminateDeadLocalVariables
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_transform_can_eliminate_dead_local_variable(
    var_exists: bool,
    read_count: i32,
    storage: i8,
) -> bool {
    can_eliminate_dead_local_variable(var_exists, read_count, storage)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_transform_has_any_dead_local_variable(
    vars: *const LocalVarUsageInfo,
    count: usize,
) -> bool {
    has_any_dead_local_variable(slice_from_raw(vars, count))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_transform_dead_local_state_create() -> *mut DeadLocalElimState
{
    Box::into_raw(Box::new(DeadLocalElimState::new()))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_transform_dead_local_state_destroy(
    state: *mut DeadLocalElimState,
) {
    if !state.is_null() {
        drop(Box::from_raw(state));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_transform_dead_local_state_on_var_decl(
    state: *mut DeadLocalElimState,
    var_id: usize,
    var_exists: bool,
    read_count: i32,
    storage: i8,
    has_initial_value: bool,
) -> i32 {
    if state.is_null() {
        return 0;
    }
    (*state).on_var_declaration(var_id, var_exists, read_count, storage, has_initial_value) as i32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_transform_dead_local_state_on_binary_assign(
    state: *mut DeadLocalElimState,
    assigned_var_id: usize,
) -> bool {
    if state.is_null() {
        return false;
    }
    (*state).on_binary_assignment(assigned_var_id)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_transform_dead_local_state_is_dead(
    state: *const DeadLocalElimState,
    var_id: usize,
) -> bool {
    if state.is_null() {
        return false;
    }
    (*state).is_dead(var_id)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_transform_dead_local_state_on_post_stmt(
    state: *mut DeadLocalElimState,
    stmt_kind: i32,
    expr_has_side_effects: bool,
) -> bool {
    if state.is_null() {
        return false;
    }
    (*state).on_post_statement(stmt_kind, expr_has_side_effects)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_transform_dead_local_state_made_changes(
    state: *const DeadLocalElimState,
) -> bool {
    if state.is_null() {
        return false;
    }
    (*state).made_changes()
}

// ============================================================================
// 5. EliminateEmptyStatements
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_transform_filter_non_empty_indices(
    is_empty: *const bool,
    count: usize,
    cb: FfiU32SliceCallback,
    ctx: *mut c_void,
) {
    let kept = filter_non_empty_indices(slice_from_raw(is_empty, count));
    if let Some(f) = cb {
        f(ctx, kept.as_ptr(), kept.len());
    }
}

// ============================================================================
// 6. EliminateUnnecessaryBraces
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_transform_classify_unnecessary_braces(
    child_is_empty: *const bool,
    count: usize,
) -> BraceElimDecision {
    classify_unnecessary_braces(slice_from_raw(child_is_empty, count))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_transform_needs_disambiguating_braces(
    stmt_kind: i32,
    has_if_false: bool,
    if_true_kind: i32,
    inner_has_if_false: bool,
) -> bool {
    needs_disambiguating_braces(stmt_kind, has_if_false, if_true_kind, inner_has_if_false)
}

// ============================================================================
// 7. EliminateUnreachableCode
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_transform_compute_unreachable_statements(
    nodes: *const UnreachableStmtNode,
    node_count: usize,
    child_indices: *const u32,
    child_count: usize,
    root: u32,
    cb: FfiU32SliceCallback,
    ctx: *mut c_void,
) {
    let dead = compute_unreachable_statements(
        slice_from_raw(nodes, node_count),
        slice_from_raw(child_indices, child_count),
        root,
    );
    if let Some(f) = cb {
        f(ctx, dead.as_ptr(), dead.len());
    }
}

// ============================================================================
// 8. FindAndDeclareBuiltinFunctions
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_transform_find_builtin_functions_wave(
    candidates: *const FfiBuiltinFuncCandidate,
    candidate_count: usize,
    already_added: *const usize,
    already_added_count: usize,
    force_no_rt_flip: bool,
    out_rt_flip_derivative: *mut bool,
    cb: FfiUsizeSliceCallback,
    ctx: *mut c_void,
) {
    let raw_candidates = slice_from_raw(candidates, candidate_count);
    let rust_candidates: Vec<BuiltinFuncCandidate<'_>> = raw_candidates
        .iter()
        .map(|c| BuiltinFuncCandidate {
            def_id: c.def_id,
            is_builtin: c.is_builtin,
            call_count: c.call_count,
            intrinsic_kind: c.intrinsic_kind,
            has_definition: c.has_definition,
            name: str_from_raw(c.name_ptr, c.name_len),
            description: str_from_raw(c.desc_ptr, c.desc_len),
        })
        .collect();
    let res = find_builtin_functions_wave(
        &rust_candidates,
        slice_from_raw(already_added, already_added_count),
        force_no_rt_flip,
    );
    if !out_rt_flip_derivative.is_null() {
        *out_rt_flip_derivative = res.rt_flip_derivative;
    }
    if let Some(f) = cb {
        f(ctx, res.added_in_wave.as_ptr(), res.added_in_wave.len());
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_transform_reverse_builtin_functions(
    added: *const usize,
    count: usize,
    cb: FfiUsizeSliceCallback,
    ctx: *mut c_void,
) {
    let rev = reverse_builtin_functions_for_prepend(slice_from_raw(added, count));
    if let Some(f) = cb {
        f(ctx, rev.as_ptr(), rev.len());
    }
}

// ============================================================================
// 9. FindAndDeclareBuiltinStructs
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_transform_contains_builtin_struct(
    is_builtin_flags: *const bool,
    count: usize,
) -> bool {
    contains_builtin_struct(slice_from_raw(is_builtin_flags, count))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_transform_collect_used_builtin_structs(
    struct_counts: *const i32,
    count: usize,
    cb: FfiU32SliceCallback,
    ctx: *mut c_void,
) {
    let used = collect_used_builtin_structs(slice_from_raw(struct_counts, count));
    if let Some(f) = cb {
        f(ctx, used.as_ptr(), used.len());
    }
}

// ============================================================================
// 10. FindAndDeclareBuiltinVariables
// ============================================================================

#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn skia_rs_sksl_transform_analyze_builtin_variables(
    program_kind: i8,
    force_no_rt_flip: bool,
    initial_interface: ProgramInterface,
    has_implicit_frag_color: bool,
    frag_decl_id: usize,
    frag_elem_kind: i32,
    frag_name_ptr: *const u8,
    frag_name_len: usize,
    used_vars: *const FfiBuiltinVarCandidate,
    used_var_count: usize,
    used_calls: *const IntrinsicCallCandidate,
    used_call_count: usize,
    out_interface: *mut ProgramInterface,
    cb: FfiUsizeSliceCallback,
    ctx: *mut c_void,
) {
    let implicit_frag = if has_implicit_frag_color {
        Some((
            frag_decl_id,
            frag_elem_kind,
            str_from_raw(frag_name_ptr, frag_name_len),
        ))
    } else {
        None
    };

    let raw_vars = slice_from_raw(used_vars, used_var_count);
    let rust_vars: Vec<BuiltinVarCandidate<'_>> = raw_vars
        .iter()
        .map(|v| BuiltinVarCandidate {
            decl_id: v.decl_id,
            elem_kind: v.elem_kind,
            name: str_from_raw(v.name_ptr, v.name_len),
            is_builtin: v.is_builtin,
            has_decl: v.has_decl,
            layout_builtin: v.layout_builtin,
        })
        .collect();

    let res = analyze_builtin_variables(
        program_kind,
        force_no_rt_flip,
        initial_interface,
        implicit_frag,
        &rust_vars,
        slice_from_raw(used_calls, used_call_count),
    );

    if !out_interface.is_null() {
        *out_interface = res.interface;
    }
    if let Some(f) = cb {
        f(ctx, res.sorted_decl_ids.as_ptr(), res.sorted_decl_ids.len());
    }
}

// ============================================================================
// 11. HoistSwitchVarDeclarationsAtTopLevel
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_transform_plan_hoist_switch_var_decls(
    nodes: *const HoistStmtNode,
    node_count: usize,
    child_indices: *const u32,
    child_count: usize,
    case_roots: *const u32,
    case_root_count: usize,
    cb: FfiHoistActionSliceCallback,
    ctx: *mut c_void,
) {
    let actions = plan_hoist_switch_var_decls(
        slice_from_raw(nodes, node_count),
        slice_from_raw(child_indices, child_count),
        slice_from_raw(case_roots, case_root_count),
    );
    if let Some(f) = cb {
        f(ctx, actions.as_ptr(), actions.len());
    }
}

// ============================================================================
// 12. RenamePrivateSymbols
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_transform_function_name_can_be_minified(
    program_kind: i8,
    is_main: bool,
    name_ptr: *const u8,
    name_len: usize,
    modifier_flags: i32,
) -> bool {
    function_name_can_be_minified_safely(
        program_kind,
        is_main,
        str_from_raw(name_ptr, name_len),
        modifier_flags,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_transform_function_minify_prefix(
    program_kind: i8,
    cb: FfiStringCallback,
    ctx: *mut c_void,
) {
    let prefix = function_minify_prefix(program_kind);
    if let Some(f) = cb {
        f(ctx, prefix.as_ptr(), prefix.len());
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_transform_find_short_name(
    orig_name_ptr: *const u8,
    orig_name_len: usize,
    prefix_ptr: *const u8,
    prefix_len: usize,
    is_taken_cb: FfiIsTakenCallback,
    is_taken_ctx: *mut c_void,
    out_cb: FfiStringCallback,
    out_ctx: *mut c_void,
) {
    let orig = str_from_raw(orig_name_ptr, orig_name_len);
    let prefix = str_from_raw(prefix_ptr, prefix_len);
    let result = find_short_name_for_symbol(orig, prefix, |cand| {
        if let Some(check) = is_taken_cb {
            check(is_taken_ctx, cand.as_ptr(), cand.len())
        } else {
            false
        }
    });
    if let Some(f) = out_cb {
        f(out_ctx, result.as_ptr(), result.len());
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_transform_should_apply_function_rename(
    short_name_len: usize,
    orig_name_len: usize,
) -> bool {
    should_apply_function_rename(short_name_len, orig_name_len)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_transform_should_minify_variable(
    name_ptr: *const u8,
    name_len: usize,
) -> bool {
    should_minify_variable(str_from_raw(name_ptr, name_len))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_transform_strip_export_flag(flags: i32) -> i32 {
    strip_export_flag(flags)
}

// ============================================================================
// 13. ReplaceConstVarsWithLiterals
// ============================================================================

#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn skia_rs_sksl_transform_should_replace_const_var(
    var_exists: bool,
    write_count: i32,
    read_count: i32,
    modifier_flags: i32,
    has_initial_value: bool,
    var_desc_len: usize,
    var_name_len: usize,
    initial_value_desc_len: usize,
) -> bool {
    should_replace_const_var_with_literal(
        var_exists,
        write_count,
        read_count,
        modifier_flags,
        has_initial_value,
        var_desc_len,
        var_name_len,
        initial_value_desc_len,
    )
}

// ============================================================================
// 14. ReplaceSplatCastsWithSwizzles
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_transform_plan_splat_cast_to_swizzle(
    expr_kind: i32,
    arg_kind: i32,
    arg_is_float: bool,
    arg_high_precision: bool,
    splat_columns: i32,
) -> SplatSwizzlePlan {
    plan_splat_cast_to_swizzle(
        expr_kind,
        arg_kind,
        arg_is_float,
        arg_high_precision,
        splat_columns,
    )
}

// ============================================================================
// 15. RewriteIndexedSwizzle
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_transform_plan_rewrite_indexed_swizzle(
    base_expr_kind: i32,
    components: *const i8,
    component_count: usize,
) -> IndexedSwizzlePlan {
    plan_rewrite_indexed_swizzle(base_expr_kind, slice_from_raw(components, component_count))
}

// ============================================================================
// 16-18. DebugTracePriv & Tracer (TraceHook)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_trace_get_slot_component_suffix(
    columns: u8,
    rows: u8,
    component_index: u8,
    cb: FfiStringCallback,
    ctx: *mut c_void,
) {
    let s = get_slot_component_suffix(columns, rows, component_index);
    if let Some(f) = cb {
        f(ctx, s.as_ptr(), s.len());
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_trace_interpret_value_bits(
    number_kind: i8,
    value_bits: i32,
) -> f64 {
    interpret_value_bits(number_kind, value_bits)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_trace_slot_value_to_string(
    number_kind: i8,
    value: f64,
    cb: FfiStringCallback,
    ctx: *mut c_void,
) {
    let s = slot_value_to_string(number_kind, value);
    if let Some(f) = cb {
        f(ctx, s.as_ptr(), s.len());
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_trace_get_slot_value(
    number_kind: i8,
    value_bits: i32,
    cb: FfiStringCallback,
    ctx: *mut c_void,
) {
    let s = get_slot_value(number_kind, value_bits);
    if let Some(f) = cb {
        f(ctx, s.as_ptr(), s.len());
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_trace_split_source_lines(
    source_ptr: *const u8,
    source_len: usize,
    cb: FfiStringCallback,
    ctx: *mut c_void,
) {
    let lines = split_source_lines(str_from_raw(source_ptr, source_len));
    if let Some(f) = cb {
        for line in &lines {
            f(ctx, line.as_ptr(), line.len());
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_trace_dump(
    slots: *const FfiSlotDebugInfo,
    slot_count: usize,
    funcs: *const FfiStringSlice,
    func_count: usize,
    trace: *const TraceInfo,
    trace_count: usize,
    cb: FfiStringCallback,
    ctx: *mut c_void,
) {
    let raw_slots = slice_from_raw(slots, slot_count);
    let rust_slots: Vec<SlotDebugInfo> = raw_slots
        .iter()
        .map(|s| SlotDebugInfo {
            name: str_from_raw(s.name_ptr, s.name_len).to_string(),
            columns: s.columns,
            rows: s.rows,
            component_index: s.component_index,
            group_index: s.group_index,
            number_kind: s.number_kind,
            line: s.line,
            fn_return_value: s.fn_return_value,
        })
        .collect();

    let raw_funcs = slice_from_raw(funcs, func_count);
    let rust_funcs: Vec<FunctionDebugInfo> = raw_funcs
        .iter()
        .map(|f| FunctionDebugInfo {
            name: str_from_raw(f.ptr, f.len).to_string(),
        })
        .collect();

    let rust_trace = slice_from_raw(trace, trace_count);
    let dumped = dump_trace(&rust_slots, &rust_funcs, rust_trace);
    if let Some(f) = cb {
        f(ctx, dumped.as_ptr(), dumped.len());
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_trace_make_op(op: i32, d0: i32, d1: i32) -> TraceInfo {
    match TraceOp::from_i32(op) {
        Some(TraceOp::Line) => make_line_op(d0),
        Some(TraceOp::Var) => make_var_op(d0, d1),
        Some(TraceOp::Enter) => make_enter_op(d0),
        Some(TraceOp::Exit) => make_exit_op(d0),
        Some(TraceOp::Scope) => make_scope_op(d0),
        None => TraceInfo { op, data: [d0, d1] },
    }
}

// ============================================================================
// 19. DebugTracePlayer
// ============================================================================

#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn skia_rs_sksl_trace_player_reset(
    has_trace: bool,
    slot_meta: *const SlotMeta,
    slot_count: usize,
    trace_info: *const TraceInfo,
    trace_count: usize,
    existing_lines: *const LineCountEntry,
    existing_line_count: usize,
    cb: FfiPlayerStateCallback,
    ctx: *mut c_void,
) {
    let mut player = TracePlayer::new();
    for entry in slice_from_raw(existing_lines, existing_line_count) {
        player.line_numbers.insert(entry.line, entry.count);
    }
    player.reset(
        has_trace,
        slice_from_raw(slot_meta, slot_count).to_vec(),
        slice_from_raw(trace_info, trace_count).to_vec(),
    );
    emit_player_state(&player, cb, ctx);
}

#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn skia_rs_sksl_trace_player_step_op(
    mode: i32,
    single_pos: usize,
    has_trace: bool,
    slot_meta: *const SlotMeta,
    slot_count: usize,
    trace_info: *const TraceInfo,
    trace_count: usize,
    cursor: usize,
    scope: i32,
    slots: *const PlayerSlot,
    stack_headers: *const StackFrameHeader,
    stack_depth: usize,
    stack_masks_packed: *const u8,
    stack_masks_len: usize,
    dirty_mask_packed: *const u8,
    dirty_mask_len: usize,
    return_values_packed: *const u8,
    return_values_len: usize,
    line_numbers: *const LineCountEntry,
    line_count: usize,
    breakpoints: *const i32,
    breakpoint_count: usize,
    cb: FfiPlayerStateCallback,
    ctx: *mut c_void,
) -> bool {
    let mut player = TracePlayer::from_snapshot(
        has_trace,
        slice_from_raw(slot_meta, slot_count),
        slice_from_raw(trace_info, trace_count),
        cursor,
        scope,
        slice_from_raw(slots, slot_count),
        slice_from_raw(stack_headers, stack_depth),
        slice_from_raw(stack_masks_packed, stack_masks_len),
        slice_from_raw(dirty_mask_packed, dirty_mask_len),
        slice_from_raw(return_values_packed, return_values_len),
        slice_from_raw(line_numbers, line_count),
        slice_from_raw(breakpoints, breakpoint_count),
    );

    let mut ret = false;
    match mode {
        x if x == PlayerStepMode::Step as i32 => player.step(),
        x if x == PlayerStepMode::StepOver as i32 => player.step_over(),
        x if x == PlayerStepMode::StepOut as i32 => player.step_out(),
        x if x == PlayerStepMode::Run as i32 => player.run(),
        x if x == PlayerStepMode::TidyOnly as i32 => player.tidy_state(),
        x if x == PlayerStepMode::ExecuteSingle as i32 => {
            ret = player.execute(single_pos);
        }
        _ => {}
    }

    emit_player_state(&player, cb, ctx);
    ret
}

#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn skia_rs_sksl_trace_player_get_variables_for_display_mask(
    slot_meta: *const SlotMeta,
    slot_count: usize,
    slots: *const PlayerSlot,
    display_mask_packed: *const u8,
    display_mask_len: usize,
    dirty_mask_packed: *const u8,
    dirty_mask_len: usize,
    cb: FfiVarDataSliceCallback,
    ctx: *mut c_void,
) {
    let vars = compute_variables_for_display_mask(
        slice_from_raw(slot_meta, slot_count),
        slice_from_raw(slots, slot_count),
        slice_from_raw(display_mask_packed, display_mask_len),
        slice_from_raw(dirty_mask_packed, dirty_mask_len),
    );
    if let Some(f) = cb {
        f(ctx, vars.as_ptr(), vars.len());
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_trace_player_update_variable_write_time(
    slot_meta: *const SlotMeta,
    slot_count: usize,
    slots: *mut PlayerSlot,
    slot_idx: i32,
    write_time: usize,
) {
    update_variable_write_time_in_place(
        slice_from_raw(slot_meta, slot_count),
        slice_from_raw_mut(slots, slot_count),
        slot_idx,
        write_time,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_trace_player_get_call_stack(
    stack_headers: *const StackFrameHeader,
    stack_len: usize,
    cb: FfiI32SliceCallback,
    ctx: *mut c_void,
) {
    let headers = slice_from_raw(stack_headers, stack_len);
    let funcs: Vec<i32> = if headers.len() <= 1 {
        Vec::new()
    } else {
        headers[1..].iter().map(|h| h.function).collect()
    };
    if let Some(f) = cb {
        f(ctx, funcs.as_ptr(), funcs.len());
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_trace_player_get_stack_depth(stack_len: usize) -> i32 {
    if stack_len == 0 {
        0
    } else {
        (stack_len - 1) as i32
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_trace_player_get_current_line(
    stack_headers: *const StackFrameHeader,
    stack_len: usize,
) -> i32 {
    let headers = slice_from_raw(stack_headers, stack_len);
    headers.last().map_or(-1, |h| h.line)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_trace_player_get_current_line_in_stack_frame(
    stack_headers: *const StackFrameHeader,
    stack_len: usize,
    stack_frame_index: i32,
) -> i32 {
    let headers = slice_from_raw(stack_headers, stack_len);
    let idx = stack_frame_index + 1;
    if idx <= 0 || (idx as usize) >= headers.len() {
        -1
    } else {
        headers[idx as usize].line
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_trace_player_trace_has_completed(
    has_trace: bool,
    cursor: usize,
    trace_count: usize,
) -> bool {
    !has_trace || cursor >= trace_count
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_trace_player_at_breakpoint(
    current_line: i32,
    breakpoints: *const i32,
    breakpoint_count: usize,
) -> bool {
    slice_from_raw(breakpoints, breakpoint_count).contains(&current_line)
}
