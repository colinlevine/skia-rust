//! Safe Rust implementation of SkSL Functions, Intrinsics, and ChildCalls:
//! - `SkSLChildCall.cpp`
//! - `SkSLFunctionCall.cpp` (including ALL constant-folding intrinsic evaluation)
//! - `SkSLFunctionDeclaration.cpp`
//! - `SkSLFunctionDefinition.cpp` (including the function finalizer state machine)

use crate::{
    layout_flag, modifier_flag, CoercionCost, IntrinsicKind, NumberKind, ProgramKind, TypeKind,
    VariableStorage, VARIABLE_SLOT_LIMIT,
};

// ============================================================================
// ChildCall
// ============================================================================

/// Formats `ChildCall::description(OperatorPrecedence)`.
pub fn format_child_call_description(child_name: &str, arg_descs: &[&str]) -> String {
    let mut cap = child_name.len() + 7;
    for a in arg_descs {
        cap += a.len() + 2;
    }
    let mut out = String::with_capacity(cap);
    out.push_str(child_name);
    out.push_str(".eval(");
    for (i, a) in arg_descs.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        out.push_str(a);
    }
    out.push(')');
    out
}

/// Validates expected parameter count for a `ChildCall` (`kBlender` -> 2, `kColorFilter`/`kShader` -> 1).
pub fn child_call_expected_arg_count(child_type_kind: TypeKind) -> Option<usize> {
    match child_type_kind {
        TypeKind::Blender => Some(2),
        TypeKind::ColorFilter | TypeKind::Shader => Some(1),
        _ => None,
    }
}

// ============================================================================
// FunctionDeclaration
// ============================================================================

/// Exact port of `type_is_valid_for_color` in `SkSLFunctionDeclaration.cpp`.
pub fn type_is_valid_for_color(is_vector: bool, columns: i32, component_is_float: bool) -> bool {
    is_vector && columns == 4 && component_is_float
}

/// Exact port of `type_is_valid_for_coords` in `SkSLFunctionDeclaration.cpp`.
pub fn type_is_valid_for_coords(
    is_vector: bool,
    high_precision: bool,
    columns: i32,
    component_is_float: bool,
) -> bool {
    is_vector && high_precision && columns == 2 && component_is_float
}

/// Computes permitted modifier flags and checks `inline` + `noinline` conflict.
pub fn check_function_modifiers(
    is_builtin_code: bool,
    flags: i32,
) -> (i32, Option<&'static str>) {
    let mut permitted = modifier_flag::INLINE | modifier_flag::NO_INLINE;
    if is_builtin_code {
        permitted |= modifier_flag::ES3 | modifier_flag::PURE | modifier_flag::EXPORT;
    }
    let conflict = if (flags & modifier_flag::INLINE) != 0 && (flags & modifier_flag::NO_INLINE) != 0
    {
        Some("functions cannot be both 'inline' and 'noinline'")
    } else {
        None
    };
    (permitted, conflict)
}

/// Applies `fForceNoInline` setting to function modifier flags.
pub fn apply_force_no_inline(flags: i32, force_no_inline: bool) -> i32 {
    if force_no_inline {
        (flags & !modifier_flag::INLINE) | modifier_flag::NO_INLINE
    } else {
        flags
    }
}

/// Exact port of `check_return_type` in `SkSLFunctionDeclaration.cpp`.
pub fn check_function_return_type(
    is_array: bool,
    strict_es2: bool,
    is_or_contains_array: bool,
    is_builtin_code: bool,
    component_is_opaque: bool,
    return_display: &str,
) -> Result<(), String> {
    if is_array {
        return Err(format!(
            "functions may not return type '{}'",
            return_display
        ));
    }
    if strict_es2 && is_or_contains_array {
        return Err(String::from(
            "functions may not return structs containing arrays",
        ));
    }
    if !is_builtin_code && component_is_opaque {
        return Err(format!(
            "functions may not return opaque type '{}'",
            return_display
        ));
    }
    Ok(())
}

/// Result of validating one parameter in `check_parameters`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParamCheckResult {
    pub permitted_modifier_flags: i32,
    pub permitted_layout_flags: i32,
    pub ok: bool,
    /// If `false`, error is reported at `param->fPosition`; if `true`, at `param->modifiersPosition()`.
    pub error_at_modifiers_pos: bool,
    /// When `true`, check_parameters returns false BEFORE checking permitted flags/layout (storage texture check).
    pub fail_before_permitted_check: bool,
    pub error_message: String,
}

/// Exact port of the per-parameter checks inside `check_parameters` in `SkSLFunctionDeclaration.cpp`.
#[allow(clippy::too_many_arguments)]
pub fn check_function_parameter(
    program_kind: ProgramKind,
    fn_modifier_flags: i32,
    intrinsic_kind: IntrinsicKind,
    param_is_opaque: bool,
    param_is_storage_texture: bool,
    param_is_readonly_texture: bool,
    param_is_effect_child: bool,
    param_modifier_flags: i32,
    param_layout_flags: i32,
    param_display: &str,
) -> ParamCheckResult {
    let mut permitted_flags = modifier_flag::CONST | modifier_flag::IN;
    let mut permitted_layout_flags = layout_flag::NONE;

    if !param_is_opaque {
        permitted_flags |= modifier_flag::OUT;
    }
    if param_is_storage_texture {
        permitted_flags |= modifier_flag::READ_ONLY | modifier_flag::WRITE_ONLY;
        permitted_layout_flags |= layout_flag::ALL_PIXEL_FORMATS;

        if intrinsic_kind == IntrinsicKind::NotIntrinsic
            && (param_layout_flags & layout_flag::ALL_PIXEL_FORMATS) == 0
        {
            return ParamCheckResult {
                permitted_modifier_flags: permitted_flags,
                permitted_layout_flags,
                ok: false,
                error_at_modifiers_pos: false,
                fail_before_permitted_check: true,
                error_message: String::from(
                    "storage texture parameters must specify a pixel format layout-qualifier",
                ),
            };
        }
    } else if param_is_readonly_texture {
        permitted_flags |= modifier_flag::READ_ONLY;
        permitted_layout_flags |= layout_flag::ALL_PIXEL_FORMATS;
    }

    if !program_kind.allows_private_identifiers() && param_is_effect_child {
        return ParamCheckResult {
            permitted_modifier_flags: permitted_flags,
            permitted_layout_flags,
            ok: false,
            error_at_modifiers_pos: false,
            fail_before_permitted_check: false,
            error_message: format!("parameters of type '{}' not allowed", param_display),
        };
    }

    if (fn_modifier_flags & modifier_flag::PURE) != 0
        && (param_modifier_flags & modifier_flag::OUT) != 0
    {
        return ParamCheckResult {
            permitted_modifier_flags: permitted_flags,
            permitted_layout_flags,
            ok: false,
            error_at_modifiers_pos: true,
            fail_before_permitted_check: false,
            error_message: String::from("pure functions cannot have out parameters"),
        };
    }

    ParamCheckResult {
        permitted_modifier_flags: permitted_flags,
        permitted_layout_flags,
        ok: true,
        error_at_modifiers_pos: false,
        fail_before_permitted_check: false,
        error_message: String::new(),
    }
}

/// Summary of a parameter's type & modifier properties for `check_main_signature` and
/// `FunctionDeclaration` constructor main-param tracking.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct MainParamDesc {
    pub is_vector: bool,
    pub high_precision: bool,
    pub columns: i32,
    pub component_is_float: bool,
    pub is_struct_attributes: bool,
    pub is_struct_varyings: bool,
    pub modifier_flags: i32,
}

/// Summary of return type properties for `check_main_signature`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct MainReturnDesc {
    pub is_void: bool,
    pub is_vector: bool,
    pub high_precision: bool,
    pub columns: i32,
    pub component_is_float: bool,
    pub is_struct_varyings: bool,
}

/// Exact port of `check_main_signature` in `SkSLFunctionDeclaration.cpp`.
pub fn check_main_signature(
    kind: ProgramKind,
    ret: MainReturnDesc,
    params: &[MainParamDesc],
) -> Result<(), &'static str> {
    let ret_is_color = type_is_valid_for_color(ret.is_vector, ret.columns, ret.component_is_float);
    let ret_is_coords = type_is_valid_for_coords(
        ret.is_vector,
        ret.high_precision,
        ret.columns,
        ret.component_is_float,
    );

    let param_is_coords = |idx: usize| -> bool {
        let p = &params[idx];
        type_is_valid_for_coords(p.is_vector, p.high_precision, p.columns, p.component_is_float)
            && p.modifier_flags == modifier_flag::NONE
    };
    let param_is_color = |idx: usize| -> bool {
        let p = &params[idx];
        type_is_valid_for_color(p.is_vector, p.columns, p.component_is_float)
            && p.modifier_flags == modifier_flag::NONE
    };
    let param_is_const_in_attributes = |idx: usize| -> bool {
        let p = &params[idx];
        p.is_struct_attributes && p.modifier_flags == modifier_flag::CONST
    };
    let param_is_const_in_varyings = |idx: usize| -> bool {
        let p = &params[idx];
        p.is_struct_varyings && p.modifier_flags == modifier_flag::CONST
    };
    let param_is_out_color = |idx: usize| -> bool {
        let p = &params[idx];
        type_is_valid_for_color(p.is_vector, p.columns, p.component_is_float)
            && p.modifier_flags == modifier_flag::OUT
    };

    match kind {
        ProgramKind::RuntimeColorFilter | ProgramKind::PrivateRuntimeColorFilter => {
            if !ret_is_color {
                return Err("'main' must return: 'vec4', 'float4', or 'half4'");
            }
            if !(params.len() == 1 && param_is_color(0)) {
                return Err("'main' parameter must be 'vec4', 'float4', or 'half4'");
            }
        }
        ProgramKind::RuntimeShader | ProgramKind::PrivateRuntimeShader => {
            if !ret_is_color {
                return Err("'main' must return: 'vec4', 'float4', or 'half4'");
            }
            if !(params.len() == 1 && param_is_coords(0)) {
                return Err("'main' parameter must be 'float2' or 'vec2'");
            }
        }
        ProgramKind::RuntimeBlender | ProgramKind::PrivateRuntimeBlender => {
            if !ret_is_color {
                return Err("'main' must return: 'vec4', 'float4', or 'half4'");
            }
            if !(params.len() == 2 && param_is_color(0) && param_is_color(1)) {
                return Err("'main' parameters must be (vec4|float4|half4, vec4|float4|half4)");
            }
        }
        ProgramKind::MeshVertex => {
            if !ret.is_struct_varyings {
                return Err("'main' must return 'Varyings'.");
            }
            if !(params.len() == 1 && param_is_const_in_attributes(0)) {
                return Err("'main' parameter must be 'const Attributes'.");
            }
        }
        ProgramKind::MeshFragment => {
            if !ret_is_coords {
                return Err("'main' must return: 'vec2' or 'float2'");
            }
            let valid = (params.len() == 1 && param_is_const_in_varyings(0))
                || (params.len() == 2
                    && param_is_const_in_varyings(0)
                    && param_is_out_color(1));
            if !valid {
                return Err("'main' parameters must be (const Varyings, (out (half4|float4))?)");
            }
        }
        ProgramKind::Fragment | ProgramKind::GraphiteFragment => {
            let valid = params.is_empty() || (params.len() == 1 && param_is_coords(0));
            if !valid {
                return Err("shader 'main' must be main() or main(float2)");
            }
        }
        ProgramKind::Vertex | ProgramKind::GraphiteVertex | ProgramKind::Compute => {
            if !ret.is_void {
                return Err("'main' must return 'void'");
            }
            if !params.is_empty() {
                return Err("shader 'main' must have zero parameters");
            }
        }
    }
    Ok(())
}

