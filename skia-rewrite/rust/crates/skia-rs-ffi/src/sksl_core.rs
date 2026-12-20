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
    #[cfg(target_arch = "x86_64")]
    let tok = if std::is_x86_feature_detected!("avx2") {
        lexer.next_token_avx2()
    } else {
        lexer.next_token()
    };
    #[cfg(not(target_arch = "x86_64"))]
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

// ---------------------------------------------------------------------------
// 13. Unified GPU Codegen IR (shared by GLSL, PipelineStage, Metal, SPIR-V, WGSL)
// ---------------------------------------------------------------------------

pub(crate) const CG_INVALID_ID: u32 = u32::MAX;

#[inline]
pub(crate) unsafe fn cg_slice<'a, T>(ptr: *const T, len: usize) -> &'a [T] {
    if ptr.is_null() || len == 0 {
        &[]
    } else {
        slice::from_raw_parts(ptr, len)
    }
}

#[inline]
pub(crate) unsafe fn cg_str<'a>(ptr: *const u8, len: usize) -> &'a str {
    if ptr.is_null() || len == 0 {
        ""
    } else {
        std::str::from_utf8_unchecked(slice::from_raw_parts(ptr, len))
    }
}

#[inline]
#[cfg_attr(not(feature = "sksl_codegen"), allow(dead_code))]
pub(crate) unsafe fn cg_opt_string(ptr: *const u8, len: usize) -> Option<String> {
    if ptr.is_null() {
        None
    } else if len == 0 {
        Some(String::new())
    } else {
        Some(std::str::from_utf8_unchecked(slice::from_raw_parts(ptr, len)).to_owned())
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct CgPosition {
    pub start_offset: i32,
    pub end_offset: i32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct CgLayout {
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

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct CgFieldDesc {
    pub name_ptr: *const u8,
    pub name_len: usize,
    pub pos: CgPosition,
    pub layout: CgLayout,
    pub modifier_flags: i32,
    pub type_id: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct CgTypeDesc {
    pub name_ptr: *const u8,
    pub name_len: usize,
    pub display_name_ptr: *const u8,
    pub display_name_len: usize,
    pub abbreviated_name_ptr: *const u8,
    pub abbreviated_name_len: usize,
    pub slot_count: usize,
    pub pos: CgPosition,
    pub resolved_type: u32,
    pub resolved_scalar_type: u32,
    pub component_type: u32,
    pub texture_type: u32,
    pub column_type: u32,
    pub columns: i32,
    pub rows: i32,
    pub bit_width: i32,
    pub dimensions: i32,
    pub type_kind: i8,
    pub number_kind: i8,
    pub texture_access: i8,
    pub builtin_tag: u8,
    pub is_effect_child: bool,
    pub is_opaque: bool,
    pub high_precision: bool,
    pub is_interface_block: bool,
    pub is_depth: bool,
    pub is_arrayed_texture: bool,
    pub is_multisampled: bool,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct CgVarDesc {
    pub name_ptr: *const u8,
    pub name_len: usize,
    pub mangled_name_ptr: *const u8,
    pub mangled_name_len: usize,
    pub pos: CgPosition,
    pub var_decl_pos: CgPosition,
    pub layout: CgLayout,
    pub type_id: u32,
    pub interface_block_type: u32,
    pub modifier_flags: i32,
    pub write_count: i32,
    pub storage: i8,
    pub is_builtin: bool,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct CgFuncDeclDesc {
    pub name_ptr: *const u8,
    pub name_len: usize,
    pub mangled_name_ptr: *const u8,
    pub mangled_name_len: usize,
    pub description_ptr: *const u8,
    pub description_len: usize,
    pub pos: CgPosition,
    pub return_type: u32,
    pub modifier_flags: i32,
    pub main_coords_param: u32,
    pub main_input_color_param: u32,
    pub main_dest_color_param: u32,
    pub module_type: i8,
    pub intrinsic_kind: i8,
    pub is_main: bool,
    pub has_definition: bool,
}

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CgExprKind {
    Binary = 0,
    ChildCall = 1,
    ConstructorArray = 2,
    ConstructorStruct = 3,
    ConstructorArrayCast = 4,
    ConstructorCompound = 5,
    ConstructorDiagonalMatrix = 6,
    ConstructorSplat = 7,
    ConstructorMatrixResize = 8,
    ConstructorScalarCast = 9,
    ConstructorCompoundCast = 10,
    Empty = 11,
    FieldAccess = 12,
    FunctionCall = 13,
    Index = 14,
    LiteralBool = 15,
    LiteralInt = 16,
    LiteralFloat = 17,
    Postfix = 18,
    Prefix = 19,
    Setting = 20,
    Swizzle = 21,
    Ternary = 22,
    VariableReference = 23,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct CgExprDesc {
    pub text_ptr: *const u8,
    pub text_len: usize,
    pub double_val: f64,
    pub int_val: i64,
    pub float_val: f32,
    pub expr_type: u32,
    pub aux_type_or_func: u32,
    pub a: u32,
    pub b: u32,
    pub c: u32,
    pub pos: CgPosition,
    pub kind: u8,
    pub op: u8,
    pub owner_kind: i8,
    pub ref_kind: i8,
    pub flag: bool,
    pub is_compile_time_constant: bool,
    pub has_constant_value: bool,
    pub has_const_int: bool,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct CgSwitchCaseDesc {
    pub value: i64,
    pub stmt: u32,
    pub is_default: bool,
}

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CgStmtKind {
    Block = 0,
    Break = 1,
    Continue = 2,
    Discard = 3,
    Do = 4,
    Expression = 5,
    For = 6,
    If = 7,
    Nop = 8,
    Return = 9,
    Switch = 10,
    VarDeclaration = 11,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct CgStmtDesc {
    pub opaque_decl_ptr: usize,
    pub pos: CgPosition,
    pub a: u32,
    pub b: u32,
    pub c: u32,
    pub d: u32,
    pub array_size: i32,
    pub unroll_count: i32,
    pub kind: u8,
    pub is_empty: bool,
    pub flag: bool,
    pub has_unroll_info: bool,
}

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CgElementKind {
    Extension = 0,
    Function = 1,
    FunctionPrototype = 2,
    GlobalVar = 3,
    InterfaceBlock = 4,
    Modifiers = 5,
    StructDefinition = 6,
    Other = 7,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct CgElementDesc {
    pub name_ptr: *const u8,
    pub name_len: usize,
    pub instance_ptr: *const u8,
    pub instance_len: usize,
    pub pos: CgPosition,
    pub layout: CgLayout,
    pub a: u32,
    pub b: u32,
    pub modifier_flags: i32,
    pub array_size: i32,
    pub kind: u8,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct CgSpecMappingDesc {
    pub desc_ptr: *const u8,
    pub desc_len: usize,
    pub param_var: u32,
    pub target_var: u32,
    pub expr_id: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct CgBuiltinIds {
    pub void_ty: u32,
    pub bool_ty: u32,
    pub bool2_ty: u32,
    pub bool3_ty: u32,
    pub bool4_ty: u32,
    pub int_ty: u32,
    pub int2_ty: u32,
    pub int3_ty: u32,
    pub int4_ty: u32,
    pub short_ty: u32,
    pub short2_ty: u32,
    pub short3_ty: u32,
    pub short4_ty: u32,
    pub uint_ty: u32,
    pub uint2_ty: u32,
    pub uint3_ty: u32,
    pub uint4_ty: u32,
    pub ushort_ty: u32,
    pub ushort2_ty: u32,
    pub ushort3_ty: u32,
    pub ushort4_ty: u32,
    pub float_ty: u32,
    pub float2_ty: u32,
    pub float3_ty: u32,
    pub float4_ty: u32,
    pub half_ty: u32,
    pub half2_ty: u32,
    pub half3_ty: u32,
    pub half4_ty: u32,
    pub sampler_ty: u32,
    pub atomic_uint_ty: u32,
    pub frag_color_var: u32,
    pub frag_coord_var: u32,
    pub clockwise_var: u32,
    pub secondary_frag_color_var: u32,
    pub clockwise_decl: u32,
}

#[cfg_attr(not(feature = "sksl_codegen"), allow(dead_code))]
pub(crate) struct CodegenField {
    pub name: String,
    pub pos: CgPosition,
    pub layout: CgLayout,
    pub modifier_flags: i32,
    pub type_id: u32,
}

#[cfg_attr(not(feature = "sksl_codegen"), allow(dead_code))]
pub(crate) struct CodegenType {
    pub name: String,
    pub display_name: String,
    pub abbreviated_name: String,
    pub slot_count: usize,
    pub pos: CgPosition,
    pub resolved_type: u32,
    pub resolved_scalar_type: u32,
    pub component_type: u32,
    pub texture_type: u32,
    pub column_type: u32,
    pub columns: i32,
    pub rows: i32,
    pub bit_width: i32,
    pub dimensions: i32,
    pub type_kind: i8,
    pub number_kind: i8,
    pub texture_access: i8,
    pub builtin_tag: u8,
    pub is_effect_child: bool,
    pub is_opaque: bool,
    pub high_precision: bool,
    pub is_interface_block: bool,
    pub is_depth: bool,
    pub is_arrayed_texture: bool,
    pub is_multisampled: bool,
    pub fields: Vec<CodegenField>,
}

#[cfg_attr(not(feature = "sksl_codegen"), allow(dead_code))]
pub(crate) struct CodegenVar {
    pub name: String,
    pub mangled_name: String,
    pub pos: CgPosition,
    pub var_decl_pos: CgPosition,
    pub layout: CgLayout,
    pub type_id: u32,
    pub interface_block_type: u32,
    pub modifier_flags: i32,
    pub write_count: i32,
    pub storage: i8,
    pub is_builtin: bool,
    pub initial_value: Option<u32>,
}

#[cfg_attr(not(feature = "sksl_codegen"), allow(dead_code))]
pub(crate) struct CodegenFuncDecl {
    pub name: String,
    pub mangled_name: String,
    pub description: String,
    pub pos: CgPosition,
    pub return_type: u32,
    pub params: Vec<u32>,
    pub modifier_flags: i32,
    pub main_coords_param: u32,
    pub main_input_color_param: u32,
    pub main_dest_color_param: u32,
    pub module_type: i8,
    pub intrinsic_kind: i8,
    pub is_main: bool,
    pub has_definition: bool,
}

#[cfg_attr(not(feature = "sksl_codegen"), allow(dead_code))]
pub(crate) struct CodegenExpr {
    pub text: String,
    pub double_val: f64,
    pub int_val: i64,
    pub float_val: f32,
    pub expr_type: u32,
    pub aux_type_or_func: u32,
    pub a: u32,
    pub b: u32,
    pub c: u32,
    pub pos: CgPosition,
    pub kind: u8,
    pub op: u8,
    pub owner_kind: i8,
    pub ref_kind: i8,
    pub flag: bool,
    pub is_compile_time_constant: bool,
    pub has_constant_value: bool,
    pub has_const_int: bool,
    pub children: Vec<u32>,
    pub swizzle: Vec<i8>,
}

#[cfg_attr(not(feature = "sksl_codegen"), allow(dead_code))]
pub(crate) struct CodegenStmt {
    pub opaque_decl_ptr: usize,
    pub pos: CgPosition,
    pub a: u32,
    pub b: u32,
    pub c: u32,
    pub d: u32,
    pub array_size: i32,
    pub unroll_count: i32,
    pub kind: u8,
    pub is_empty: bool,
    pub flag: bool,
    pub has_unroll_info: bool,
    pub children: Vec<u32>,
    pub cases: Vec<CgSwitchCaseDesc>,
}

#[cfg_attr(not(feature = "sksl_codegen"), allow(dead_code))]
pub(crate) struct CodegenElement {
    pub name: String,
    pub instance_name: String,
    pub pos: CgPosition,
    pub layout: CgLayout,
    pub a: u32,
    pub b: u32,
    pub modifier_flags: i32,
    pub array_size: i32,
    pub kind: u8,
    pub is_shared: bool,
}

#[cfg_attr(not(feature = "sksl_codegen"), allow(dead_code))]
pub(crate) struct CodegenSpecMapping {
    pub param_var: u32,
    pub target_var: u32,
    pub expr_id: u32,
    pub desc: String,
}

#[derive(Default)]
pub(crate) struct CodegenProgram {
    pub types: Vec<CodegenType>,
    pub vars: Vec<CodegenVar>,
    pub funcs: Vec<CodegenFuncDecl>,
    pub exprs: Vec<CodegenExpr>,
    pub stmts: Vec<CodegenStmt>,
    pub elements: Vec<CodegenElement>,
    pub usage_var_names: Vec<String>,
    pub spec_funcs: Vec<(u32, Vec<Vec<CodegenSpecMapping>>)>,
    pub spec_calls: Vec<(u32, i32, i32)>,
    pub builtins: CgBuiltinIds,
}

thread_local! {
    static TLS_CODEGEN_PROGRAM: std::cell::RefCell<Option<Box<CodegenProgram>>> =
        const { std::cell::RefCell::new(None) };
}

impl CodegenProgram {
    fn reset_for_reuse(&mut self) {
        self.types.clear();
        self.vars.clear();
        self.funcs.clear();
        self.exprs.clear();
        self.stmts.clear();
        self.elements.clear();
        self.usage_var_names.clear();
        self.spec_funcs.clear();
        self.spec_calls.clear();
        self.builtins = CgBuiltinIds::default();
        self.builtins.frag_color_var = CG_INVALID_ID;
        self.builtins.frag_coord_var = CG_INVALID_ID;
        self.builtins.clockwise_var = CG_INVALID_ID;
        self.builtins.secondary_frag_color_var = CG_INVALID_ID;
        self.builtins.clockwise_decl = CG_INVALID_ID;
    }

    fn within_pool_cap(&self) -> bool {
        self.exprs.capacity() <= 4096
            && self.stmts.capacity() <= 2048
            && self.types.capacity() <= 512
            && self.vars.capacity() <= 1024
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_sksl_cg_program_new() -> *mut c_void {
    let mut p = TLS_CODEGEN_PROGRAM
        .try_with(|cell| {
            cell.try_borrow_mut()
                .ok()
                .and_then(|mut slot| slot.take())
        })
        .ok()
        .flatten()
        .unwrap_or_else(|| Box::new(CodegenProgram::default()));
    p.reset_for_reuse();
    Box::into_raw(p) as *mut c_void
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_cg_program_free(prog: *mut c_void) {
    if !prog.is_null() {
        let mut p = Box::from_raw(prog as *mut CodegenProgram);
        p.reset_for_reuse();
        if p.within_pool_cap() {
            let _ = TLS_CODEGEN_PROGRAM.try_with(|cell| {
                if let Ok(mut slot) = cell.try_borrow_mut() {
                    if slot.is_none() {
                        *slot = Some(p);
                    }
                }
            });
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_cg_add_type(
    prog: *mut c_void,
    desc: *const CgTypeDesc,
    fields: *const CgFieldDesc,
    field_count: usize,
) -> u32 {
    if prog.is_null() || desc.is_null() {
        return CG_INVALID_ID;
    }
    let p = &mut *(prog as *mut CodegenProgram);
    let d = &*desc;
    let field_vec = cg_slice(fields, field_count)
        .iter()
        .map(|f| CodegenField {
            name: cg_str(f.name_ptr, f.name_len).to_owned(),
            pos: f.pos,
            layout: f.layout,
            modifier_flags: f.modifier_flags,
            type_id: f.type_id,
        })
        .collect();
    let id = p.types.len() as u32;
    p.types.push(CodegenType {
        name: cg_str(d.name_ptr, d.name_len).to_owned(),
        display_name: cg_str(d.display_name_ptr, d.display_name_len).to_owned(),
        abbreviated_name: cg_str(d.abbreviated_name_ptr, d.abbreviated_name_len).to_owned(),
        slot_count: d.slot_count,
        pos: d.pos,
        resolved_type: if d.resolved_type == CG_INVALID_ID {
            id
        } else {
            d.resolved_type
        },
        resolved_scalar_type: if d.resolved_scalar_type == CG_INVALID_ID {
            id
        } else {
            d.resolved_scalar_type
        },
        component_type: if d.component_type == CG_INVALID_ID {
            id
        } else {
            d.component_type
        },
        texture_type: d.texture_type,
        column_type: d.column_type,
        columns: d.columns,
        rows: d.rows,
        bit_width: d.bit_width,
        dimensions: d.dimensions,
        type_kind: d.type_kind,
        number_kind: d.number_kind,
        texture_access: d.texture_access,
        builtin_tag: d.builtin_tag,
        is_effect_child: d.is_effect_child,
        is_opaque: d.is_opaque,
        high_precision: d.high_precision,
        is_interface_block: d.is_interface_block,
        is_depth: d.is_depth,
        is_arrayed_texture: d.is_arrayed_texture,
        is_multisampled: d.is_multisampled,
        fields: field_vec,
    });
    id
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_cg_add_var(
    prog: *mut c_void,
    desc: *const CgVarDesc,
) -> u32 {
    if prog.is_null() || desc.is_null() {
        return CG_INVALID_ID;
    }
    let p = &mut *(prog as *mut CodegenProgram);
    let d = &*desc;
    let id = p.vars.len() as u32;
    p.vars.push(CodegenVar {
        name: cg_str(d.name_ptr, d.name_len).to_owned(),
        mangled_name: cg_str(d.mangled_name_ptr, d.mangled_name_len).to_owned(),
        pos: d.pos,
        var_decl_pos: d.var_decl_pos,
        layout: d.layout,
        type_id: d.type_id,
        interface_block_type: d.interface_block_type,
        modifier_flags: d.modifier_flags,
        write_count: d.write_count,
        storage: d.storage,
        is_builtin: d.is_builtin,
        initial_value: None,
    });
    id
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_cg_set_var_init(
    prog: *mut c_void,
    var_id: u32,
    init_expr: u32,
) {
    if prog.is_null() {
        return;
    }
    let p = &mut *(prog as *mut CodegenProgram);
    if let Some(v) = p.vars.get_mut(var_id as usize) {
        v.initial_value = if init_expr == CG_INVALID_ID {
            None
        } else {
            Some(init_expr)
        };
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_cg_add_func(
    prog: *mut c_void,
    desc: *const CgFuncDeclDesc,
    params: *const u32,
    param_count: usize,
) -> u32 {
    if prog.is_null() || desc.is_null() {
        return CG_INVALID_ID;
    }
    let p = &mut *(prog as *mut CodegenProgram);
    let d = &*desc;
    let id = p.funcs.len() as u32;
    p.funcs.push(CodegenFuncDecl {
        name: cg_str(d.name_ptr, d.name_len).to_owned(),
        mangled_name: cg_str(d.mangled_name_ptr, d.mangled_name_len).to_owned(),
        description: cg_str(d.description_ptr, d.description_len).to_owned(),
        pos: d.pos,
        return_type: d.return_type,
        params: cg_slice(params, param_count).to_vec(),
        modifier_flags: d.modifier_flags,
        main_coords_param: d.main_coords_param,
        main_input_color_param: d.main_input_color_param,
        main_dest_color_param: d.main_dest_color_param,
        module_type: d.module_type,
        intrinsic_kind: d.intrinsic_kind,
        is_main: d.is_main,
        has_definition: d.has_definition,
    });
    id
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_cg_add_expr(
    prog: *mut c_void,
    desc: *const CgExprDesc,
    children: *const u32,
    child_count: usize,
    swizzle: *const i8,
    swizzle_count: usize,
) -> u32 {
    if prog.is_null() || desc.is_null() {
        return CG_INVALID_ID;
    }
    let p = &mut *(prog as *mut CodegenProgram);
    let d = &*desc;
    let id = p.exprs.len() as u32;
    p.exprs.push(CodegenExpr {
        text: cg_str(d.text_ptr, d.text_len).to_owned(),
        double_val: d.double_val,
        int_val: d.int_val,
        float_val: d.float_val,
        expr_type: d.expr_type,
        aux_type_or_func: d.aux_type_or_func,
        a: d.a,
        b: d.b,
        c: d.c,
        pos: d.pos,
        kind: d.kind,
        op: d.op,
        owner_kind: d.owner_kind,
        ref_kind: d.ref_kind,
        flag: d.flag,
        is_compile_time_constant: d.is_compile_time_constant,
        has_constant_value: d.has_constant_value,
        has_const_int: d.has_const_int,
        children: cg_slice(children, child_count).to_vec(),
        swizzle: cg_slice(swizzle, swizzle_count).to_vec(),
    });
    id
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_cg_add_stmt(
    prog: *mut c_void,
    desc: *const CgStmtDesc,
    children: *const u32,
    child_count: usize,
    cases: *const CgSwitchCaseDesc,
    case_count: usize,
) -> u32 {
    if prog.is_null() || desc.is_null() {
        return CG_INVALID_ID;
    }
    let p = &mut *(prog as *mut CodegenProgram);
    let d = &*desc;
    let id = p.stmts.len() as u32;
    p.stmts.push(CodegenStmt {
        opaque_decl_ptr: d.opaque_decl_ptr,
        pos: d.pos,
        a: d.a,
        b: d.b,
        c: d.c,
        d: d.d,
        array_size: d.array_size,
        unroll_count: d.unroll_count,
        kind: d.kind,
        is_empty: d.is_empty,
        flag: d.flag,
        has_unroll_info: d.has_unroll_info,
        children: cg_slice(children, child_count).to_vec(),
        cases: cg_slice(cases, case_count).to_vec(),
    });
    id
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_cg_add_element(
    prog: *mut c_void,
    desc: *const CgElementDesc,
    is_shared: bool,
) -> u32 {
    if prog.is_null() || desc.is_null() {
        return CG_INVALID_ID;
    }
    let p = &mut *(prog as *mut CodegenProgram);
    let d = &*desc;
    let id = p.elements.len() as u32;
    p.elements.push(CodegenElement {
        name: cg_str(d.name_ptr, d.name_len).to_owned(),
        instance_name: cg_str(d.instance_ptr, d.instance_len).to_owned(),
        pos: d.pos,
        layout: d.layout,
        a: d.a,
        b: d.b,
        modifier_flags: d.modifier_flags,
        array_size: d.array_size,
        kind: d.kind,
        is_shared,
    });
    id
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_cg_add_usage_var_name(
    prog: *mut c_void,
    ptr: *const u8,
    len: usize,
) {
    if !prog.is_null() {
        (*(prog as *mut CodegenProgram))
            .usage_var_names
            .push(cg_str(ptr, len).to_owned());
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_cg_register_spec_func(prog: *mut c_void, func_id: u32) {
    if prog.is_null() {
        return;
    }
    let p = &mut *(prog as *mut CodegenProgram);
    if !p.spec_funcs.iter().any(|(id, _)| *id == func_id) {
        p.spec_funcs.push((func_id, Vec::new()));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_cg_add_spec_entry(
    prog: *mut c_void,
    func_id: u32,
    mappings: *const CgSpecMappingDesc,
    count: usize,
) {
    if prog.is_null() {
        return;
    }
    let p = &mut *(prog as *mut CodegenProgram);
    let vec: Vec<CodegenSpecMapping> = cg_slice(mappings, count)
        .iter()
        .map(|m| CodegenSpecMapping {
            param_var: m.param_var,
            target_var: m.target_var,
            expr_id: m.expr_id,
            desc: cg_str(m.desc_ptr, m.desc_len).to_owned(),
        })
        .collect();
    if let Some((_, list)) = p.spec_funcs.iter_mut().find(|(id, _)| *id == func_id) {
        list.push(vec);
    } else {
        p.spec_funcs.push((func_id, vec![vec]));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_cg_add_call_spec(
    prog: *mut c_void,
    call_expr_id: u32,
    parent_spec_index: i32,
    target_spec_index: i32,
) {
    if !prog.is_null() {
        (*(prog as *mut CodegenProgram)).spec_calls.push((
            call_expr_id,
            parent_spec_index,
            target_spec_index,
        ));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_cg_set_builtins(
    prog: *mut c_void,
    builtins: *const CgBuiltinIds,
) {
    if !prog.is_null() && !builtins.is_null() {
        (*(prog as *mut CodegenProgram)).builtins = *builtins;
    }
}

#[cfg(test)]
mod tests {
    #[cfg(target_arch = "x86_64")]
    use skia_rs_sksl_core::lexer::{Lexer, TokenKind};

    #[cfg(target_arch = "x86_64")]
    #[test]
    fn test_lexer_avx2_exact_parity_all_256_bytes() {
        if !std::is_x86_feature_detected!("avx2") {
            return;
        }
        for b in 0u8..=255 {
            // 1. Whitespace run with every possible byte at offset 19 (inside a 40-byte chunk)
            let mut ws = [b' '; 40];
            ws[19] = b;
            let mut s1 = Lexer::new(&ws);
            let mut s2 = Lexer::new(&ws);
            assert_eq!(s1.next_token(), unsafe { s2.next_token_avx2() }, "ws byte {b}");
            assert_eq!(s1.offset(), s2.offset());

            // 2. Identifier run with every possible byte at offset 23
            let mut id = [b'a'; 40];
            id[23] = b;
            let mut s1 = Lexer::new(&id);
            let mut s2 = Lexer::new(&id);
            assert_eq!(s1.next_token(), unsafe { s2.next_token_avx2() }, "id byte {b}");
            assert_eq!(s1.offset(), s2.offset());

            // 3. Line comment with every possible byte at offset 27
            let mut lc = [b'x'; 42];
            lc[0] = b'/';
            lc[1] = b'/';
            lc[27] = b;
            let mut s1 = Lexer::new(&lc);
            let mut s2 = Lexer::new(&lc);
            assert_eq!(s1.next_token(), unsafe { s2.next_token_avx2() }, "lc byte {b}");
            assert_eq!(s1.offset(), s2.offset());
        }

        // 4. Multi-token shaders with long comments, identifiers, and edge cases
        let samples: &[&[u8]] = &[
            b"                                        float very_long_graphite_identifier_name_over_32_bytes = 1.0;",
            b"// a very long line comment that exceeds thirty-two bytes easily\n/* a very long block comment * with stars *** and more text over 32 bytes */ half4 main(float2 p) { return half4(1); }",
            b"/*/***/ int x;",
            b"/* unterminated block comment longer than thirty-two bytes without closing",
            b"1e+x 0xG $pure $es3 $export $foo sampler2D texture2D sampler2DShadow image2D gl_Position float4",
        ];
        for &src in samples {
            let mut l1 = Lexer::new(src);
            let mut l2 = Lexer::new(src);
            loop {
                let t1 = l1.next_non_whitespace_token();
                let t2 = unsafe { l2.next_non_whitespace_token_avx2() };
                assert_eq!(t1, t2);
                assert_eq!(l1.offset(), l2.offset());
                if t1.kind == TokenKind::EndOfFile as u8 {
                    break;
                }
            }
        }
    }
}
