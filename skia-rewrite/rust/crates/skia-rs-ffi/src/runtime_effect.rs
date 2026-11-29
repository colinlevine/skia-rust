//! C++/Rust FFI exports for Phase 3 Module P3.12 (`skia-rs-runtime-effect`).
//!
//! Thin `extern "C"` wrappers delegating all logic to `#![forbid(unsafe_code)]`
//! crate `skia_rs_runtime_effect`.

use core::ffi::c_char;
use core::ptr;
use core::slice;

use skia_rs_runtime_effect::effect;
use skia_rs_runtime_effect::effects_impl;
use skia_rs_runtime_effect::known_effects;
use skia_rs_runtime_effect::types::{
    ChildType, RuntimeChildDesc, RuntimeEffectAnalysisInput, RuntimeEffectFlagsResult,
    RuntimeEffectOptionsFfi, RuntimeEffectTarget, RuntimeIRect, RuntimeISize,
    RuntimeProgramSettingsFfi, RuntimeRectF, RuntimeStrView, RuntimeUniformMeta,
    RuntimeVarUniformInput, SkSLType, SkSLTypeKind, StableKey, UniformType, OVERDRAW_NUM_COLORS,
};

#[inline]
unsafe fn raw_bytes<'a>(data: *const u8, len: usize) -> &'a [u8] {
    if len == 0 || data.is_null() {
        &[]
    } else {
        slice::from_raw_parts(data, len)
    }
}