/// Output flags for `FunctionDeclaration` constructor's `main()` parameter tracking.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MainParamFlags {
    pub has_coords: bool,
    pub has_input_color: bool,
    pub has_dest_color: bool,
}

/// Exact port of `FunctionDeclaration` constructor's `main()` parameter classification loop.
pub fn compute_main_param_flags(
    is_main: bool,
    kind: ProgramKind,
    params: &[MainParamDesc],
) -> MainParamFlags {
    let mut out = MainParamFlags {
        has_coords: false,
        has_input_color: false,
        has_dest_color: false,
    };
    if !is_main {
        return out;
    }
    let mut builtin_color_index = 0;
    for p in params {
        if kind.is_runtime_shader() || kind.is_fragment() {
            if type_is_valid_for_coords(
                p.is_vector,
                p.high_precision,
                p.columns,
                p.component_is_float,
            ) {
                out.has_coords = true;
            }
        } else if kind.is_runtime_color_filter() || kind.is_runtime_blender() {
            if type_is_valid_for_color(p.is_vector, p.columns, p.component_is_float) {
                match builtin_color_index {
                    0 => out.has_input_color = true,
                    1 => out.has_dest_color = true,
                    _ => {}
                }
                builtin_color_index += 1;
            }
        }
    }
    out
}

/// Exact port of `FunctionDeclaration::mangledName()`.
pub fn format_function_mangled_name(
    name: &str,
    is_builtin: bool,
    has_definition: bool,
    is_main: bool,
    return_abbrev: &str,
    param_abbrevs: &[&str],
) -> String {
    if (is_builtin && !has_definition) || is_main {
        return String::from(name);
    }
    let (trimmed, marker) = if let Some(rest) = name.strip_prefix('$') {
        (rest, "Q")
    } else {
        (name, "")
    };
    let mut cap = trimmed.len() + 1 + marker.len() + return_abbrev.len();
    for p in param_abbrevs {
        cap += p.len();
    }
    let mut out = String::with_capacity(cap);
    out.push_str(trimmed);
    out.push('_');
    out.push_str(marker);
    out.push_str(return_abbrev);
    for p in param_abbrevs {
        out.push_str(p);
    }
    out
}

/// Exact port of `FunctionDeclaration::description()`.
pub fn format_function_decl_description(
    modifier_desc: &str,
    return_display: &str,
    name: &str,
    param_descs: &[&str],
) -> String {
    let mut out = String::new();
    if !modifier_desc.is_empty() {
        out.push_str(modifier_desc);
        out.push(' ');
    }
    out.push_str(return_display);
    out.push(' ');
    out.push_str(name);
    out.push('(');
    for (i, p) in param_descs.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        out.push_str(p);
    }
    out.push(')');
    out
}

/// Error message formatters for `find_existing_declaration`.
pub fn format_symbol_already_defined_error(name: &str) -> String {
    format!("symbol '{}' was already defined", name)
}

pub fn format_differ_return_type_error(decl_desc: &str, other_desc: &str) -> String {
    format!(
        "functions '{}' and '{}' differ only in return type",
        decl_desc, other_desc
    )
}

pub fn format_param_modifiers_differ_error(param_index_zero_based: usize) -> String {
    format!(
        "modifiers on parameter {} differ between declaration and definition",
        param_index_zero_based + 1
    )
}

pub fn format_duplicate_intrinsic_error(name: &str) -> String {
    format!("duplicate definition of intrinsic function '{}'", name)
}

pub fn format_differ_modifiers_error(decl_desc: &str, other_desc: &str) -> String {
    format!(
        "functions '{}' and '{}' differ only in modifiers",
        decl_desc, other_desc
    )
}

// ============================================================================
// FunctionDefinition & Finalizer state machine
// ============================================================================

/// Validates the preconditions of `FunctionDefinition::Convert`.
pub fn validate_function_definition_convert(
    is_intrinsic: bool,
    body_is_braced_block: bool,
    already_defined: bool,
    fn_name: &str,
    fn_desc: &str,
) -> Result<(), String> {
    if is_intrinsic {
        return Err(format!(
            "intrinsic function '{}' should not have a definition",
            fn_name
        ));
    }
    if !body_is_braced_block {
        return Err(format!(
            "function body '{}' must be a braced block",
            fn_desc
        ));
    }
    if already_defined {
        return Err(format!("function '{}' was already defined", fn_desc));
    }
    Ok(())
}

pub fn format_can_exit_without_returning_error(fn_name: &str) -> String {
    format!("function '{}' can exit without returning a value", fn_name)
}

/// Safe Rust state machine mirroring `FunctionDefinition::Convert`'s `Finalizer`.
#[derive(Clone, Debug)]
pub struct FunctionFinalizerState {
    pub is_vertex_main: bool,
    pub returns_value: bool,
    pub breakable_level: i32,
    pub slots_used: usize,
    /// Stack of continuable loop depths (top is `last()`).
    pub continuable_stack: Vec<i32>,
}

impl FunctionFinalizerState {
    pub fn new(is_vertex_main: bool, returns_value: bool) -> Self {
        Self {
            is_vertex_main,
            returns_value,
            breakable_level: 0,
            slots_used: 0,
            continuable_stack: vec![0],
        }
    }

    /// Exact port of `Finalizer::addLocalVariable`.
    pub fn add_local_variable(
        &mut self,
        is_or_contains_unsized_array: bool,
        storage: VariableStorage,
        slot_count: usize,
        var_name: &str,
    ) -> Option<String> {
        if is_or_contains_unsized_array {
            if storage != VariableStorage::Parameter {
                return Some(String::from("unsized arrays are not permitted here"));
            }
            return None;
        }
        let prev_slots_used = self.slots_used;
        // Mirrors `SkSafeMath::Add(fSlotsUsed, var->type().slotCount())`:
        // Note SkSafeMath::Add returns 0 on overflow, or saturating check. Here slotCount is
        // bounded in practice; saturating_add guarantees `>= VARIABLE_SLOT_LIMIT` triggers on overflow too.
        self.slots_used = self.slots_used.saturating_add(slot_count);
        if prev_slots_used < VARIABLE_SLOT_LIMIT && self.slots_used >= VARIABLE_SLOT_LIMIT {
            return Some(format!(
                "variable '{}' exceeds the stack size limit",
                var_name
            ));
        }
        None
    }

    pub fn enter_loop(&mut self) {
        self.breakable_level += 1;
        if let Some(top) = self.continuable_stack.last_mut() {
            *top += 1;
        }
    }

    pub fn leave_loop(&mut self) {
        if let Some(top) = self.continuable_stack.last_mut() {
            *top -= 1;
        }
        self.breakable_level -= 1;
    }

    pub fn enter_switch(&mut self) {
        self.breakable_level += 1;
        self.continuable_stack.push(0);
    }

    pub fn leave_switch(&mut self) {
        if self.continuable_stack.len() > 1 {
            self.continuable_stack.pop();
        }
        self.breakable_level -= 1;
    }

    pub fn check_break(&self) -> Option<&'static str> {
        if self.breakable_level == 0 {
            Some("break statement must be inside a loop or switch")
        } else {
            None
        }
    }

    pub fn check_continue(&self) -> Option<&'static str> {
        if *self.continuable_stack.last().unwrap_or(&0) == 0 {
            if self.continuable_stack.iter().any(|&lvl| lvl > 0) {
                Some("continue statement cannot be used in a switch")
            } else {
                Some("continue statement must be inside a loop")
            }
        } else {
            None
        }
    }

    /// Checks a `ReturnStatement`.
    /// Returns `(early_vertex_return_err, return_expr_action, return_value_err)`.
    pub fn check_return(
        &self,
        has_expr: bool,
        return_type_display: &str,
    ) -> (Option<&'static str>, ReturnAction, Option<String>) {
        let early_err = if self.is_vertex_main {
            Some("early returns from vertex programs are not supported")
        } else {
            None
        };
        if has_expr {
            if self.returns_value {
                (early_err, ReturnAction::CoerceExpression, None)
            } else {
                (
                    early_err,
                    ReturnAction::ClearExpressionErrorAtExpr,
                    Some(String::from("may not return a value from a void function")),
                )
            }
        } else if self.returns_value {
            (
                early_err,
                ReturnAction::ErrorAtStmt,
                Some(format!(
                    "expected function to return '{}'",
                    return_type_display
                )),
            )
        } else {
            (early_err, ReturnAction::None, None)
        }
    }
}

