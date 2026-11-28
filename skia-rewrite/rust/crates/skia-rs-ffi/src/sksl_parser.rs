//! C++/Rust FFI exports for Phase 3 Module P3.4 (`skia-rs-sksl-parser`).
//!
//! Thin `extern "C"` wrappers delegating all ConstantFolder, Compiler, Inliner,
//! and Parser logic to the `#![forbid(unsafe_code)]` crate `skia_rs_sksl_parser`.

use std::ffi::c_void;
use std::slice;

use skia_rs_sksl_parser::compiler::{
    finalize_settings, format_error_count, format_error_with_source_caret,
    module_for_program_kind, module_minify_plan, program_finalize_plan, program_optimize_plan,
    FinalizedSettings,
};
use skia_rs_sksl_parser::constant_folder::{
    is_constant_splat, simplify, ConstantFoldInput, ConstantFoldResult, FoldError, SlotValue,
};
use skia_rs_sksl_parser::inliner::{
    argument_needs_scratch_variable, candidate_can_be_inlined, classify_call_replacement,
    classify_expr_candidate_visit, classify_return_action, expected_inlined_stmt_count,
    filter_candidates_by_cost, find_parent_statement_index, format_missing_return_error,
    is_safe_to_inline, needs_result_scratch_variable, over_inline_statement_limit,
    parent_requires_scoped_block, resolve_statement_remap, should_visit_binary_rhs, ArgScratchInfo,
    CandidateCostInfo, ParamInlineInfo,
};
use skia_rs_sksl_parser::parser::{
    apply_layout_int, assignment_op_for_token, is_whitespace_token, lookup_layout_qualifier,
    parse_modifier_token, parse_sksl_float, parse_sksl_int, range_of_at_least_one_char,
    unary_op_for_token, ExprHandle, FfiForLoopPositions, FfiParsedField, FfiTypeLookup,
    FuncDeclHandle, ParserEngine, ParserHost, StmtHandle, SymTabHandle, TypeHandle, VarHandle,
};
use skia_rs_sksl_parser::types::{
    BlockKind, FfiLayout, FfiModifiers, FfiPosition, OperatorKind, OverrideFlag, ProgramKind,
    RawToken, ReturnComplexity, TokenKind, VariableStorage, Version,
};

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
unsafe fn slice_from_raw_mut<'a, T>(ptr: *mut T, len: usize) -> &'a mut [T] {
    if ptr.is_null() || len == 0 {
        &mut []
    } else {
        slice::from_raw_parts_mut(ptr, len)
    }
}

pub type FfiBytesCallback =
    Option<unsafe extern "C" fn(ctx: *mut c_void, ptr: *const u8, len: usize)>;

