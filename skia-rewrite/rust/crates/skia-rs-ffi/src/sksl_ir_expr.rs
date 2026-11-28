//! C++/Rust FFI bindings for `skia-rs-sksl-ir-expr` (`Phase 3 Module P3.3`).

use std::slice;

use skia_rs_sksl_ir_expr::{
    access_swizzle::{self, SwizzleCtorArgInfo, SwizzleReorderedArg},
    constructors::{self, MatrixSlotLookup},
    functions::{
        self, FunctionFinalizerState, IntrinsicArgValue, IntrinsicEvalOutput, IntrinsicReturnInfo,
        MainParamDesc, MainParamFlags, MainReturnDesc,
    },
    literal, ops_expr, CoercionCost, ComparisonResult, ExpressionKind, IntrinsicKind, NumberKind,
    OperatorKind, OperatorPrecedence, ProgramKind, TypeKind, VariableStorage,
};

// ============================================================================
// Owned UTF-8 string & raw slice helpers
// ============================================================================

#[repr(C)]
pub struct SkiaRsSkSLExprString {
    pub ptr: *mut u8,
    pub len: usize,
    pub cap: usize,
}

impl SkiaRsSkSLExprString {
    fn from_string(s: String) -> Self {
        let mut bytes = s.into_bytes();
        let out = Self {
            ptr: bytes.as_mut_ptr(),
            len: bytes.len(),
            cap: bytes.capacity(),
        };
        std::mem::forget(bytes);
        out
    }