#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReturnAction {
    None = 0,
    CoerceExpression = 1,
    ClearExpressionErrorAtExpr = 2,
    ErrorAtStmt = 3,
}

// ============================================================================
// FunctionCall validation, overload selection & formatting
// ============================================================================

/// Formats `FunctionCall::description(OperatorPrecedence)`.
pub fn format_function_call_description(fn_name: &str, arg_descs: &[&str]) -> String {
    let mut cap = fn_name.len() + 2;
    for a in arg_descs {
        cap += a.len() + 2;
    }
    let mut out = String::with_capacity(cap);
    out.push_str(fn_name);
    out.push('(');
    for (i, a) in arg_descs.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        out.push_str(a);
    }
    out.push(')');
    out
}

/// Formats `build_argument_type_list`.
pub fn format_argument_type_list(arg_type_displays: &[&str]) -> String {
    let mut out = String::from("(");
    for (i, t) in arg_type_displays.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        out.push_str(t);
    }
    out.push(')');
    out
}

pub fn format_no_match_function_error(fn_name: &str, arg_type_displays: &[&str]) -> String {
    format!(
        "no match for {}{}",
        fn_name,
        format_argument_type_list(arg_type_displays)
    )
}

pub fn format_no_match_method_error(
    self_type_display: &str,
    raw_method_name: &str,
    arg_type_displays: &[&str],
) -> String {
    let trimmed = raw_method_name.get(1..).unwrap_or(raw_method_name);
    format!(
        "no match for {}::{}{}",
        self_type_display,
        trimmed,
        format_argument_type_list(arg_type_displays)
    )
}

pub fn format_es3_call_error(fn_desc: &str) -> String {
    format!("call to '{}' is not supported", fn_desc)
}

pub fn format_wrong_arg_count_error(fn_name: &str, expected: usize, found: usize) -> String {
    let plural = if expected != 1 { "s" } else { "" };
    format!(
        "call to '{}' expected {} argument{}, but found {}",
        fn_name, expected, plural, found
    )
}

pub fn format_expected_arg_type_error(
    layout_padded_desc: &str,
    modifier_padded_desc: &str,
    type_desc: &str,
) -> String {
    format!(
        "expected argument of type '{}{}{}'",
        layout_padded_desc, modifier_padded_desc, type_desc
    )
}

/// Validates `subgroupBroadcast` / `subgroupShuffle` ID operand.
pub fn validate_subgroup_id(
    intrinsic: IntrinsicKind,
    fn_name: &str,
    is_constant_int: bool,
    id: i64,
) -> Result<(), String> {
    if intrinsic != IntrinsicKind::SubgroupBroadcast && intrinsic != IntrinsicKind::SubgroupShuffle
    {
        return Ok(());
    }
    let is_broadcast = intrinsic == IntrinsicKind::SubgroupBroadcast;
    if !is_constant_int {
        if is_broadcast {
            return Err(String::from(
                "subgroupBroadcast id must be a constant expression",
            ));
        }
    } else if !(0..128).contains(&id) {
        return Err(format!("{} id must be less than 128", fn_name));
    }
    Ok(())
}

/// Selects the best overload index from a slice of `CoercionCost`s using Skia's exact `<=` tie-break.
pub fn select_best_overload(costs: &[CoercionCost]) -> Option<usize> {
    let mut best_cost = CoercionCost::impossible();
    let mut best_idx: Option<usize> = None;
    for (i, &cost) in costs.iter().enumerate() {
        if cost.le(best_cost) {
            best_cost = cost;
            best_idx = Some(i);
        }
    }
    if best_cost.impossible {
        None
    } else {
        best_idx
    }
}

/// Checks `argument_and_parameter_flags_match` pixel-format equality.
pub fn pixel_format_flags_match(
    param_is_storage_or_readonly_texture: bool,
    has_root_var: bool,
    arg_layout_flags: i32,
    param_layout_flags: i32,
) -> bool {
    if !param_is_storage_or_readonly_texture {
        return true;
    }
    if !has_root_var {
        return false;
    }
    (arg_layout_flags & layout_flag::ALL_PIXEL_FORMATS)
        == (param_layout_flags & layout_flag::ALL_PIXEL_FORMATS)
}

// ============================================================================
// Half-float (IEEE 754 binary16) & Matrix inversion matching Skia bit-for-bit
// ============================================================================

const SK_HALF_NAN: u16 = 0x7E00;

fn float_to_half(f: f32) -> u16 {
    if f.is_nan() {
        return SK_HALF_NAN;
    }
    let sem = f.to_bits() as i32;
    let s = sem & (0x8000_0000u32 as i32);
    let em = (sem ^ s).min(0x4780_0000);
    let em_f = f32::from_bits(em as u32);
    let magic = ((em_f * 8192.0f32).max(0.5f32).to_bits() as i32) & (255 << 23);
    let rounded = (em_f + f32::from_bits(magic as u32)).to_bits() as i32;
    let exp = (magic >> 13).wrapping_sub((127 - 15 + 13 + 1) << 10);
    let f16 = rounded.wrapping_add(exp);
    (((s >> 16) | f16) as u32) as u16
}

fn half_to_float(h: u16) -> f32 {
    let wide = h as i32;
    let s = wide & 0x8000;
    let em = wide ^ s;
    let inf_or_nan = if em >= (31 << 10) { 255 << 23 } else { 0 };
    let is_norm = em > 0x3ff;
    let sub = ((em as f32) * (1.0f32 / ((1u32 << 24) as f32))).to_bits() as i32;
    let norm = (em << 13).wrapping_add((127 - 15) << 23);
    let finite = if is_norm { norm } else { sub };
    f32::from_bits(((s << 16) | finite | inf_or_nan) as u32)
}

fn all_finite(vals: &[f32]) -> bool {
    vals.iter().all(|v| v.is_finite())
}

fn invert_2x2_matrix(in_matrix: &[f32; 4], out_matrix: Option<&mut [f32; 4]>) -> f32 {
    let a00 = in_matrix[0] as f64;
    let a01 = in_matrix[1] as f64;
    let a10 = in_matrix[2] as f64;
    let a11 = in_matrix[3] as f64;

    let mut determinant = a00 * a11 - a01 * a10;
    if let Some(out) = out_matrix {
        let invdet = 1.0_f64 / determinant;
        out[0] = (a11 * invdet) as f32;
        out[1] = (-a01 * invdet) as f32;
        out[2] = (-a10 * invdet) as f32;
        out[3] = (a00 * invdet) as f32;
        if !all_finite(out) {
            determinant = 0.0;
        }
    }
    determinant as f32
}

fn invert_3x3_matrix(in_matrix: &[f32; 9], out_matrix: Option<&mut [f32; 9]>) -> f32 {
    let a00 = in_matrix[0] as f64;
    let a01 = in_matrix[1] as f64;
    let a02 = in_matrix[2] as f64;
    let a10 = in_matrix[3] as f64;
    let a11 = in_matrix[4] as f64;
    let a12 = in_matrix[5] as f64;
    let a20 = in_matrix[6] as f64;
    let a21 = in_matrix[7] as f64;
    let a22 = in_matrix[8] as f64;

    let b01 = a22 * a11 - a12 * a21;
    let b11 = -a22 * a10 + a12 * a20;
    let b21 = a21 * a10 - a11 * a20;

    let mut determinant = a00 * b01 + a01 * b11 + a02 * b21;
    if let Some(out) = out_matrix {
        let invdet = 1.0_f64 / determinant;
        out[0] = (b01 * invdet) as f32;
        out[1] = ((-a22 * a01 + a02 * a21) * invdet) as f32;
        out[2] = ((a12 * a01 - a02 * a11) * invdet) as f32;
        out[3] = (b11 * invdet) as f32;
        out[4] = ((a22 * a00 - a02 * a20) * invdet) as f32;
        out[5] = ((-a12 * a00 + a02 * a10) * invdet) as f32;
        out[6] = (b21 * invdet) as f32;
        out[7] = ((-a21 * a00 + a01 * a20) * invdet) as f32;
        out[8] = ((a11 * a00 - a01 * a10) * invdet) as f32;
        if !all_finite(out) {
            determinant = 0.0;
        }
    }
    determinant as f32
}

