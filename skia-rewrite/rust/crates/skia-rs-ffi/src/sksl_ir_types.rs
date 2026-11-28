//! C++/Rust FFI bindings for `skia-rs-sksl-ir-types` (`Phase 3 Module P3.2`).

use std::ffi::c_void;
use std::slice;

use skia_rs_sksl_ir_types::{
    layout::Layout,
    modifier_flags::ModifierFlags,
    program_rules,
    stmt_rules::{
        self, BlockKind, BlockMakePlan, IfMakePlan, SwitchCaseLabel, SwitchStaticMatch,
    },
    symbol_table::{self, SymbolKind},
    type_rules::{
        self, AccessQualifierOutcome, ArraySizeError, CoercionCost, CoercionTypeDesc, NumberKind,
        PrecisionQualifierOutcome, ProgramKind, StructFieldCheckInput, TypeKind,
    },
    var_rules::{
        self, ExtensionAction, InterfaceBlockError, SettingKind, VarDeclErrorCheckInput,
        VarErrorPos, VarMangleAction, VariableStorage,
    },
};

// ============================================================================
// Owned UTF-8 String buffer & error callback helpers
// ============================================================================

#[repr(C)]
pub struct SkiaRsSkSLIRString {
    pub ptr: *mut u8,
    pub len: usize,
    pub cap: usize,
}

