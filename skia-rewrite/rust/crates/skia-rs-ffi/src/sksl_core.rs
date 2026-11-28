//! C++/Rust FFI exports for Phase 3 Module P3.1 (`skia-rs-sksl-core`).
//!
//! Thin `extern "C"` wrappers delegating all logic to `#![forbid(unsafe_code)]`
//! crate `skia_rs_sksl_core`.

use core::ffi::{c_char, c_void};
use core::slice;

use skia_rs_sksl_core::builtin_types::{
    BuiltinTypeId, BuiltinTypeRecipe, BUILTIN_TYPE_SPECS, PRIVATE_TYPES, PUBLIC_TYPE_ALIASES,
    ROOT_TYPES,
};
use skia_rs_sksl_core::context;
use skia_rs_sksl_core::error_reporter;
use skia_rs_sksl_core::intrinsic_list::{find_intrinsic_kind, ALL_INTRINSICS};
use skia_rs_sksl_core::lexer::Lexer;
use skia_rs_sksl_core::mangler::Mangler;
use skia_rs_sksl_core::module::{
    classify_module_element_for_shrink, get_graphite_module_data, module_program_kind,
    set_graphite_module_data, static_module_data_index, ModuleType,
};
use skia_rs_sksl_core::operator::{
    BinaryTypeChoice, BinaryTypeInputs, CoercionCost, OperandTypeInfo, Operator, OperatorKind,
};
use skia_rs_sksl_core::pool;
use skia_rs_sksl_core::position::position_line;
use skia_rs_sksl_core::sample_usage::{SampleUsage, SampleUsageKind};
use skia_rs_sksl_core::string::{stod, stoi, to_string_f32, to_string_f64};
use skia_rs_sksl_core::type_shared::SkSLType;
use skia_rs_sksl_core::util::{builtin_type_to_sksl_type, ShaderCaps};

// ---------------------------------------------------------------------------
// 1. Lexer
// ---------------------------------------------------------------------------

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_lexer_next(
    text: *const u8,
    len: usize,
    offset: *mut i32,
    out_kind: *mut u8,
    out_offset: *mut i32,
    out_length: *mut i32,
) {
    let bytes = if len == 0 || text.is_null() {
        &[]
    } else {
        slice::from_raw_parts(text, len)
    };
    let cur = (*offset).max(0) as usize;
    let mut lexer = Lexer::with_offset(bytes, cur);
    let tok = lexer.next_token();
    *offset = lexer.offset() as i32;
    *out_kind = tok.kind;
    *out_offset = tok.offset;
    *out_length = tok.length;
}

// ---------------------------------------------------------------------------
// 2. Operator
// ---------------------------------------------------------------------------

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiCoercionCost {
    pub normal_cost: i32,
    pub narrowing_cost: i32,
    pub impossible: bool,
}