fn invert_4x4_matrix(in_matrix: &[f32; 16], out_matrix: Option<&mut [f32; 16]>) -> f32 {
    let a00 = in_matrix[0] as f64;
    let a01 = in_matrix[1] as f64;
    let a02 = in_matrix[2] as f64;
    let a03 = in_matrix[3] as f64;
    let a10 = in_matrix[4] as f64;
    let a11 = in_matrix[5] as f64;
    let a12 = in_matrix[6] as f64;
    let a13 = in_matrix[7] as f64;
    let a20 = in_matrix[8] as f64;
    let a21 = in_matrix[9] as f64;
    let a22 = in_matrix[10] as f64;
    let a23 = in_matrix[11] as f64;
    let a30 = in_matrix[12] as f64;
    let a31 = in_matrix[13] as f64;
    let a32 = in_matrix[14] as f64;
    let a33 = in_matrix[15] as f64;

    let mut b00 = a00 * a11 - a01 * a10;
    let mut b01 = a00 * a12 - a02 * a10;
    let mut b02 = a00 * a13 - a03 * a10;
    let mut b03 = a01 * a12 - a02 * a11;
    let mut b04 = a01 * a13 - a03 * a11;
    let mut b05 = a02 * a13 - a03 * a12;
    let mut b06 = a20 * a31 - a21 * a30;
    let mut b07 = a20 * a32 - a22 * a30;
    let mut b08 = a20 * a33 - a23 * a30;
    let mut b09 = a21 * a32 - a22 * a31;
    let mut b10 = a21 * a33 - a23 * a31;
    let mut b11 = a22 * a33 - a23 * a32;

    let mut determinant =
        b00 * b11 - b01 * b10 + b02 * b09 + b03 * b08 - b04 * b07 + b05 * b06;
    if let Some(out) = out_matrix {
        let invdet = 1.0_f64 / determinant;
        b00 *= invdet;
        b01 *= invdet;
        b02 *= invdet;
        b03 *= invdet;
        b04 *= invdet;
        b05 *= invdet;
        b06 *= invdet;
        b07 *= invdet;
        b08 *= invdet;
        b09 *= invdet;
        b10 *= invdet;
        b11 *= invdet;

        out[0] = (a11 * b11 - a12 * b10 + a13 * b09) as f32;
        out[1] = (a02 * b10 - a01 * b11 - a03 * b09) as f32;
        out[2] = (a31 * b05 - a32 * b04 + a33 * b03) as f32;
        out[3] = (a22 * b04 - a21 * b05 - a23 * b03) as f32;
        out[4] = (a12 * b08 - a10 * b11 - a13 * b07) as f32;
        out[5] = (a00 * b11 - a02 * b08 + a03 * b07) as f32;
        out[6] = (a32 * b02 - a30 * b05 - a33 * b01) as f32;
        out[7] = (a20 * b05 - a22 * b02 + a23 * b01) as f32;
        out[8] = (a10 * b10 - a11 * b08 + a13 * b06) as f32;
        out[9] = (a01 * b08 - a00 * b10 - a03 * b06) as f32;
        out[10] = (a30 * b04 - a31 * b02 + a33 * b00) as f32;
        out[11] = (a21 * b02 - a20 * b04 - a23 * b00) as f32;
        out[12] = (a11 * b07 - a10 * b09 - a12 * b06) as f32;
        out[13] = (a00 * b09 - a01 * b07 + a02 * b06) as f32;
        out[14] = (a31 * b01 - a30 * b03 - a32 * b00) as f32;
        out[15] = (a20 * b03 - a21 * b01 + a22 * b00) as f32;

        if !all_finite(out) {
            determinant = 0.0;
        }
    }
    determinant as f32
}

// ============================================================================
// Intrinsic Constant Evaluation (`optimize_intrinsic_call` in SkSLFunctionCall.cpp)
// ============================================================================

/// Constant argument passed across FFI to `evaluate_intrinsic_call`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct IntrinsicArgValue {
    pub values: [f64; 16],
    pub slot_count: u8,
    pub columns: u8,
    pub rows: u8,
    pub is_scalar: bool,
    pub is_vector: bool,
    pub component_kind: i8,
}

impl IntrinsicArgValue {
    pub fn empty() -> Self {
        Self {
            values: [0.0; 16],
            slot_count: 0,
            columns: 0,
            rows: 0,
            is_scalar: false,
            is_vector: false,
            component_kind: NumberKind::Nonnumeric as i8,
        }
    }

    fn from_scalar_float(val: f64) -> Self {
        let mut values = [0.0; 16];
        values[0] = val;
        Self {
            values,
            slot_count: 1,
            columns: 1,
            rows: 1,
            is_scalar: true,
            is_vector: false,
            component_kind: NumberKind::Float as i8,
        }
    }

    fn from_vec_float(vals: &[f64], cols: u8) -> Self {
        let mut values = [0.0; 16];
        values[..cols as usize].copy_from_slice(&vals[..cols as usize]);
        Self {
            values,
            slot_count: cols,
            columns: cols,
            rows: 1,
            is_scalar: cols == 1,
            is_vector: cols > 1,
            component_kind: NumberKind::Float as i8,
        }
    }
}

/// Return type metadata for `evaluate_intrinsic_call`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct IntrinsicReturnInfo {
    pub slot_count: u8,
    pub columns: u8,
    pub rows: u8,
    pub component_kind: i8,
    pub min_value: f64,
    pub max_value: f64,
}

/// Result of `evaluate_intrinsic_call`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct IntrinsicEvalOutput {
    pub ok: bool,
    pub is_scalar_literal: bool,
    pub count: u8,
    pub values: [f64; 16],
}

impl IntrinsicEvalOutput {
    const fn none() -> Self {
        Self {
            ok: false,
            is_scalar_literal: false,
            count: 0,
            values: [0.0; 16],
        }
    }

    fn scalar(val: f64) -> Self {
        let mut values = [0.0; 16];
        values[0] = val;
        Self {
            ok: true,
            is_scalar_literal: true,
            count: 1,
            values,
        }
    }

    fn compound(count: u8, values: [f64; 16]) -> Self {
        Self {
            ok: true,
            is_scalar_literal: false,
            count,
            values,
        }
    }
}

#[inline]
fn round_to_literal(value: f64, kind: NumberKind) -> f64 {
    match kind {
        NumberKind::Float => (value as f32) as f64,
        NumberKind::Signed | NumberKind::Unsigned => (value as i64) as f64,
        NumberKind::Boolean => {
            if value != 0.0 {
                1.0
            } else {
                0.0
            }
        }
        NumberKind::Nonnumeric => value,
    }
}

fn coalesce_n_way_vector(
    arg0: &IntrinsicArgValue,
    arg1: Option<&IntrinsicArgValue>,
    starting_state: f64,
    min_value: f64,
    max_value: f64,
    coalesce: fn(f64, f64, f64) -> f64,
    finalize: Option<fn(f64) -> f64>,
) -> Option<f64> {
    let cols = if arg0.is_vector {
        arg0.columns
    } else if let Some(a1) = arg1 {
        if a1.is_vector {
            a1.columns
        } else {
            arg0.columns
        }
    } else {
        arg0.columns
    };

    let mut value = starting_state;
    let mut arg0_index = 0usize;
    let mut arg1_index = 0usize;

    for _ in 0..cols {
        let v0 = arg0.values[arg0_index];
        if arg0.is_vector {
            arg0_index += 1;
        }
        let v1 = if let Some(a1) = arg1 {
            let v = a1.values[arg1_index];
            if a1.is_vector {
                arg1_index += 1;
            }
            v
        } else {
            0.0
        };

        value = coalesce(value, v0, v1);
        if !(value >= min_value && value <= max_value) {
            return None;
        }
    }

    if let Some(f) = finalize {
        value = f(value);
    }
    Some(value)
}

fn evaluate_n_way(
    arg0: &IntrinsicArgValue,
    arg1: Option<&IntrinsicArgValue>,
    arg2: Option<&IntrinsicArgValue>,
    slots: u8,
    min_value: f64,
    max_value: f64,
    eval: fn(f64, f64, f64) -> f64,
) -> Option<[f64; 16]> {
    let mut out = [0.0f64; 16];
    let mut i0 = 0usize;
    let mut i1 = 0usize;
    let mut i2 = 0usize;

    for idx in 0..slots as usize {
        let v0 = arg0.values[i0];
        if !arg0.is_scalar {
            i0 += 1;
        }
        let v1 = if let Some(a1) = arg1 {
            let v = a1.values[i1];
            if !a1.is_scalar {
                i1 += 1;
            }
            v
        } else {
            0.0
        };
        let v2 = if let Some(a2) = arg2 {
            let v = a2.values[i2];
            if !a2.is_scalar {
                i2 += 1;
            }
            v
        } else {
            0.0
        };

        let r = eval(v0, v1, v2);
        if !(r >= min_value && r <= max_value) {
            return None;
        }
        out[idx] = r;
    }
    Some(out)
}

fn eval_intermediate_float_op(
    arg0: &IntrinsicArgValue,
    arg1: Option<&IntrinsicArgValue>,
    min_value: f64,
    max_value: f64,
    eval: fn(f64, f64, f64) -> f64,
) -> Option<IntrinsicArgValue> {
    let slots = arg0.slot_count;
    let mut vals = evaluate_n_way(arg0, arg1, None, slots, min_value, max_value, eval)?;
    for v in vals.iter_mut().take(slots as usize) {
        *v = round_to_literal(*v, NumberKind::Float);
    }
    Some(IntrinsicArgValue::from_vec_float(&vals, slots))
}

fn eval_clamp(x: f64, l: f64, h: f64) -> f64 {
    if x < l {
        l
    } else if x > h {
        h
    } else {
        x
    }
}

fn eval_round_even(a: f64) -> f64 {
    if !a.is_finite() {
        return f64::NAN;
    }
    if a == 0.0 {
        return 0.0;
    }
    let rem = a - a.round_ties_even();
    a - rem
}

fn eval_smoothstep(edge0: f64, edge1: f64, x: f64) -> f64 {
    let mut t = (x - edge0) / (edge1 - edge0);
    t = if t < 0.0 {
        0.0
    } else if t > 1.0 {
        1.0
    } else {
        t
    };
    t * t * (3.0 - 2.0 * t)
}