    fn empty() -> Self {
        Self {
            ptr: std::ptr::null_mut(),
            len: 0,
            cap: 0,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsSkSLExprStrView {
    pub ptr: *const u8,
    pub len: usize,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_free_string(s: SkiaRsSkSLExprString) {
    if !s.ptr.is_null() && s.cap > 0 {
        drop(Vec::from_raw_parts(s.ptr, s.len, s.cap));
    }
}

#[inline]
unsafe fn slice_from_raw<'a, T>(ptr: *const T, len: usize) -> Option<&'a [T]> {
    if len == 0 {
        Some(&[])
    } else if ptr.is_null() {
        None
    } else {
        Some(slice::from_raw_parts(ptr, len))
    }
}

#[inline]
unsafe fn bytes_from_view<'a>(v: SkiaRsSkSLExprStrView) -> Option<&'a [u8]> {
    slice_from_raw(v.ptr, v.len)
}

#[inline]
unsafe fn str_from_view<'a>(v: SkiaRsSkSLExprStrView) -> Option<&'a str> {
    let bytes = bytes_from_view(v)?;
    std::str::from_utf8(bytes).ok()
}

#[inline]
unsafe fn collect_str_views<'a>(
    ptr: *const SkiaRsSkSLExprStrView,
    len: usize,
) -> Option<Vec<&'a str>> {
    let views = slice_from_raw(ptr, len)?;
    let mut out = Vec::with_capacity(views.len());
    for &v in views {
        out.push(str_from_view(v)?);
    }
    Some(out)
}

#[inline]
unsafe fn write_out_string(out: *mut SkiaRsSkSLExprString, s: String) {
    if !out.is_null() {
        *out = SkiaRsSkSLExprString::from_string(s);
    }
}

#[inline]
unsafe fn clear_out_string(out: *mut SkiaRsSkSLExprString) {
    if !out.is_null() {
        *out = SkiaRsSkSLExprString::empty();
    }
}

// ============================================================================
// Literal & Expression
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_format_literal(
    number_kind: i8,
    value: f64,
) -> SkiaRsSkSLExprString {
    let kind = NumberKind::from_i8(number_kind).unwrap_or(NumberKind::Float);
    SkiaRsSkSLExprString::from_string(literal::format_literal_description(kind, value))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_check_incomplete(
    expr_kind: i32,
    is_sk_caps: bool,
    out_use_after: *mut bool,
    out_error: *mut SkiaRsSkSLExprString,
) -> bool {
    clear_out_string(out_error);
    let Some(kind) = ExpressionKind::from_i32(expr_kind) else {
        if !out_use_after.is_null() {
            *out_use_after = false;
        }
        return false;
    };
    let res = literal::check_expression_incomplete(kind, is_sk_caps);
    if !out_use_after.is_null() {
        *out_use_after = res.use_after_pos;
    }
    if res.is_incomplete {
        write_out_string(out_error, String::from(res.error_message));
    }
    res.is_incomplete
}

// ============================================================================
// BinaryExpression, PrefixExpression, PostfixExpression, TernaryExpression
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_binary_assignment_ref_kind(
    op: u8,
    out_ref_kind: *mut i8,
) -> bool {
    let Some(op_kind) = OperatorKind::from_u8(op) else {
        return false;
    };
    if let Some(rk) = ops_expr::binary_assignment_ref_kind(op_kind) {
        if !out_ref_kind.is_null() {
            *out_ref_kind = rk as i8;
        }
        true
    } else {
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_validate_binary_convert(
    op: u8,
    binary_type_ok: bool,
    left_display: SkiaRsSkSLExprStrView,
    right_display: SkiaRsSkSLExprStrView,
    left_comp_opaque: bool,
    left_contains_atomic: bool,
    strict_es2: bool,
    left_contains_array: bool,
    right_contains_array: bool,
    out_error_pos: *mut i32,
    out_error: *mut SkiaRsSkSLExprString,
) -> bool {
    clear_out_string(out_error);
    let (Some(op_kind), Some(ld), Some(rd)) = (
        OperatorKind::from_u8(op),
        str_from_view(left_display),
        str_from_view(right_display),
    ) else {
        return false;
    };
    let res = ops_expr::validate_binary_convert(
        op_kind,
        binary_type_ok,
        ld,
        rd,
        left_comp_opaque,
        left_contains_atomic,
        strict_es2,
        left_contains_array,
        right_contains_array,
    );
    if !out_error_pos.is_null() {
        *out_error_pos = res.error_pos as i32;
    }
    if !res.ok {
        write_out_string(out_error, res.error_message);
    }
    res.ok
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_format_binary_description(
    op: u8,
    parent_prec: u8,
    left_desc: SkiaRsSkSLExprStrView,
    right_desc: SkiaRsSkSLExprStrView,
) -> SkiaRsSkSLExprString {
    let (Some(op_kind), Some(prec), Some(ld), Some(rd)) = (
        OperatorKind::from_u8(op),
        OperatorPrecedence::from_u8(parent_prec),
        str_from_view(left_desc),
        str_from_view(right_desc),
    ) else {
        return SkiaRsSkSLExprString::empty();
    };
    SkiaRsSkSLExprString::from_string(ops_expr::format_binary_description(op_kind, prec, ld, rd))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_validate_prefix_convert(
    op: u8,
    strict_es2: bool,
    base_is_array: bool,
    base_comp_is_number: bool,
    base_is_boolean: bool,
    base_comp_is_integer: bool,
    base_display: SkiaRsSkSLExprStrView,
    out_needs_assignable: *mut bool,
    out_error: *mut SkiaRsSkSLExprString,
) -> bool {
    clear_out_string(out_error);
    if !out_needs_assignable.is_null() {
        *out_needs_assignable = false;
    }
    let (Some(op_kind), Some(bd)) = (OperatorKind::from_u8(op), str_from_view(base_display)) else {
        return false;
    };
    let res = ops_expr::validate_prefix_convert(
        op_kind,
        strict_es2,
        base_is_array,
        base_comp_is_number,
        base_is_boolean,
        base_comp_is_integer,
        bd,
    );
    if !out_needs_assignable.is_null() {
        *out_needs_assignable = res.needs_assignable_check;
    }
    if !res.ok {
        write_out_string(out_error, res.error_message);
    }
    res.ok
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_plan_prefix_simplify(
    op: u8,
    const_val_kind: i32,
    const_val_is_compile_time_const: bool,
    has_inner_prefix_op: bool,
    inner_prefix_op: u8,
    has_inner_binary_op: bool,
    inner_binary_op: u8,
    out_inverted_op: *mut u8,
) -> i32 {
    let (Some(op_kind), Some(expr_kind)) = (
        OperatorKind::from_u8(op),
        ExpressionKind::from_i32(const_val_kind),
    ) else {
        return ops_expr::PrefixSimplifyPlan::KeepPrefix as i32;
    };
    let inner_pre = if has_inner_prefix_op {
        OperatorKind::from_u8(inner_prefix_op)
    } else {
        None
    };
    let inner_bin = if has_inner_binary_op {
        OperatorKind::from_u8(inner_binary_op)
    } else {
        None
    };
    let (plan, inv_op) = ops_expr::plan_prefix_simplify(
        op_kind,
        expr_kind,
        const_val_is_compile_time_const,
        inner_pre,
        inner_bin,
    );
    if let Some(inv) = inv_op {
        if !out_inverted_op.is_null() {
            *out_inverted_op = inv as u8;
        }
    }
    plan as i32
}

#[no_mangle]
pub extern "C" fn skia_rs_sksl_expr_negate_value(value: f64) -> f64 {
    ops_expr::negate_constant_value(value)
}

#[no_mangle]
pub extern "C" fn skia_rs_sksl_expr_bitwise_not_value(value: f64) -> f64 {
    ops_expr::bitwise_not_constant_value(value)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_format_prefix_description(
    op: u8,
    parent_prec: u8,
    operand_desc: SkiaRsSkSLExprStrView,
) -> SkiaRsSkSLExprString {
    let (Some(op_kind), Some(prec), Some(od)) = (
        OperatorKind::from_u8(op),
        OperatorPrecedence::from_u8(parent_prec),
        str_from_view(operand_desc),
    ) else {
        return SkiaRsSkSLExprString::empty();
    };
    SkiaRsSkSLExprString::from_string(ops_expr::format_prefix_description(op_kind, prec, od))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_validate_postfix_convert(
    op: u8,
    base_is_array: bool,
    base_comp_is_number: bool,
    base_display: SkiaRsSkSLExprStrView,
    out_error: *mut SkiaRsSkSLExprString,
) -> bool {
    clear_out_string(out_error);
    let (Some(op_kind), Some(bd)) = (OperatorKind::from_u8(op), str_from_view(base_display)) else {
        return false;
    };
    match ops_expr::validate_postfix_convert(op_kind, base_is_array, base_comp_is_number, bd) {
        Ok(()) => true,
        Err(msg) => {
            write_out_string(out_error, msg);
            false
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_format_postfix_description(
    op: u8,
    parent_prec: u8,
    operand_desc: SkiaRsSkSLExprStrView,
) -> SkiaRsSkSLExprString {
    let (Some(op_kind), Some(prec), Some(od)) = (
        OperatorKind::from_u8(op),
        OperatorPrecedence::from_u8(parent_prec),
        str_from_view(operand_desc),
    ) else {
        return SkiaRsSkSLExprString::empty();
    };
    SkiaRsSkSLExprString::from_string(ops_expr::format_postfix_description(op_kind, prec, od))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_validate_ternary_convert(
    if_true_comp_opaque: bool,
    if_true_is_void: bool,
    if_true_display: SkiaRsSkSLExprStrView,
    if_false_display: SkiaRsSkSLExprStrView,
    types_matched: bool,
    true_contains_array: bool,
    out_error_pos: *mut i32,
    out_error: *mut SkiaRsSkSLExprString,
) -> bool {
    clear_out_string(out_error);
    let (Some(td), Some(fd)) = (str_from_view(if_true_display), str_from_view(if_false_display))
    else {
        return false;
    };
    let res = ops_expr::validate_ternary_convert(
        if_true_comp_opaque,
        if_true_is_void,
        td,
        fd,
        types_matched,
        true_contains_array,
    );
    if !out_error_pos.is_null() {
        *out_error_pos = res.error_pos as i32;
    }
    if !res.ok {
        write_out_string(out_error, res.error_message);
    }
    res.ok
}

#[no_mangle]
pub extern "C" fn skia_rs_sksl_expr_plan_ternary_make(
    optimize: bool,
    test_is_bool_lit: bool,
    test_bool_val: bool,
    branches_same_tree: bool,
    test_has_side_effects: bool,
    if_true_is_bool_lit: bool,
    if_true_bool_val: bool,
    if_false_is_bool_lit: bool,
    if_false_bool_val: bool,
    if_true_is_lit: bool,
    if_true_val: f64,
    if_false_is_lit: bool,
    if_false_val: f64,
) -> i32 {
    ops_expr::plan_ternary_make(
        optimize,
        test_is_bool_lit,
        test_bool_val,
        branches_same_tree,
        test_has_side_effects,
        if_true_is_bool_lit,
        if_true_bool_val,
        if_false_is_bool_lit,
        if_false_bool_val,
        if_true_is_lit,
        if_true_val,
        if_false_is_lit,
        if_false_val,
    ) as i32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_format_ternary_description(
    parent_prec: u8,
    test_desc: SkiaRsSkSLExprStrView,
    if_true_desc: SkiaRsSkSLExprStrView,
    if_false_desc: SkiaRsSkSLExprStrView,
) -> SkiaRsSkSLExprString {
    let (Some(prec), Some(t), Some(tr), Some(fl)) = (
        OperatorPrecedence::from_u8(parent_prec),
        str_from_view(test_desc),
        str_from_view(if_true_desc),
        str_from_view(if_false_desc),
    ) else {
        return SkiaRsSkSLExprString::empty();
    };
    SkiaRsSkSLExprString::from_string(ops_expr::format_ternary_description(prec, t, tr, fl))
}

// ============================================================================
// FieldAccess, IndexExpression, Swizzle
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_field_access_initial_slot(
    field_slots: *const usize,
    num_fields: usize,
    field_index: usize,
) -> usize {
    let Some(slots) = slice_from_raw(field_slots, num_fields) else {
        return 0;
    };
    access_swizzle::field_access_initial_slot(slots, field_index)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_format_field_access_description(
    base_desc: SkiaRsSkSLExprStrView,
    field_name: SkiaRsSkSLExprStrView,
) -> SkiaRsSkSLExprString {
    let (Some(bd), Some(fn_)) = (str_from_view(base_desc), str_from_view(field_name)) else {
        return SkiaRsSkSLExprString::empty();
    };
    SkiaRsSkSLExprString::from_string(access_swizzle::format_field_access_description(bd, fn_))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_format_no_method_error(
    base_display: SkiaRsSkSLExprStrView,
    field: SkiaRsSkSLExprStrView,
) -> SkiaRsSkSLExprString {
    let (Some(bd), Some(f)) = (str_from_view(base_display), str_from_view(field)) else {
        return SkiaRsSkSLExprString::empty();
    };
    SkiaRsSkSLExprString::from_string(access_swizzle::format_no_method_error(bd, f))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_format_no_field_error(
    base_display: SkiaRsSkSLExprStrView,
    field: SkiaRsSkSLExprStrView,
) -> SkiaRsSkSLExprString {
    let (Some(bd), Some(f)) = (str_from_view(base_display), str_from_view(field)) else {
        return SkiaRsSkSLExprString::empty();
    };
    SkiaRsSkSLExprString::from_string(access_swizzle::format_no_field_error(bd, f))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_check_index_in_range(
    index: i64,
    base_columns: i32,
    base_display: SkiaRsSkSLExprStrView,
    out_error: *mut SkiaRsSkSLExprString,
) -> bool {
    clear_out_string(out_error);
    let Some(bd) = str_from_view(base_display) else {
        return false;
    };
    match access_swizzle::check_index_in_range(index, base_columns, bd) {
        Ok(()) => true,
        Err(msg) => {
            write_out_string(out_error, msg);
            false
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_format_expected_array_error(
    base_display: SkiaRsSkSLExprStrView,
) -> SkiaRsSkSLExprString {
    let Some(bd) = str_from_view(base_display) else {
        return SkiaRsSkSLExprString::empty();
    };
    SkiaRsSkSLExprString::from_string(access_swizzle::format_expected_array_error(bd))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_format_index_description(
    base_desc: SkiaRsSkSLExprStrView,
    index_desc: SkiaRsSkSLExprStrView,
) -> SkiaRsSkSLExprString {
    let (Some(bd), Some(id)) = (str_from_view(base_desc), str_from_view(index_desc)) else {
        return SkiaRsSkSLExprString::empty();
    };
    SkiaRsSkSLExprString::from_string(access_swizzle::format_index_description(bd, id))
}

#[repr(C)]
pub struct SkiaRsSkSLSwizzleConvertPlan {
    pub error_pos_kind: i32,
    pub error_sub_start: usize,
    pub error_sub_end: usize,
    pub mask_components: [i8; 4],
    pub mask_len: usize,
    pub needs_constant_shuffle: bool,
    pub const_literals: [i8; 2],
    pub const_literals_len: usize,
    pub const_ctor_columns: i32,
    pub shuffle_components: [i8; 4],
    pub shuffle_len: usize,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_swizzle_mask_string(
    components: *const i8,
    len: usize,
) -> SkiaRsSkSLExprString {
    let Some(slice) = slice_from_raw(components, len) else {
        return SkiaRsSkSLExprString::empty();
    };
    SkiaRsSkSLExprString::from_string(access_swizzle::swizzle_mask_string(slice))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_swizzle_is_identity(
    components: *const i8,
    len: usize,
) -> bool {
    let Some(slice) = slice_from_raw(components, len) else {
        return false;
    };
    access_swizzle::swizzle_is_identity(slice)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_swizzle_compose(
    base_comps: *const i8,
    base_len: usize,
    outer_comps: *const i8,
    outer_len: usize,
    out_comps: *mut i8,
) -> usize {
    let (Some(base), Some(outer)) = (
        slice_from_raw(base_comps, base_len),
        slice_from_raw(outer_comps, outer_len),
    ) else {
        return 0;
    };
    if out_comps.is_null() && outer_len > 0 {
        return 0;
    }
    let composed = access_swizzle::compose_swizzle_components(base, outer);
    for (i, &c) in composed.iter().enumerate() {
        *out_comps.add(i) = c;
    }
    composed.len()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_swizzle_plan_convert(
    component_str: SkiaRsSkSLExprStrView,
    base_is_vec_or_scalar: bool,
    base_columns: i32,
    base_display: SkiaRsSkSLExprStrView,
    out_plan: *mut SkiaRsSkSLSwizzleConvertPlan,
    out_error: *mut SkiaRsSkSLExprString,
) -> bool {
    clear_out_string(out_error);
    let (Some(comp_bytes), Some(bd)) = (bytes_from_view(component_str), str_from_view(base_display))
    else {
        return false;
    };
    let plan = access_swizzle::plan_swizzle_convert(
        comp_bytes,
        base_is_vec_or_scalar,
        base_columns,
        bd,
    );
    if !out_plan.is_null() {
        *out_plan = SkiaRsSkSLSwizzleConvertPlan {
            error_pos_kind: plan.error_pos_kind as i32,
            error_sub_start: plan.error_sub_start,
            error_sub_end: plan.error_sub_end,
            mask_components: plan.mask_components,
            mask_len: plan.mask_len,
            needs_constant_shuffle: plan.needs_constant_shuffle,
            const_literals: plan.const_literals,
            const_literals_len: plan.const_literals_len,
            const_ctor_columns: plan.const_ctor_columns,
            shuffle_components: plan.shuffle_components,
            shuffle_len: plan.shuffle_len,
        };
    }
    if !plan.ok {
        write_out_string(out_error, plan.error_message);
    }
    plan.ok
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_swizzle_plan_optimize_ctor(
    num_ctor_cols: i32,
    args: *const SwizzleCtorArgInfo,
    args_len: usize,
    comps: *const i8,
    comps_len: usize,
    out_reordered: *mut SwizzleReorderedArg,
    out_len: *mut usize,
) -> bool {
    let (Some(arg_slice), Some(comp_slice)) = (
        slice_from_raw(args, args_len),
        slice_from_raw(comps, comps_len),
    ) else {
        return false;
    };
    if out_reordered.is_null() || out_len.is_null() {
        return false;
    }
    if let Some((reordered, len)) =
        access_swizzle::plan_optimize_constructor_swizzle(num_ctor_cols, arg_slice, comp_slice)
    {
        for (i, item) in reordered.iter().take(len).enumerate() {
            *out_reordered.add(i) = *item;
        }
        *out_len = len;
        true
    } else {
        *out_len = 0;
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_format_swizzle_description(
    base_desc: SkiaRsSkSLExprStrView,
    comps: *const i8,
    comps_len: usize,
) -> SkiaRsSkSLExprString {
    let (Some(bd), Some(cs)) = (str_from_view(base_desc), slice_from_raw(comps, comps_len)) else {
        return SkiaRsSkSLExprString::empty();
    };
    SkiaRsSkSLExprString::from_string(access_swizzle::format_swizzle_description(bd, cs))
}

// ============================================================================
// ChildCall, FunctionDeclaration, FunctionDefinition, FunctionCall
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_format_child_call_description(
    child_name: SkiaRsSkSLExprStrView,
    args: *const SkiaRsSkSLExprStrView,
    args_len: usize,
) -> SkiaRsSkSLExprString {
    let (Some(name), Some(arg_strs)) = (str_from_view(child_name), collect_str_views(args, args_len))
    else {
        return SkiaRsSkSLExprString::empty();
    };
    SkiaRsSkSLExprString::from_string(functions::format_child_call_description(name, &arg_strs))
}

#[no_mangle]
pub extern "C" fn skia_rs_sksl_expr_child_call_expected_arg_count(child_type_kind: i8) -> i32 {
    TypeKind::from_i8(child_type_kind)
        .and_then(functions::child_call_expected_arg_count)
        .map(|n| n as i32)
        .unwrap_or(-1)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_check_fn_modifiers(
    is_builtin_code: bool,
    flags: i32,
    out_permitted: *mut i32,
    out_error: *mut SkiaRsSkSLExprString,
) -> bool {
    clear_out_string(out_error);
    let (permitted, err) = functions::check_function_modifiers(is_builtin_code, flags);
    if !out_permitted.is_null() {
        *out_permitted = permitted;
    }
    if let Some(msg) = err {
        write_out_string(out_error, String::from(msg));
        false
    } else {
        true
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_sksl_expr_apply_force_no_inline(
    flags: i32,
    force_no_inline: bool,
) -> i32 {
    functions::apply_force_no_inline(flags, force_no_inline)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_check_fn_return_type(
    is_array: bool,
    strict_es2: bool,
    is_or_contains_array: bool,
    is_builtin_code: bool,
    comp_is_opaque: bool,
    return_display: SkiaRsSkSLExprStrView,
    out_error: *mut SkiaRsSkSLExprString,
) -> bool {
    clear_out_string(out_error);
    let Some(rd) = str_from_view(return_display) else {
        return false;
    };
    match functions::check_function_return_type(
        is_array,
        strict_es2,
        is_or_contains_array,
        is_builtin_code,
        comp_is_opaque,
        rd,
    ) {
        Ok(()) => true,
        Err(msg) => {
            write_out_string(out_error, msg);
            false
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_check_fn_param(
    program_kind: i8,
    fn_mod_flags: i32,
    intrinsic_kind: i8,
    param_is_opaque: bool,
    param_is_storage_tex: bool,
    param_is_readonly_tex: bool,
    param_is_effect_child: bool,
    param_mod_flags: i32,
    param_layout_flags: i32,
    param_display: SkiaRsSkSLExprStrView,
    out_permitted_mods: *mut i32,
    out_permitted_layout: *mut i32,
    out_error_at_mods_pos: *mut bool,
    out_fail_before_permitted: *mut bool,
    out_error: *mut SkiaRsSkSLExprString,
) -> bool {
    clear_out_string(out_error);
    let (Some(pk), Some(ik), Some(pd)) = (
        ProgramKind::from_i8(program_kind),
        IntrinsicKind::from_i8(intrinsic_kind),
        str_from_view(param_display),
    ) else {
        return false;
    };
    let res = functions::check_function_parameter(
        pk,
        fn_mod_flags,
        ik,
        param_is_opaque,
        param_is_storage_tex,
        param_is_readonly_tex,
        param_is_effect_child,
        param_mod_flags,
        param_layout_flags,
        pd,
    );
    if !out_permitted_mods.is_null() {
        *out_permitted_mods = res.permitted_modifier_flags;
    }
    if !out_permitted_layout.is_null() {
        *out_permitted_layout = res.permitted_layout_flags;
    }
    if !out_error_at_mods_pos.is_null() {
        *out_error_at_mods_pos = res.error_at_modifiers_pos;
    }
    if !out_fail_before_permitted.is_null() {
        *out_fail_before_permitted = res.fail_before_permitted_check;
    }
    if !res.ok {
        write_out_string(out_error, res.error_message);
    }
    res.ok
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_check_main_signature(
    program_kind: i8,
    ret: MainReturnDesc,
    params: *const MainParamDesc,
    params_len: usize,
    out_error: *mut SkiaRsSkSLExprString,
) -> bool {
    clear_out_string(out_error);
    let (Some(pk), Some(param_slice)) = (
        ProgramKind::from_i8(program_kind),
        slice_from_raw(params, params_len),
    ) else {
        return false;
    };
    match functions::check_main_signature(pk, ret, param_slice) {
        Ok(()) => true,
        Err(msg) => {
            write_out_string(out_error, String::from(msg));
            false
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_compute_main_param_flags(
    is_main: bool,
    program_kind: i8,
    params: *const MainParamDesc,
    params_len: usize,
) -> MainParamFlags {
    let (Some(pk), Some(param_slice)) = (
        ProgramKind::from_i8(program_kind),
        slice_from_raw(params, params_len),
    ) else {
        return MainParamFlags {
            has_coords: false,
            has_input_color: false,
            has_dest_color: false,
        };
    };
    functions::compute_main_param_flags(is_main, pk, param_slice)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_format_fn_mangled_name(
    name: SkiaRsSkSLExprStrView,
    is_builtin: bool,
    has_definition: bool,
    is_main: bool,
    return_abbrev: SkiaRsSkSLExprStrView,
    param_abbrevs: *const SkiaRsSkSLExprStrView,
    param_len: usize,
) -> SkiaRsSkSLExprString {
    let (Some(n), Some(ra), Some(pa)) = (
        str_from_view(name),
        str_from_view(return_abbrev),
        collect_str_views(param_abbrevs, param_len),
    ) else {
        return SkiaRsSkSLExprString::empty();
    };
    SkiaRsSkSLExprString::from_string(functions::format_function_mangled_name(
        n,
        is_builtin,
        has_definition,
        is_main,
        ra,
        &pa,
    ))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_format_fn_decl_description(
    mod_desc: SkiaRsSkSLExprStrView,
    ret_display: SkiaRsSkSLExprStrView,
    name: SkiaRsSkSLExprStrView,
    param_descs: *const SkiaRsSkSLExprStrView,
    param_len: usize,
) -> SkiaRsSkSLExprString {
    let (Some(md), Some(rd), Some(n), Some(pds)) = (
        str_from_view(mod_desc),
        str_from_view(ret_display),
        str_from_view(name),
        collect_str_views(param_descs, param_len),
    ) else {
        return SkiaRsSkSLExprString::empty();
    };
    SkiaRsSkSLExprString::from_string(functions::format_function_decl_description(
        md, rd, n, &pds,
    ))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_format_fn_decl_error(
    kind: i32,
    s1: SkiaRsSkSLExprStrView,
    s2: SkiaRsSkSLExprStrView,
    param_idx: usize,
) -> SkiaRsSkSLExprString {
    let (Some(a), Some(b)) = (str_from_view(s1), str_from_view(s2)) else {
        return SkiaRsSkSLExprString::empty();
    };
    let msg = match kind {
        0 => functions::format_symbol_already_defined_error(a),
        1 => functions::format_differ_return_type_error(a, b),
        2 => functions::format_param_modifiers_differ_error(param_idx),
        3 => functions::format_duplicate_intrinsic_error(a),
        4 => functions::format_differ_modifiers_error(a, b),
        _ => String::from("duplicate definition of 'main'"),
    };
    SkiaRsSkSLExprString::from_string(msg)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_validate_fn_def_convert(
    is_intrinsic: bool,
    body_is_braced_block: bool,
    already_defined: bool,
    fn_name: SkiaRsSkSLExprStrView,
    fn_desc: SkiaRsSkSLExprStrView,
    out_error: *mut SkiaRsSkSLExprString,
) -> bool {
    clear_out_string(out_error);
    let (Some(n), Some(d)) = (str_from_view(fn_name), str_from_view(fn_desc)) else {
        return false;
    };
    match functions::validate_function_definition_convert(
        is_intrinsic,
        body_is_braced_block,
        already_defined,
        n,
        d,
    ) {
        Ok(()) => true,
        Err(msg) => {
            write_out_string(out_error, msg);
            false
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_format_can_exit_without_returning(
    fn_name: SkiaRsSkSLExprStrView,
) -> SkiaRsSkSLExprString {
    let Some(n) = str_from_view(fn_name) else {
        return SkiaRsSkSLExprString::empty();
    };
    SkiaRsSkSLExprString::from_string(functions::format_can_exit_without_returning_error(n))
}

#[no_mangle]
pub extern "C" fn skia_rs_sksl_expr_finalizer_create(
    is_vertex_main: bool,
    returns_value: bool,
) -> *mut FunctionFinalizerState {
    Box::into_raw(Box::new(FunctionFinalizerState::new(
        is_vertex_main,
        returns_value,
    )))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_finalizer_destroy(state: *mut FunctionFinalizerState) {
    if !state.is_null() {
        drop(Box::from_raw(state));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_finalizer_add_local(
    state: *mut FunctionFinalizerState,
    is_unsized: bool,
    storage: i8,
    slot_count: usize,
    var_name: SkiaRsSkSLExprStrView,
    out_error: *mut SkiaRsSkSLExprString,
) -> bool {
    clear_out_string(out_error);
    let (Some(st), Some(vs), Some(vn)) = (
        state.as_mut(),
        VariableStorage::from_i8(storage),
        str_from_view(var_name),
    ) else {
        return false;
    };
    if let Some(msg) = st.add_local_variable(is_unsized, vs, slot_count, vn) {
        write_out_string(out_error, msg);
        false
    } else {
        true
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_finalizer_enter_loop(state: *mut FunctionFinalizerState) {
    if let Some(st) = state.as_mut() {
        st.enter_loop();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_finalizer_leave_loop(state: *mut FunctionFinalizerState) {
    if let Some(st) = state.as_mut() {
        st.leave_loop();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_finalizer_enter_switch(
    state: *mut FunctionFinalizerState,
) {
    if let Some(st) = state.as_mut() {
        st.enter_switch();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_finalizer_leave_switch(
    state: *mut FunctionFinalizerState,
) {
    if let Some(st) = state.as_mut() {
        st.leave_switch();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_finalizer_check_break(
    state: *const FunctionFinalizerState,
    out_error: *mut SkiaRsSkSLExprString,
) -> bool {
    clear_out_string(out_error);
    let Some(st) = state.as_ref() else {
        return true;
    };
    if let Some(msg) = st.check_break() {
        write_out_string(out_error, String::from(msg));
        false
    } else {
        true
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_finalizer_check_continue(
    state: *const FunctionFinalizerState,
    out_error: *mut SkiaRsSkSLExprString,
) -> bool {
    clear_out_string(out_error);
    let Some(st) = state.as_ref() else {
        return true;
    };
    if let Some(msg) = st.check_continue() {
        write_out_string(out_error, String::from(msg));
        false
    } else {
        true
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_finalizer_check_return(
    state: *const FunctionFinalizerState,
    has_expr: bool,
    ret_display: SkiaRsSkSLExprStrView,
    out_early_err: *mut SkiaRsSkSLExprString,
    out_val_err: *mut SkiaRsSkSLExprString,
) -> i32 {
    clear_out_string(out_early_err);
    clear_out_string(out_val_err);
    let (Some(st), Some(rd)) = (state.as_ref(), str_from_view(ret_display)) else {
        return functions::ReturnAction::None as i32;
    };
    let (early, action, val_err) = st.check_return(has_expr, rd);
    if let Some(e) = early {
        write_out_string(out_early_err, String::from(e));
    }
    if let Some(ve) = val_err {
        write_out_string(out_val_err, ve);
    }
    action as i32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_format_fn_call_description(
    fn_name: SkiaRsSkSLExprStrView,
    args: *const SkiaRsSkSLExprStrView,
    args_len: usize,
) -> SkiaRsSkSLExprString {
    let (Some(name), Some(arg_strs)) = (str_from_view(fn_name), collect_str_views(args, args_len))
    else {
        return SkiaRsSkSLExprString::empty();
    };
    SkiaRsSkSLExprString::from_string(functions::format_function_call_description(name, &arg_strs))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_format_fn_call_no_match(
    fn_name: SkiaRsSkSLExprStrView,
    arg_types: *const SkiaRsSkSLExprStrView,
    args_len: usize,
) -> SkiaRsSkSLExprString {
    let (Some(name), Some(types)) = (
        str_from_view(fn_name),
        collect_str_views(arg_types, args_len),
    ) else {
        return SkiaRsSkSLExprString::empty();
    };
    SkiaRsSkSLExprString::from_string(functions::format_no_match_function_error(name, &types))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_format_method_call_no_match(
    self_type: SkiaRsSkSLExprStrView,
    raw_method_name: SkiaRsSkSLExprStrView,
    arg_types: *const SkiaRsSkSLExprStrView,
    args_len: usize,
) -> SkiaRsSkSLExprString {
    let (Some(st), Some(rm), Some(types)) = (
        str_from_view(self_type),
        str_from_view(raw_method_name),
        collect_str_views(arg_types, args_len),
    ) else {
        return SkiaRsSkSLExprString::empty();
    };
    SkiaRsSkSLExprString::from_string(functions::format_no_match_method_error(st, rm, &types))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_format_es3_call_error(
    fn_desc: SkiaRsSkSLExprStrView,
) -> SkiaRsSkSLExprString {
    let Some(fd) = str_from_view(fn_desc) else {
        return SkiaRsSkSLExprString::empty();
    };
    SkiaRsSkSLExprString::from_string(functions::format_es3_call_error(fd))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_format_wrong_arg_count(
    fn_name: SkiaRsSkSLExprStrView,
    expected: usize,
    found: usize,
) -> SkiaRsSkSLExprString {
    let Some(name) = str_from_view(fn_name) else {
        return SkiaRsSkSLExprString::empty();
    };
    SkiaRsSkSLExprString::from_string(functions::format_wrong_arg_count_error(
        name, expected, found,
    ))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_format_expected_arg_type(
    layout_padded: SkiaRsSkSLExprStrView,
    mod_padded: SkiaRsSkSLExprStrView,
    type_desc: SkiaRsSkSLExprStrView,
) -> SkiaRsSkSLExprString {
    let (Some(l), Some(m), Some(t)) = (
        str_from_view(layout_padded),
        str_from_view(mod_padded),
        str_from_view(type_desc),
    ) else {
        return SkiaRsSkSLExprString::empty();
    };
    SkiaRsSkSLExprString::from_string(functions::format_expected_arg_type_error(l, m, t))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_validate_subgroup_id(
    intrinsic: i8,
    fn_name: SkiaRsSkSLExprStrView,
    is_const_int: bool,
    id: i64,
    out_error: *mut SkiaRsSkSLExprString,
) -> bool {
    clear_out_string(out_error);
    let (Some(ik), Some(name)) = (IntrinsicKind::from_i8(intrinsic), str_from_view(fn_name)) else {
        return true;
    };
    match functions::validate_subgroup_id(ik, name, is_const_int, id) {
        Ok(()) => true,
        Err(msg) => {
            write_out_string(out_error, msg);
            false
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_select_best_overload(
    costs: *const CoercionCost,
    len: usize,
) -> isize {
    let Some(slice) = slice_from_raw(costs, len) else {
        return -1;
    };
    match functions::select_best_overload(slice) {
        Some(idx) => idx as isize,
        None => -1,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_sksl_expr_pixel_format_flags_match(
    param_is_tex: bool,
    has_root_var: bool,
    arg_layout_flags: i32,
    param_layout_flags: i32,
) -> bool {
    functions::pixel_format_flags_match(
        param_is_tex,
        has_root_var,
        arg_layout_flags,
        param_layout_flags,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_evaluate_intrinsic(
    intrinsic: i8,
    arg_count: usize,
    args: *const IntrinsicArgValue,
    ret: IntrinsicReturnInfo,
) -> IntrinsicEvalOutput {
    let Some(ik) = IntrinsicKind::from_i8(intrinsic) else {
        return IntrinsicEvalOutput {
            ok: false,
            is_scalar_literal: false,
            count: 0,
            values: [0.0; 16],
        };
    };
    if arg_count == 0 || arg_count > 3 || args.is_null() {
        return IntrinsicEvalOutput {
            ok: false,
            is_scalar_literal: false,
            count: 0,
            values: [0.0; 16],
        };
    }
    let slice = slice::from_raw_parts(args, arg_count);
    let mut fixed = [
        IntrinsicArgValue::empty(),
        IntrinsicArgValue::empty(),
        IntrinsicArgValue::empty(),
    ];
    for (i, item) in slice.iter().enumerate() {
        fixed[i] = *item;
    }
    functions::evaluate_intrinsic_call(ik, arg_count, &fixed, ret)
}

// ============================================================================
// Constructors
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_sksl_expr_dispatch_ctor_convert(
    args_len: usize,
    arg0_matches_type: bool,
    type_component_opaque: bool,
    type_is_scalar: bool,
    type_is_vector: bool,
    type_is_matrix: bool,
    type_is_array: bool,
    type_columns: i32,
    type_is_struct: bool,
    type_field_count: usize,
) -> i32 {
    constructors::dispatch_constructor_convert(
        args_len,
        arg0_matches_type,
        type_component_opaque,
        type_is_scalar,
        type_is_vector,
        type_is_matrix,
        type_is_array,
        type_columns,
        type_is_struct,
        type_field_count,
    ) as i32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_format_cannot_construct(
    type_display: SkiaRsSkSLExprStrView,
) -> SkiaRsSkSLExprString {
    let Some(td) = str_from_view(type_display) else {
        return SkiaRsSkSLExprString::empty();
    };
    SkiaRsSkSLExprString::from_string(constructors::format_cannot_construct_error(td))
}

#[no_mangle]
pub extern "C" fn skia_rs_sksl_expr_plan_compound_single_arg(
    type_is_vector: bool,
    type_is_matrix: bool,
    type_columns: i32,
    type_slot_count: usize,
    arg_is_scalar: bool,
    arg_is_vector: bool,
    arg_is_matrix: bool,
    arg_columns: i32,
    arg_slot_count: usize,
    arg_comp_matches_type_comp: bool,
) -> i32 {
    constructors::plan_compound_single_arg(
        type_is_vector,
        type_is_matrix,
        type_columns,
        type_slot_count,
        arg_is_scalar,
        arg_is_vector,
        arg_is_matrix,
        arg_columns,
        arg_slot_count,
        arg_comp_matches_type_comp,
    ) as i32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_format_vector_slice_error(
    arg_display: SkiaRsSkSLExprStrView,
    type_display: SkiaRsSkSLExprStrView,
    type_slot_count: usize,
) -> SkiaRsSkSLExprString {
    let (Some(ad), Some(td)) = (str_from_view(arg_display), str_from_view(type_display)) else {
        return SkiaRsSkSLExprString::empty();
    };
    SkiaRsSkSLExprString::from_string(constructors::format_vector_slice_error(
        ad,
        td,
        type_slot_count,
    ))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_format_invalid_ctor_param(
    arg_display: SkiaRsSkSLExprStrView,
    type_display: SkiaRsSkSLExprStrView,
) -> SkiaRsSkSLExprString {
    let (Some(ad), Some(td)) = (str_from_view(arg_display), str_from_view(type_display)) else {
        return SkiaRsSkSLExprString::empty();
    };
    SkiaRsSkSLExprString::from_string(constructors::format_invalid_ctor_param_error(ad, td))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_format_compound_scalar_count_error(
    type_display: SkiaRsSkSLExprStrView,
    expected: i32,
    actual: i32,
) -> SkiaRsSkSLExprString {
    let Some(td) = str_from_view(type_display) else {
        return SkiaRsSkSLExprString::empty();
    };
    SkiaRsSkSLExprString::from_string(constructors::format_compound_scalar_count_error(
        td, expected, actual,
    ))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_resolve_ctor_slot(
    arg_slots: *const i32,
    args_len: usize,
    n: i32,
    out_arg_idx: *mut usize,
    out_local_slot: *mut i32,
) -> bool {
    let Some(slots) = slice_from_raw(arg_slots, args_len) else {
        return false;
    };
    if let Some((idx, local)) = constructors::resolve_constructor_slot(slots, n) {
        if !out_arg_idx.is_null() {
            *out_arg_idx = idx;
        }
        if !out_local_slot.is_null() {
            *out_local_slot = local;
        }
        true
    } else {
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_compare_constant_slots(
    lhs_has: *const bool,
    lhs_val: *const f64,
    rhs_has: *const bool,
    rhs_val: *const f64,
    len: usize,
) -> i32 {
    let (Some(lh), Some(lv), Some(rh), Some(rv)) = (
        slice_from_raw(lhs_has, len),
        slice_from_raw(lhs_val, len),
        slice_from_raw(rhs_has, len),
        slice_from_raw(rhs_val, len),
    ) else {
        return ComparisonResult::Unknown as i32;
    };
    let mut l_opts = Vec::with_capacity(len);
    let mut r_opts = Vec::with_capacity(len);
    for i in 0..len {
        l_opts.push(if lh[i] { Some(lv[i]) } else { None });
        r_opts.push(if rh[i] { Some(rv[i]) } else { None });
    }
    constructors::compare_constant_slots(&l_opts, &r_opts) as i32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_format_ctor_description(
    type_desc: SkiaRsSkSLExprStrView,
    arg_descs: *const SkiaRsSkSLExprStrView,
    args_len: usize,
) -> SkiaRsSkSLExprString {
    let (Some(td), Some(args)) = (
        str_from_view(type_desc),
        collect_str_views(arg_descs, args_len),
    ) else {
        return SkiaRsSkSLExprString::empty();
    };
    SkiaRsSkSLExprString::from_string(constructors::format_constructor_description(td, &args))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_validate_ctor_array_convert(
    strict_es2: bool,
    type_contains_atomic: bool,
    type_columns: i32,
    type_display: SkiaRsSkSLExprStrView,
    args_len: usize,
    arg0_is_array: bool,
    arg0_can_coerce_narrowing: bool,
    out_error: *mut SkiaRsSkSLExprString,
) -> i32 {
    clear_out_string(out_error);
    let Some(td) = str_from_view(type_display) else {
        return constructors::ConstructorArrayConvertAction::Error as i32;
    };
    let res = constructors::validate_constructor_array_convert(
        strict_es2,
        type_contains_atomic,
        type_columns,
        td,
        args_len,
        arg0_is_array,
        arg0_can_coerce_narrowing,
    );
    if res.action == constructors::ConstructorArrayConvertAction::Error {
        write_out_string(out_error, res.error_message);
    }
    res.action as i32
}

#[no_mangle]
pub extern "C" fn skia_rs_sksl_expr_compound_is_safe_to_eliminate(
    type_is_scalar: bool,
    type_is_vector: bool,
    arg_matches_type: bool,
) -> bool {
    constructors::compound_is_safe_to_eliminate(type_is_scalar, type_is_vector, arg_matches_type)
}

#[no_mangle]
pub extern "C" fn skia_rs_sksl_expr_lookup_diagonal_matrix_slot(
    n: i32,
    rows: i32,
    cols: i32,
) -> MatrixSlotLookup {
    constructors::lookup_diagonal_matrix_slot(n, rows, cols)
}

#[no_mangle]
pub extern "C" fn skia_rs_sksl_expr_lookup_matrix_resize_slot(
    n: i32,
    dest_rows: i32,
    dest_cols: i32,
    arg_rows: i32,
    arg_cols: i32,
) -> MatrixSlotLookup {
    constructors::lookup_matrix_resize_slot(n, dest_rows, dest_cols, arg_rows, arg_cols)
}

#[no_mangle]
pub extern "C" fn skia_rs_sksl_expr_matrix_resize_is_noop(
    dest_rows: i32,
    dest_cols: i32,
    arg_rows: i32,
    arg_cols: i32,
) -> bool {
    constructors::matrix_resize_is_noop(dest_rows, dest_cols, arg_rows, arg_cols)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_validate_scalar_cast_convert(
    type_display: SkiaRsSkSLExprStrView,
    args_len: usize,
    arg0_is_scalar: bool,
    arg0_is_vector: bool,
    arg0_is_matrix: bool,
    arg0_comp_matches_type: bool,
    arg0_display: SkiaRsSkSLExprStrView,
    out_error: *mut SkiaRsSkSLExprString,
) -> bool {
    clear_out_string(out_error);
    let (Some(td), Some(ad)) = (str_from_view(type_display), str_from_view(arg0_display)) else {
        return false;
    };
    match constructors::validate_scalar_cast_convert(
        td,
        args_len,
        arg0_is_scalar,
        arg0_is_vector,
        arg0_is_matrix,
        arg0_comp_matches_type,
        ad,
    ) {
        Ok(()) => true,
        Err(msg) => {
            write_out_string(out_error, msg);
            false
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_expr_validate_ctor_struct_convert(
    type_display: SkiaRsSkSLExprStrView,
    field_count: usize,
    args_len: usize,
    type_contains_atomic: bool,
    out_error: *mut SkiaRsSkSLExprString,
) -> bool {
    clear_out_string(out_error);
    let Some(td) = str_from_view(type_display) else {
        return false;
    };
    match constructors::validate_constructor_struct_convert(
        td,
        field_count,
        args_len,
        type_contains_atomic,
    ) {
        Ok(()) => true,
        Err(msg) => {
            write_out_string(out_error, msg);
            false
        }
    }
}