// ============================================================================
// 1. ConstantFolder FFI
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_parser_cf_is_constant_splat(
    slots: *const SlotValue,
    count: usize,
    value: f64,
) -> bool {
    is_constant_splat(slice_from_raw(slots, count), value)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_parser_cf_simplify(
    input: *const ConstantFoldInput,
    left_slots: *const SlotValue,
    left_count: usize,
    right_slots: *const SlotValue,
    right_count: usize,
    out: *mut ConstantFoldResult,
) -> bool {
    if input.is_null() || out.is_null() {
        return false;
    }
    let res = simplify(
        &*input,
        slice_from_raw(left_slots, left_count),
        slice_from_raw(right_slots, right_count),
    );
    *out = res;
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_parser_cf_error_message(
    error_code: i32,
    out_ptr: *mut *const u8,
    out_len: *mut usize,
) {
    let err = match error_code {
        1 => FoldError::DivisionByZero,
        2 => FoldError::ArithmeticOverflow,
        3 => FoldError::ShiftOutOfRange,
        _ => FoldError::None,
    };
    let msg = err.message();
    if !out_ptr.is_null() {
        *out_ptr = msg.as_ptr();
    }
    if !out_len.is_null() {
        *out_len = msg.len();
    }
}

// ============================================================================
// 2. Compiler FFI
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_sksl_parser_compiler_module_for_program_kind(kind: i8) -> i32 {
    let pk = ProgramKind::from_i8(kind).unwrap_or(ProgramKind::Fragment);
    module_for_program_kind(pk) as i32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_parser_compiler_finalize_settings(
    settings: *mut FinalizedSettings,
    kind: i8,
    optimizer_override: i32,
    inliner_override: i32,
) {
    if settings.is_null() {
        return;
    }
    let pk = ProgramKind::from_i8(kind).unwrap_or(ProgramKind::Fragment);
    finalize_settings(
        &mut *settings,
        pk,
        OverrideFlag::from_i32(optimizer_override),
        OverrideFlag::from_i32(inliner_override),
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_parser_compiler_program_optimize_plan(
    optimize: bool,
    has_errors: bool,
    optimize_size: bool,
    out_passes: *mut i32,
    capacity: usize,
) -> usize {
    let plan = program_optimize_plan(optimize, has_errors, optimize_size);
    let dst = slice_from_raw_mut(out_passes, capacity);
    let n = plan.len().min(dst.len());
    for i in 0..n {
        dst[i] = plan[i] as i32;
    }
    n
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_parser_compiler_module_minify_plan(
    kind: i8,
    shrink_symbols: bool,
    out_passes: *mut i32,
    capacity: usize,
) -> usize {
    let pk = ProgramKind::from_i8(kind).unwrap_or(ProgramKind::Fragment);
    let plan = module_minify_plan(pk, shrink_symbols);
    let dst = slice_from_raw_mut(out_passes, capacity);
    let n = plan.len().min(dst.len());
    for i in 0..n {
        dst[i] = plan[i] as i32;
    }
    n
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_parser_compiler_program_finalize_plan(
    strict_es2_mode: bool,
    out_passes: *mut i32,
    capacity: usize,
) -> usize {
    let plan = program_finalize_plan(strict_es2_mode);
    let dst = slice_from_raw_mut(out_passes, capacity);
    let n = plan.len().min(dst.len());
    for i in 0..n {
        dst[i] = plan[i] as i32;
    }
    n
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_parser_compiler_format_error(
    msg_ptr: *const u8,
    msg_len: usize,
    src_ptr: *const u8,
    src_len: usize,
    has_source_ptr: bool,
    pos_valid: bool,
    start_offset: i32,
    end_offset: i32,
    cb: FfiBytesCallback,
    ctx: *mut c_void,
) {
    let msg = slice_from_raw(msg_ptr, msg_len);
    let src = slice_from_raw(src_ptr, src_len);
    let formatted = format_error_with_source_caret(
        msg,
        src,
        has_source_ptr,
        pos_valid,
        start_offset,
        end_offset,
    );
    if let Some(f) = cb {
        f(ctx, formatted.as_ptr(), formatted.len());
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_parser_compiler_format_error_count(
    count: i32,
    cb: FfiBytesCallback,
    ctx: *mut c_void,
) {
    let formatted = format_error_count(count);
    if let Some(f) = cb {
        f(ctx, formatted.as_ptr(), formatted.len());
    }
}

// ============================================================================
// 3. Inliner FFI
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_sksl_parser_inliner_over_statement_limit(
    is_builtin_code: bool,
    inlined_statement_counter: i32,
) -> bool {
    over_inline_statement_limit(is_builtin_code, inlined_statement_counter)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_parser_inliner_is_safe_to_inline(
    inline_threshold: i32,
    is_builtin_code: bool,
    inlined_statement_counter: i32,
    has_definition: bool,
    is_no_inline: bool,
    return_complexity: i32,
    params: *const ParamInlineInfo,
    param_count: usize,
) -> bool {
    is_safe_to_inline(
        inline_threshold,
        is_builtin_code,
        inlined_statement_counter,
        has_definition,
        is_no_inline,
        ReturnComplexity::from_i32(return_complexity),
        slice_from_raw(params, param_count),
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_parser_inliner_argument_needs_scratch(
    info: *const ArgScratchInfo,
) -> bool {
    if info.is_null() {
        return true;
    }
    argument_needs_scratch_variable(&*info)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_parser_inliner_candidate_can_be_inlined(
    func_inlinable: bool,
    opaque_args: *const ArgScratchInfo,
    opaque_arg_count: usize,
) -> bool {
    candidate_can_be_inlined(func_inlinable, slice_from_raw(opaque_args, opaque_arg_count))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_parser_inliner_filter_candidates_by_cost(
    candidates: *const CandidateCostInfo,
    count: usize,
    inline_threshold: i32,
    keep_out: *mut bool,
) {
    filter_candidates_by_cost(
        slice_from_raw(candidates, count),
        inline_threshold,
        slice_from_raw_mut(keep_out, count),
    );
}

#[no_mangle]
pub extern "C" fn skia_rs_sksl_parser_inliner_needs_result_scratch(
    return_complexity: i32,
    return_is_void: bool,
) -> bool {
    needs_result_scratch_variable(ReturnComplexity::from_i32(return_complexity), return_is_void)
}

#[no_mangle]
pub extern "C" fn skia_rs_sksl_parser_inliner_classify_return(
    has_return_expr: bool,
    return_complexity: i32,
) -> i32 {
    classify_return_action(has_return_expr, ReturnComplexity::from_i32(return_complexity)) as i32
}

#[no_mangle]
pub extern "C" fn skia_rs_sksl_parser_inliner_classify_call_replacement(
    has_result_expr: bool,
    return_is_void: bool,
) -> i32 {
    classify_call_replacement(has_result_expr, return_is_void) as i32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_parser_inliner_format_missing_return_error(
    name_ptr: *const u8,
    name_len: usize,
    cb: FfiBytesCallback,
    ctx: *mut c_void,
) {
    let bytes = slice_from_raw(name_ptr, name_len);
    let name = String::from_utf8_lossy(bytes);
    let msg = format_missing_return_error(&name);
    if let Some(f) = cb {
        f(ctx, msg.as_ptr(), msg.len());
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_sksl_parser_inliner_expected_stmt_count(
    arg_count: i32,
    body_child_count: i32,
) -> i32 {
    expected_inlined_stmt_count(arg_count, body_child_count)
}

#[no_mangle]
pub extern "C" fn skia_rs_sksl_parser_inliner_parent_requires_scoped_block(
    inlined_is_block: bool,
    has_parent: bool,
    parent_stmt_kind: i32,
    parent_is_scopeless_block: bool,
) -> bool {
    parent_requires_scoped_block(
        inlined_is_block,
        has_parent,
        parent_stmt_kind,
        parent_is_scopeless_block,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_parser_inliner_find_parent_stmt_index(
    stack_is_scopeless_block: *const bool,
    len: usize,
) -> i32 {
    find_parent_statement_index(slice_from_raw(stack_is_scopeless_block, len))
}

#[no_mangle]
pub extern "C" fn skia_rs_sksl_parser_inliner_should_visit_binary_rhs(op: u8) -> bool {
    match OperatorKind::from_u8(op) {
        Some(o) => should_visit_binary_rhs(o),
        None => true,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_parser_inliner_resolve_stmt_remap(
    start: u64,
    keys: *const u64,
    values: *const u64,
    len: usize,
) -> u64 {
    resolve_statement_remap(start, slice_from_raw(keys, len), slice_from_raw(values, len))
}

#[no_mangle]
pub extern "C" fn skia_rs_sksl_parser_inliner_classify_expr_visit(kind: i32) -> i32 {
    classify_expr_candidate_visit(kind) as i32
}

// ============================================================================
// 4. Parser FFI (Full Recursive-Descent Engine + Standalone Helpers)
// ============================================================================

/// C callback table bridging `ParserHost` to C++ `SkSL::Parser` IR factories.
#[repr(C)]
pub struct FfiParserHostVTable {
    pub lexer_next: unsafe extern "C" fn(ctx: *mut c_void) -> RawToken,
    pub lexer_checkpoint: unsafe extern "C" fn(ctx: *mut c_void) -> i32,
    pub lexer_rewind: unsafe extern "C" fn(ctx: *mut c_void, offset: i32),

    pub report_error:
        unsafe extern "C" fn(ctx: *mut c_void, pos: FfiPosition, msg_ptr: *const u8, msg_len: usize),

    pub push_checkpoint: unsafe extern "C" fn(ctx: *mut c_void) -> usize,
    pub accept_checkpoint: unsafe extern "C" fn(ctx: *mut c_void, id: usize),
    pub rewind_checkpoint: unsafe extern "C" fn(ctx: *mut c_void, id: usize),

    pub set_required_sksl_version: unsafe extern "C" fn(ctx: *mut c_void, version: i32),

    pub is_builtin_type:
        unsafe extern "C" fn(ctx: *mut c_void, name_ptr: *const u8, name_len: usize) -> bool,
    pub is_type:
        unsafe extern "C" fn(ctx: *mut c_void, name_ptr: *const u8, name_len: usize) -> bool,
    pub resolve_type: unsafe extern "C" fn(
        ctx: *mut c_void,
        pos: FfiPosition,
        qualifier_range: FfiPosition,
        modifiers: *mut FfiModifiers,
        name_ptr: *const u8,
        name_len: usize,
    ) -> FfiTypeLookup,
    pub invalid_type: unsafe extern "C" fn(ctx: *mut c_void) -> TypeHandle,
    pub poison_type: unsafe extern "C" fn(ctx: *mut c_void) -> TypeHandle,

    pub array_type: unsafe extern "C" fn(
        ctx: *mut c_void,
        base: TypeHandle,
        count: i32,
        pos: FfiPosition,
    ) -> TypeHandle,
    pub unsized_array_type:
        unsafe extern "C" fn(ctx: *mut c_void, base: TypeHandle, pos: FfiPosition) -> TypeHandle,

    pub push_symbol_table: unsafe extern "C" fn(ctx: *mut c_void) -> SymTabHandle,
    pub pop_symbol_table: unsafe extern "C" fn(ctx: *mut c_void),
    pub free_symbol_table: unsafe extern "C" fn(ctx: *mut c_void, symtab: SymTabHandle),
    pub add_decl_params_to_symbol_table:
        unsafe extern "C" fn(ctx: *mut c_void, decl: FuncDeclHandle, symtab: SymTabHandle),

    pub add_extension: unsafe extern "C" fn(
        ctx: *mut c_void,
        pos: FfiPosition,
        name_ptr: *const u8,
        name_len: usize,
        behavior_ptr: *const u8,
        behavior_len: usize,
    ),
    pub add_modifiers_declaration:
        unsafe extern "C" fn(ctx: *mut c_void, mods: *const FfiModifiers) -> bool,
    pub convert_function_declaration: unsafe extern "C" fn(
        ctx: *mut c_void,
        pos: FfiPosition,
        mods: *const FfiModifiers,
        name_ptr: *const u8,
        name_len: usize,
        params_ptr: *const VarHandle,
        params_len: usize,
        start_pos: FfiPosition,
        return_type: TypeHandle,
    ) -> FuncDeclHandle,
    pub add_function_prototype:
        unsafe extern "C" fn(ctx: *mut c_void, decl: FuncDeclHandle) -> bool,
    pub define_function: unsafe extern "C" fn(
        ctx: *mut c_void,
        pos: FfiPosition,
        decl: FuncDeclHandle,
        body: StmtHandle,
    ) -> bool,

    pub add_global_var_declaration: unsafe extern "C" fn(
        ctx: *mut c_void,
        pos: FfiPosition,
        mods: *const FfiModifiers,
        var_type: TypeHandle,
        name_pos: FfiPosition,
        name_ptr: *const u8,
        name_len: usize,
        initializer: ExprHandle,
    ),
    pub convert_local_var_declaration: unsafe extern "C" fn(
        ctx: *mut c_void,
        pos: FfiPosition,
        mods: *const FfiModifiers,
        var_type: TypeHandle,
        name_pos: FfiPosition,
        name_ptr: *const u8,
        name_len: usize,
        initializer: ExprHandle,
    ) -> StmtHandle,
    pub make_compound_statement: unsafe extern "C" fn(
        ctx: *mut c_void,
        existing: StmtHandle,
        additional: StmtHandle,
    ) -> StmtHandle,

    pub convert_struct_definition: unsafe extern "C" fn(
        ctx: *mut c_void,
        pos: FfiPosition,
        name_ptr: *const u8,
        name_len: usize,
        fields_ptr: *const FfiParsedField,
        fields_len: usize,
    ) -> TypeHandle,
    pub convert_parameter: unsafe extern "C" fn(
        ctx: *mut c_void,
        pos: FfiPosition,
        mods: *const FfiModifiers,
        param_type: TypeHandle,
        name_pos: FfiPosition,
        name_ptr: *const u8,
        name_len: usize,
        storage: i8,
    ) -> VarHandle,
    pub convert_interface_block: unsafe extern "C" fn(
        ctx: *mut c_void,
        pos: FfiPosition,
        mods: *const FfiModifiers,
        type_name_ptr: *const u8,
        type_name_len: usize,
        fields_ptr: *const FfiParsedField,
        fields_len: usize,
        instance_name_ptr: *const u8,
        instance_name_len: usize,
        array_size: i64,
    ) -> bool,

    pub make_nop: unsafe extern "C" fn(ctx: *mut c_void) -> StmtHandle,
    pub statement_or_nop:
        unsafe extern "C" fn(ctx: *mut c_void, pos: FfiPosition, stmt: StmtHandle) -> StmtHandle,
    pub make_block: unsafe extern "C" fn(
        ctx: *mut c_void,
        pos: FfiPosition,
        stmts_ptr: *const StmtHandle,
        stmts_len: usize,
        block_kind: i32,
        symtab: SymTabHandle,
        force_real_block: bool,
    ) -> StmtHandle,
    pub convert_if: unsafe extern "C" fn(
        ctx: *mut c_void,
        pos: FfiPosition,
        test: ExprHandle,
        if_true: StmtHandle,
        if_false: StmtHandle,
    ) -> StmtHandle,
    pub convert_do: unsafe extern "C" fn(
        ctx: *mut c_void,
        pos: FfiPosition,
        body: StmtHandle,
        test: ExprHandle,
    ) -> StmtHandle,
    pub convert_while: unsafe extern "C" fn(
        ctx: *mut c_void,
        pos: FfiPosition,
        test: ExprHandle,
        body: StmtHandle,
    ) -> StmtHandle,
    pub convert_for: unsafe extern "C" fn(
        ctx: *mut c_void,
        pos: FfiPosition,
        loop_positions: FfiForLoopPositions,
        initializer: StmtHandle,
        test: ExprHandle,
        next: ExprHandle,
        body: StmtHandle,
        symtab: SymTabHandle,
    ) -> StmtHandle,
    pub convert_switch: unsafe extern "C" fn(
        ctx: *mut c_void,
        pos: FfiPosition,
        value: ExprHandle,
        case_values_ptr: *const ExprHandle,
        case_blocks_ptr: *const StmtHandle,
        case_count: usize,
        symtab: SymTabHandle,
    ) -> StmtHandle,
    pub make_return:
        unsafe extern "C" fn(ctx: *mut c_void, pos: FfiPosition, expr: ExprHandle) -> StmtHandle,
    pub make_break: unsafe extern "C" fn(ctx: *mut c_void, pos: FfiPosition) -> StmtHandle,
    pub make_continue: unsafe extern "C" fn(ctx: *mut c_void, pos: FfiPosition) -> StmtHandle,
    pub convert_discard: unsafe extern "C" fn(ctx: *mut c_void, pos: FfiPosition) -> StmtHandle,
    pub convert_expression_statement:
        unsafe extern "C" fn(ctx: *mut c_void, expr: ExprHandle) -> StmtHandle,

    pub make_poison: unsafe extern "C" fn(ctx: *mut c_void, pos: FfiPosition) -> ExprHandle,
    pub expr_or_poison:
        unsafe extern "C" fn(ctx: *mut c_void, pos: FfiPosition, expr: ExprHandle) -> ExprHandle,
    pub expr_position: unsafe extern "C" fn(ctx: *mut c_void, expr: ExprHandle) -> FfiPosition,
    pub set_expr_position:
        unsafe extern "C" fn(ctx: *mut c_void, expr: ExprHandle, pos: FfiPosition),
    pub expr_is_poison: unsafe extern "C" fn(ctx: *mut c_void, expr: ExprHandle) -> bool,
    pub expr_get_constant_int:
        unsafe extern "C" fn(ctx: *mut c_void, expr: ExprHandle, out: *mut i64) -> bool,

    pub instantiate_symbol_ref: unsafe extern "C" fn(
        ctx: *mut c_void,
        name_ptr: *const u8,
        name_len: usize,
        pos: FfiPosition,
    ) -> ExprHandle,
    pub make_int_literal:
        unsafe extern "C" fn(ctx: *mut c_void, pos: FfiPosition, val: i64) -> ExprHandle,
    pub make_float_literal:
        unsafe extern "C" fn(ctx: *mut c_void, pos: FfiPosition, val: f32) -> ExprHandle,
    pub make_bool_literal:
        unsafe extern "C" fn(ctx: *mut c_void, pos: FfiPosition, val: bool) -> ExprHandle,
    pub convert_binary: unsafe extern "C" fn(
        ctx: *mut c_void,
        pos: FfiPosition,
        left: ExprHandle,
        op: u8,
        right: ExprHandle,
    ) -> ExprHandle,
    pub convert_ternary: unsafe extern "C" fn(
        ctx: *mut c_void,
        pos: FfiPosition,
        test: ExprHandle,
        if_true: ExprHandle,
        if_false: ExprHandle,
    ) -> ExprHandle,
    pub convert_prefix: unsafe extern "C" fn(
        ctx: *mut c_void,
        pos: FfiPosition,
        op: u8,
        operand: ExprHandle,
    ) -> ExprHandle,
    pub convert_postfix: unsafe extern "C" fn(
        ctx: *mut c_void,
        pos: FfiPosition,
        operand: ExprHandle,
        op: u8,
    ) -> ExprHandle,
    pub convert_index: unsafe extern "C" fn(
        ctx: *mut c_void,
        pos: FfiPosition,
        base: ExprHandle,
        index: ExprHandle,
    ) -> ExprHandle,
    pub convert_swizzle_or_field: unsafe extern "C" fn(
        ctx: *mut c_void,
        pos: FfiPosition,
        base: ExprHandle,
        mask_ptr: *const u8,
        mask_len: usize,
        mask_pos: FfiPosition,
    ) -> ExprHandle,
    pub convert_call: unsafe extern "C" fn(
        ctx: *mut c_void,
        pos: FfiPosition,
        base: ExprHandle,
        args_ptr: *const ExprHandle,
        args_len: usize,
    ) -> ExprHandle,

    pub free_expr: unsafe extern "C" fn(ctx: *mut c_void, expr: ExprHandle),
    pub free_stmt: unsafe extern "C" fn(ctx: *mut c_void, stmt: StmtHandle),
    pub free_var: unsafe extern "C" fn(ctx: *mut c_void, var: VarHandle),
}

struct FfiHostAdapter<'a> {
    vt: &'a FfiParserHostVTable,
    ctx: *mut c_void,
}

impl<'a> ParserHost for FfiHostAdapter<'a> {
    fn lexer_next(&mut self) -> RawToken {
        unsafe { (self.vt.lexer_next)(self.ctx) }
    }
    fn lexer_checkpoint(&self) -> i32 {
        unsafe { (self.vt.lexer_checkpoint)(self.ctx) }
    }
    fn lexer_rewind(&mut self, offset: i32) {
        unsafe { (self.vt.lexer_rewind)(self.ctx, offset) }
    }
    fn report_error(&mut self, pos: FfiPosition, msg: &[u8]) {
        unsafe { (self.vt.report_error)(self.ctx, pos, msg.as_ptr(), msg.len()) }
    }
    fn push_checkpoint(&mut self) -> usize {
        unsafe { (self.vt.push_checkpoint)(self.ctx) }
    }
    fn accept_checkpoint(&mut self, id: usize) {
        unsafe { (self.vt.accept_checkpoint)(self.ctx, id) }
    }
    fn rewind_checkpoint(&mut self, id: usize) {
        unsafe { (self.vt.rewind_checkpoint)(self.ctx, id) }
    }
    fn set_required_sksl_version(&mut self, version: Version) {
        unsafe { (self.vt.set_required_sksl_version)(self.ctx, version as i32) }
    }
    fn is_builtin_type(&self, name: &[u8]) -> bool {
        unsafe { (self.vt.is_builtin_type)(self.ctx, name.as_ptr(), name.len()) }
    }
    fn is_type(&self, name: &[u8]) -> bool {
        unsafe { (self.vt.is_type)(self.ctx, name.as_ptr(), name.len()) }
    }
    fn resolve_type(
        &mut self,
        pos: FfiPosition,
        qualifier_range: FfiPosition,
        modifiers: Option<&mut FfiModifiers>,
        name: &[u8],
    ) -> FfiTypeLookup {
        let mod_ptr = match modifiers {
            Some(m) => m as *mut FfiModifiers,
            None => std::ptr::null_mut(),
        };
        unsafe {
            (self.vt.resolve_type)(
                self.ctx,
                pos,
                qualifier_range,
                mod_ptr,
                name.as_ptr(),
                name.len(),
            )
        }
    }
    fn invalid_type(&self) -> TypeHandle {
        unsafe { (self.vt.invalid_type)(self.ctx) }
    }
    fn poison_type(&self) -> TypeHandle {
        unsafe { (self.vt.poison_type)(self.ctx) }
    }
    fn array_type(&mut self, base: TypeHandle, count: i32, pos: FfiPosition) -> TypeHandle {
        unsafe { (self.vt.array_type)(self.ctx, base, count, pos) }
    }
    fn unsized_array_type(&mut self, base: TypeHandle, pos: FfiPosition) -> TypeHandle {
        unsafe { (self.vt.unsized_array_type)(self.ctx, base, pos) }
    }
    fn push_symbol_table(&mut self) -> SymTabHandle {
        unsafe { (self.vt.push_symbol_table)(self.ctx) }
    }
    fn pop_symbol_table(&mut self) {
        unsafe { (self.vt.pop_symbol_table)(self.ctx) }
    }
    fn free_symbol_table(&mut self, symtab: SymTabHandle) {
        unsafe { (self.vt.free_symbol_table)(self.ctx, symtab) }
    }
    fn add_decl_params_to_symbol_table(&mut self, decl: FuncDeclHandle, symtab: SymTabHandle) {
        unsafe { (self.vt.add_decl_params_to_symbol_table)(self.ctx, decl, symtab) }
    }
    fn add_extension(&mut self, pos: FfiPosition, name: &[u8], behavior: &[u8]) {
        unsafe {
            (self.vt.add_extension)(
                self.ctx,
                pos,
                name.as_ptr(),
                name.len(),
                behavior.as_ptr(),
                behavior.len(),
            )
        }
    }
    fn add_modifiers_declaration(&mut self, mods: &FfiModifiers) -> bool {
        unsafe { (self.vt.add_modifiers_declaration)(self.ctx, mods as *const FfiModifiers) }
    }
    fn convert_function_declaration(
        &mut self,
        pos: FfiPosition,
        mods: &FfiModifiers,
        name: &[u8],
        params: &[VarHandle],
        start_pos: FfiPosition,
        return_type: TypeHandle,
    ) -> FuncDeclHandle {
        unsafe {
            (self.vt.convert_function_declaration)(
                self.ctx,
                pos,
                mods as *const FfiModifiers,
                name.as_ptr(),
                name.len(),
                params.as_ptr(),
                params.len(),
                start_pos,
                return_type,
            )
        }
    }
    fn add_function_prototype(&mut self, decl: FuncDeclHandle) -> bool {
        unsafe { (self.vt.add_function_prototype)(self.ctx, decl) }
    }
    fn define_function(
        &mut self,
        pos: FfiPosition,
        decl: FuncDeclHandle,
        body: StmtHandle,
    ) -> bool {
        unsafe { (self.vt.define_function)(self.ctx, pos, decl, body) }
    }
    fn add_global_var_declaration(
        &mut self,
        pos: FfiPosition,
        mods: &FfiModifiers,
        var_type: TypeHandle,
        name_pos: FfiPosition,
        name: &[u8],
        initializer: ExprHandle,
    ) {
        unsafe {
            (self.vt.add_global_var_declaration)(
                self.ctx,
                pos,
                mods as *const FfiModifiers,
                var_type,
                name_pos,
                name.as_ptr(),
                name.len(),
                initializer,
            )
        }
    }
    fn convert_local_var_declaration(
        &mut self,
        pos: FfiPosition,
        mods: &FfiModifiers,
        var_type: TypeHandle,
        name_pos: FfiPosition,
        name: &[u8],
        initializer: ExprHandle,
    ) -> StmtHandle {
        unsafe {
            (self.vt.convert_local_var_declaration)(
                self.ctx,
                pos,
                mods as *const FfiModifiers,
                var_type,
                name_pos,
                name.as_ptr(),
                name.len(),
                initializer,
            )
        }
    }
    fn make_compound_statement(
        &mut self,
        existing: StmtHandle,
        additional: StmtHandle,
    ) -> StmtHandle {
        unsafe { (self.vt.make_compound_statement)(self.ctx, existing, additional) }
    }
    fn convert_struct_definition(
        &mut self,
        pos: FfiPosition,
        name: &[u8],
        fields: &[FfiParsedField],
    ) -> TypeHandle {
        unsafe {
            (self.vt.convert_struct_definition)(
                self.ctx,
                pos,
                name.as_ptr(),
                name.len(),
                fields.as_ptr(),
                fields.len(),
            )
        }
    }
    fn convert_parameter(
        &mut self,
        pos: FfiPosition,
        mods: &FfiModifiers,
        param_type: TypeHandle,
        name_pos: FfiPosition,
        name: &[u8],
        storage: VariableStorage,
    ) -> VarHandle {
        unsafe {
            (self.vt.convert_parameter)(
                self.ctx,
                pos,
                mods as *const FfiModifiers,
                param_type,
                name_pos,
                name.as_ptr(),
                name.len(),
                storage as i8,
            )
        }
    }
    fn convert_interface_block(
        &mut self,
        pos: FfiPosition,
        mods: &FfiModifiers,
        type_name: &[u8],
        fields: &[FfiParsedField],
        instance_name: &[u8],
        array_size: i64,
    ) -> bool {
        unsafe {
            (self.vt.convert_interface_block)(
                self.ctx,
                pos,
                mods as *const FfiModifiers,
                type_name.as_ptr(),
                type_name.len(),
                fields.as_ptr(),
                fields.len(),
                instance_name.as_ptr(),
                instance_name.len(),
                array_size,
            )
        }
    }
    fn make_nop(&mut self) -> StmtHandle {
        unsafe { (self.vt.make_nop)(self.ctx) }
    }
    fn statement_or_nop(&mut self, pos: FfiPosition, stmt: StmtHandle) -> StmtHandle {
        unsafe { (self.vt.statement_or_nop)(self.ctx, pos, stmt) }
    }
    fn make_block(
        &mut self,
        pos: FfiPosition,
        stmts: &[StmtHandle],
        block_kind: BlockKind,
        symtab: SymTabHandle,
        force_real_block: bool,
    ) -> StmtHandle {
        unsafe {
            (self.vt.make_block)(
                self.ctx,
                pos,
                stmts.as_ptr(),
                stmts.len(),
                block_kind as i32,
                symtab,
                force_real_block,
            )
        }
    }
    fn convert_if(
        &mut self,
        pos: FfiPosition,
        test: ExprHandle,
        if_true: StmtHandle,
        if_false: StmtHandle,
    ) -> StmtHandle {
        unsafe { (self.vt.convert_if)(self.ctx, pos, test, if_true, if_false) }
    }
    fn convert_do(&mut self, pos: FfiPosition, body: StmtHandle, test: ExprHandle) -> StmtHandle {
        unsafe { (self.vt.convert_do)(self.ctx, pos, body, test) }
    }
    fn convert_while(
        &mut self,
        pos: FfiPosition,
        test: ExprHandle,
        body: StmtHandle,
    ) -> StmtHandle {
        unsafe { (self.vt.convert_while)(self.ctx, pos, test, body) }
    }
    fn convert_for(
        &mut self,
        pos: FfiPosition,
        loop_positions: FfiForLoopPositions,
        initializer: StmtHandle,
        test: ExprHandle,
        next: ExprHandle,
        body: StmtHandle,
        symtab: SymTabHandle,
    ) -> StmtHandle {
        unsafe {
            (self.vt.convert_for)(
                self.ctx,
                pos,
                loop_positions,
                initializer,
                test,
                next,
                body,
                symtab,
            )
        }
    }
    fn convert_switch(
        &mut self,
        pos: FfiPosition,
        value: ExprHandle,
        case_values: &[ExprHandle],
        case_blocks: &[StmtHandle],
        symtab: SymTabHandle,
    ) -> StmtHandle {
        unsafe {
            (self.vt.convert_switch)(
                self.ctx,
                pos,
                value,
                case_values.as_ptr(),
                case_blocks.as_ptr(),
                case_values.len().min(case_blocks.len()),
                symtab,
            )
        }
    }
    fn make_return(&mut self, pos: FfiPosition, expr: ExprHandle) -> StmtHandle {
        unsafe { (self.vt.make_return)(self.ctx, pos, expr) }
    }
    fn make_break(&mut self, pos: FfiPosition) -> StmtHandle {
        unsafe { (self.vt.make_break)(self.ctx, pos) }
    }
    fn make_continue(&mut self, pos: FfiPosition) -> StmtHandle {
        unsafe { (self.vt.make_continue)(self.ctx, pos) }
    }
    fn convert_discard(&mut self, pos: FfiPosition) -> StmtHandle {
        unsafe { (self.vt.convert_discard)(self.ctx, pos) }
    }
    fn convert_expression_statement(&mut self, expr: ExprHandle) -> StmtHandle {
        unsafe { (self.vt.convert_expression_statement)(self.ctx, expr) }
    }
    fn make_poison(&mut self, pos: FfiPosition) -> ExprHandle {
        unsafe { (self.vt.make_poison)(self.ctx, pos) }
    }
    fn expr_or_poison(&mut self, pos: FfiPosition, expr: ExprHandle) -> ExprHandle {
        unsafe { (self.vt.expr_or_poison)(self.ctx, pos, expr) }
    }
    fn expr_position(&self, expr: ExprHandle) -> FfiPosition {
        unsafe { (self.vt.expr_position)(self.ctx, expr) }
    }
    fn set_expr_position(&mut self, expr: ExprHandle, pos: FfiPosition) {
        unsafe { (self.vt.set_expr_position)(self.ctx, expr, pos) }
    }
    fn expr_is_poison(&self, expr: ExprHandle) -> bool {
        unsafe { (self.vt.expr_is_poison)(self.ctx, expr) }
    }
    fn expr_get_constant_int(&self, expr: ExprHandle) -> Option<i64> {
        let mut out = 0i64;
        if unsafe { (self.vt.expr_get_constant_int)(self.ctx, expr, &mut out) } {
            Some(out)
        } else {
            None
        }
    }
    fn instantiate_symbol_ref(&mut self, name: &[u8], pos: FfiPosition) -> ExprHandle {
        unsafe { (self.vt.instantiate_symbol_ref)(self.ctx, name.as_ptr(), name.len(), pos) }
    }
    fn make_int_literal(&mut self, pos: FfiPosition, val: i64) -> ExprHandle {
        unsafe { (self.vt.make_int_literal)(self.ctx, pos, val) }
    }
    fn make_float_literal(&mut self, pos: FfiPosition, val: f32) -> ExprHandle {
        unsafe { (self.vt.make_float_literal)(self.ctx, pos, val) }
    }
    fn make_bool_literal(&mut self, pos: FfiPosition, val: bool) -> ExprHandle {
        unsafe { (self.vt.make_bool_literal)(self.ctx, pos, val) }
    }
    fn convert_binary(
        &mut self,
        pos: FfiPosition,
        left: ExprHandle,
        op: OperatorKind,
        right: ExprHandle,
    ) -> ExprHandle {
        unsafe { (self.vt.convert_binary)(self.ctx, pos, left, op as u8, right) }
    }
    fn convert_ternary(
        &mut self,
        pos: FfiPosition,
        test: ExprHandle,
        if_true: ExprHandle,
        if_false: ExprHandle,
    ) -> ExprHandle {
        unsafe { (self.vt.convert_ternary)(self.ctx, pos, test, if_true, if_false) }
    }
    fn convert_prefix(
        &mut self,
        pos: FfiPosition,
        op: OperatorKind,
        operand: ExprHandle,
    ) -> ExprHandle {
        unsafe { (self.vt.convert_prefix)(self.ctx, pos, op as u8, operand) }
    }
    fn convert_postfix(
        &mut self,
        pos: FfiPosition,
        operand: ExprHandle,
        op: OperatorKind,
    ) -> ExprHandle {
        unsafe { (self.vt.convert_postfix)(self.ctx, pos, operand, op as u8) }
    }
    fn convert_index(
        &mut self,
        pos: FfiPosition,
        base: ExprHandle,
        index: ExprHandle,
    ) -> ExprHandle {
        unsafe { (self.vt.convert_index)(self.ctx, pos, base, index) }
    }
    fn convert_swizzle_or_field(
        &mut self,
        pos: FfiPosition,
        base: ExprHandle,
        mask: &[u8],
        mask_pos: FfiPosition,
    ) -> ExprHandle {
        unsafe {
            (self.vt.convert_swizzle_or_field)(
                self.ctx,
                pos,
                base,
                mask.as_ptr(),
                mask.len(),
                mask_pos,
            )
        }
    }
    fn convert_call(
        &mut self,
        pos: FfiPosition,
        base: ExprHandle,
        args: &[ExprHandle],
    ) -> ExprHandle {
        unsafe { (self.vt.convert_call)(self.ctx, pos, base, args.as_ptr(), args.len()) }
    }
    fn free_expr(&mut self, expr: ExprHandle) {
        unsafe { (self.vt.free_expr)(self.ctx, expr) }
    }
    fn free_stmt(&mut self, stmt: StmtHandle) {
        unsafe { (self.vt.free_stmt)(self.ctx, stmt) }
    }
    fn free_var(&mut self, var: VarHandle) {
        unsafe { (self.vt.free_var)(self.ctx, var) }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_parser_parse_declarations(
    src_ptr: *const u8,
    src_len: usize,
    program_kind: i8,
    vtable: *const FfiParserHostVTable,
    ctx: *mut c_void,
    out_fatal: *mut bool,
) {
    if vtable.is_null() {
        return;
    }
    let src = slice_from_raw(src_ptr, src_len);
    let kind = ProgramKind::from_i8(program_kind).unwrap_or(ProgramKind::Fragment);
    let host = FfiHostAdapter { vt: &*vtable, ctx };
    let mut engine = ParserEngine::new(src, kind, host);
    engine.parse_declarations();
    if !out_fatal.is_null() {
        *out_fatal = engine.encountered_fatal_error;
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_sksl_parser_is_whitespace_token(kind: i32) -> bool {
    match TokenKind::from_i32(kind) {
        Some(k) => is_whitespace_token(k),
        None => false,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_sksl_parser_parse_modifier_token(kind: i32) -> i32 {
    match TokenKind::from_i32(kind) {
        Some(k) => parse_modifier_token(k),
        None => 0,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_parser_lookup_layout_qualifier(
    name_ptr: *const u8,
    name_len: usize,
    out_flag: *mut i32,
    out_takes_int: *mut bool,
) -> bool {
    let name = slice_from_raw(name_ptr, name_len);
    match lookup_layout_qualifier(name) {
        Some((flag, takes_int)) => {
            if !out_flag.is_null() {
                *out_flag = flag;
            }
            if !out_takes_int.is_null() {
                *out_takes_int = takes_int;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_parser_apply_layout_int(
    layout: *mut FfiLayout,
    flag: i32,
    value: i32,
) {
    if !layout.is_null() {
        apply_layout_int(&mut *layout, flag, value);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_parser_parse_int(
    ptr: *const u8,
    len: usize,
    out: *mut i64,
) -> bool {
    match parse_sksl_int(slice_from_raw(ptr, len)) {
        Some(v) => {
            if !out.is_null() {
                *out = v;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_parser_parse_float(
    ptr: *const u8,
    len: usize,
    out: *mut f32,
) -> bool {
    match parse_sksl_float(slice_from_raw(ptr, len)) {
        Some(v) => {
            if !out.is_null() {
                *out = v;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_sksl_parser_range_of_at_least_one_char(
    start: i32,
    end: i32,
) -> FfiPosition {
    range_of_at_least_one_char(start, end)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_parser_assignment_op_for_token(
    kind: i32,
    out_op: *mut u8,
) -> bool {
    match TokenKind::from_i32(kind).and_then(assignment_op_for_token) {
        Some(op) => {
            if !out_op.is_null() {
                *out_op = op as u8;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_parser_unary_op_for_token(
    kind: i32,
    out_op: *mut u8,
) -> bool {
    match TokenKind::from_i32(kind).and_then(unary_op_for_token) {
        Some(op) => {
            if !out_op.is_null() {
                *out_op = op as u8;
            }
            true
        }
        None => false,
    }
}
