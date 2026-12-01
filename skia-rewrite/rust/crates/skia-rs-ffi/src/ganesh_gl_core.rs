//! C++/Rust FFI exports for Phase 4A Module P4.16 (`skia-rs-ganesh-gl-core`).
//!
//! Thin `extern "C"` wrappers delegating all Ganesh OpenGL/EGL core logic to
//! `#![forbid(unsafe_code)]` crate `skia_rs_ganesh_gl_core`.

use core::ffi::{c_char, c_void, CStr};
use core::ptr;
use core::slice;

use skia_rs_ganesh_core::types::{GrTextureType, TextureCompressionType};
use skia_rs_ganesh_gl_core::backend_surface;
use skia_rs_ganesh_gl_core::caps::{
    self, DstCopyRestrictionsResult, ExternalIoEntry, GlCapsInitInput, GlCapsResolved,
    SupportedReadWriteResult, TestingCombination,
};
use skia_rs_ganesh_gl_core::context::{self, ContextGlslAdjustInput};
use skia_rs_ganesh_gl_core::extensions;
use skia_rs_ganesh_gl_core::gl_constants::{GlslGeneration, GrGLFormat, GrGLStandard};
use skia_rs_ganesh_gl_core::interface;
use skia_rs_ganesh_gl_core::util::{
    self, GlSurfaceInfoFields, GlTextureSpecFields, GrGLDriverInfo, NonsamplerState,
    SamplerOverriddenState,
};

/// Safe helper converting a possibly-null C string pointer to `&str`.
#[inline]
unsafe fn cstr_or_empty<'a>(p: *const c_char) -> &'a str {
    if p.is_null() {
        ""
    } else {
        CStr::from_ptr(p).to_str().unwrap_or("")
    }
}

/// Builds a `Vec<&str>` from parallel C arrays `(ptrs, lens, count)`.
#[inline]
unsafe fn build_str_slice_vec<'a>(
    ptrs: *const *const u8,
    lens: *const usize,
    count: usize,
) -> Vec<&'a str> {
    if count == 0 || ptrs.is_null() || lens.is_null() {
        return Vec::new();
    }
    let ptr_slice = slice::from_raw_parts(ptrs, count);
    let len_slice = slice::from_raw_parts(lens, count);
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let p = ptr_slice[i];
        let l = len_slice[i];
        if p.is_null() || l == 0 {
            out.push("");
        } else {
            let bytes = slice::from_raw_parts(p, l);
            out.push(core::str::from_utf8(bytes).unwrap_or(""));
        }
    }
    out
}

type HasExtCb = Option<extern "C" fn(*const c_void, *const c_char) -> bool>;

/// Invokes a C `hasExtension(const char*)` callback with a stack NUL-terminated copy.
#[inline]
fn call_has_ext(cb: HasExtCb, ctx: *const c_void, ext: &str) -> bool {
    let Some(f) = cb else {
        return false;
    };
    let bytes = ext.as_bytes();
    if bytes.len() < 128 {
        let mut buf = [0u8; 128];
        buf[..bytes.len()].copy_from_slice(bytes);
        f(ctx, buf.as_ptr() as *const c_char)
    } else {
        let mut v = Vec::with_capacity(bytes.len() + 1);
        v.extend_from_slice(bytes);
        v.push(0);
        f(ctx, v.as_ptr() as *const c_char)
    }
}

#[inline]
fn decode_opt_tex_type(v: i32) -> Option<GrTextureType> {
    if v < 0 {
        None
    } else {
        GrTextureType::from_u32(v as u32)
    }
}