/// Complete, exact port of `optimize_intrinsic_call` in `src/sksl/ir/SkSLFunctionCall.cpp`.
pub fn evaluate_intrinsic_call(
    intrinsic: IntrinsicKind,
    arg_count: usize,
    args: &[IntrinsicArgValue; 3],
    ret: IntrinsicReturnInfo,
) -> IntrinsicEvalOutput {
    if arg_count == 0 || arg_count > 3 {
        return IntrinsicEvalOutput::none();
    }
    let a0 = &args[0];
    let a1 = if arg_count >= 2 { Some(&args[1]) } else { None };
    let a2 = if arg_count >= 3 { Some(&args[2]) } else { None };
    let min_v = ret.min_value;
    let max_v = ret.max_value;
    let slots = ret.slot_count;

    let get_f32 = |arg_idx: usize, col: usize| -> f32 { args[arg_idx].values[col] as f32 };

    let unary = |f: fn(f64, f64, f64) -> f64| -> IntrinsicEvalOutput {
        match evaluate_n_way(a0, None, None, slots, min_v, max_v, f) {
            Some(vals) => IntrinsicEvalOutput::compound(slots, vals),
            None => IntrinsicEvalOutput::none(),
        }
    };
    let binary = |f: fn(f64, f64, f64) -> f64| -> IntrinsicEvalOutput {
        match evaluate_n_way(a0, a1, None, slots, min_v, max_v, f) {
            Some(vals) => IntrinsicEvalOutput::compound(slots, vals),
            None => IntrinsicEvalOutput::none(),
        }
    };
    let ternary = |f: fn(f64, f64, f64) -> f64| -> IntrinsicEvalOutput {
        match evaluate_n_way(a0, a1, a2, slots, min_v, max_v, f) {
            Some(vals) => IntrinsicEvalOutput::compound(slots, vals),
            None => IntrinsicEvalOutput::none(),
        }
    };
    let compare = |cmp: fn(f64, f64) -> bool| -> IntrinsicEvalOutput {
        let Some(right) = a1 else {
            return IntrinsicEvalOutput::none();
        };
        let cols = a0.columns;
        let mut out = [0.0f64; 16];
        for i in 0..cols as usize {
            out[i] = if cmp(a0.values[i], right.values[i]) {
                1.0
            } else {
                0.0
            };
        }
        IntrinsicEvalOutput::compound(cols, out)
    };

    match intrinsic {
        // 8.1 : Angle and Trigonometry Functions
        IntrinsicKind::Radians => unary(|a, _, _| a * 0.0174532925),
        IntrinsicKind::Degrees => unary(|a, _, _| a * 57.2957795),
        IntrinsicKind::Sin => unary(|a, _, _| a.sin()),
        IntrinsicKind::Cos => unary(|a, _, _| a.cos()),
        IntrinsicKind::Tan => unary(|a, _, _| a.tan()),
        IntrinsicKind::Sinh => unary(|a, _, _| a.sinh()),
        IntrinsicKind::Cosh => unary(|a, _, _| a.cosh()),
        IntrinsicKind::Tanh => unary(|a, _, _| a.tanh()),
        IntrinsicKind::Asin => unary(|a, _, _| a.asin()),
        IntrinsicKind::Acos => unary(|a, _, _| a.acos()),
        IntrinsicKind::Atan => {
            if arg_count == 1 {
                unary(|a, _, _| a.atan())
            } else {
                binary(|a, b, _| a.atan2(b))
            }
        }
        IntrinsicKind::Asinh => unary(|a, _, _| a.asinh()),
        IntrinsicKind::Acosh => unary(|a, _, _| a.acosh()),
        IntrinsicKind::Atanh => unary(|a, _, _| a.atanh()),

        // 8.2 : Exponential Functions
        IntrinsicKind::Pow => binary(|a, b, _| a.powf(b)),
        IntrinsicKind::Exp => unary(|a, _, _| a.exp()),
        IntrinsicKind::Log => unary(|a, _, _| a.ln()),
        IntrinsicKind::Exp2 => unary(|a, _, _| a.exp2()),
        IntrinsicKind::Log2 => unary(|a, _, _| a.log2()),
        IntrinsicKind::Sqrt => unary(|a, _, _| a.sqrt()),
        IntrinsicKind::Inversesqrt => unary(|a, _, _| 1.0 / a.sqrt()),

        // 8.3 : Common Functions
        IntrinsicKind::Abs => unary(|a, _, _| a.abs()),
        IntrinsicKind::Sign => unary(|a, _, _| ((a > 0.0) as i32 - (a < 0.0) as i32) as f64),
        IntrinsicKind::Floor => unary(|a, _, _| a.floor()),
        IntrinsicKind::Ceil => unary(|a, _, _| a.ceil()),
        IntrinsicKind::Fract => unary(|a, _, _| a - a.floor()),
        IntrinsicKind::Mod => binary(|a, b, _| a - b * (a / b).floor()),
        IntrinsicKind::Min => binary(|a, b, _| if a < b { a } else { b }),
        IntrinsicKind::Max => binary(|a, b, _| if a > b { a } else { b }),
        IntrinsicKind::Clamp => ternary(eval_clamp),
        IntrinsicKind::Fma => ternary(|a, b, c| a * b + c),
        IntrinsicKind::Saturate => unary(|a, _, _| {
            if a < 0.0 {
                0.0
            } else if a > 1.0 {
                1.0
            } else {
                a
            }
        }),
        IntrinsicKind::Mix => ternary(|x, y, a| x * (1.0 - a) + y * a),
        IntrinsicKind::Step => binary(|e, x, _| if x < e { 0.0 } else { 1.0 }),
        IntrinsicKind::Smoothstep => ternary(eval_smoothstep),
        IntrinsicKind::Trunc => unary(|a, _, _| a.trunc()),
        IntrinsicKind::Round | IntrinsicKind::RoundEven => unary(|a, _, _| eval_round_even(a)),
        IntrinsicKind::FloatBitsToInt => unary(|a, _, _| ((a as f32).to_bits() as i32) as f64),
        IntrinsicKind::FloatBitsToUint => unary(|a, _, _| ((a as f32).to_bits()) as f64),
        IntrinsicKind::IntBitsToFloat => {
            unary(|a, _, _| f32::from_bits((a as i32) as u32) as f64)
        }
        IntrinsicKind::UintBitsToFloat => unary(|a, _, _| f32::from_bits(a as u32) as f64),

        // 8.4 : Floating-Point Pack and Unpack Functions
        IntrinsicKind::PackUnorm2x16 => {
            let pack = |n: usize| -> u32 {
                let x = get_f32(0, n) as f64;
                ((eval_clamp(x, 0.0, 1.0) * 65535.0).round() as i32) as u32
            };
            let packed = ((pack(0) & 0x0000_FFFF) | ((pack(1) << 16) & 0xFFFF_0000)) as f64;
            let mut out = [0.0; 16];
            out[0] = packed;
            IntrinsicEvalOutput::compound(1, out)
        }
        IntrinsicKind::PackSnorm2x16 => {
            let pack = |n: usize| -> u32 {
                let x = get_f32(0, n) as f64;
                ((eval_clamp(x, -1.0, 1.0) * 32767.0).round() as i32) as u32
            };
            let packed = ((pack(0) & 0x0000_FFFF) | ((pack(1) << 16) & 0xFFFF_0000)) as f64;
            let mut out = [0.0; 16];
            out[0] = packed;
            IntrinsicEvalOutput::compound(1, out)
        }
        IntrinsicKind::PackHalf2x16 => {
            let p0 = float_to_half(get_f32(0, 0)) as u32;
            let p1 = float_to_half(get_f32(0, 1)) as u32;
            let packed = ((p0 & 0x0000_FFFF) | ((p1 << 16) & 0xFFFF_0000)) as f64;
            let mut out = [0.0; 16];
            out[0] = packed;
            IntrinsicEvalOutput::compound(1, out)
        }
        IntrinsicKind::UnpackUnorm2x16 => {
            let x = a0.values[0] as i64;
            let a = (x & 0x0000_FFFF) as u16;
            let b = ((x >> 16) & 0x0000_FFFF) as u16;
            let mut out = [0.0; 16];
            out[0] = (a as f64) / 65535.0;
            out[1] = (b as f64) / 65535.0;
            IntrinsicEvalOutput::compound(2, out)
        }
        IntrinsicKind::UnpackSnorm2x16 => {
            let x = a0.values[0] as i64;
            let a = (x & 0x0000_FFFF) as i16;
            let b = ((x >> 16) & 0x0000_FFFF) as i16;
            let mut out = [0.0; 16];
            out[0] = eval_clamp((a as f64) / 32767.0, -1.0, 1.0);
            out[1] = eval_clamp((b as f64) / 32767.0, -1.0, 1.0);
            IntrinsicEvalOutput::compound(2, out)
        }
        IntrinsicKind::UnpackHalf2x16 => {
            let x = a0.values[0] as i64;
            let a = (x & 0x0000_FFFF) as u16;
            let b = ((x >> 16) & 0x0000_FFFF) as u16;
            let mut out = [0.0; 16];
            out[0] = half_to_float(a) as f64;
            out[1] = half_to_float(b) as f64;
            IntrinsicEvalOutput::compound(2, out)
        }

        // 8.5 : Geometric Functions
        IntrinsicKind::Length => {
            match coalesce_n_way_vector(
                a0,
                None,
                0.0,
                min_v,
                max_v,
                |a, b, _| a + (b * b),
                Some(|a| a.sqrt()),
            ) {
                Some(v) => IntrinsicEvalOutput::scalar(v),
                None => IntrinsicEvalOutput::none(),
            }
        }
        IntrinsicKind::Distance => {
            match coalesce_n_way_vector(
                a0,
                a1,
                0.0,
                min_v,
                max_v,
                |a, mut b, c| {
                    b -= c;
                    a + (b * b)
                },
                Some(|a| a.sqrt()),
            ) {
                Some(v) => IntrinsicEvalOutput::scalar(v),
                None => IntrinsicEvalOutput::none(),
            }
        }
        IntrinsicKind::Dot => {
            match coalesce_n_way_vector(a0, a1, 0.0, min_v, max_v, |a, b, c| a + (b * c), None) {
                Some(v) => IntrinsicEvalOutput::scalar(v),
                None => IntrinsicEvalOutput::none(),
            }
        }
        IntrinsicKind::Cross => {
            let x0 = get_f32(0, 0);
            let x1 = get_f32(0, 1);
            let x2 = get_f32(0, 2);
            let y0 = get_f32(1, 0);
            let y1 = get_f32(1, 1);
            let y2 = get_f32(1, 2);
            let mut out = [0.0; 16];
            out[0] = (x1 * y2 - y1 * x2) as f64;
            out[1] = (x2 * y0 - y2 * x0) as f64;
            out[2] = (x0 * y1 - y0 * x1) as f64;
            IntrinsicEvalOutput::compound(3, out)
        }
        IntrinsicKind::Normalize => {
            let Some(len_val) = coalesce_n_way_vector(
                a0,
                None,
                0.0,
                min_v,
                max_v,
                |a, b, _| a + (b * b),
                Some(|a| a.sqrt()),
            ) else {
                return IntrinsicEvalOutput::none();
            };
            let len_arg =
                IntrinsicArgValue::from_scalar_float(round_to_literal(len_val, NumberKind::Float));
            match evaluate_n_way(a0, Some(&len_arg), None, slots, min_v, max_v, |a, b, _| {
                a / b
            }) {
                Some(vals) => IntrinsicEvalOutput::compound(slots, vals),
                None => IntrinsicEvalOutput::none(),
            }
        }
        IntrinsicKind::Faceforward => {
            let (Some(i_vec), Some(nref_vec)) = (a1, a2) else {
                return IntrinsicEvalOutput::none();
            };
            let Some(dot_val) = coalesce_n_way_vector(
                i_vec,
                Some(nref_vec),
                0.0,
                min_v,
                max_v,
                |a, b, c| a + (b * c),
                None,
            ) else {
                return IntrinsicEvalOutput::none();
            };
            let dot_arg =
                IntrinsicArgValue::from_scalar_float(round_to_literal(dot_val, NumberKind::Float));
            let Some(sign_arg) =
                eval_intermediate_float_op(&dot_arg, None, min_v, max_v, |a, _, _| {
                    ((a < 0.0) as i32 - (a > 0.0) as i32) as f64
                })
            else {
                return IntrinsicEvalOutput::none();
            };
            match evaluate_n_way(a0, Some(&sign_arg), None, slots, min_v, max_v, |a, b, _| {
                a * b
            }) {
                Some(vals) => IntrinsicEvalOutput::compound(slots, vals),
                None => IntrinsicEvalOutput::none(),
            }
        }
        IntrinsicKind::Reflect => {
            let Some(n_vec) = a1 else {
                return IntrinsicEvalOutput::none();
            };
            let Some(dot_val) = coalesce_n_way_vector(
                n_vec,
                Some(a0),
                0.0,
                min_v,
                max_v,
                |a, b, c| a + (b * c),
                None,
            ) else {
                return IntrinsicEvalOutput::none();
            };
            let dot_arg =
                IntrinsicArgValue::from_scalar_float(round_to_literal(dot_val, NumberKind::Float));
            let Some(mul_arg) =
                eval_intermediate_float_op(n_vec, Some(&dot_arg), min_v, max_v, |a, b, _| a * b)
            else {
                return IntrinsicEvalOutput::none();
            };
            let Some(add_arg) =
                eval_intermediate_float_op(&mul_arg, Some(&mul_arg), min_v, max_v, |a, b, _| a + b)
            else {
                return IntrinsicEvalOutput::none();
            };
            match evaluate_n_way(a0, Some(&add_arg), None, slots, min_v, max_v, |a, b, _| {
                a - b
            }) {
                Some(vals) => IntrinsicEvalOutput::compound(slots, vals),
                None => IntrinsicEvalOutput::none(),
            }
        }
        IntrinsicKind::Refract => {
            let (Some(n_vec), Some(eta)) = (a1, a2) else {
                return IntrinsicEvalOutput::none();
            };
            // DotNI = Dot(N, I)
            let Some(dot_ni_val) = coalesce_n_way_vector(
                n_vec,
                Some(a0),
                0.0,
                min_v,
                max_v,
                |a, b, c| a + (b * c),
                None,
            ) else {
                return IntrinsicEvalOutput::none();
            };
            let dot_ni = IntrinsicArgValue::from_scalar_float(round_to_literal(
                dot_ni_val,
                NumberKind::Float,
            ));
            // DotNI2 = DotNI * DotNI
            let Some(dot_ni2) =
                eval_intermediate_float_op(&dot_ni, Some(&dot_ni), min_v, max_v, |a, b, _| a * b)
            else {
                return IntrinsicEvalOutput::none();
            };
            // OneMinusDot = 1 - DotNI2
            let one_lit = IntrinsicArgValue::from_scalar_float(1.0);
            let Some(one_minus_dot) =
                eval_intermediate_float_op(&one_lit, Some(&dot_ni2), min_v, max_v, |a, b, _| a - b)
            else {
                return IntrinsicEvalOutput::none();
            };
            // Eta2 = Eta * Eta
            let Some(eta2) =
                eval_intermediate_float_op(eta, Some(eta), min_v, max_v, |a, b, _| a * b)
            else {
                return IntrinsicEvalOutput::none();
            };
            // Eta2xDot = Eta2 * OneMinusDot
            let Some(eta2_x_dot) = eval_intermediate_float_op(
                &eta2,
                Some(&one_minus_dot),
                min_v,
                max_v,
                |a, b, _| a * b,
            ) else {
                return IntrinsicEvalOutput::none();
            };
            // K = 1.0 - Eta2xDot
            let Some(k_arg) = eval_intermediate_float_op(
                &one_lit,
                Some(&eta2_x_dot),
                min_v,
                max_v,
                |a, b, _| a - b,
            ) else {
                return IntrinsicEvalOutput::none();
            };
            let k_val = k_arg.values[0];
            if k_val < 0.0 {
                return IntrinsicEvalOutput::compound(slots, [0.0; 16]);
            }
            // EtaDot = Eta * DotNI
            let Some(eta_dot) =
                eval_intermediate_float_op(eta, Some(&dot_ni), min_v, max_v, |a, b, _| a * b)
            else {
                return IntrinsicEvalOutput::none();
            };
            // EtaDotSqrt = EtaDot + Sqrt(K) (C++ Literal{Position{}, std::sqrt(kValue), &Eta->type()})
            let sqrt_k_lit = IntrinsicArgValue::from_scalar_float(k_val.sqrt());
            let Some(eta_dot_sqrt) = eval_intermediate_float_op(
                &eta_dot,
                Some(&sqrt_k_lit),
                min_v,
                max_v,
                |a, b, _| a + b,
            ) else {
                return IntrinsicEvalOutput::none();
            };
            // NxEDS = N * EtaDotSqrt
            let Some(nx_eds) = eval_intermediate_float_op(
                n_vec,
                Some(&eta_dot_sqrt),
                min_v,
                max_v,
                |a, b, _| a * b,
            ) else {
                return IntrinsicEvalOutput::none();
            };
            // IEta = I * Eta
            let Some(i_eta) =
                eval_intermediate_float_op(a0, Some(eta), min_v, max_v, |a, b, _| a * b)
            else {
                return IntrinsicEvalOutput::none();
            };
            // Refract = IEta - NxEDS
            match evaluate_n_way(&i_eta, Some(&nx_eds), None, slots, min_v, max_v, |a, b, _| {
                a - b
            }) {
                Some(vals) => IntrinsicEvalOutput::compound(slots, vals),
                None => IntrinsicEvalOutput::none(),
            }
        }

        // 8.6 : Matrix Functions
        IntrinsicKind::MatrixCompMult => binary(|x, y, _| x * y),
        IntrinsicKind::Transpose => {
            let mut mat = [0.0f64; 16];
            let mut idx = 0usize;
            for c in 0..ret.columns as usize {
                for r in 0..ret.rows as usize {
                    mat[idx] = get_f32(0, (ret.columns as usize * r) + c) as f64;
                    idx += 1;
                }
            }
            IntrinsicEvalOutput::compound(slots, mat)
        }
        IntrinsicKind::OuterProduct => {
            let mut mat = [0.0f64; 16];
            let mut idx = 0usize;
            for c in 0..ret.columns as usize {
                for r in 0..ret.rows as usize {
                    mat[idx] = (get_f32(0, r) * get_f32(1, c)) as f64;
                    idx += 1;
                }
            }
            IntrinsicEvalOutput::compound(slots, mat)
        }
        IntrinsicKind::Determinant => {
            let det = match a0.slot_count {
                4 => {
                    let m = [
                        get_f32(0, 0),
                        get_f32(0, 1),
                        get_f32(0, 2),
                        get_f32(0, 3),
                    ];
                    invert_2x2_matrix(&m, None)
                }
                9 => {
                    let mut m = [0.0f32; 9];
                    for (i, dst) in m.iter_mut().enumerate() {
                        *dst = get_f32(0, i);
                    }
                    invert_3x3_matrix(&m, None)
                }
                16 => {
                    let mut m = [0.0f32; 16];
                    for (i, dst) in m.iter_mut().enumerate() {
                        *dst = get_f32(0, i);
                    }
                    invert_4x4_matrix(&m, None)
                }
                _ => return IntrinsicEvalOutput::none(),
            };
            IntrinsicEvalOutput::scalar(det as f64)
        }
        IntrinsicKind::Inverse => {
            let mut dmat = [0.0f64; 16];
            match a0.slot_count {
                4 => {
                    let m = [
                        get_f32(0, 0),
                        get_f32(0, 1),
                        get_f32(0, 2),
                        get_f32(0, 3),
                    ];
                    let mut out = [0.0f32; 4];
                    if invert_2x2_matrix(&m, Some(&mut out)) == 0.0f32 {
                        return IntrinsicEvalOutput::none();
                    }
                    for i in 0..4 {
                        dmat[i] = out[i] as f64;
                    }
                }
                9 => {
                    let mut m = [0.0f32; 9];
                    for (i, dst) in m.iter_mut().enumerate() {
                        *dst = get_f32(0, i);
                    }
                    let mut out = [0.0f32; 9];
                    if invert_3x3_matrix(&m, Some(&mut out)) == 0.0f32 {
                        return IntrinsicEvalOutput::none();
                    }
                    for i in 0..9 {
                        dmat[i] = out[i] as f64;
                    }
                }
                16 => {
                    let mut m = [0.0f32; 16];
                    for (i, dst) in m.iter_mut().enumerate() {
                        *dst = get_f32(0, i);
                    }
                    let mut out = [0.0f32; 16];
                    if invert_4x4_matrix(&m, Some(&mut out)) == 0.0f32 {
                        return IntrinsicEvalOutput::none();
                    }
                    for i in 0..16 {
                        dmat[i] = out[i] as f64;
                    }
                }
                _ => return IntrinsicEvalOutput::none(),
            }
            IntrinsicEvalOutput::compound(slots, dmat)
        }

        // 8.7 : Vector Relational Functions
        IntrinsicKind::LessThan => compare(|a, b| a < b),
        IntrinsicKind::LessThanEqual => compare(|a, b| a <= b),
        IntrinsicKind::GreaterThan => compare(|a, b| a > b),
        IntrinsicKind::GreaterThanEqual => compare(|a, b| a >= b),
        IntrinsicKind::Equal => compare(|a, b| a == b),
        IntrinsicKind::NotEqual => compare(|a, b| a != b),
        IntrinsicKind::Any => {
            match coalesce_n_way_vector(
                a0,
                None,
                0.0,
                min_v,
                max_v,
                |a, b, _| if a != 0.0 || b != 0.0 { 1.0 } else { 0.0 },
                None,
            ) {
                Some(v) => IntrinsicEvalOutput::scalar(v),
                None => IntrinsicEvalOutput::none(),
            }
        }
        IntrinsicKind::All => {
            match coalesce_n_way_vector(
                a0,
                None,
                1.0,
                min_v,
                max_v,
                |a, b, _| if a != 0.0 && b != 0.0 { 1.0 } else { 0.0 },
                None,
            ) {
                Some(v) => IntrinsicEvalOutput::scalar(v),
                None => IntrinsicEvalOutput::none(),
            }
        }
        IntrinsicKind::Not => unary(|a, _, _| if a == 0.0 { 1.0 } else { 0.0 }),

        _ => IntrinsicEvalOutput::none(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f32_ret(slots: u8, cols: u8, rows: u8) -> IntrinsicReturnInfo {
        IntrinsicReturnInfo {
            slot_count: slots,
            columns: cols,
            rows,
            component_kind: NumberKind::Float as i8,
            min_value: -(f32::MAX as f64),
            max_value: f32::MAX as f64,
        }
    }

    #[test]
    fn test_main_signature_and_mangling() {
        let color_ret = MainReturnDesc {
            is_void: false,
            is_vector: true,
            high_precision: false,
            columns: 4,
            component_is_float: true,
            is_struct_varyings: false,
        };
        let coords_param = MainParamDesc {
            is_vector: true,
            high_precision: true,
            columns: 2,
            component_is_float: true,
            is_struct_attributes: false,
            is_struct_varyings: false,
            modifier_flags: 0,
        };
        assert!(check_main_signature(ProgramKind::RuntimeShader, color_ret, &[coords_param]).is_ok());
        assert_eq!(
            check_main_signature(ProgramKind::RuntimeShader, color_ret, &[]).unwrap_err(),
            "'main' parameter must be 'float2' or 'vec2'"
        );

        assert_eq!(
            format_function_mangled_name("$foo", true, true, false, "h4", &["f2", "i"]),
            "foo_Qh4f2i"
        );
        assert_eq!(
            format_function_mangled_name("sin", true, false, false, "f", &["f"]),
            "sin"
        );
        assert_eq!(
            format_function_mangled_name("main", false, true, true, "h4", &["f2"]),
            "main"
        );
    }

    #[test]
    fn test_finalizer_state_machine() {
        let mut st = FunctionFinalizerState::new(true, false);
        assert_eq!(
            st.check_break(),
            Some("break statement must be inside a loop or switch")
        );
        assert_eq!(
            st.check_continue(),
            Some("continue statement must be inside a loop")
        );

        st.enter_loop();
        assert_eq!(st.check_break(), None);
        assert_eq!(st.check_continue(), None);

        st.enter_switch();
        assert_eq!(st.check_break(), None);
        assert_eq!(
            st.check_continue(),
            Some("continue statement cannot be used in a switch")
        );
        st.leave_switch();
        assert_eq!(st.check_continue(), None);
        st.leave_loop();
        assert_eq!(st.breakable_level, 0);

        // Slot limit test
        assert!(st
            .add_local_variable(false, VariableStorage::Local, 99_999, "a")
            .is_none());
        assert_eq!(
            st.add_local_variable(false, VariableStorage::Local, 1, "b").as_deref(),
            Some("variable 'b' exceeds the stack size limit")
        );
        // Subsequent var does not re-trigger error
        assert!(st
            .add_local_variable(false, VariableStorage::Local, 10, "c")
            .is_none());
    }

    #[test]
    fn test_intrinsic_eval_math_geometric_matrix_pack() {
        // dot(vec3(1, 2, 3), vec3(4, 5, 6)) = 32
        let a0 = IntrinsicArgValue::from_vec_float(&[1.0, 2.0, 3.0], 3);
        let a1 = IntrinsicArgValue::from_vec_float(&[4.0, 5.0, 6.0], 3);
        let args = [a0, a1, IntrinsicArgValue::empty()];
        let out = evaluate_intrinsic_call(IntrinsicKind::Dot, 2, &args, f32_ret(1, 1, 1));
        assert!(out.ok && out.is_scalar_literal);
        assert_eq!(out.values[0], 32.0);

        // cross(vec3(1, 0, 0), vec3(0, 1, 0)) = vec3(0, 0, 1)
        let x = IntrinsicArgValue::from_vec_float(&[1.0, 0.0, 0.0], 3);
        let y = IntrinsicArgValue::from_vec_float(&[0.0, 1.0, 0.0], 3);
        let c_out = evaluate_intrinsic_call(
            IntrinsicKind::Cross,
            2,
            &[x, y, IntrinsicArgValue::empty()],
            f32_ret(3, 3, 1),
        );
        assert!(c_out.ok);
        assert_eq!(&c_out.values[..3], &[0.0, 0.0, 1.0]);

        // roundEven(-0.5) -> +0.0 (matching C++ -0.5 - std::remainder(-0.5, 1.0))
        let neg_half = IntrinsicArgValue::from_scalar_float(-0.5);
        let r_out = evaluate_intrinsic_call(
            IntrinsicKind::RoundEven,
            1,
            &[neg_half, IntrinsicArgValue::empty(), IntrinsicArgValue::empty()],
            f32_ret(1, 1, 1),
        );
        assert!(r_out.ok);
        assert_eq!(r_out.values[0], 0.0);
        assert!(!r_out.values[0].is_sign_negative());

        // inverse & determinant of 2x2 [4, 7, 2, 6]
        let mut mat2 = IntrinsicArgValue::empty();
        mat2.values[..4].copy_from_slice(&[4.0, 7.0, 2.0, 6.0]);
        mat2.slot_count = 4;
        mat2.columns = 2;
        mat2.rows = 2;
        mat2.component_kind = NumberKind::Float as i8;
        let det = evaluate_intrinsic_call(
            IntrinsicKind::Determinant,
            1,
            &[mat2, IntrinsicArgValue::empty(), IntrinsicArgValue::empty()],
            f32_ret(1, 1, 1),
        );
        assert!(det.ok && det.is_scalar_literal);
        assert_eq!(det.values[0], 10.0);

        let inv = evaluate_intrinsic_call(
            IntrinsicKind::Inverse,
            1,
            &[mat2, IntrinsicArgValue::empty(), IntrinsicArgValue::empty()],
            f32_ret(4, 2, 2),
        );
        assert!(inv.ok);
        assert!((inv.values[0] - 0.6).abs() < 1e-6);
        assert!((inv.values[1] + 0.7).abs() < 1e-6);

        // packHalf2x16 / unpackHalf2x16 roundtrip
        let v2 = IntrinsicArgValue::from_vec_float(&[1.5, -2.25], 2);
        let packed = evaluate_intrinsic_call(
            IntrinsicKind::PackHalf2x16,
            1,
            &[v2, IntrinsicArgValue::empty(), IntrinsicArgValue::empty()],
            IntrinsicReturnInfo {
                slot_count: 1,
                columns: 1,
                rows: 1,
                component_kind: NumberKind::Unsigned as i8,
                min_value: 0.0,
                max_value: u32::MAX as f64,
            },
        );
        assert!(packed.ok);
        let mut p_arg = IntrinsicArgValue::empty();
        p_arg.values[0] = packed.values[0];
        p_arg.slot_count = 1;
        p_arg.columns = 1;
        p_arg.rows = 1;
        p_arg.is_scalar = true;
        p_arg.component_kind = NumberKind::Unsigned as i8;
        let unpacked = evaluate_intrinsic_call(
            IntrinsicKind::UnpackHalf2x16,
            1,
            &[p_arg, IntrinsicArgValue::empty(), IntrinsicArgValue::empty()],
            f32_ret(2, 2, 1),
        );
        assert!(unpacked.ok);
        assert_eq!(unpacked.values[0], 1.5);
        assert_eq!(unpacked.values[1], -2.25);
    }

    #[test]
    fn test_overload_selection() {
        let costs = [
            CoercionCost::narrowing(1),
            CoercionCost::normal(2),
            CoercionCost::free(),
            CoercionCost::impossible(),
        ];
        assert_eq!(select_best_overload(&costs), Some(2));
        // Tie goes to later overload (`<=` in Skia)
        let tied = [CoercionCost::normal(1), CoercionCost::normal(1)];
        assert_eq!(select_best_overload(&tied), Some(1));
        assert_eq!(select_best_overload(&[CoercionCost::impossible()]), None);
    }

    #[test]
    fn test_intrinsic_geometric_and_bit_ops_and_edge_cases() {
        // normalize(vec2(3, 4)) = vec2(0.6, 0.8)
        let v = IntrinsicArgValue::from_vec_float(&[3.0, 4.0], 2);
        let n_out = evaluate_intrinsic_call(
            IntrinsicKind::Normalize,
            1,
            &[v, IntrinsicArgValue::empty(), IntrinsicArgValue::empty()],
            f32_ret(2, 2, 1),
        );
        assert!(n_out.ok);
        assert!((n_out.values[0] - 0.6).abs() < 1e-6);
        assert!((n_out.values[1] - 0.8).abs() < 1e-6);

        // normalize(vec2(0, 0)) -> NaN -> ok == false
        let zero2 = IntrinsicArgValue::from_vec_float(&[0.0, 0.0], 2);
        let z_out = evaluate_intrinsic_call(
            IntrinsicKind::Normalize,
            1,
            &[zero2, IntrinsicArgValue::empty(), IntrinsicArgValue::empty()],
            f32_ret(2, 2, 1),
        );
        assert!(!z_out.ok);

        // reflect(vec2(1, -1), vec2(0, 1)) = vec2(1, 1)
        let i_v = IntrinsicArgValue::from_vec_float(&[1.0, -1.0], 2);
        let n_v = IntrinsicArgValue::from_vec_float(&[0.0, 1.0], 2);
        let r_out = evaluate_intrinsic_call(
            IntrinsicKind::Reflect,
            2,
            &[i_v, n_v, IntrinsicArgValue::empty()],
            f32_ret(2, 2, 1),
        );
        assert!(r_out.ok);
        assert_eq!(&r_out.values[..2], &[1.0, 1.0]);

        // faceforward(N=(1,0), I=(1,0), NRef=(1,0)) -> dot>0 -> -N = (-1, 0)
        let ff_out = evaluate_intrinsic_call(
            IntrinsicKind::Faceforward,
            3,
            &[
                IntrinsicArgValue::from_vec_float(&[1.0, 0.0], 2),
                IntrinsicArgValue::from_vec_float(&[1.0, 0.0], 2),
                IntrinsicArgValue::from_vec_float(&[1.0, 0.0], 2),
            ],
            f32_ret(2, 2, 1),
        );
        assert!(ff_out.ok);
        assert_eq!(&ff_out.values[..2], &[-1.0, 0.0]);

        // refract total internal reflection (k < 0 -> zero vector)
        let tir = evaluate_intrinsic_call(
            IntrinsicKind::Refract,
            3,
            &[
                IntrinsicArgValue::from_vec_float(&[1.0, 0.0], 2),
                IntrinsicArgValue::from_vec_float(&[0.0, 1.0], 2),
                IntrinsicArgValue::from_scalar_float(2.0),
            ],
            f32_ret(2, 2, 1),
        );
        assert!(tir.ok);
        assert_eq!(&tir.values[..2], &[0.0, 0.0]);

        // floatBitsToInt(1.0) == 0x3f800000
        let one = IntrinsicArgValue::from_scalar_float(1.0);
        let bits = evaluate_intrinsic_call(
            IntrinsicKind::FloatBitsToInt,
            1,
            &[one, IntrinsicArgValue::empty(), IntrinsicArgValue::empty()],
            IntrinsicReturnInfo {
                slot_count: 1,
                columns: 1,
                rows: 1,
                component_kind: NumberKind::Signed as i8,
                min_value: i32::MIN as f64,
                max_value: i32::MAX as f64,
            },
        );
        assert!(bits.ok);
        assert_eq!(bits.values[0] as i32, 0x3f80_0000);

        // singular 2x2 matrix -> inverse returns ok == false
        let mut sing = IntrinsicArgValue::empty();
        sing.values[..4].copy_from_slice(&[1.0, 2.0, 2.0, 4.0]);
        sing.slot_count = 4;
        sing.columns = 2;
        sing.rows = 2;
        sing.component_kind = NumberKind::Float as i8;
        let inv_sing = evaluate_intrinsic_call(
            IntrinsicKind::Inverse,
            1,
            &[sing, IntrinsicArgValue::empty(), IntrinsicArgValue::empty()],
            f32_ret(4, 2, 2),
        );
        assert!(!inv_sing.ok);

        // lessThan(vec3(1, 2, 3), vec3(2, 2, 1)) = bvec3(true, false, false)
        let lt = evaluate_intrinsic_call(
            IntrinsicKind::LessThan,
            2,
            &[
                IntrinsicArgValue::from_vec_float(&[1.0, 2.0, 3.0], 3),
                IntrinsicArgValue::from_vec_float(&[2.0, 2.0, 1.0], 3),
                IntrinsicArgValue::empty(),
            ],
            IntrinsicReturnInfo {
                slot_count: 3,
                columns: 3,
                rows: 1,
                component_kind: NumberKind::Boolean as i8,
                min_value: 0.0,
                max_value: 1.0,
            },
        );
        assert!(lt.ok);
        assert_eq!(&lt.values[..3], &[1.0, 0.0, 0.0]);

        // packUnorm2x16 / unpackUnorm2x16 & packSnorm2x16 / unpackSnorm2x16
        let pu = evaluate_intrinsic_call(
            IntrinsicKind::PackUnorm2x16,
            1,
            &[
                IntrinsicArgValue::from_vec_float(&[0.0, 1.0], 2),
                IntrinsicArgValue::empty(),
                IntrinsicArgValue::empty(),
            ],
            IntrinsicReturnInfo {
                slot_count: 1,
                columns: 1,
                rows: 1,
                component_kind: NumberKind::Unsigned as i8,
                min_value: 0.0,
                max_value: u32::MAX as f64,
            },
        );
        assert!(pu.ok);
        assert_eq!(pu.values[0] as u32, 0xFFFF_0000);

        let mut pu_arg = IntrinsicArgValue::empty();
        pu_arg.values[0] = pu.values[0];
        pu_arg.slot_count = 1;
        pu_arg.columns = 1;
        pu_arg.rows = 1;
        pu_arg.is_scalar = true;
        let uu = evaluate_intrinsic_call(
            IntrinsicKind::UnpackUnorm2x16,
            1,
            &[pu_arg, IntrinsicArgValue::empty(), IntrinsicArgValue::empty()],
            f32_ret(2, 2, 1),
        );
        assert!(uu.ok);
        assert_eq!(&uu.values[..2], &[0.0, 1.0]);

        // subgroup validation
        assert!(validate_subgroup_id(IntrinsicKind::SubgroupBroadcast, "subgroupBroadcast", false, 0).is_err());
        assert!(validate_subgroup_id(IntrinsicKind::SubgroupShuffle, "subgroupShuffle", false, 0).is_ok());
        assert_eq!(
            validate_subgroup_id(IntrinsicKind::SubgroupShuffle, "subgroupShuffle", true, 128).unwrap_err(),
            "subgroupShuffle id must be less than 128"
        );
        assert!(validate_subgroup_id(IntrinsicKind::SubgroupBroadcast, "subgroupBroadcast", true, 127).is_ok());
    }

    #[test]
    fn test_all_program_kinds_main_signature() {
        let void_ret = MainReturnDesc {
            is_void: true,
            is_vector: false,
            high_precision: false,
            columns: 1,
            component_is_float: false,
            is_struct_varyings: false,
        };
        let varyings_ret = MainReturnDesc {
            is_void: false,
            is_vector: false,
            high_precision: false,
            columns: 1,
            component_is_float: false,
            is_struct_varyings: true,
        };
        let coords_ret = MainReturnDesc {
            is_void: false,
            is_vector: true,
            high_precision: true,
            columns: 2,
            component_is_float: true,
            is_struct_varyings: false,
        };
        let color_ret = MainReturnDesc {
            is_void: false,
            is_vector: true,
            high_precision: false,
            columns: 4,
            component_is_float: true,
            is_struct_varyings: false,
        };
        let attr_param = MainParamDesc {
            is_vector: false,
            high_precision: false,
            columns: 1,
            component_is_float: false,
            is_struct_attributes: true,
            is_struct_varyings: false,
            modifier_flags: modifier_flag::CONST,
        };
        let var_param = MainParamDesc {
            is_vector: false,
            high_precision: false,
            columns: 1,
            component_is_float: false,
            is_struct_attributes: false,
            is_struct_varyings: true,
            modifier_flags: modifier_flag::CONST,
        };
        let out_color_param = MainParamDesc {
            is_vector: true,
            high_precision: false,
            columns: 4,
            component_is_float: true,
            is_struct_attributes: false,
            is_struct_varyings: false,
            modifier_flags: modifier_flag::OUT,
        };
        let color_param = MainParamDesc {
            is_vector: true,
            high_precision: false,
            columns: 4,
            component_is_float: true,
            is_struct_attributes: false,
            is_struct_varyings: false,
            modifier_flags: 0,
        };

        assert!(check_main_signature(ProgramKind::Vertex, void_ret, &[]).is_ok());
        assert!(check_main_signature(ProgramKind::Compute, void_ret, &[]).is_ok());
        assert!(check_main_signature(ProgramKind::Fragment, void_ret, &[]).is_ok());
        assert!(check_main_signature(ProgramKind::MeshVertex, varyings_ret, &[attr_param]).is_ok());
        assert!(check_main_signature(ProgramKind::MeshFragment, coords_ret, &[var_param]).is_ok());
        assert!(check_main_signature(
            ProgramKind::MeshFragment,
            coords_ret,
            &[var_param, out_color_param]
        )
        .is_ok());
        assert!(check_main_signature(
            ProgramKind::RuntimeBlender,
            color_ret,
            &[color_param, color_param]
        )
        .is_ok());
        assert!(check_main_signature(
            ProgramKind::RuntimeColorFilter,
            color_ret,
            &[color_param]
        )
        .is_ok());
    }
}