// ---------------------------------------------------------------------------
// 1. SkRuntimeEffect & SkRuntimeEffectPriv
// ---------------------------------------------------------------------------

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_compute_effect_hash(
    source: *const u8,
    source_len: usize,
    options: *const RuntimeEffectOptionsFfi,
) -> u32 {
    if options.is_null() {
        return 0;
    }
    let src = raw_bytes(source, source_len);
    effect::compute_effect_hash(src, &*options)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_compute_cache_key(
    source: *const u8,
    source_len: usize,
) -> u64 {
    let src = raw_bytes(source, source_len);
    effect::compute_cache_key(src)
}

#[no_mangle]
pub extern "C" fn skia_rs_runtime_uniform_element_size(uniform_type: i32) -> usize {
    match UniformType::from_raw(uniform_type) {
        Some(t) => effect::uniform_element_size(t),
        None => 0,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_runtime_uniform_size_in_bytes(uniform_type: i32, count: i32) -> usize {
    match UniformType::from_raw(uniform_type) {
        Some(t) => effect::uniform_size_in_bytes(t, count),
        None => 0,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_uniform_type_from_sksl(
    sksl_type: i8,
    out_type: *mut i32,
) -> bool {
    let Some(st) = SkSLType::from_raw(sksl_type) else {
        return false;
    };
    let Some(ut) = effect::uniform_type_from_sksl_type(st) else {
        return false;
    };
    if !out_type.is_null() {
        *out_type = ut as i32;
    }
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_layout_var_as_uniform(
    input: *const RuntimeVarUniformInput,
    offset: *mut usize,
) -> RuntimeUniformMeta {
    if input.is_null() || offset.is_null() {
        return RuntimeUniformMeta {
            offset: 0,
            uniform_type: 0,
            count: 0,
            flags: 0,
            ok: false,
        };
    }
    effect::layout_var_as_uniform(&*input, &mut *offset)
}

#[no_mangle]
pub extern "C" fn skia_rs_runtime_total_uniform_size(
    has_uniforms: bool,
    last_offset: usize,
    last_size: usize,
) -> usize {
    effect::total_uniform_size(has_uniforms, last_offset, last_size)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_child_type_from_type_kind(
    type_kind: i8,
    out_child_type: *mut i32,
) -> bool {
    let Some(tk) = SkSLTypeKind::from_raw(type_kind) else {
        return false;
    };
    let Some(ct) = effect::child_type_from_type_kind(tk) else {
        return false;
    };
    if !out_child_type.is_null() {
        *out_child_type = ct as i32;
    }
    true
}

#[no_mangle]
pub extern "C" fn skia_rs_runtime_child_type_to_cstr(child_type: i32) -> *const c_char {
    match ChildType::from_raw(child_type) {
        Some(ct) => effect::child_type_to_cstr(ct).as_ptr() as *const c_char,
        None => ptr::null(),
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_runtime_flattenable_is_valid_as_child(
    is_null: bool,
    flattenable_type: i32,
) -> bool {
    effect::flattenable_is_valid_as_child(is_null, flattenable_type)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_child_type_from_flattenable(
    is_null: bool,
    flattenable_type: i32,
    out_child_type: *mut i32,
) -> bool {
    let Some(ct) = effect::child_type_from_flattenable(is_null, flattenable_type) else {
        return false;
    };
    if !out_child_type.is_null() {
        *out_child_type = ct as i32;
    }
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_verify_child_effects(
    expected: *const i32,
    expected_len: usize,
    actual: *const i32,
    actual_len: usize,
) -> bool {
    let exp = if expected_len == 0 || expected.is_null() {
        &[]
    } else {
        slice::from_raw_parts(expected, expected_len)
    };
    let act = if actual_len == 0 || actual.is_null() {
        &[]
    } else {
        slice::from_raw_parts(actual, actual_len)
    };
    effect::verify_child_effects(exp, act)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_find_name_index(
    names: *const RuntimeStrView,
    names_len: usize,
    target: *const u8,
    target_len: usize,
) -> isize {
    let views = if names_len == 0 || names.is_null() {
        &[]
    } else {
        slice::from_raw_parts(names, names_len)
    };
    let target_bytes = raw_bytes(target, target_len);
    let mut slices: Vec<&[u8]> = Vec::with_capacity(views.len());
    for v in views {
        slices.push(raw_bytes(v.data, v.len));
    }
    match effect::find_name_index(&slices, target_bytes) {
        Some(idx) => idx as isize,
        None => -1,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_runtime_program_kind_for_target(
    target: i32,
    allow_private_access: bool,
) -> i8 {
    match RuntimeEffectTarget::from_raw(target) {
        Some(t) => effect::program_kind_for_target(t, allow_private_access) as i8,
        None => -1,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_make_program_settings(
    options: *const RuntimeEffectOptionsFfi,
) -> RuntimeProgramSettingsFfi {
    if options.is_null() {
        return RuntimeProgramSettingsFfi {
            inline_threshold: 0,
            max_version_allowed: 0,
            force_no_inline: false,
            optimize: true,
            use_memory_pool: false,
        };
    }
    effect::make_program_settings(&*options)
}

#[no_mangle]
pub extern "C" fn skia_rs_runtime_needs_rp_optimization(
    flags: u32,
    settings_optimize: bool,
    settings_inline_threshold: i32,
) -> bool {
    effect::needs_rp_optimization(flags, settings_optimize, settings_inline_threshold)
}

#[no_mangle]
pub extern "C" fn skia_rs_runtime_can_draw(required_version: i32, caps_version: i32) -> bool {
    effect::can_draw(required_version, caps_version)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_compute_effect_flags(
    input: *const RuntimeEffectAnalysisInput,
) -> RuntimeEffectFlagsResult {
    if input.is_null() {
        return RuntimeEffectFlagsResult {
            flags: 0,
            error_code: 3,
            ok: false,
        };
    }
    effect::compute_effect_flags(&*input)
}

#[no_mangle]
pub extern "C" fn skia_rs_runtime_finalize_sample_coords_flag(
    flags: u32,
    elided_sample_coords: i32,
    sample_coords_read: i32,
    sample_coords_write: i32,
) -> u32 {
    effect::finalize_sample_coords_flag(
        flags,
        elided_sample_coords,
        sample_coords_read,
        sample_coords_write,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_runtime_error_message_cstr(error_code: i32) -> *const c_char {
    effect::error_message_cstr(error_code).as_ptr() as *const c_char
}

#[no_mangle]
pub extern "C" fn skia_rs_runtime_unoptimized_clone_options() -> RuntimeEffectOptionsFfi {
    effect::unoptimized_clone_options()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_validate_make_instance(
    flags: u32,
    target: i32,
    expected: *const i32,
    expected_len: usize,
    actual: *const i32,
    actual_len: usize,
    uniform_data_size: usize,
    expected_uniform_size: usize,
) -> bool {
    let Some(t) = RuntimeEffectTarget::from_raw(target) else {
        return false;
    };
    let exp = if expected_len == 0 || expected.is_null() {
        &[]
    } else {
        slice::from_raw_parts(expected, expected_len)
    };
    let act = if actual_len == 0 || actual.is_null() {
        &[]
    } else {
        slice::from_raw_parts(actual, actual_len)
    };
    effect::validate_make_instance(
        flags,
        t,
        exp,
        act,
        uniform_data_size,
        expected_uniform_size,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_validate_make_deferred_shader(
    flags: u32,
    expected: *const i32,
    expected_len: usize,
    actual: *const i32,
    actual_len: usize,
    has_callback: bool,
) -> bool {
    let exp = if expected_len == 0 || expected.is_null() {
        &[]
    } else {
        slice::from_raw_parts(expected, expected_len)
    };
    let act = if actual_len == 0 || actual.is_null() {
        &[]
    } else {
        slice::from_raw_parts(actual, actual_len)
    };
    effect::validate_make_deferred_shader(flags, exp, act, has_callback)
}

#[no_mangle]
pub extern "C" fn skia_rs_runtime_should_copy_uniforms_into_alloc(
    always_copy: bool,
    transformed_changed: bool,
) -> bool {
    effect::should_copy_uniforms_into_alloc(always_copy, transformed_changed)
}

// ---------------------------------------------------------------------------
// 2. SkKnownRuntimeEffects
// ---------------------------------------------------------------------------

#[no_mangle]
pub extern "C" fn skia_rs_runtime_is_skia_known_effect(candidate: i32) -> bool {
    known_effects::is_skia_known_runtime_effect(candidate)
}

#[no_mangle]
pub extern "C" fn skia_rs_runtime_is_user_defined_effect(candidate: i32) -> bool {
    known_effects::is_user_defined_runtime_effect(candidate)
}

#[no_mangle]
pub extern "C" fn skia_rs_runtime_is_viable_user_defined_known_effect(candidate: i32) -> bool {
    known_effects::is_viable_user_defined_known_runtime_effect(candidate)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_maybe_known_effect_key(
    candidate: u32,
    out_key: *mut u32,
) -> bool {
    let Some(key) = known_effects::maybe_known_runtime_effect_key(candidate) else {
        return false;
    };
    if !out_key.is_null() {
        *out_key = key as u32;
    }
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_get_known_effect_spec(
    stable_key: u32,
    out_target: *mut i32,
    out_sksl_cstr: *mut *const c_char,
    out_slot_index: *mut usize,
) -> bool {
    let Some(key) = StableKey::from_raw(stable_key) else {
        return false;
    };
    let Some(spec) = known_effects::get_known_runtime_effect_spec(key) else {
        return false;
    };
    if !out_target.is_null() {
        *out_target = spec.target as i32;
    }
    if !out_sksl_cstr.is_null() {
        *out_sksl_cstr = spec.sksl_cstr.as_ptr() as *const c_char;
    }
    if !out_slot_index.is_null() {
        *out_slot_index = known_effects::stable_key_slot_index(key);
    }
    true
}

// ---------------------------------------------------------------------------
// 3. SkRuntimeBlender, SkRuntimeShader, SkRuntimeColorFilter, SkRuntimeImageFilter
// ---------------------------------------------------------------------------

#[no_mangle]
pub extern "C" fn skia_rs_runtime_should_serialize_stable_key(stable_key: u32) -> bool {
    effects_impl::should_serialize_stable_key(stable_key)
}

#[no_mangle]
pub extern "C" fn skia_rs_runtime_should_read_stable_key(picture_version: u32) -> bool {
    effects_impl::should_read_stable_key(picture_version)
}

#[no_mangle]
pub extern "C" fn skia_rs_runtime_is_valid_missing_known_effect_key(
    candidate_stable_key: u32,
) -> bool {
    effects_impl::is_valid_missing_known_effect_key(candidate_stable_key)
}

#[no_mangle]
pub extern "C" fn skia_rs_runtime_should_read_legacy_local_matrix(picture_version: u32) -> bool {
    effects_impl::should_read_legacy_local_matrix(picture_version)
}

#[no_mangle]
pub extern "C" fn skia_rs_runtime_has_legacy_local_matrix_flag(flags: u32) -> bool {
    effects_impl::has_legacy_local_matrix_flag(flags)
}

#[no_mangle]
pub extern "C" fn skia_rs_runtime_classify_lerp_color_filter(
    weight: f32,
    has_cf0: bool,
    has_cf1: bool,
    same_cf: bool,
) -> i32 {
    effects_impl::classify_lerp_color_filter(weight, has_cf0, has_cf1, same_cf) as i32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_overdraw_colors_to_premul_f32(
    colors: *const u32,
    out_rgba24: *mut f32,
) {
    if colors.is_null() || out_rgba24.is_null() {
        return;
    }
    let slice_colors = slice::from_raw_parts(colors, OVERDRAW_NUM_COLORS);
    let mut arr = [0u32; OVERDRAW_NUM_COLORS];
    arr.copy_from_slice(slice_colors);
    let premul = effects_impl::overdraw_colors_to_premul_f32(&arr);
    let out_slice = slice::from_raw_parts_mut(out_rgba24, 24);
    out_slice.copy_from_slice(&premul);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_image_filter_resolve_single_child(
    requested: *const u8,
    requested_len: usize,
    effect_children: *const RuntimeStrView,
    effect_children_len: usize,
    out_name: *mut RuntimeStrView,
) -> bool {
    let req = raw_bytes(requested, requested_len);
    let views = if effect_children_len == 0 || effect_children.is_null() {
        &[]
    } else {
        slice::from_raw_parts(effect_children, effect_children_len)
    };
    let mut child_slices: Vec<&[u8]> = Vec::with_capacity(views.len());
    for v in views {
        child_slices.push(raw_bytes(v.data, v.len));
    }
    let Some(resolved) = effects_impl::resolve_single_child_shader_name(req, &child_slices) else {
        return false;
    };
    if !out_name.is_null() {
        *out_name = RuntimeStrView {
            data: resolved.as_ptr(),
            len: resolved.len(),
        };
    }
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_image_filter_validate_args(
    max_sample_radius: f32,
    child_names: *const RuntimeStrView,
    child_names_len: usize,
    input_count: usize,
    effect_children: *const RuntimeChildDesc,
    effect_children_len: usize,
) -> bool {
    let name_views = if child_names_len == 0 || child_names.is_null() {
        &[]
    } else {
        slice::from_raw_parts(child_names, child_names_len)
    };
    let child_descs = if effect_children_len == 0 || effect_children.is_null() {
        &[]
    } else {
        slice::from_raw_parts(effect_children, effect_children_len)
    };

    let mut names: Vec<&[u8]> = Vec::with_capacity(name_views.len());
    for v in name_views {
        names.push(raw_bytes(v.data, v.len));
    }
    let mut children: Vec<(&[u8], i32)> = Vec::with_capacity(child_descs.len());
    for c in child_descs {
        children.push((raw_bytes(c.name_data, c.name_len), c.child_type));
    }

    effects_impl::validate_runtime_image_filter_args(
        max_sample_radius,
        &names,
        input_count,
        &children,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_runtime_image_filter_affects_transparent_black(
    restrict_output_to_input_bounds: bool,
) -> bool {
    effects_impl::runtime_image_filter_affects_transparent_black(restrict_output_to_input_bounds)
}

#[no_mangle]
pub extern "C" fn skia_rs_runtime_image_filter_irect_outset(
    rect: RuntimeIRect,
    delta: RuntimeISize,
) -> RuntimeIRect {
    effects_impl::irect_outset(rect, delta)
}

#[no_mangle]
pub extern "C" fn skia_rs_runtime_image_filter_irect_join(
    a: RuntimeIRect,
    b: RuntimeIRect,
) -> RuntimeIRect {
    effects_impl::irect_join(a, b)
}

#[no_mangle]
pub extern "C" fn skia_rs_runtime_image_filter_compute_fast_bounds(
    base_fast_bounds: RuntimeRectF,
    max_sample_radius: f32,
    restrict_output_to_input_bounds: bool,
) -> RuntimeRectF {
    effects_impl::runtime_image_filter_compute_fast_bounds(
        base_fast_bounds,
        max_sample_radius,
        restrict_output_to_input_bounds,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_runtime_image_filter_should_read_sample_radius(
    picture_version: u32,
) -> bool {
    effects_impl::should_read_image_filter_sample_radius(picture_version)
}

#[no_mangle]
pub extern "C" fn skia_rs_runtime_image_filter_should_read_restricted_output(
    picture_version: u32,
) -> bool {
    effects_impl::should_read_image_filter_restricted_output(picture_version)
}