impl From<FfiCoercionCost> for CoercionCost {
    fn from(c: FfiCoercionCost) -> Self {
        Self {
            normal_cost: c.normal_cost,
            narrowing_cost: c.narrowing_cost,
            impossible: c.impossible,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiOperandTypeInfo {
    pub columns: i32,
    pub rows: i32,
    pub is_void: bool,
    pub is_opaque: bool,
    pub is_scalar: bool,
    pub is_vector: bool,
    pub is_matrix: bool,
    pub component_is_boolean: bool,
    pub component_is_integer: bool,
}

impl From<FfiOperandTypeInfo> for OperandTypeInfo {
    fn from(info: FfiOperandTypeInfo) -> Self {
        Self {
            is_void: info.is_void,
            is_opaque: info.is_opaque,
            is_scalar: info.is_scalar,
            is_vector: info.is_vector,
            is_matrix: info.is_matrix,
            component_is_boolean: info.component_is_boolean,
            component_is_integer: info.component_is_integer,
            columns: info.columns,
            rows: info.rows,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiBinaryTypeInputs {
    pub left: FfiOperandTypeInfo,
    pub right: FfiOperandTypeInfo,
    pub right_to_left: FfiCoercionCost,
    pub left_to_right: FfiCoercionCost,
    pub left_to_bool: FfiCoercionCost,
    pub right_to_bool: FfiCoercionCost,
    pub right_comp_to_left_comp: FfiCoercionCost,
    pub left_comp_to_right_comp: FfiCoercionCost,
    pub allow_narrowing: bool,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiBinaryTypeChoice {
    pub columns: i32,
    pub rows: i32,
    pub kind: u8,
}

impl From<BinaryTypeChoice> for FfiBinaryTypeChoice {
    fn from(c: BinaryTypeChoice) -> Self {
        Self {
            columns: c.columns,
            rows: c.rows,
            kind: c.kind as u8,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiBinaryTypeResult {
    pub left: FfiBinaryTypeChoice,
    pub right: FfiBinaryTypeChoice,
    pub result: FfiBinaryTypeChoice,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_operator_binary_precedence(kind: u8) -> u8 {
    match OperatorKind::from_u8(kind).and_then(|k| Operator(k).get_binary_precedence()) {
        Some(p) => p as u8,
        None => 0,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_operator_name(kind: u8) -> *const c_char {
    match OperatorKind::from_u8(kind) {
        Some(k) => Operator(k).operator_name_cstr().as_ptr() as *const c_char,
        None => core::ptr::null(),
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_operator_tight_name(
    kind: u8,
    out_len: *mut usize,
) -> *const u8 {
    match OperatorKind::from_u8(kind) {
        Some(k) => {
            let s = Operator(k).tight_operator_name();
            if !out_len.is_null() {
                *out_len = s.len();
            }
            s.as_ptr()
        }
        None => {
            if !out_len.is_null() {
                *out_len = 0;
            }
            core::ptr::null()
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_operator_is_assignment(kind: u8) -> bool {
    OperatorKind::from_u8(kind).is_some_and(|k| Operator(k).is_assignment())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_operator_is_compound_assignment(kind: u8) -> bool {
    OperatorKind::from_u8(kind).is_some_and(|k| Operator(k).is_compound_assignment())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_operator_remove_assignment(kind: u8) -> u8 {
    OperatorKind::from_u8(kind)
        .map(|k| Operator(k).remove_assignment().kind() as u8)
        .unwrap_or(kind)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_operator_is_relational(kind: u8) -> bool {
    OperatorKind::from_u8(kind).is_some_and(|k| Operator(k).is_relational())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_operator_is_only_valid_for_integral_types(kind: u8) -> bool {
    OperatorKind::from_u8(kind).is_some_and(|k| Operator(k).is_only_valid_for_integral_types())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_operator_is_valid_for_matrix_or_vector(kind: u8) -> bool {
    OperatorKind::from_u8(kind).is_some_and(|k| Operator(k).is_valid_for_matrix_or_vector())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_operator_is_matrix_multiply(
    kind: u8,
    left_is_matrix: bool,
    left_is_vector: bool,
    right_is_matrix: bool,
    right_is_vector: bool,
) -> bool {
    OperatorKind::from_u8(kind).is_some_and(|k| {
        Operator(k).is_matrix_multiply(
            left_is_matrix,
            left_is_vector,
            right_is_matrix,
            right_is_vector,
        )
    })
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_operator_determine_binary_type(
    kind: u8,
    inputs: *const FfiBinaryTypeInputs,
    out: *mut FfiBinaryTypeResult,
) -> bool {
    let Some(op_kind) = OperatorKind::from_u8(kind) else {
        return false;
    };
    if inputs.is_null() || out.is_null() {
        return false;
    }
    let inp = &*inputs;
    let rust_inputs = BinaryTypeInputs {
        allow_narrowing: inp.allow_narrowing,
        left: inp.left.into(),
        right: inp.right.into(),
        right_to_left: inp.right_to_left.into(),
        left_to_right: inp.left_to_right.into(),
        left_to_bool: inp.left_to_bool.into(),
        right_to_bool: inp.right_to_bool.into(),
        right_comp_to_left_comp: inp.right_comp_to_left_comp.into(),
        left_comp_to_right_comp: inp.left_comp_to_right_comp.into(),
    };
    match Operator(op_kind).determine_binary_type(&rust_inputs) {
        Some(res) => {
            *out = FfiBinaryTypeResult {
                left: res.left.into(),
                right: res.right.into(),
                result: res.result.into(),
            };
            true
        }
        None => false,
    }
}

// ---------------------------------------------------------------------------
// 3. Position
// ---------------------------------------------------------------------------

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_position_line(
    start_offset: i32,
    source: *const u8,
    source_len: usize,
) -> i32 {
    if source.is_null() {
        return position_line(start_offset, None);
    }
    let bytes = slice::from_raw_parts(source, source_len);
    position_line(start_offset, Some(bytes))
}

// ---------------------------------------------------------------------------
// 4. String formatting & parsing
// ---------------------------------------------------------------------------

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_f32_to_string(
    value: f32,
    buf: *mut u8,
    cap: usize,
) -> usize {
    let s = to_string_f32(value);
    let bytes = s.as_bytes();
    let n = bytes.len().min(cap);
    if !buf.is_null() && n > 0 {
        core::ptr::copy_nonoverlapping(bytes.as_ptr(), buf, n);
    }
    bytes.len()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_f64_to_string(
    value: f64,
    buf: *mut u8,
    cap: usize,
) -> usize {
    let s = to_string_f64(value);
    let bytes = s.as_bytes();
    let n = bytes.len().min(cap);
    if !buf.is_null() && n > 0 {
        core::ptr::copy_nonoverlapping(bytes.as_ptr(), buf, n);
    }
    bytes.len()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_stod(
    data: *const u8,
    len: usize,
    out_value: *mut f32,
) -> bool {
    let bytes = if len == 0 || data.is_null() {
        &[]
    } else {
        slice::from_raw_parts(data, len)
    };
    let Ok(s) = core::str::from_utf8(bytes) else {
        return false;
    };
    match stod(s) {
        Some(v) => {
            if !out_value.is_null() {
                *out_value = v;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_stoi(
    data: *const u8,
    len: usize,
    out_value: *mut i64,
) -> bool {
    let bytes = if len == 0 || data.is_null() {
        &[]
    } else {
        slice::from_raw_parts(data, len)
    };
    let Ok(s) = core::str::from_utf8(bytes) else {
        return false;
    };
    match stoi(s) {
        Some(v) => {
            if !out_value.is_null() {
                *out_value = v;
            }
            true
        }
        None => false,
    }
}

// ---------------------------------------------------------------------------
// 5. Mangler
// ---------------------------------------------------------------------------

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_mangler_unique_name(
    counter: *mut i32,
    base_name: *const u8,
    base_len: usize,
    exists_cb: extern "C" fn(*mut c_void, *const u8, usize) -> bool,
    cb_ctx: *mut c_void,
    out_buf: *mut u8,
    out_cap: usize,
) -> usize {
    let base_bytes = if base_len == 0 || base_name.is_null() {
        &[]
    } else {
        slice::from_raw_parts(base_name, base_len)
    };
    let base_str = core::str::from_utf8(base_bytes).unwrap_or("");
    let mut mangler = Mangler::with_counter(*counter);
    let result = mangler.unique_name(base_str, |candidate| {
        exists_cb(cb_ctx, candidate.as_ptr(), candidate.len())
    });
    *counter = mangler.counter();
    let res_bytes = result.as_bytes();
    let n = res_bytes.len().min(out_cap);
    if !out_buf.is_null() && n > 0 {
        core::ptr::copy_nonoverlapping(res_bytes.as_ptr(), out_buf, n);
    }
    res_bytes.len()
}

// ---------------------------------------------------------------------------
// 6. SampleUsage
// ---------------------------------------------------------------------------

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_sample_usage_merge(
    a_kind: i32,
    a_has_perspective: bool,
    b_kind: i32,
    b_has_perspective: bool,
    out_kind: *mut i32,
    out_has_perspective: *mut bool,
) {
    let ak = SampleUsageKind::from_i32(a_kind).unwrap_or(SampleUsageKind::None);
    let bk = SampleUsageKind::from_i32(b_kind).unwrap_or(SampleUsageKind::None);
    let mut a = SampleUsage {
        kind: ak,
        has_perspective: a_has_perspective,
    };
    let b = SampleUsage {
        kind: bk,
        has_perspective: b_has_perspective,
    };
    let merged = a.merge(b);
    *out_kind = merged.kind as i32;
    *out_has_perspective = merged.has_perspective;
}

// ---------------------------------------------------------------------------
// 7. IntrinsicList
// ---------------------------------------------------------------------------

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_find_intrinsic_kind(name: *const u8, len: usize) -> i8 {
    let bytes = if len == 0 || name.is_null() {
        &[]
    } else {
        slice::from_raw_parts(name, len)
    };
    match core::str::from_utf8(bytes) {
        Ok(s) => find_intrinsic_kind(s) as i8,
        Err(_) => -1,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_intrinsic_count() -> usize {
    ALL_INTRINSICS.len()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_intrinsic_entry(
    index: usize,
    out_name: *mut *const u8,
    out_len: *mut usize,
    out_kind: *mut i8,
) -> bool {
    let Some(&(name, kind)) = ALL_INTRINSICS.get(index) else {
        return false;
    };
    *out_name = name.as_ptr();
    *out_len = name.len();
    *out_kind = kind as i8;
    true
}

// ---------------------------------------------------------------------------
// 8. SkSLTypeShared
// ---------------------------------------------------------------------------

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_type_string(t: i8) -> *const c_char {
    match SkSLType::from_i8(t) {
        Some(ty) => ty.type_string_cstr().as_ptr() as *const c_char,
        None => core::ptr::null(),
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_type_is_full_precision_numeric(t: i8) -> bool {
    SkSLType::from_i8(t).is_some_and(SkSLType::is_full_precision_numeric_type)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_type_matrix_size(t: i8) -> i32 {
    SkSLType::from_i8(t)
        .map(SkSLType::matrix_size)
        .unwrap_or(-1)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_type_is_combined_sampler(t: i8) -> bool {
    SkSLType::from_i8(t).is_some_and(SkSLType::is_combined_sampler_type)
}

// ---------------------------------------------------------------------------
// 9. Util / ShaderCaps
// ---------------------------------------------------------------------------

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiShaderCapsInit {
    pub shader_derivative_support: bool,
    pub explicit_texture_lod_support: bool,
    pub flat_interpolation_support: bool,
    pub no_perspective_interpolation_support: bool,
    pub sample_mask_support: bool,
    pub external_texture_support: bool,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_make_shader_caps(
    standalone_or_no_ganesh: bool,
    out: *mut FfiShaderCapsInit,
) {
    let caps = ShaderCaps::make_shader_caps(standalone_or_no_ganesh);
    if !out.is_null() {
        *out = FfiShaderCapsInit {
            shader_derivative_support: caps.shader_derivative_support,
            explicit_texture_lod_support: caps.explicit_texture_lod_support,
            flat_interpolation_support: caps.flat_interpolation_support,
            no_perspective_interpolation_support: caps.no_perspective_interpolation_support,
            sample_mask_support: caps.sample_mask_support,
            external_texture_support: caps.external_texture_support,
        };
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_builtin_type_to_sksl_type(
    builtin_id: u8,
    out_type: *mut i8,
) -> bool {
    let Some(&(id, _)) = BUILTIN_TYPE_SPECS.get(builtin_id as usize) else {
        return false;
    };
    match builtin_type_to_sksl_type(id) {
        Some(ty) => {
            if !out_type.is_null() {
                *out_type = ty as i8;
            }
            true
        }
        None => false,
    }
}

// ---------------------------------------------------------------------------
// 10. ErrorReporter
// ---------------------------------------------------------------------------

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_should_report_error(msg: *const u8, len: usize) -> bool {
    let bytes = if len == 0 || msg.is_null() {
        &[]
    } else {
        slice::from_raw_parts(msg, len)
    };
    match core::str::from_utf8(bytes) {
        Ok(s) => error_reporter::should_report_error(s),
        Err(_) => !bytes
            .windows(error_reporter::POISON_TAG.len())
            .any(|w| w == error_reporter::POISON_TAG.as_bytes()),
    }
}

// ---------------------------------------------------------------------------
// 11. Pool & Context
// ---------------------------------------------------------------------------

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_pool_get_tls() -> usize {
    pool::get_thread_local_pool()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_pool_is_attached() -> bool {
    pool::is_attached()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_pool_attach(handle: usize) -> bool {
    pool::attach_to_thread(handle)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_pool_detach(handle: usize) -> bool {
    pool::detach_from_thread(handle)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_pool_on_destroy(handle: usize) -> bool {
    pool::on_pool_destroy(handle)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_context_validate_lifecycle() -> bool {
    context::validate_context_lifecycle()
}

// ---------------------------------------------------------------------------
// 12. BuiltinTypes & Modules
// ---------------------------------------------------------------------------

#[repr(u8)]
#[derive(Copy, Clone)]
pub enum FfiBuiltinRecipeTag {
    Scalar = 0,
    Vector = 1,
    Matrix = 2,
    Special = 3,
    Literal = 4,
    Alias = 5,
    Texture = 6,
    Sampler = 7,
    Generic = 8,
    Atomic = 9,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiBuiltinTypeSpec {
    pub name: *const c_char,
    pub abbrev: *const c_char,
    pub generic_types: *const u8,
    pub generic_count: usize,
    pub spv_dim: i32,
    pub id: u8,
    pub recipe_tag: u8,
    pub number_kind: i8,
    pub priority: i8,
    pub bit_width: i8,
    pub columns: i8,
    pub rows: i8,
    pub type_kind: i8,
    pub texture_access: i8,
    pub ref_type_id: u8,
    pub is_depth: bool,
    pub is_arrayed: bool,
    pub is_multisampled: bool,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_builtin_type_count() -> usize {
    BUILTIN_TYPE_SPECS.len()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_builtin_type_spec(
    index: usize,
    out: *mut FfiBuiltinTypeSpec,
) -> bool {
    let Some(&(id, recipe)) = BUILTIN_TYPE_SPECS.get(index) else {
        return false;
    };
    if out.is_null() {
        return false;
    }
    let mut spec = FfiBuiltinTypeSpec {
        name: core::ptr::null(),
        abbrev: core::ptr::null(),
        generic_types: core::ptr::null(),
        generic_count: 0,
        spv_dim: 0,
        id: id as u8,
        recipe_tag: 0,
        number_kind: 0,
        priority: 0,
        bit_width: 0,
        columns: 0,
        rows: 0,
        type_kind: 0,
        texture_access: 0,
        ref_type_id: 0,
        is_depth: false,
        is_arrayed: false,
        is_multisampled: false,
    };

    match recipe {
        BuiltinTypeRecipe::Scalar {
            name,
            abbrev,
            number_kind,
            priority,
            bit_width,
        } => {
            spec.recipe_tag = FfiBuiltinRecipeTag::Scalar as u8;
            spec.name = name.as_ptr() as *const c_char;
            spec.abbrev = abbrev.as_ptr() as *const c_char;
            spec.number_kind = number_kind as i8;
            spec.priority = priority;
            spec.bit_width = bit_width;
        }
        BuiltinTypeRecipe::Vector {
            name,
            abbrev,
            component,
            columns,
        } => {
            spec.recipe_tag = FfiBuiltinRecipeTag::Vector as u8;
            spec.name = name.as_ptr() as *const c_char;
            spec.abbrev = abbrev.as_ptr() as *const c_char;
            spec.ref_type_id = component as u8;
            spec.columns = columns;
        }
        BuiltinTypeRecipe::Matrix {
            name,
            abbrev,
            component,
            columns,
            rows,
        } => {
            spec.recipe_tag = FfiBuiltinRecipeTag::Matrix as u8;
            spec.name = name.as_ptr() as *const c_char;
            spec.abbrev = abbrev.as_ptr() as *const c_char;
            spec.ref_type_id = component as u8;
            spec.columns = columns;
            spec.rows = rows;
        }
        BuiltinTypeRecipe::Special {
            name,
            abbrev,
            type_kind,
        } => {
            spec.recipe_tag = FfiBuiltinRecipeTag::Special as u8;
            spec.name = name.as_ptr() as *const c_char;
            spec.abbrev = abbrev.as_ptr() as *const c_char;
            spec.type_kind = type_kind as i8;
        }
        BuiltinTypeRecipe::Literal {
            name,
            scalar,
            priority,
        } => {
            spec.recipe_tag = FfiBuiltinRecipeTag::Literal as u8;
            spec.name = name.as_ptr() as *const c_char;
            spec.ref_type_id = scalar as u8;
            spec.priority = priority;
        }
        BuiltinTypeRecipe::Alias { name, target } => {
            spec.recipe_tag = FfiBuiltinRecipeTag::Alias as u8;
            spec.name = name.as_ptr() as *const c_char;
            spec.ref_type_id = target as u8;
        }
        BuiltinTypeRecipe::Texture {
            name,
            spv_dim,
            is_depth,
            is_arrayed,
            is_multisampled,
            access,
        } => {
            spec.recipe_tag = FfiBuiltinRecipeTag::Texture as u8;
            spec.name = name.as_ptr() as *const c_char;
            spec.spv_dim = spv_dim;
            spec.is_depth = is_depth;
            spec.is_arrayed = is_arrayed;
            spec.is_multisampled = is_multisampled;
            spec.texture_access = access as i8;
        }
        BuiltinTypeRecipe::Sampler { name, texture } => {
            spec.recipe_tag = FfiBuiltinRecipeTag::Sampler as u8;
            spec.name = name.as_ptr() as *const c_char;
            spec.ref_type_id = texture as u8;
        }
        BuiltinTypeRecipe::Generic {
            name,
            types,
            slot_type,
        } => {
            spec.recipe_tag = FfiBuiltinRecipeTag::Generic as u8;
            spec.name = name.as_ptr() as *const c_char;
            spec.generic_types = types.as_ptr() as *const u8;
            spec.generic_count = types.len();
            spec.ref_type_id = slot_type as u8;
        }
        BuiltinTypeRecipe::Atomic { name, abbrev } => {
            spec.recipe_tag = FfiBuiltinRecipeTag::Atomic as u8;
            spec.name = name.as_ptr() as *const c_char;
            spec.abbrev = abbrev.as_ptr() as *const c_char;
        }
    }

    *out = spec;
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_root_types(out_len: *mut usize) -> *const u8 {
    if !out_len.is_null() {
        *out_len = ROOT_TYPES.len();
    }
    ROOT_TYPES.as_ptr() as *const u8
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_private_types(out_len: *mut usize) -> *const u8 {
    if !out_len.is_null() {
        *out_len = PRIVATE_TYPES.len();
    }
    PRIVATE_TYPES.as_ptr() as *const u8
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_public_type_aliases(out_len: *mut usize) -> *const u8 {
    if !out_len.is_null() {
        *out_len = PUBLIC_TYPE_ALIASES.len();
    }
    PUBLIC_TYPE_ALIASES.as_ptr() as *const u8
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_module_type_to_string(module_type: i8) -> *const c_char {
    let mt = ModuleType::from_i8(module_type).unwrap_or(ModuleType::Unknown);
    mt.to_cstr().as_ptr() as *const c_char
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_module_filename(module_type: i8) -> *const c_char {
    let mt = ModuleType::from_i8(module_type).unwrap_or(ModuleType::Unknown);
    mt.filename_cstr().as_ptr() as *const c_char
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_module_program_kind(module_type: i8) -> i8 {
    ModuleType::from_i8(module_type)
        .and_then(module_program_kind)
        .map(|k| k as i8)
        .unwrap_or(-1)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_module_classify_element(element_kind: i32) -> u8 {
    classify_module_element_for_shrink(element_kind) as u8
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_module_static_index(module_type: i8) -> i32 {
    let Some(mt) = ModuleType::from_i8(module_type) else {
        return -2;
    };
    if let Some(idx) = static_module_data_index(mt) {
        idx as i32
    } else if matches!(
        mt,
        ModuleType::SkslGraphiteFrag | ModuleType::SkslGraphiteVert
    ) {
        -1
    } else {
        -2
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_set_graphite_module_data(
    frag: *const u8,
    frag_len: usize,
    vert: *const u8,
    vert_len: usize,
) -> i32 {
    let frag_bytes = if frag_len == 0 || frag.is_null() {
        &[]
    } else {
        slice::from_raw_parts(frag, frag_len)
    };
    let vert_bytes = if vert_len == 0 || vert.is_null() {
        &[]
    } else {
        slice::from_raw_parts(vert, vert_len)
    };
    let frag_str = core::str::from_utf8(frag_bytes).unwrap_or("");
    let vert_str = core::str::from_utf8(vert_bytes).unwrap_or("");
    match set_graphite_module_data(frag_str, vert_str) {
        Ok(()) => 0,
        Err("We should only initialize this once") => 1,
        Err(_) => 2,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_get_graphite_module_data(
    module_type: i8,
    cb: extern "C" fn(*mut c_void, *const u8, usize),
    ctx: *mut c_void,
) -> bool {
    let Some(mt) = ModuleType::from_i8(module_type) else {
        return false;
    };
    let Some(data) = get_graphite_module_data(mt) else {
        return false;
    };
    cb(ctx, data.as_ptr(), data.len());
    true
}

// Compile-time sanity check that `BuiltinTypeId` is a 1-byte `#[repr(u8)]` enum for FFI slices.
const _: () = assert!(core::mem::size_of::<BuiltinTypeId>() == 1);