// ============================================================================
// 1. Util, GLSL, TypesPriv (`GrGLUtil.cpp`, `GrGLGLSL.cpp`, `GrGLTypesPriv.cpp`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gl_core_get_standard_from_string(
    version_str: *const c_char,
) -> u32 {
    if version_str.is_null() {
        return GrGLStandard::None as u32;
    }
    util::gl_get_standard_in_use_from_string(cstr_or_empty(version_str)) as u32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gl_core_get_version_from_string(
    version_str: *const c_char,
) -> u32 {
    if version_str.is_null() {
        return skia_rs_ganesh_gl_core::gl_constants::GR_GL_INVALID_VER;
    }
    util::gl_get_version_from_string(cstr_or_empty(version_str))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gl_core_get_driver_info(
    standard: u32,
    version_str: *const c_char,
    sl_version_str: *const c_char,
    renderer_str: *const c_char,
    vendor_str: *const c_char,
    has_nv_path_rendering: bool,
    has_webgl_debug_renderer_info: bool,
    webgl_vendor_str: *const c_char,
    webgl_renderer_str: *const c_char,
    is_android: bool,
) -> GrGLDriverInfo {
    util::gl_get_driver_info(
        GrGLStandard::from_u32(standard),
        cstr_or_empty(version_str),
        cstr_or_empty(sl_version_str),
        cstr_or_empty(renderer_str),
        cstr_or_empty(vendor_str),
        has_nv_path_rendering,
        has_webgl_debug_renderer_info,
        cstr_or_empty(webgl_vendor_str),
        cstr_or_empty(webgl_renderer_str),
        is_android,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gl_core_get_glsl_generation(
    info: *const GrGLDriverInfo,
    out_gen: *mut u32,
) -> bool {
    if info.is_null() || out_gen.is_null() {
        return false;
    }
    match util::gl_get_glsl_generation(&*info) {
        Some(gen) => {
            *out_gen = gen as u32;
            true
        }
        None => false,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_core_to_stencil_func(test: u16) -> u32 {
    util::gl_to_stencil_func(test)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_core_format_is_compressed(format: u32) -> bool {
    util::gl_format_is_compressed(GrGLFormat::from_u32(format))
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_core_sampler_state_default() -> SamplerOverriddenState {
    SamplerOverriddenState::new_default()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_core_sampler_state_invalidated() -> SamplerOverriddenState {
    SamplerOverriddenState::invalidated()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_core_nonsampler_state_default() -> NonsamplerState {
    NonsamplerState::new_default()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_core_nonsampler_state_invalidated() -> NonsamplerState {
    NonsamplerState::invalidated()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_core_texture_spec_to_surface_info(
    spec: GlTextureSpecFields,
    sample_count: u32,
    level_count: u32,
    is_protected: bool,
) -> GlSurfaceInfoFields {
    util::gl_texture_spec_to_surface_info(spec, sample_count, level_count, is_protected)
}

// ============================================================================
// 2. BackendSurface (`GrGLBackendSurface.cpp`)
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_core_target_to_gr_target(target: u32) -> i32 {
    match backend_surface::gl_target_to_gr_target(target) {
        Some(t) => t as i32,
        None => -1,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_core_format_enum_to_compression_type(gl_format: u32) -> u32 {
    backend_surface::gl_format_enum_to_compression_type(gl_format) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_core_external_backend_format_enum() -> u32 {
    backend_surface::gl_external_backend_format_enum()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_core_backend_rt_sample_count(sample_cnt: i32) -> i32 {
    backend_surface::gl_backend_rt_sample_count(sample_cnt)
}

// ============================================================================
// 3. Extensions (`GrGLExtensions.cpp`)
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_core_should_use_indexed_extensions(
    standard: u32,
    version: u32,
) -> bool {
    extensions::should_use_indexed_extensions(GrGLStandard::from_u32(standard), version)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gl_core_parse_space_sep_extensions(
    input: *const c_char,
    cb: Option<extern "C" fn(*mut c_void, *const u8, usize)>,
    ctx: *mut c_void,
) {
    let Some(emit) = cb else {
        return;
    };
    if input.is_null() {
        return;
    }
    let s = cstr_or_empty(input);
    let mut parsed = Vec::new();
    extensions::parse_space_sep_strings(s, &mut parsed);
    for ext in &parsed {
        emit(ctx, ext.as_ptr(), ext.len());
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gl_core_find_extension_sorted(
    ptrs: *const *const u8,
    lens: *const usize,
    count: usize,
    ext: *const c_char,
) -> i32 {
    let list = build_str_slice_vec(ptrs, lens, count);
    let needle = cstr_or_empty(ext);
    match extensions::find_extension_sorted(&list, needle) {
        Some(idx) => idx as i32,
        None => -1,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gl_core_find_extension_insert_pos(
    ptrs: *const *const u8,
    lens: *const usize,
    count: usize,
    ext: *const c_char,
) -> i32 {
    let list = build_str_slice_vec(ptrs, lens, count);
    let needle = cstr_or_empty(ext);
    match extensions::find_extension_insert_pos(&list, needle) {
        Some(pos) => pos as i32,
        None => -1,
    }
}

// ============================================================================
// 4. Interface Assembly, Validation & EGL
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gl_core_select_assembled_standard(
    ver_str: *const c_char,
) -> u32 {
    if ver_str.is_null() {
        return GrGLStandard::None as u32;
    }
    interface::select_assembled_interface_standard(cstr_or_empty(ver_str)) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_core_is_valid_assemble_version(
    standard: u32,
    version: u32,
) -> bool {
    match GrGLStandard::from_u32(standard) {
        GrGLStandard::Gl => interface::is_valid_gl_assemble_version(version),
        GrGLStandard::Gles => interface::is_valid_gles_assemble_version(version),
        GrGLStandard::WebGl => interface::is_valid_webgl_assemble_version(version),
        GrGLStandard::None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gl_core_plan_interface_assembly(
    standard: u32,
    gl_ver: u32,
    has_ext_cb: HasExtCb,
    has_ext_ctx: *const c_void,
    out_func_ids: *mut u16,
    out_proc_names: *mut *const c_char,
    max_entries: usize,
) -> usize {
    let has_ext = |e: &str| call_has_ext(has_ext_cb, has_ext_ctx, e);
    let plan = match GrGLStandard::from_u32(standard) {
        GrGLStandard::Gl => interface::plan_gl_interface_assembly(gl_ver, has_ext),
        GrGLStandard::Gles => interface::plan_gles_interface_assembly(gl_ver, has_ext),
        GrGLStandard::WebGl => interface::plan_webgl_interface_assembly(gl_ver, has_ext),
        GrGLStandard::None => Vec::new(),
    };
    let n = plan.len().min(max_entries);
    if !out_func_ids.is_null() && !out_proc_names.is_null() {
        for (i, step) in plan.iter().take(n).enumerate() {
            *out_func_ids.add(i) = step.func_id as u16;
            *out_proc_names.add(i) = step.proc_name_nul.as_ptr() as *const c_char;
        }
    }
    plan.len()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_core_should_remove_khr_debug_on_gles(
    has_khr_debug: bool,
    has_debug_message_control: bool,
) -> bool {
    interface::should_remove_khr_debug_on_gles(has_khr_debug, has_debug_message_control)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gl_core_validate_interface(
    standard: u32,
    extensions_initialized: bool,
    gl_ver: u32,
    has_ext_cb: HasExtCb,
    has_ext_ctx: *const c_void,
    present_mask: *const u64,
) -> bool {
    if present_mask.is_null() {
        return false;
    }
    let mask_slice = slice::from_raw_parts(present_mask, 4);
    let mask = [mask_slice[0], mask_slice[1], mask_slice[2], mask_slice[3]];
    let has_ext = |e: &str| call_has_ext(has_ext_cb, has_ext_ctx, e);
    interface::validate_gl_interface(
        GrGLStandard::from_u32(standard),
        extensions_initialized,
        gl_ver,
        has_ext,
        &mask,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_core_error_string(err: u32) -> *const c_char {
    let bytes: &'static [u8] = match interface::gl_error_string(err) {
        "" => b"\0",
        "Invalid Enum" => b"Invalid Enum\0",
        "Invalid Value" => b"Invalid Value\0",
        "Invalid Operation" => b"Invalid Operation\0",
        "Out of Memory" => b"Out of Memory\0",
        "Context Lost" => b"Context Lost\0",
        _ => b"Unknown\0",
    };
    bytes.as_ptr() as *const c_char
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gl_core_egl_core_function_index(
    name: *const c_char,
) -> i32 {
    if name.is_null() {
        return -1;
    }
    match interface::egl_core_function_index(cstr_or_empty(name)) {
        Some(idx) => idx as i32,
        None => -1,
    }
}

// ============================================================================
// 5. Context (`GrGLContext.cpp`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gl_core_context_resolve_glsl_generation(
    input: *const ContextGlslAdjustInput,
    out_gen: *mut u32,
) -> bool {
    if input.is_null() || out_gen.is_null() {
        return false;
    }
    match context::resolve_context_glsl_generation(&*input) {
        Some(gen) => {
            *out_gen = gen as u32;
            true
        }
        None => false,
    }
}

// ============================================================================
// 6. Caps (`GrGLCaps.cpp`)
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_core_caps_glsl_version_decl_string(
    standard: u32,
    glsl_gen: u32,
    is_core_profile: bool,
) -> *const c_char {
    caps::get_glsl_version_decl_string_nul(
        GrGLStandard::from_u32(standard),
        GlslGeneration::from_u32(glsl_gen),
        is_core_profile,
    )
    .as_ptr() as *const c_char
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_core_caps_static_str(id: u8) -> *const c_char {
    match caps::shader_caps_static_str(id) {
        Some(b) => b.as_ptr() as *const c_char,
        None => ptr::null(),
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_core_caps_should_query_shader_precision(
    standard: u32,
    version: u32,
    has_arb_es2_compat: bool,
) -> bool {
    caps::should_query_shader_precision(
        GrGLStandard::from_u32(standard),
        version,
        has_arb_es2_compat,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_core_caps_eval_float_fp32(
    frag_r0: i32,
    frag_r1: i32,
    frag_bits: i32,
    vert_r0: i32,
    vert_r1: i32,
    vert_bits: i32,
) -> bool {
    caps::eval_float_fp32([frag_r0, frag_r1], frag_bits, [vert_r0, vert_r1], vert_bits)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_core_caps_offset_alignment_for_transfer_buffer(
    external_type: u32,
) -> usize {
    caps::offset_alignment_for_transfer_buffer(external_type)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_core_caps_should_query_aniso(
    standard: u32,
    version: u32,
    has_ext_cb: HasExtCb,
    has_ext_ctx: *const c_void,
) -> bool {
    let has_ext = |e: &str| call_has_ext(has_ext_cb, has_ext_ctx, e);
    caps::should_query_aniso(GrGLStandard::from_u32(standard), version, has_ext)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_core_caps_should_query_program_binary(
    standard: u32,
    version: u32,
    has_ext_cb: HasExtCb,
    has_ext_ctx: *const c_void,
) -> bool {
    let has_ext = |e: &str| call_has_ext(has_ext_cb, has_ext_ctx, e);
    caps::should_query_program_binary(GrGLStandard::from_u32(standard), version, has_ext)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_core_caps_should_query_internalformat_samples(
    standard: u32,
    version: u32,
    has_ext_cb: HasExtCb,
    has_ext_ctx: *const c_void,
) -> bool {
    let has_ext = |e: &str| call_has_ext(has_ext_cb, has_ext_ctx, e);
    caps::should_query_internalformat_sample_counts(
        GrGLStandard::from_u32(standard),
        version,
        has_ext,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gl_core_caps_resolve(
    input: *const GlCapsInitInput,
    has_ext_cb: HasExtCb,
    has_ext_ctx: *const c_void,
    out: *mut GlCapsResolved,
) {
    if input.is_null() || out.is_null() {
        return;
    }
    let has_ext = |e: &str| call_has_ext(has_ext_cb, has_ext_ctx, e);
    *out = caps::resolve_gl_caps(&*input, has_ext);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gl_core_caps_compute_sample_counts(
    format_flags: u32,
    use_internalformat_query: bool,
    ms_fbo_type: u32,
    raw_max_sample_cnt: i32,
    is_ios_simulator: bool,
    queried_counts: *const i32,
    queried_len: usize,
    out_counts: *mut i32,
    out_cap: usize,
) -> usize {
    let raw = if queried_len == 0 || queried_counts.is_null() {
        &[]
    } else {
        slice::from_raw_parts(queried_counts, queried_len)
    };
    let result = caps::compute_format_sample_counts(
        format_flags,
        use_internalformat_query,
        ms_fbo_type,
        raw_max_sample_cnt,
        is_ios_simulator,
        raw,
    );
    let n = result.len().min(out_cap);
    if !out_counts.is_null() && n > 0 {
        ptr::copy_nonoverlapping(result.as_ptr(), out_counts, n);
    }
    result.len()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gl_core_caps_get_rt_sample_count(
    requested: i32,
    counts: *const i32,
    len: usize,
    max_msaa_4: bool,
) -> i32 {
    let s = if len == 0 || counts.is_null() {
        &[]
    } else {
        slice::from_raw_parts(counts, len)
    };
    caps::get_render_target_sample_count(requested, s, max_msaa_4)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gl_core_caps_max_rt_sample_count(
    counts: *const i32,
    len: usize,
    max_msaa_4: bool,
) -> i32 {
    let s = if len == 0 || counts.is_null() {
        &[]
    } else {
        slice::from_raw_parts(counts, len)
    };
    caps::max_render_target_sample_count(s, max_msaa_4)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gl_core_caps_apply_options_overrides(
    shader_cache_strategy: u32,
    skip_gl_error_checks_opt: u32,
    program_binary_support: *mut bool,
    skip_error_checks: *mut bool,
) {
    if program_binary_support.is_null() || skip_error_checks.is_null() {
        return;
    }
    let (pb, se) = caps::apply_options_overrides(
        shader_cache_strategy,
        skip_gl_error_checks_opt,
        *program_binary_support,
        *skip_error_checks,
    );
    *program_binary_support = pb;
    *skip_error_checks = se;
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_core_caps_can_copy_tex_sub_image(
    standard: u32,
    allow_bgra8_copy: bool,
    allow_srgb_copy: bool,
    dst_format: u32,
    dst_default_ext_type: u32,
    dst_has_msaa_rb: bool,
    dst_tex_type: i32,
    src_format: u32,
    src_default_ext_type: u32,
    src_has_msaa_rb: bool,
    src_tex_type: i32,
    src_can_be_fbo_attachment: bool,
) -> bool {
    caps::can_copy_tex_sub_image(
        GrGLStandard::from_u32(standard),
        allow_bgra8_copy,
        allow_srgb_copy,
        GrGLFormat::from_u32(dst_format),
        dst_default_ext_type,
        dst_has_msaa_rb,
        decode_opt_tex_type(dst_tex_type),
        GrGLFormat::from_u32(src_format),
        src_default_ext_type,
        src_has_msaa_rb,
        decode_opt_tex_type(src_tex_type),
        src_can_be_fbo_attachment,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_core_caps_can_copy_as_blit(
    blit_flags: u32,
    use_draw_instead_of_all_rt_writes: bool,
    dst_format: u32,
    dst_can_be_fbo: bool,
    dst_sample_cnt: i32,
    dst_tex_type: i32,
    src_format: u32,
    src_can_be_fbo: bool,
    src_sample_cnt: i32,
    src_tex_type: i32,
    src_bounds_l: f32,
    src_bounds_t: f32,
    src_bounds_r: f32,
    src_bounds_b: f32,
    src_bounds_exact: bool,
    src_l: i32,
    src_t: i32,
    src_r: i32,
    src_b: i32,
    dst_l: i32,
    dst_t: i32,
    dst_r: i32,
    dst_b: i32,
) -> bool {
    caps::can_copy_as_blit(
        blit_flags,
        use_draw_instead_of_all_rt_writes,
        GrGLFormat::from_u32(dst_format),
        dst_can_be_fbo,
        dst_sample_cnt,
        decode_opt_tex_type(dst_tex_type),
        GrGLFormat::from_u32(src_format),
        src_can_be_fbo,
        src_sample_cnt,
        decode_opt_tex_type(src_tex_type),
        [src_bounds_l, src_bounds_t, src_bounds_r, src_bounds_b],
        src_bounds_exact,
        [src_l, src_t, src_r, src_b],
        [dst_l, dst_t, dst_r, dst_b],
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_core_caps_can_copy_as_draw(
    dst_is_renderable_1x: bool,
    src_is_texturable: bool,
    disable_scaling_copy_as_draws: bool,
    scaling_copy: bool,
) -> bool {
    caps::can_copy_as_draw(
        dst_is_renderable_1x,
        src_is_texturable,
        disable_scaling_copy_as_draws,
        scaling_copy,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_core_caps_get_dst_copy_restrictions(
    src_is_texture: bool,
    src_format_renderable_for_ct: bool,
    src_tex_type: u32,
    src_num_samples: i32,
    src_format: u32,
    src_can_be_fbo: bool,
    uses_msaa_render_buffers: bool,
    blit_flags: u32,
) -> DstCopyRestrictionsResult {
    caps::get_dst_copy_restrictions(
        src_is_texture,
        src_format_renderable_for_ct,
        GrTextureType::from_u32(src_tex_type).unwrap_or(GrTextureType::None),
        src_num_samples,
        GrGLFormat::from_u32(src_format),
        src_can_be_fbo,
        uses_msaa_render_buffers,
        blit_flags,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_core_caps_surface_supports_write_pixels(
    disallow_tex_sub_image_ever_bound_to_fbo: bool,
    use_draw_instead_of_all_rt_writes: bool,
    uses_msaa_render_buffers: bool,
    is_texture: bool,
    has_base_level_been_bound_to_fbo: bool,
    is_render_target: bool,
    rt_num_samples: i32,
) -> bool {
    caps::surface_supports_write_pixels(
        disallow_tex_sub_image_ever_bound_to_fbo,
        use_draw_instead_of_all_rt_writes,
        uses_msaa_render_buffers,
        is_texture,
        has_base_level_been_bound_to_fbo,
        is_render_target,
        rt_num_samples,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_core_caps_surface_supports_read_pixels(
    is_protected: bool,
    is_texture: bool,
    tex_target: u32,
    tex_format: u32,
    is_render_target: bool,
    rt_num_samples: i32,
    rt_as_texture: bool,
) -> u32 {
    caps::surface_supports_read_pixels(
        is_protected,
        is_texture,
        tex_target,
        GrGLFormat::from_u32(tex_format),
        is_render_target,
        rt_num_samples,
        rt_as_texture,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_core_caps_compressed_read_pixels_color_type(
    compression: u32,
) -> u32 {
    let comp = TextureCompressionType::from_u32(compression).unwrap_or(TextureCompressionType::None);
    caps::compressed_read_pixels_color_type(comp) as u32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gl_core_caps_resolve_supported_read_pixels(
    format_flags: u32,
    have_queried_impl_read: bool,
    pad_rg88_transfer_alignment: bool,
    dst_color_type: u32,
    entries: *const ExternalIoEntry,
    count: usize,
) -> SupportedReadWriteResult {
    let slice = if count == 0 || entries.is_null() {
        &[]
    } else {
        slice::from_raw_parts(entries, count)
    };
    caps::resolve_supported_read_pixels(
        format_flags,
        have_queried_impl_read,
        pad_rg88_transfer_alignment,
        dst_color_type,
        slice,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gl_core_caps_resolve_supported_write_pixels(
    format_flags: u32,
    src_color_type: u32,
    entries: *const ExternalIoEntry,
    count: usize,
) -> SupportedReadWriteResult {
    let slice = if count == 0 || entries.is_null() {
        &[]
    } else {
        slice::from_raw_parts(entries, count)
    };
    caps::resolve_supported_write_pixels(format_flags, src_color_type, slice)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_core_caps_gl_enum_from_compression_type(
    compression: u32,
    etc2_texturable: bool,
    etc1_texturable: bool,
    bc1_rgb_texturable: bool,
    bc1_rgba_texturable: bool,
) -> u32 {
    let comp = TextureCompressionType::from_u32(compression).unwrap_or(TextureCompressionType::None);
    caps::gl_enum_from_compression_type(
        comp,
        etc2_texturable,
        etc1_texturable,
        bc1_rgb_texturable,
        bc1_rgba_texturable,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_core_caps_dst_sample_flags_for_proxy(
    is_texture_proxy: bool,
) -> u32 {
    caps::dst_sample_flags_for_proxy(is_texture_proxy)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gl_core_caps_max_stencil_bytes_per_block(
    formats: *const u32,
    len: usize,
) -> usize {
    let s = if len == 0 || formats.is_null() {
        &[]
    } else {
        slice::from_raw_parts(formats, len)
    };
    caps::max_stencil_bytes_per_block(s)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gl_core_caps_get_testing_combinations(
    standard: u32,
    rectangle_texture_support: bool,
    out: *mut TestingCombination,
    cap: usize,
) -> usize {
    let combos = caps::get_testing_combinations(
        GrGLStandard::from_u32(standard),
        rectangle_texture_support,
    );
    let n = combos.len().min(cap);
    if !out.is_null() && n > 0 {
        ptr::copy_nonoverlapping(combos.as_ptr(), out, n);
    }
    combos.len()
}

/// Enum-to-string helper for `GrGLCaps::onDumpJSON`.
/// `kind`: 0=MultiDrawType, 1=MSFBOType, 2=InvalidateFBType, 3=InvalidateBufferType, 4=MapBufferType.
#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_core_caps_enum_name(kind: u32, value: u32) -> *const c_char {
    let bytes = match kind {
        0 => caps::multi_draw_type_name_nul(value),
        1 => caps::msfbo_type_name_nul(value),
        2 => caps::invalidate_fb_type_name_nul(value),
        3 => caps::invalidate_buffer_type_name_nul(value),
        4 => caps::map_buffer_type_name_nul(value),
        _ => b"None\0",
    };
    bytes.as_ptr() as *const c_char
}