impl SkiaRsSkSLIRString {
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

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_ir_free_string(s: SkiaRsSkSLIRString) {
    if !s.ptr.is_null() && s.cap > 0 {
        drop(Vec::from_raw_parts(s.ptr, s.len, s.cap));
    }
}

pub type SkiaRsSkSLIRErrorCb =
    Option<unsafe extern "C" fn(*mut c_void, i32, usize, *const u8, usize)>;

#[inline]
unsafe fn emit_err(
    cb: SkiaRsSkSLIRErrorCb,
    ctx: *mut c_void,
    pos_kind: i32,
    field_index: usize,
    msg: &str,
) {
    if let Some(f) = cb {
        f(ctx, pos_kind, field_index, msg.as_ptr(), msg.len());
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

// ============================================================================
// Shared #[repr(C)] structs verified by C++ static_asserts
// ============================================================================

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsSkSLLayout {
    pub flags: i32,
    pub location: i32,
    pub offset: i32,
    pub binding: i32,
    pub texture: i32,
    pub sampler: i32,
    pub index: i32,
    pub set: i32,
    pub builtin: i32,
    pub input_attachment_index: i32,
    pub local_size_x: i32,
    pub local_size_y: i32,
    pub local_size_z: i32,
}

impl SkiaRsSkSLLayout {
    fn to_rust(self) -> Layout {
        Layout {
            flags: self.flags,
            location: self.location,
            offset: self.offset,
            binding: self.binding,
            texture: self.texture,
            sampler: self.sampler,
            index: self.index,
            set: self.set,
            builtin: self.builtin,
            input_attachment_index: self.input_attachment_index,
            local_size_x: self.local_size_x,
            local_size_y: self.local_size_y,
            local_size_z: self.local_size_z,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsSkSLCoercionCost {
    pub normal_cost: i32,
    pub narrowing_cost: i32,
    pub impossible: bool,
}

impl From<CoercionCost> for SkiaRsSkSLCoercionCost {
    fn from(c: CoercionCost) -> Self {
        Self {
            normal_cost: c.normal_cost,
            narrowing_cost: c.narrowing_cost,
            impossible: c.impossible,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsSkSLCoercionTypeDesc {
    pub type_kind: i8,
    pub is_vector: bool,
    pub is_matrix: bool,
    pub is_array: bool,
    pub is_literal: bool,
    pub number_kind: i8,
    pub priority: i32,
    pub columns: i32,
    pub rows: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsSkSLStructFieldDesc {
    pub name_ptr: *const u8,
    pub name_len: usize,
    pub modifier_flags: i32,
    pub layout_flags: i32,
    pub is_void: bool,
    pub is_opaque: bool,
    pub is_atomic: bool,
    pub is_or_contains_bool: bool,
    pub is_or_contains_unsized_array: bool,
    pub slot_count: usize,
    pub nesting_depth: i32,
    pub type_display_ptr: *const u8,
    pub type_display_len: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsSkSLStructFieldFormatDesc {
    pub layout: SkiaRsSkSLLayout,
    pub modifier_flags: i32,
    pub type_desc_ptr: *const u8,
    pub type_desc_len: usize,
    pub field_name_ptr: *const u8,
    pub field_name_len: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsSkSLVarDeclCheckInput {
    pub program_kind: i8,
    pub is_builtin_code: bool,
    pub layout: SkiaRsSkSLLayout,
    pub modifier_flags: i32,
    pub storage: i8,
    pub type_is_unsized_array: bool,
    pub base_type_kind: i8,
    pub base_display_ptr: *const u8,
    pub base_display_len: usize,
    pub base_is_scalar: bool,
    pub base_is_vector: bool,
    pub base_is_matrix: bool,
    pub base_is_struct: bool,
    pub base_is_interface_block: bool,
    pub base_is_opaque: bool,
    pub base_is_atomic: bool,
    pub base_is_or_contains_atomic: bool,
    pub base_is_effect_child: bool,
    pub base_is_storage_texture: bool,
    pub base_is_read_only_texture: bool,
    pub base_columns: i32,
    pub base_rows: i32,
    pub base_component_is_opaque: bool,
    pub base_component_is_atomic: bool,
    pub base_component_number_kind: i8,
    pub base_component_bit_width: i32,
    pub base_allowed_in_uniform: bool,
    pub base_uniform_error_pos_valid: bool,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsSkSLSwitchCaseLabel {
    pub is_default: bool,
    pub value: i64,
}

// ============================================================================
// Layout FFI (`SkSLLayout.cpp`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_ir_layout_padded_description(
    layout: *const SkiaRsSkSLLayout,
) -> SkiaRsSkSLIRString {
    if layout.is_null() {
        return SkiaRsSkSLIRString::empty();
    }
    SkiaRsSkSLIRString::from_string((*layout).to_rust().padded_description())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_ir_layout_description(
    layout: *const SkiaRsSkSLLayout,
) -> SkiaRsSkSLIRString {
    if layout.is_null() {
        return SkiaRsSkSLIRString::empty();
    }
    SkiaRsSkSLIRString::from_string((*layout).to_rust().description())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_ir_layout_check_permitted(
    layout: *const SkiaRsSkSLLayout,
    permitted_flags: i32,
    err_cb: SkiaRsSkSLIRErrorCb,
    err_ctx: *mut c_void,
) -> bool {
    if layout.is_null() {
        return true;
    }
    let (ok, errs) = (*layout).to_rust().check_permitted_layout(permitted_flags);
    for msg in &errs {
        emit_err(err_cb, err_ctx, 0, 0, msg);
    }
    ok
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_ir_layout_equals(
    a: *const SkiaRsSkSLLayout,
    b: *const SkiaRsSkSLLayout,
) -> bool {
    if a.is_null() || b.is_null() {
        return a.is_null() && b.is_null();
    }
    (*a).to_rust() == (*b).to_rust()
}

// ============================================================================
// ModifierFlags FFI (`SkSLModifierFlags.cpp`)
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_sksl_ir_modifier_flags_padded_description(
    flags: i32,
) -> SkiaRsSkSLIRString {
    SkiaRsSkSLIRString::from_string(ModifierFlags::new(flags).padded_description())
}

#[no_mangle]
pub extern "C" fn skia_rs_sksl_ir_modifier_flags_description(flags: i32) -> SkiaRsSkSLIRString {
    SkiaRsSkSLIRString::from_string(ModifierFlags::new(flags).description())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_ir_modifier_flags_check_permitted(
    flags: i32,
    permitted: i32,
    err_cb: SkiaRsSkSLIRErrorCb,
    err_ctx: *mut c_void,
) -> bool {
    let (ok, errs) =
        ModifierFlags::new(flags).check_permitted_flags(ModifierFlags::new(permitted));
    for msg in &errs {
        emit_err(err_cb, err_ctx, 0, 0, msg);
    }
    ok
}

// ============================================================================
// Type, TypeReference & StructDefinition FFI
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_sksl_ir_type_scalar_coercion_cost(
    src_is_literal: bool,
    src_num_kind: i8,
    src_priority: i32,
    dst_num_kind: i8,
    dst_priority: i32,
) -> SkiaRsSkSLCoercionCost {
    let src_nk = NumberKind::from_i8(src_num_kind).unwrap_or(NumberKind::Nonnumeric);
    let dst_nk = NumberKind::from_i8(dst_num_kind).unwrap_or(NumberKind::Nonnumeric);
    type_rules::scalar_coercion_cost(src_is_literal, src_nk, src_priority, dst_nk, dst_priority)
        .into()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_ir_type_can_coerce_compound(
    src: *const SkiaRsSkSLCoercionTypeDesc,
    dst: *const SkiaRsSkSLCoercionTypeDesc,
) -> bool {
    if src.is_null() || dst.is_null() {
        return false;
    }
    let s = *src;
    let d = *dst;
    let s_desc = CoercionTypeDesc {
        type_kind: TypeKind::from_i8(s.type_kind).unwrap_or(TypeKind::Other),
        is_vector: s.is_vector,
        is_matrix: s.is_matrix,
        is_array: s.is_array,
        is_literal: s.is_literal,
        number_kind: NumberKind::from_i8(s.number_kind).unwrap_or(NumberKind::Nonnumeric),
        priority: s.priority,
        columns: s.columns,
        rows: s.rows,
    };
    let d_desc = CoercionTypeDesc {
        type_kind: TypeKind::from_i8(d.type_kind).unwrap_or(TypeKind::Other),
        is_vector: d.is_vector,
        is_matrix: d.is_matrix,
        is_array: d.is_array,
        is_literal: d.is_literal,
        number_kind: NumberKind::from_i8(d.number_kind).unwrap_or(NumberKind::Nonnumeric),
        priority: d.priority,
        columns: d.columns,
        rows: d.rows,
    };
    type_rules::can_coerce_compound_shapes(s_desc, d_desc)
}

#[no_mangle]
pub extern "C" fn skia_rs_sksl_ir_type_generic_coercion_cost(
    found: bool,
    index: usize,
) -> SkiaRsSkSLCoercionCost {
    type_rules::generic_coercion_cost(if found { Some(index) } else { None }).into()
}

#[no_mangle]
pub extern "C" fn skia_rs_sksl_ir_type_scalar_min_value(num_kind: i8, bit_width: i32) -> f64 {
    let nk = NumberKind::from_i8(num_kind).unwrap_or(NumberKind::Nonnumeric);
    type_rules::scalar_min_value(nk, bit_width)
}

#[no_mangle]
pub extern "C" fn skia_rs_sksl_ir_type_scalar_max_value(num_kind: i8, bit_width: i32) -> f64 {
    let nk = NumberKind::from_i8(num_kind).unwrap_or(NumberKind::Nonnumeric);
    type_rules::scalar_max_value(nk, bit_width)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_ir_type_get_array_name(
    name_ptr: *const u8,
    name_len: usize,
    array_size: i32,
) -> SkiaRsSkSLIRString {
    let name = str_from_raw(name_ptr, name_len);
    SkiaRsSkSLIRString::from_string(type_rules::format_array_name(name, array_size))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_ir_type_check_out_of_range_literal(
    num_kind: i8,
    bit_width: i32,
    value: f64,
    display_ptr: *const u8,
    display_len: usize,
    err_cb: SkiaRsSkSLIRErrorCb,
    err_ctx: *mut c_void,
) -> bool {
    let nk = NumberKind::from_i8(num_kind).unwrap_or(NumberKind::Nonnumeric);
    let display = str_from_raw(display_ptr, display_len);
    if let Some(msg) = type_rules::check_out_of_range_literal(nk, bit_width, value, display) {
        emit_err(err_cb, err_ctx, 0, 0, &msg);
        true
    } else {
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_ir_type_check_usable_in_array(
    is_array: bool,
    is_void: bool,
    is_opaque: bool,
    is_atomic: bool,
    name_ptr: *const u8,
    name_len: usize,
    err_cb: SkiaRsSkSLIRErrorCb,
    err_ctx: *mut c_void,
) -> bool {
    let name = str_from_raw(name_ptr, name_len);
    if let Some(msg) =
        type_rules::check_usable_in_array(is_array, is_void, is_opaque, is_atomic, name)
    {
        emit_err(err_cb, err_ctx, 0, 0, &msg);
        false
    } else {
        true
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_ir_type_validate_array_size(
    is_array: bool,
    is_void: bool,
    is_opaque: bool,
    is_atomic: bool,
    name_ptr: *const u8,
    name_len: usize,
    size: i64,
    is_or_contains_unsized_array: bool,
    slot_count: usize,
    err_cb: SkiaRsSkSLIRErrorCb,
    err_ctx: *mut c_void,
) -> i64 {
    let name = str_from_raw(name_ptr, name_len);
    match type_rules::validate_array_size(
        is_array,
        is_void,
        is_opaque,
        is_atomic,
        name,
        size,
        is_or_contains_unsized_array,
        slot_count,
    ) {
        Ok(valid_size) => valid_size,
        Err(ArraySizeError::AtArrayPos(msg)) => {
            emit_err(err_cb, err_ctx, 0, 0, &msg);
            0
        }
        Err(ArraySizeError::AtSizePos(msg)) => {
            emit_err(err_cb, err_ctx, 1, 0, &msg);
            0
        }
    }
}

/// Returns:
/// - 0: KeepSelf
/// - 1: ToHalf
/// - 2: ToShort
/// - 3: ToUShort
/// - 4: ToPoisonCompound
/// - 5: ErrorPoison (error emitted via `err_cb`)
#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_ir_type_apply_precision_qualifiers(
    program_kind: i8,
    modifier_flags: *mut i32,
    component_high_precision: bool,
    component_num_kind: i8,
    display_ptr: *const u8,
    display_len: usize,
    err_cb: SkiaRsSkSLIRErrorCb,
    err_ctx: *mut c_void,
) -> i32 {
    if modifier_flags.is_null() {
        return 0;
    }
    let pk = ProgramKind::from_i8(program_kind).unwrap_or(ProgramKind::Fragment);
    let nk = NumberKind::from_i8(component_num_kind).unwrap_or(NumberKind::Nonnumeric);
    let display = str_from_raw(display_ptr, display_len);
    let (updated, outcome) = type_rules::apply_precision_qualifiers(
        pk,
        ModifierFlags::new(*modifier_flags),
        component_high_precision,
        nk,
        display,
    );
    *modifier_flags = updated.bits();
    match outcome {
        PrecisionQualifierOutcome::KeepSelf => 0,
        PrecisionQualifierOutcome::ToHalf => 1,
        PrecisionQualifierOutcome::ToShort => 2,
        PrecisionQualifierOutcome::ToUShort => 3,
        PrecisionQualifierOutcome::ToPoisonCompound => 4,
        PrecisionQualifierOutcome::ErrorPoison(msg) => {
            emit_err(err_cb, err_ctx, 0, 0, &msg);
            5
        }
    }
}

/// Returns:
/// - 0: KeepSelf
/// - 1: ReadOnlyTexture2D
/// - 2: WriteOnlyTexture2D
#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_ir_type_apply_access_qualifiers(
    is_texture2d: bool,
    modifier_flags: *mut i32,
    display_ptr: *const u8,
    display_len: usize,
    err_cb: SkiaRsSkSLIRErrorCb,
    err_ctx: *mut c_void,
) -> i32 {
    if modifier_flags.is_null() {
        return 0;
    }
    let display = str_from_raw(display_ptr, display_len);
    let (updated, outcome) = type_rules::apply_access_qualifiers(
        is_texture2d,
        ModifierFlags::new(*modifier_flags),
        display,
    );
    *modifier_flags = updated.bits();
    match outcome {
        AccessQualifierOutcome::KeepSelf => 0,
        AccessQualifierOutcome::ReadOnlyTexture2D => 1,
        AccessQualifierOutcome::WriteOnlyTexture2D => 2,
        AccessQualifierOutcome::KeepSelfWithError(msg) => {
            emit_err(err_cb, err_ctx, 0, 0, &msg);
            0
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_ir_type_validate_struct(
    struct_name_ptr: *const u8,
    struct_name_len: usize,
    interface_block: bool,
    fields: *const SkiaRsSkSLStructFieldDesc,
    field_count: usize,
    err_cb: SkiaRsSkSLIRErrorCb,
    err_ctx: *mut c_void,
) -> i32 {
    let struct_name = str_from_raw(struct_name_ptr, struct_name_len);
    let raw_fields = if fields.is_null() || field_count == 0 {
        &[]
    } else {
        slice::from_raw_parts(fields, field_count)
    };
    let mut rust_fields = Vec::with_capacity(raw_fields.len());
    for f in raw_fields {
        rust_fields.push(StructFieldCheckInput {
            name: str_from_raw(f.name_ptr, f.name_len),
            modifier_flags: ModifierFlags::new(f.modifier_flags),
            layout_flags: f.layout_flags,
            is_void: f.is_void,
            is_opaque: f.is_opaque,
            is_atomic: f.is_atomic,
            is_or_contains_bool: f.is_or_contains_bool,
            is_or_contains_unsized_array: f.is_or_contains_unsized_array,
            slot_count: f.slot_count,
            nesting_depth: f.nesting_depth,
            type_display_name: str_from_raw(f.type_display_ptr, f.type_display_len),
        });
    }
    let (nesting_depth_plus_one, errors) =
        type_rules::validate_struct_type(struct_name, interface_block, &rust_fields);
    for e in &errors {
        match e.field_index {
            None => emit_err(err_cb, err_ctx, 0, 0, &e.message),
            Some(idx) => emit_err(err_cb, err_ctx, 1, idx, &e.message),
        }
    }
    nesting_depth_plus_one
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_ir_type_verify_reference(
    is_builtin_code: bool,
    has_type: bool,
    is_generic_or_literal: bool,
    is_allowed_in_es2: bool,
    name_ptr: *const u8,
    name_len: usize,
    err_cb: SkiaRsSkSLIRErrorCb,
    err_ctx: *mut c_void,
) -> bool {
    let name = str_from_raw(name_ptr, name_len);
    if let Some(msg) = type_rules::verify_type_reference(
        is_builtin_code,
        has_type,
        is_generic_or_literal,
        is_allowed_in_es2,
        name,
    ) {
        emit_err(err_cb, err_ctx, 0, 0, &msg);
        false
    } else {
        true
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_ir_field_description(
    layout: *const SkiaRsSkSLLayout,
    modifier_flags: i32,
    type_disp_ptr: *const u8,
    type_disp_len: usize,
    name_ptr: *const u8,
    name_len: usize,
) -> SkiaRsSkSLIRString {
    let l = if layout.is_null() {
        Layout::default()
    } else {
        (*layout).to_rust()
    };
    let type_disp = str_from_raw(type_disp_ptr, type_disp_len);
    let name = str_from_raw(name_ptr, name_len);
    SkiaRsSkSLIRString::from_string(type_rules::format_field_description(
        &l,
        ModifierFlags::new(modifier_flags),
        type_disp,
        name,
    ))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_ir_struct_def_description(
    struct_name_ptr: *const u8,
    struct_name_len: usize,
    fields: *const SkiaRsSkSLStructFieldFormatDesc,
    field_count: usize,
) -> SkiaRsSkSLIRString {
    let struct_name = str_from_raw(struct_name_ptr, struct_name_len);
    let raw_fields = if fields.is_null() || field_count == 0 {
        &[]
    } else {
        slice::from_raw_parts(fields, field_count)
    };
    let mut rust_fields = Vec::with_capacity(raw_fields.len());
    for f in raw_fields {
        rust_fields.push((
            f.layout.to_rust(),
            ModifierFlags::new(f.modifier_flags),
            str_from_raw(f.type_desc_ptr, f.type_desc_len),
            str_from_raw(f.field_name_ptr, f.field_name_len),
        ));
    }
    SkiaRsSkSLIRString::from_string(type_rules::format_struct_definition_description(
        struct_name,
        &rust_fields,
    ))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_ir_type_format_coercion_error(
    exp_ptr: *const u8,
    exp_len: usize,
    found_ptr: *const u8,
    found_len: usize,
) -> SkiaRsSkSLIRString {
    let exp = str_from_raw(exp_ptr, exp_len);
    let found = str_from_raw(found_ptr, found_len);
    SkiaRsSkSLIRString::from_string(type_rules::format_coercion_error(exp, found))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_ir_type_format_cannot_construct_error(
    disp_ptr: *const u8,
    disp_len: usize,
) -> SkiaRsSkSLIRString {
    let disp = str_from_raw(disp_ptr, disp_len);
    SkiaRsSkSLIRString::from_string(type_rules::format_cannot_construct_error(disp))
}

// ============================================================================
// Symbol & SymbolTable FFI
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_sksl_ir_symbol_instantiate_action(symbol_kind: i32) -> i32 {
    match SymbolKind::from_i32(symbol_kind) {
        Some(k) => symbol_table::symbol_instantiate_action(k) as i32,
        None => 0,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_sksl_ir_symbol_table_decide_add(
    name_is_empty: bool,
    is_func_decl: bool,
    existing_in_chain_is_func_decl: bool,
    at_module_boundary: bool,
    parent_has_symbol: bool,
) -> i32 {
    symbol_table::decide_symbol_add(
        name_is_empty,
        is_func_decl,
        existing_in_chain_is_func_decl,
        at_module_boundary,
        parent_has_symbol,
    ) as i32
}

#[no_mangle]
pub extern "C" fn skia_rs_sksl_ir_symbol_table_should_hoist_array_dim(
    has_parent: bool,
    at_module_boundary: bool,
    is_builtin_code: bool,
    type_is_builtin: bool,
) -> bool {
    symbol_table::should_hoist_array_dimension(
        has_parent,
        at_module_boundary,
        is_builtin_code,
        type_is_builtin,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_ir_symbol_table_duplicate_error(
    name_ptr: *const u8,
    name_len: usize,
) -> SkiaRsSkSLIRString {
    let name = str_from_raw(name_ptr, name_len);
    SkiaRsSkSLIRString::from_string(symbol_table::format_duplicate_symbol_error(name))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_ir_symbol_table_unknown_ident_error(
    name_ptr: *const u8,
    name_len: usize,
) -> SkiaRsSkSLIRString {
    let name = str_from_raw(name_ptr, name_len);
    SkiaRsSkSLIRString::from_string(symbol_table::format_unknown_identifier_error(name))
}

// ============================================================================
// Variable, VarDeclaration, InterfaceBlock, Extension, ModifiersDecl, Setting
// ============================================================================

/// Returns: 0 = None, 1 = Direct (written to `out_mangled`), 2 = MangleIntrinsic
#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_ir_variable_convert_validate(
    program_kind: i8,
    layout: *const SkiaRsSkSLLayout,
    flags: *mut i32,
    type_is_unsized_array: bool,
    name_ptr: *const u8,
    name_len: usize,
    name_is_intrinsic: bool,
    storage: i8,
    out_mangled: *mut SkiaRsSkSLIRString,
    err_cb: SkiaRsSkSLIRErrorCb,
    err_ctx: *mut c_void,
) -> i32 {
    let pk = ProgramKind::from_i8(program_kind).unwrap_or(ProgramKind::Fragment);
    let l = if layout.is_null() {
        Layout::default()
    } else {
        (*layout).to_rust()
    };
    let in_flags = if flags.is_null() {
        0
    } else {
        *flags
    };
    let st = VariableStorage::from_i8(storage).unwrap_or(VariableStorage::Local);
    let name = str_from_raw(name_ptr, name_len);

    let res = var_rules::validate_variable_convert(
        pk,
        &l,
        ModifierFlags::new(in_flags),
        type_is_unsized_array,
        name,
        name_is_intrinsic,
        st,
    );
    if !flags.is_null() {
        *flags = res.normalized_flags.bits();
    }
    for e in &res.errors {
        emit_err(err_cb, err_ctx, e.pos_kind as i32, e.field_index, &e.message);
    }
    match res.mangle_action {
        VarMangleAction::None => 0,
        VarMangleAction::Direct(mangled) => {
            if !out_mangled.is_null() {
                *out_mangled = SkiaRsSkSLIRString::from_string(mangled);
            }
            1
        }
        VarMangleAction::MangleIntrinsic => 2,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_ir_variable_needs_extended(
    component_is_interface_block: bool,
    has_mangled_name: bool,
    layout: *const SkiaRsSkSLLayout,
) -> bool {
    let l = if layout.is_null() {
        Layout::default()
    } else {
        (*layout).to_rust()
    };
    var_rules::variable_needs_extended(component_is_interface_block, has_mangled_name, &l)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_ir_var_decl_error_check(
    input: *const SkiaRsSkSLVarDeclCheckInput,
    ib_field_unsized: *const bool,
    ib_field_count: usize,
    err_cb: SkiaRsSkSLIRErrorCb,
    err_ctx: *mut c_void,
) {
    if input.is_null() {
        return;
    }
    let inp = *input;
    let ib_slice = if ib_field_unsized.is_null() || ib_field_count == 0 {
        &[]
    } else {
        slice::from_raw_parts(ib_field_unsized, ib_field_count)
    };
    let rust_input = VarDeclErrorCheckInput {
        program_kind: ProgramKind::from_i8(inp.program_kind).unwrap_or(ProgramKind::Fragment),
        is_builtin_code: inp.is_builtin_code,
        layout: inp.layout.to_rust(),
        modifier_flags: ModifierFlags::new(inp.modifier_flags),
        storage: VariableStorage::from_i8(inp.storage).unwrap_or(VariableStorage::Local),
        type_is_unsized_array: inp.type_is_unsized_array,
        base_type_kind: TypeKind::from_i8(inp.base_type_kind).unwrap_or(TypeKind::Other),
        base_display_name: str_from_raw(inp.base_display_ptr, inp.base_display_len),
        base_is_scalar: inp.base_is_scalar,
        base_is_vector: inp.base_is_vector,
        base_is_matrix: inp.base_is_matrix,
        base_is_struct: inp.base_is_struct,
        base_is_interface_block: inp.base_is_interface_block,
        base_is_opaque: inp.base_is_opaque,
        base_is_atomic: inp.base_is_atomic,
        base_is_or_contains_atomic: inp.base_is_or_contains_atomic,
        base_is_effect_child: inp.base_is_effect_child,
        base_is_storage_texture: inp.base_is_storage_texture,
        base_is_read_only_texture: inp.base_is_read_only_texture,
        base_columns: inp.base_columns,
        base_rows: inp.base_rows,
        base_component_is_opaque: inp.base_component_is_opaque,
        base_component_is_atomic: inp.base_component_is_atomic,
        base_component_number_kind: NumberKind::from_i8(inp.base_component_number_kind)
            .unwrap_or(NumberKind::Nonnumeric),
        base_component_bit_width: inp.base_component_bit_width,
        base_allowed_in_uniform: inp.base_allowed_in_uniform,
        base_uniform_error_pos_valid: inp.base_uniform_error_pos_valid,
        ib_field_is_unsized_array: ib_slice,
    };
    let errs = var_rules::var_declaration_error_check(&rust_input);
    for e in &errs {
        emit_err(err_cb, err_ctx, e.pos_kind as i32, e.field_index, &e.message);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_ir_var_decl_check_pre_coerce_init(
    has_value: bool,
    type_is_opaque: bool,
    type_is_or_contains_atomic: bool,
    type_is_or_contains_array: bool,
    display_ptr: *const u8,
    display_len: usize,
    modifier_flags: i32,
    storage: i8,
    strict_es2: bool,
    err_cb: SkiaRsSkSLIRErrorCb,
    err_ctx: *mut c_void,
) -> bool {
    let display = str_from_raw(display_ptr, display_len);
    let st = VariableStorage::from_i8(storage).unwrap_or(VariableStorage::Local);
    if let Some(e) = var_rules::check_var_decl_pre_coerce_initializer(
        has_value,
        type_is_opaque,
        type_is_or_contains_atomic,
        type_is_or_contains_array,
        display,
        ModifierFlags::new(modifier_flags),
        st,
        strict_es2,
    ) {
        emit_err(err_cb, err_ctx, e.pos_kind as i32, e.field_index, &e.message);
        false
    } else {
        true
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_ir_var_decl_check_post_coerce(
    has_value: bool,
    value_is_constant: bool,
    type_is_opaque: bool,
    display_ptr: *const u8,
    display_len: usize,
    modifier_flags: i32,
    storage: i8,
    err_cb: SkiaRsSkSLIRErrorCb,
    err_ctx: *mut c_void,
) -> bool {
    let display = str_from_raw(display_ptr, display_len);
    let st = VariableStorage::from_i8(storage).unwrap_or(VariableStorage::Local);
    if let Some(e) = var_rules::check_var_decl_post_coerce(
        has_value,
        value_is_constant,
        type_is_opaque,
        display,
        ModifierFlags::new(modifier_flags),
        st,
    ) {
        emit_err(err_cb, err_ctx, e.pos_kind as i32, e.field_index, &e.message);
        false
    } else {
        true
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_ir_var_decl_check_global_name(
    storage: i8,
    already_defined: bool,
    name_ptr: *const u8,
    name_len: usize,
    type_is_float4: bool,
    err_cb: SkiaRsSkSLIRErrorCb,
    err_ctx: *mut c_void,
) -> bool {
    let st = VariableStorage::from_i8(storage).unwrap_or(VariableStorage::Local);
    let name = str_from_raw(name_ptr, name_len);
    if let Some(msg) =
        var_rules::check_var_decl_global_name(st, already_defined, name, type_is_float4)
    {
        emit_err(err_cb, err_ctx, VarErrorPos::VarPos as i32, 0, &msg);
        false
    } else {
        true
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_ir_var_decl_description(
    layout: *const SkiaRsSkSLLayout,
    modifier_flags: i32,
    base_type_desc_ptr: *const u8,
    base_type_desc_len: usize,
    var_name_ptr: *const u8,
    var_name_len: usize,
    array_size: i32,
    has_value: bool,
    value_desc_ptr: *const u8,
    value_desc_len: usize,
) -> SkiaRsSkSLIRString {
    let l = if layout.is_null() {
        Layout::default()
    } else {
        (*layout).to_rust()
    };
    let base_desc = str_from_raw(base_type_desc_ptr, base_type_desc_len);
    let var_name = str_from_raw(var_name_ptr, var_name_len);
    let val_opt = if has_value {
        Some(str_from_raw(value_desc_ptr, value_desc_len))
    } else {
        None
    };
    SkiaRsSkSLIRString::from_string(var_rules::format_var_declaration_description(
        &l,
        ModifierFlags::new(modifier_flags),
        base_desc,
        var_name,
        array_size,
        val_opt,
    ))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_ir_interface_block_validate(
    program_kind: i8,
    has_rt_adjust: bool,
    rt_adjust_is_float4: bool,
    err_cb: SkiaRsSkSLIRErrorCb,
    err_ctx: *mut c_void,
) -> bool {
    let pk = ProgramKind::from_i8(program_kind).unwrap_or(ProgramKind::Fragment);
    match var_rules::validate_interface_block_convert(pk, has_rt_adjust, rt_adjust_is_float4) {
        Ok(()) => true,
        Err(InterfaceBlockError::NotAllowedInProgram(msg)) => {
            emit_err(err_cb, err_ctx, 0, 0, msg);
            false
        }
        Err(InterfaceBlockError::BadRTAdjustType(msg)) => {
            emit_err(err_cb, err_ctx, 1, 0, msg);
            false
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_ir_interface_block_description(
    layout: *const SkiaRsSkSLLayout,
    modifier_flags: i32,
    type_name_ptr: *const u8,
    type_name_len: usize,
    field_ptrs: *const *const u8,
    field_lens: *const usize,
    field_count: usize,
    instance_name_ptr: *const u8,
    instance_name_len: usize,
    array_size: i32,
) -> SkiaRsSkSLIRString {
    let l = if layout.is_null() {
        Layout::default()
    } else {
        (*layout).to_rust()
    };
    let type_name = str_from_raw(type_name_ptr, type_name_len);
    let instance_name = str_from_raw(instance_name_ptr, instance_name_len);
    let mut field_descs = Vec::with_capacity(field_count);
    if !field_ptrs.is_null() && !field_lens.is_null() && field_count > 0 {
        let ptrs = slice::from_raw_parts(field_ptrs, field_count);
        let lens = slice::from_raw_parts(field_lens, field_count);
        for i in 0..field_count {
            field_descs.push(str_from_raw(ptrs[i], lens[i]));
        }
    }
    SkiaRsSkSLIRString::from_string(var_rules::format_interface_block_description(
        &l,
        ModifierFlags::new(modifier_flags),
        type_name,
        &field_descs,
        instance_name,
        array_size,
    ))
}

/// Returns: 0 = Error, 1 = NoOp, 2 = Make
#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_ir_extension_validate(
    program_kind: i8,
    behavior_ptr: *const u8,
    behavior_len: usize,
    err_cb: SkiaRsSkSLIRErrorCb,
    err_ctx: *mut c_void,
) -> i32 {
    let pk = ProgramKind::from_i8(program_kind).unwrap_or(ProgramKind::Fragment);
    let behavior = str_from_raw(behavior_ptr, behavior_len);
    match var_rules::validate_extension(pk, behavior) {
        ExtensionAction::Error(msg) => {
            emit_err(err_cb, err_ctx, 0, 0, msg);
            0
        }
        ExtensionAction::NoOp => 1,
        ExtensionAction::Make => 2,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_ir_modifiers_decl_validate(
    program_kind: i8,
    layout: *const SkiaRsSkSLLayout,
    flags: i32,
    err_cb: SkiaRsSkSLIRErrorCb,
    err_ctx: *mut c_void,
) -> bool {
    let pk = ProgramKind::from_i8(program_kind).unwrap_or(ProgramKind::Fragment);
    let l = if layout.is_null() {
        Layout::default()
    } else {
        (*layout).to_rust()
    };
    match var_rules::validate_modifiers_declaration(pk, &l, ModifierFlags::new(flags)) {
        Ok(()) => true,
        Err(msg) => {
            emit_err(err_cb, err_ctx, 0, 0, msg);
            false
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_ir_setting_lookup(
    program_kind: i8,
    name_ptr: *const u8,
    name_len: usize,
    err_cb: SkiaRsSkSLIRErrorCb,
    err_ctx: *mut c_void,
) -> i32 {
    let pk = ProgramKind::from_i8(program_kind).unwrap_or(ProgramKind::Fragment);
    let name = str_from_raw(name_ptr, name_len);
    match var_rules::lookup_setting(pk, name) {
        Ok(kind) => kind as i32,
        Err(msg) => {
            emit_err(err_cb, err_ctx, 0, 0, &msg);
            -1
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_ir_setting_name(
    setting_kind: i32,
    out_len: *mut usize,
) -> *const u8 {
    match SettingKind::from_i32(setting_kind) {
        Some(k) => {
            let s = k.name();
            if !out_len.is_null() {
                *out_len = s.len();
            }
            s.as_ptr()
        }
        None => {
            if !out_len.is_null() {
                *out_len = 0;
            }
            std::ptr::null()
        }
    }
}

// ============================================================================
// Program FFI (`SkSLProgram.cpp`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_ir_program_description(
    ver_ptr: *const u8,
    ver_len: usize,
    elem_ptrs: *const *const u8,
    elem_lens: *const usize,
    elem_count: usize,
) -> SkiaRsSkSLIRString {
    let ver = str_from_raw(ver_ptr, ver_len);
    let mut elems = Vec::with_capacity(elem_count);
    if !elem_ptrs.is_null() && !elem_lens.is_null() && elem_count > 0 {
        let ptrs = slice::from_raw_parts(elem_ptrs, elem_count);
        let lens = slice::from_raw_parts(elem_lens, elem_count);
        for i in 0..elem_count {
            elems.push(str_from_raw(ptrs[i], lens[i]));
        }
    }
    SkiaRsSkSLIRString::from_string(program_rules::format_program_description(ver, &elems))
}

#[no_mangle]
pub extern "C" fn skia_rs_sksl_ir_program_is_valid_function(
    symbol_found: bool,
    is_func_decl: bool,
    has_definition: bool,
) -> bool {
    program_rules::is_valid_program_function(symbol_found, is_func_decl, has_definition)
}

// ============================================================================
// Statement FFI (Block, Do, For, If, SwitchCase, Switch, Discard, ExprStmt)
// ============================================================================

/// Returns:
/// - 0: KeepBlockWithSymbols
/// - 1: KeepBlockNoSymbols
/// - 2: SynthesizeNop
/// - 3: UnwrapChild (writes index to `out_unwrap_index`)
#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_ir_block_make_plan(
    kind: i32,
    has_nonempty_symbols: bool,
    child_empty: *const bool,
    child_count: usize,
    out_unwrap_index: *mut usize,
) -> i32 {
    let bk = BlockKind::from_i32(kind).unwrap_or(BlockKind::BracedScope);
    const SINGLE_PLACEHOLDER: [bool; 1] = [false];
    let empties: &[bool] = if child_count == 0 {
        &[]
    } else if child_empty.is_null() {
        // Fast path: C++ only inspects `isEmpty()` when `child_count > 1` and `!BracedScope && !has_nonempty_symbols`.
        if child_count == 1 {
            &SINGLE_PLACEHOLDER
        } else {
            &[]
        }
    } else {
        slice::from_raw_parts(child_empty, child_count)
    };
    match stmt_rules::plan_block_make(bk, has_nonempty_symbols, empties) {
        BlockMakePlan::KeepBlockWithSymbols => 0,
        BlockMakePlan::KeepBlockNoSymbols => 1,
        BlockMakePlan::SynthesizeNop => 2,
        BlockMakePlan::UnwrapChild(idx) => {
            if !out_unwrap_index.is_null() {
                *out_unwrap_index = idx;
            }
            3
        }
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_sksl_ir_block_compound_plan(
    existing_present: bool,
    existing_empty: bool,
    existing_is_compound: bool,
    additional_present: bool,
    additional_empty: bool,
) -> i32 {
    stmt_rules::plan_compound_statement(
        existing_present,
        existing_empty,
        existing_is_compound,
        additional_present,
        additional_empty,
    ) as i32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_ir_block_description(
    is_scope: bool,
    is_empty: bool,
    child_ptrs: *const *const u8,
    child_lens: *const usize,
    child_count: usize,
) -> SkiaRsSkSLIRString {
    let mut children = Vec::with_capacity(child_count);
    if !child_ptrs.is_null() && !child_lens.is_null() && child_count > 0 {
        let ptrs = slice::from_raw_parts(child_ptrs, child_count);
        let lens = slice::from_raw_parts(child_lens, child_count);
        for i in 0..child_count {
            children.push(str_from_raw(ptrs[i], lens[i]));
        }
    }
    SkiaRsSkSLIRString::from_string(stmt_rules::format_block_description(
        is_scope, is_empty, &children,
    ))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_ir_do_validate(
    strict_es2: bool,
    err_cb: SkiaRsSkSLIRErrorCb,
    err_ctx: *mut c_void,
) -> bool {
    match stmt_rules::validate_do_statement(strict_es2) {
        Ok(()) => true,
        Err(msg) => {
            emit_err(err_cb, err_ctx, 0, 0, msg);
            false
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_ir_do_description(
    stmt_ptr: *const u8,
    stmt_len: usize,
    test_ptr: *const u8,
    test_len: usize,
) -> SkiaRsSkSLIRString {
    let stmt = str_from_raw(stmt_ptr, stmt_len);
    let test = str_from_raw(test_ptr, test_len);
    SkiaRsSkSLIRString::from_string(stmt_rules::format_do_statement_description(stmt, test))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_ir_while_validate(
    strict_es2: bool,
    err_cb: SkiaRsSkSLIRErrorCb,
    err_ctx: *mut c_void,
) -> bool {
    match stmt_rules::validate_while_statement(strict_es2) {
        Ok(()) => true,
        Err(msg) => {
            emit_err(err_cb, err_ctx, 0, 0, msg);
            false
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_ir_for_classify_init(
    is_simple: bool,
    is_vardecl_block: bool,
    err_cb: SkiaRsSkSLIRErrorCb,
    err_ctx: *mut c_void,
) -> i32 {
    let plan = stmt_rules::classify_for_initializer(is_simple, is_vardecl_block);
    if plan == stmt_rules::ForInitPlan::Invalid {
        emit_err(err_cb, err_ctx, 0, 0, stmt_rules::INVALID_FOR_INITIALIZER_ERROR);
    }
    plan as i32
}

#[no_mangle]
pub extern "C" fn skia_rs_sksl_ir_for_should_replace_with_nop(
    has_unroll_info: bool,
    unroll_count: i32,
    body_is_empty: bool,
) -> bool {
    stmt_rules::for_make_should_replace_with_nop(has_unroll_info, unroll_count, body_is_empty)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_ir_for_description(
    has_init: bool,
    init_ptr: *const u8,
    init_len: usize,
    has_test: bool,
    test_ptr: *const u8,
    test_len: usize,
    has_next: bool,
    next_ptr: *const u8,
    next_len: usize,
    body_ptr: *const u8,
    body_len: usize,
) -> SkiaRsSkSLIRString {
    let init = if has_init {
        Some(str_from_raw(init_ptr, init_len))
    } else {
        None
    };
    let test = if has_test {
        Some(str_from_raw(test_ptr, test_len))
    } else {
        None
    };
    let next = if has_next {
        Some(str_from_raw(next_ptr, next_len))
    } else {
        None
    };
    let body = str_from_raw(body_ptr, body_len);
    SkiaRsSkSLIRString::from_string(stmt_rules::format_for_statement_description(
        init, test, next, body,
    ))
}

/// Returns:
/// - 0: ReduceToTestExpression
/// - 1: FoldTrueBranch (`out_flag_a` = `replace_with_nop`)
/// - 2: FoldFalseBranch (`out_flag_a` = `replace_with_nop`)
/// - 3: BuildIf (`out_flag_a` = `replace_true_with_nop`, `out_flag_b` = `drop_false`)
#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_ir_if_make_plan(
    optimize: bool,
    true_is_empty: bool,
    true_is_nop: bool,
    false_present: bool,
    false_is_empty: bool,
    false_is_nop: bool,
    has_const_bool: bool,
    const_bool_val: bool,
    out_flag_a: *mut bool,
    out_flag_b: *mut bool,
) -> i32 {
    let const_opt = if has_const_bool {
        Some(const_bool_val)
    } else {
        None
    };
    match stmt_rules::plan_if_make(
        optimize,
        true_is_empty,
        true_is_nop,
        false_present,
        false_is_empty,
        false_is_nop,
        const_opt,
    ) {
        IfMakePlan::ReduceToTestExpression => 0,
        IfMakePlan::FoldTrueBranch { replace_with_nop } => {
            if !out_flag_a.is_null() {
                *out_flag_a = replace_with_nop;
            }
            1
        }
        IfMakePlan::FoldFalseBranch { replace_with_nop } => {
            if !out_flag_a.is_null() {
                *out_flag_a = replace_with_nop;
            }
            2
        }
        IfMakePlan::BuildIf {
            replace_true_with_nop,
            drop_false,
        } => {
            if !out_flag_a.is_null() {
                *out_flag_a = replace_true_with_nop;
            }
            if !out_flag_b.is_null() {
                *out_flag_b = drop_false;
            }
            3
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_ir_if_description(
    test_ptr: *const u8,
    test_len: usize,
    true_ptr: *const u8,
    true_len: usize,
    has_false: bool,
    false_ptr: *const u8,
    false_len: usize,
) -> SkiaRsSkSLIRString {
    let test = str_from_raw(test_ptr, test_len);
    let t = str_from_raw(true_ptr, true_len);
    let f = if has_false {
        Some(str_from_raw(false_ptr, false_len))
    } else {
        None
    };
    SkiaRsSkSLIRString::from_string(stmt_rules::format_if_statement_description(test, t, f))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_ir_switch_case_description(
    is_default: bool,
    value: i64,
    stmt_ptr: *const u8,
    stmt_len: usize,
) -> SkiaRsSkSLIRString {
    let stmt = str_from_raw(stmt_ptr, stmt_len);
    SkiaRsSkSLIRString::from_string(stmt_rules::format_switch_case_description(
        is_default, value, stmt,
    ))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_ir_switch_description(
    val_ptr: *const u8,
    val_len: usize,
    block_ptr: *const u8,
    block_len: usize,
) -> SkiaRsSkSLIRString {
    let val = str_from_raw(val_ptr, val_len);
    let blk = str_from_raw(block_ptr, block_len);
    SkiaRsSkSLIRString::from_string(stmt_rules::format_switch_statement_description(val, blk))
}

/// Returns `true` if any duplicate cases were found (and emits each error via `err_cb` with
/// `field_index = case_index`).
#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_ir_switch_find_duplicates(
    cases: *const SkiaRsSkSLSwitchCaseLabel,
    case_count: usize,
    err_cb: SkiaRsSkSLIRErrorCb,
    err_ctx: *mut c_void,
) -> bool {
    if cases.is_null() || case_count == 0 {
        return false;
    }
    let raw = slice::from_raw_parts(cases, case_count);
    let labels: Vec<SwitchCaseLabel> = raw
        .iter()
        .map(|c| SwitchCaseLabel {
            is_default: c.is_default,
            value: c.value,
        })
        .collect();
    let dups = stmt_rules::find_duplicate_switch_cases(&labels);
    if dups.is_empty() {
        return false;
    }
    for idx in dups {
        let c = labels[idx];
        let msg = stmt_rules::format_duplicate_switch_case_error(c.is_default, c.value);
        emit_err(err_cb, err_ctx, 0, idx, &msg);
    }
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_ir_switch_match_static(
    cases: *const SkiaRsSkSLSwitchCaseLabel,
    case_count: usize,
    switch_value: i64,
    out_matched_index: *mut usize,
) -> bool {
    if cases.is_null() || case_count == 0 {
        return false;
    }
    let raw = slice::from_raw_parts(cases, case_count);
    let labels: Vec<SwitchCaseLabel> = raw
        .iter()
        .map(|c| SwitchCaseLabel {
            is_default: c.is_default,
            value: c.value,
        })
        .collect();
    match stmt_rules::match_static_switch_case(&labels, switch_value) {
        SwitchStaticMatch::NoMatchNoDefault => false,
        SwitchStaticMatch::MatchedCase(idx) => {
            if !out_matched_index.is_null() {
                *out_matched_index = idx;
            }
            true
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_ir_switch_capture_range(
    start_index: usize,
    cond_exits: *const bool,
    uncond_exits: *const bool,
    case_count: usize,
    out_end_exclusive: *mut usize,
    out_remove_breaks: *mut bool,
) -> bool {
    if cond_exits.is_null() || uncond_exits.is_null() || start_index > case_count {
        return false;
    }
    let ce = slice::from_raw_parts(cond_exits, case_count);
    let ue = slice::from_raw_parts(uncond_exits, case_count);
    match stmt_rules::compute_switch_capture_range(start_index, ce, ue) {
        Some((end_excl, remove_breaks)) => {
            if !out_end_exclusive.is_null() {
                *out_end_exclusive = end_excl;
            }
            if !out_remove_breaks.is_null() {
                *out_remove_breaks = remove_breaks;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_ir_discard_validate(
    program_kind: i8,
    err_cb: SkiaRsSkSLIRErrorCb,
    err_ctx: *mut c_void,
) -> bool {
    let pk = ProgramKind::from_i8(program_kind).unwrap_or(ProgramKind::Fragment);
    match stmt_rules::validate_discard_statement(pk) {
        Ok(()) => true,
        Err(msg) => {
            emit_err(err_cb, err_ctx, 0, 0, msg);
            false
        }
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_sksl_ir_expr_stmt_make_plan(
    optimize: bool,
    has_side_effects: bool,
    is_assign_var_rw: bool,
) -> i32 {
    stmt_rules::plan_expression_statement_make(optimize, has_side_effects, is_assign_var_rw) as i32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_ir_expr_stmt_description(
    expr_ptr: *const u8,
    expr_len: usize,
) -> SkiaRsSkSLIRString {
    let expr = str_from_raw(expr_ptr, expr_len);
    SkiaRsSkSLIRString::from_string(stmt_rules::format_expression_statement_description(expr))
}
