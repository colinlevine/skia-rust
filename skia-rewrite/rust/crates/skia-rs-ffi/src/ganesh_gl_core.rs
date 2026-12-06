//! C++/Rust FFI exports for Phase 4A Module P4.16 (`skia-rs-ganesh-gl-core`).
//!
//! Direct GL-querying `extern "C"` wrappers delegating all Ganesh OpenGL/EGL core logic to
//! `#![forbid(unsafe_code)]` crate `skia_rs_ganesh_gl_core`.

use core::ffi::{c_char, c_void, CStr};
use core::ptr;
use core::slice;

use skia_rs_ganesh_core::types::{GrTextureType, TextureCompressionType};
use skia_rs_ganesh_gl_core::backend_surface;
use skia_rs_ganesh_gl_core::caps::{
    self, DstCopyRestrictionsResult, ExternalIoEntry, GlCapsInitInput, GlCapsResolved,
    SupportedReadWriteResult, TestingCombination, MSFBO_ES_IMG_MS_TO_TEXTURE, MSFBO_NONE,
};
use skia_rs_ganesh_gl_core::caps_formats::FORMAT_FLAG_FBO_COLOR_ATTACHMENT_WITH_MSAA;
use skia_rs_ganesh_gl_core::context::{self, ContextGlslAdjustInput};
use skia_rs_ganesh_gl_core::extensions;
use skia_rs_ganesh_gl_core::gl_constants::{
    self as glc, GlslGeneration, GrGLAngleBackend, GrGLDriver, GrGLFormat, GrGLRenderer,
    GrGLStandard, GrGLVendor,
};
use skia_rs_ganesh_gl_core::interface;
use skia_rs_ganesh_gl_core::util::{
    self, GlSurfaceInfoFields, GlTextureSpecFields, GrGLDriverInfo, NonsamplerState,
    SamplerOverriddenState,
};

// ============================================================================
// Collision-free C ABI types emitted into `gen/skia_rs_ganesh_gl_core.h`
// ============================================================================

pub type SkiaRsGlHasExtCb = Option<unsafe extern "C" fn(*const c_void, *const c_char) -> bool>;
pub type SkiaRsGlEmitExtCb = Option<unsafe extern "C" fn(*mut c_void, *const u8, usize)>;
pub type SkiaRsGlEmitI32SliceCb = Option<unsafe extern "C" fn(*mut c_void, u32, *const i32, usize)>;

pub type SkiaRsGlCapsResolved = GlCapsResolved;
pub type SkiaRsGlExternalIoEntry = ExternalIoEntry;
pub type SkiaRsGlTestingCombination = TestingCombination;
pub type SkiaRsGlDstCopyRestrictions = DstCopyRestrictionsResult;
pub type SkiaRsGlSupportedReadWrite = SupportedReadWriteResult;
pub type SkiaRsGlSamplerOverriddenState = SamplerOverriddenState;
pub type SkiaRsGlNonsamplerState = NonsamplerState;
pub type SkiaRsGlTextureSpecFields = GlTextureSpecFields;
pub type SkiaRsGlSurfaceInfoFields = GlSurfaceInfoFields;

/// Raw GL query function-pointer table extracted from `GrGLInterface::fFunctions`.
#[repr(C)]
#[derive(Copy, Clone)]
pub struct SkiaRsGlCoreProcs {
    pub get_string: Option<unsafe extern "C" fn(*const c_void, u32) -> *const u8>,
    pub get_integerv: Option<unsafe extern "C" fn(*const c_void, u32, *mut i32)>,
    pub get_floatv: Option<unsafe extern "C" fn(*const c_void, u32, *mut f32)>,
    pub get_shader_precision_format:
        Option<unsafe extern "C" fn(*const c_void, u32, u32, *mut i32, *mut i32)>,
    pub get_internalformativ:
        Option<unsafe extern "C" fn(*const c_void, u32, u32, u32, i32, *mut i32)>,
}

/// Collision-free mirror of `GrGLDriverInfo` (all enum fields encoded as `u32`).
#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct SkiaRsGlDriverInfo {
    pub standard: u32,
    pub version: u32,
    pub glsl_version: u32,
    pub vendor: u32,
    pub renderer: u32,
    pub driver: u32,
    pub driver_version: u64,
    pub angle_backend: u32,
    pub angle_vendor: u32,
    pub angle_renderer: u32,
    pub angle_driver: u32,
    pub angle_driver_version: u64,
    pub webgl_vendor: u32,
    pub webgl_renderer: u32,
    pub is_over_command_buffer: bool,
    pub is_running_over_virgl: bool,
}

impl From<GrGLDriverInfo> for SkiaRsGlDriverInfo {
    fn from(d: GrGLDriverInfo) -> Self {
        Self {
            standard: d.standard as u32,
            version: d.version,
            glsl_version: d.glsl_version,
            vendor: d.vendor as u32,
            renderer: d.renderer as u32,
            driver: d.driver as u32,
            driver_version: d.driver_version,
            angle_backend: d.angle_backend as u32,
            angle_vendor: d.angle_vendor as u32,
            angle_renderer: d.angle_renderer as u32,
            angle_driver: d.angle_driver as u32,
            angle_driver_version: d.angle_driver_version,
            webgl_vendor: d.webgl_vendor as u32,
            webgl_renderer: d.webgl_renderer as u32,
            is_over_command_buffer: d.is_over_command_buffer,
            is_running_over_virgl: d.is_running_over_virgl,
        }
    }
}

impl SkiaRsGlDriverInfo {
    fn to_core(self) -> GrGLDriverInfo {
        GrGLDriverInfo {
            standard: GrGLStandard::from_u32(self.standard),
            version: self.version,
            glsl_version: self.glsl_version,
            vendor: GrGLVendor::from_u32(self.vendor),
            renderer: GrGLRenderer::from_u32(self.renderer),
            driver: GrGLDriver::from_u32(self.driver),
            driver_version: self.driver_version,
            angle_backend: GrGLAngleBackend::from_u32(self.angle_backend),
            angle_vendor: GrGLVendor::from_u32(self.angle_vendor),
            angle_renderer: GrGLRenderer::from_u32(self.angle_renderer),
            angle_driver: GrGLDriver::from_u32(self.angle_driver),
            angle_driver_version: self.angle_driver_version,
            webgl_vendor: GrGLVendor::from_u32(self.webgl_vendor),
            webgl_renderer: GrGLRenderer::from_u32(self.webgl_renderer),
            is_over_command_buffer: self.is_over_command_buffer,
            is_running_over_virgl: self.is_running_over_virgl,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct SkiaRsGlContextGlslAdjustInput {
    pub driver_info: SkiaRsGlDriverInfo,
    pub standard: u32,
    pub disable_driver_correctness_workarounds: bool,
    pub prefer_external_images_over_es3: bool,
    pub is_android: bool,
    pub android_api_version: i32,
    pub has_ext_oes_egl_image_external: bool,
    pub has_ext_oes_egl_image_external_essl3: bool,
}

/// Non-GL options/workarounds/platform flags passed to `skia_rs_ganesh_gl_core_caps_init_and_resolve`.
/// All GL integer/float/precision queries are executed directly by Rust via `SkiaRsGlCoreProcs`.
#[repr(C)]
#[derive(Copy, Clone)]
pub struct SkiaRsGlCapsInitOptions {
    pub driver_info: SkiaRsGlDriverInfo,
    pub glsl_generation: u32,
    pub has_start_and_end_tiling_funcs: bool,
    pub initial_buffer_map_threshold: i32,
    pub avoid_stencil_buffers: bool,
    pub disable_driver_correctness_workarounds: bool,
    pub do_manual_mipmapping_option: bool,
    pub always_use_tex_storage_when_available: bool,
    pub allow_msaa_on_new_intel: bool,
    pub wb_pack_parameters_workaround_with_pack_buffer: bool,
    pub wb_disable_discard_framebuffer: bool,
    pub wb_gl_clear_broken: bool,
    pub wb_disallow_large_instanced_draw: bool,
    pub wb_disable_blend_equation_advanced: bool,
    pub is_android: bool,
    pub android_api_at_least_26: bool,
    pub is_android_framework: bool,
    pub is_mac: bool,
    pub is_mac_tsan: bool,
    pub is_ios: bool,
    pub is_ios_simulator: bool,
    pub is_win: bool,
}

// ============================================================================
// Internal FFI Helpers
// ============================================================================

#[inline]
unsafe fn cstr_or_empty<'a>(p: *const c_char) -> &'a str {
    if p.is_null() {
        ""
    } else {
        CStr::from_ptr(p).to_str().unwrap_or("")
    }
}

#[inline]
unsafe fn gl_get_str<'a>(procs: &SkiaRsGlCoreProcs, iface: *const c_void, name: u32) -> &'a str {
    let Some(f) = procs.get_string else {
        return "";
    };
    let p = f(iface, name);
    if p.is_null() {
        ""
    } else {
        CStr::from_ptr(p as *const c_char).to_str().unwrap_or("")
    }
}

#[inline]
unsafe fn gl_get_int(procs: &SkiaRsGlCoreProcs, iface: *const c_void, pname: u32) -> i32 {
    let mut v: i32 = 0;
    if let Some(f) = procs.get_integerv {
        f(iface, pname, &mut v);
    }
    v
}

#[inline]
unsafe fn gl_get_float(procs: &SkiaRsGlCoreProcs, iface: *const c_void, pname: u32) -> f32 {
    let mut v: f32 = 0.0;
    if let Some(f) = procs.get_floatv {
        f(iface, pname, &mut v);
    }
    v
}

#[inline]
unsafe fn query_is_float_fp32(
    procs: &SkiaRsGlCoreProcs,
    iface: *const c_void,
    standard: GrGLStandard,
    version: u32,
    has_arb_es2_compat: bool,
    precision: u32,
) -> bool {
    if !caps::should_query_shader_precision(standard, version, has_arb_es2_compat) {
        return true;
    }
    let mut frag_range = [0i32; 2];
    let mut frag_bits = 0i32;
    let mut vert_range = [0i32; 2];
    let mut vert_bits = 0i32;
    if let Some(f) = procs.get_shader_precision_format {
        f(
            iface,
            glc::GR_GL_FRAGMENT_SHADER,
            precision,
            frag_range.as_mut_ptr(),
            &mut frag_bits,
        );
        f(
            iface,
            glc::GR_GL_VERTEX_SHADER,
            precision,
            vert_range.as_mut_ptr(),
            &mut vert_bits,
        );
    }
    caps::eval_float_fp32(frag_range, frag_bits, vert_range, vert_bits)
}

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
        out.push(if p.is_null() || l == 0 {
            ""
        } else {
            core::str::from_utf8(slice::from_raw_parts(p, l)).unwrap_or("")
        });
    }
    out
}

#[inline]
fn call_has_ext(cb: SkiaRsGlHasExtCb, ctx: *const c_void, ext: &str) -> bool {
    let Some(f) = cb else {
        return false;
    };
    let bytes = ext.as_bytes();
    if bytes.len() < 128 {
        let mut buf = [0u8; 128];
        buf[..bytes.len()].copy_from_slice(bytes);
        unsafe { f(ctx, buf.as_ptr() as *const c_char) }
    } else {
        let mut v = Vec::with_capacity(bytes.len() + 1);
        v.extend_from_slice(bytes);
        v.push(0);
        unsafe { f(ctx, v.as_ptr() as *const c_char) }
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
        return glc::GR_GL_INVALID_VER;
    }
    util::gl_get_version_from_string(cstr_or_empty(version_str))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gl_core_get_driver_info(
    standard: u32,
    procs: *const SkiaRsGlCoreProcs,
    iface: *const c_void,
    has_nv_path_rendering: bool,
    has_webgl_debug_renderer_info: bool,
    is_android: bool,
) -> SkiaRsGlDriverInfo {
    if procs.is_null() || iface.is_null() {
        return SkiaRsGlDriverInfo::default();
    }
    let p = &*procs;
    let version = gl_get_str(p, iface, glc::GR_GL_VERSION);
    let slversion = gl_get_str(p, iface, glc::GR_GL_SHADING_LANGUAGE_VERSION);
    let renderer = gl_get_str(p, iface, glc::GR_GL_RENDERER);
    let vendor = gl_get_str(p, iface, glc::GR_GL_VENDOR);
    let (webgl_vendor, webgl_renderer) =
        if has_webgl_debug_renderer_info && renderer.contains("WebGL") {
            (
                gl_get_str(p, iface, glc::GR_UNMASKED_VENDOR_WEBGL),
                gl_get_str(p, iface, glc::GR_UNMASKED_RENDERER_WEBGL),
            )
        } else {
            ("", "")
        };
    util::gl_get_driver_info(
        GrGLStandard::from_u32(standard),
        version,
        slversion,
        renderer,
        vendor,
        has_nv_path_rendering,
        has_webgl_debug_renderer_info,
        webgl_vendor,
        webgl_renderer,
        is_android,
    )
    .into()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gl_core_get_glsl_generation(
    info: *const SkiaRsGlDriverInfo,
    out_gen: *mut u32,
) -> bool {
    if info.is_null() || out_gen.is_null() {
        return false;
    }
    match util::gl_get_glsl_generation(&(*info).to_core()) {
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
pub extern "C" fn skia_rs_ganesh_gl_core_sampler_state_default() -> SkiaRsGlSamplerOverriddenState {
    SamplerOverriddenState::new_default()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_core_sampler_state_invalidated(
) -> SkiaRsGlSamplerOverriddenState {
    SamplerOverriddenState::invalidated()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_core_nonsampler_state_default() -> SkiaRsGlNonsamplerState {
    NonsamplerState::new_default()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_core_nonsampler_state_invalidated() -> SkiaRsGlNonsamplerState {
    NonsamplerState::invalidated()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_core_texture_spec_to_surface_info(
    spec: SkiaRsGlTextureSpecFields,
    sample_count: u32,
    level_count: u32,
    is_protected: bool,
) -> SkiaRsGlSurfaceInfoFields {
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
    cb: SkiaRsGlEmitExtCb,
    ctx: *mut c_void,
) {
    let Some(emit) = cb else {
        return;
    };
    if input.is_null() {
        return;
    }
    let mut parsed = Vec::new();
    extensions::parse_space_sep_strings(cstr_or_empty(input), &mut parsed);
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
    match extensions::find_extension_sorted(&list, cstr_or_empty(ext)) {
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
    match extensions::find_extension_insert_pos(&list, cstr_or_empty(ext)) {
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
    has_ext_cb: SkiaRsGlHasExtCb,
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
    has_ext_cb: SkiaRsGlHasExtCb,
    has_ext_ctx: *const c_void,
    present_mask: *const u64,
) -> bool {
    if present_mask.is_null() {
        return false;
    }
    let m = slice::from_raw_parts(present_mask, 4);
    let has_ext = |e: &str| call_has_ext(has_ext_cb, has_ext_ctx, e);
    interface::validate_gl_interface(
        GrGLStandard::from_u32(standard),
        extensions_initialized,
        gl_ver,
        has_ext,
        &[m[0], m[1], m[2], m[3]],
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
    input: *const SkiaRsGlContextGlslAdjustInput,
    out_gen: *mut u32,
) -> bool {
    if input.is_null() || out_gen.is_null() {
        return false;
    }
    let i = &*input;
    let core_in = ContextGlslAdjustInput {
        driver_info: i.driver_info.to_core(),
        standard: i.standard,
        disable_driver_correctness_workarounds: i.disable_driver_correctness_workarounds,
        prefer_external_images_over_es3: i.prefer_external_images_over_es3,
        is_android: i.is_android,
        android_api_version: i.android_api_version,
        has_ext_oes_egl_image_external: i.has_ext_oes_egl_image_external,
        has_ext_oes_egl_image_external_essl3: i.has_ext_oes_egl_image_external_essl3,
    };
    match context::resolve_context_glsl_generation(&core_in) {
        Some(gen) => {
            *out_gen = gen as u32;
            true
        }
        None => false,
    }
}

// ============================================================================
// 6. Caps (`GrGLCaps.cpp`) — Direct GL Querying + Resolution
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
pub unsafe extern "C" fn skia_rs_ganesh_gl_core_caps_is_float_fp32(
    procs: *const SkiaRsGlCoreProcs,
    iface: *const c_void,
    standard: u32,
    version: u32,
    has_arb_es2_compat: bool,
    precision: u32,
) -> bool {
    if procs.is_null() || iface.is_null() {
        return true;
    }
    query_is_float_fp32(
        &*procs,
        iface,
        GrGLStandard::from_u32(standard),
        version,
        has_arb_es2_compat,
        precision,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_core_caps_offset_alignment_for_transfer_buffer(
    external_type: u32,
) -> usize {
    caps::offset_alignment_for_transfer_buffer(external_type)
}

/// Queries all OpenGL/GLES caps directly via `procs` + `iface`, resolves `GrGLCaps`,
/// and emits `program_binary_formats` (tag=0xFFFF) + per-format sample counts (tag=0..24)
/// through `emit_i32_cb`.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gl_core_caps_init_and_resolve(
    opts: *const SkiaRsGlCapsInitOptions,
    procs: *const SkiaRsGlCoreProcs,
    iface: *const c_void,
    has_ext_cb: SkiaRsGlHasExtCb,
    has_ext_ctx: *const c_void,
    emit_i32_cb: SkiaRsGlEmitI32SliceCb,
    emit_ctx: *mut c_void,
    out: *mut SkiaRsGlCapsResolved,
) {
    if opts.is_null() || procs.is_null() || iface.is_null() || out.is_null() {
        return;
    }
    let o = &*opts;
    let p = &*procs;
    let has_ext = |e: &str| call_has_ext(has_ext_cb, has_ext_ctx, e);
    let standard = GrGLStandard::from_u32(o.driver_info.standard);
    let version = o.driver_info.version;

    // Exact original GrGLCaps::init GL query order:
    let mut max_frag_raw = 0i32;
    let mut profile_mask = 0i32;
    if standard.is_gl() {
        max_frag_raw = gl_get_int(p, iface, glc::GR_GL_MAX_FRAGMENT_UNIFORM_COMPONENTS);
        if version >= glc::gl_ver(3, 2) {
            profile_mask = gl_get_int(p, iface, glc::GR_GL_CONTEXT_PROFILE_MASK);
        }
    } else if standard.is_gles() || standard.is_webgl() {
        max_frag_raw = gl_get_int(p, iface, glc::GR_GL_MAX_FRAGMENT_UNIFORM_VECTORS);
    }

    let max_vertex_attribs = gl_get_int(p, iface, glc::GR_GL_MAX_VERTEX_ATTRIBS);
    let context_flags = if has_ext("GL_EXT_protected_textures") {
        gl_get_int(p, iface, glc::GR_GL_CONTEXT_FLAGS)
    } else {
        0
    };

    let has_arb_es2 = has_ext("GL_ARB_ES2_compatibility");
    let high_fp32 =
        query_is_float_fp32(p, iface, standard, version, has_arb_es2, glc::GR_GL_HIGH_FLOAT);
    let medium_fp32 = query_is_float_fp32(
        p,
        iface,
        standard,
        version,
        has_arb_es2,
        glc::GR_GL_MEDIUM_FLOAT,
    );

    let max_tex_units = gl_get_int(p, iface, glc::GR_GL_MAX_TEXTURE_IMAGE_UNITS);
    let client_arrays =
        if (standard.is_gl() || standard.is_gles()) && has_ext("GL_ANGLE_client_arrays") {
            gl_get_int(p, iface, glc::GR_GL_CLIENT_ARRAYS_ANGLE)
        } else {
            glc::GR_GL_TRUE as i32
        };

    let max_aniso = if caps::should_query_aniso(standard, version, &has_ext) {
        gl_get_float(p, iface, glc::GR_GL_MAX_TEXTURE_MAX_ANISOTROPY)
    } else {
        1.0
    };

    let max_tex_size = gl_get_int(p, iface, glc::GR_GL_MAX_TEXTURE_SIZE);
    let max_rb_size = gl_get_int(p, iface, glc::GR_GL_MAX_RENDERBUFFER_SIZE);
    let max_win_rects = if has_ext("GL_EXT_window_rectangles") {
        gl_get_int(p, iface, glc::GR_GL_MAX_WINDOW_RECTANGLES)
    } else {
        0
    };

    let mut num_prog_bin = 0i32;
    if caps::should_query_program_binary(standard, version, &has_ext) {
        num_prog_bin = gl_get_int(p, iface, glc::GR_GL_NUM_PROGRAM_BINARY_FORMATS);
        if num_prog_bin > 0 {
            let mut fmts = vec![0i32; num_prog_bin as usize];
            if let Some(f) = p.get_integerv {
                f(iface, glc::GR_GL_PROGRAM_BINARY_FORMATS, fmts.as_mut_ptr());
            }
            if let Some(emit) = emit_i32_cb {
                emit(emit_ctx, 0xFFFF, fmts.as_ptr(), fmts.len());
            }
        }
    }

    let inp = GlCapsInitInput {
        driver_info: o.driver_info.to_core(),
        glsl_generation: o.glsl_generation,
        max_fragment_uniform_raw: max_frag_raw,
        context_profile_mask: profile_mask,
        max_vertex_attributes: max_vertex_attribs,
        context_flags,
        max_texture_image_units: max_tex_units,
        client_arrays_enabled: client_arrays,
        max_texture_max_anisotropy: max_aniso,
        max_texture_size: max_tex_size,
        max_renderbuffer_size: max_rb_size,
        max_window_rectangles: max_win_rects,
        num_program_binary_formats: num_prog_bin,
        high_float_is_fp32: high_fp32,
        medium_float_is_fp32: medium_fp32,
        has_start_and_end_tiling_funcs: o.has_start_and_end_tiling_funcs,
        initial_buffer_map_threshold: o.initial_buffer_map_threshold,
        avoid_stencil_buffers: o.avoid_stencil_buffers,
        disable_driver_correctness_workarounds: o.disable_driver_correctness_workarounds,
        do_manual_mipmapping_option: o.do_manual_mipmapping_option,
        always_use_tex_storage_when_available: o.always_use_tex_storage_when_available,
        allow_msaa_on_new_intel: o.allow_msaa_on_new_intel,
        wb_pack_parameters_workaround_with_pack_buffer: o
            .wb_pack_parameters_workaround_with_pack_buffer,
        wb_disable_discard_framebuffer: o.wb_disable_discard_framebuffer,
        wb_gl_clear_broken: o.wb_gl_clear_broken,
        wb_disallow_large_instanced_draw: o.wb_disallow_large_instanced_draw,
        wb_disable_blend_equation_advanced: o.wb_disable_blend_equation_advanced,
        is_android: o.is_android,
        android_api_at_least_26: o.android_api_at_least_26,
        is_android_framework: o.is_android_framework,
        is_mac: o.is_mac,
        is_mac_tsan: o.is_mac_tsan,
        is_ios: o.is_ios,
        is_win: o.is_win,
    };

    let resolved = caps::resolve_gl_caps(&inp, &has_ext);
    let ms_fbo_type = resolved.ms_fbo_type;
    let mut format_flags = [0u32; 25];
    let mut rb_formats = [0u32; 25];
    for i in 0..25 {
        format_flags[i] = resolved.format_table[i].flags;
        rb_formats[i] = resolved.format_table[i].internal_format_for_renderbuffer;
    }
    ptr::write(out, resolved);

    // Query and emit per-format sample counts immediately
    query_and_emit_sample_counts(
        p,
        iface,
        standard,
        version,
        ms_fbo_type,
        o.is_ios_simulator,
        &format_flags,
        &rb_formats,
        has_ext_cb,
        has_ext_ctx,
        emit_i32_cb,
        emit_ctx,
    );
}

unsafe fn query_and_emit_sample_counts(
    p: &SkiaRsGlCoreProcs,
    iface: *const c_void,
    standard: GrGLStandard,
    version: u32,
    ms_fbo_type: u32,
    is_ios_simulator: bool,
    format_flags: &[u32; 25],
    rb_formats: &[u32; 25],
    has_ext_cb: SkiaRsGlHasExtCb,
    has_ext_ctx: *const c_void,
    emit_i32_cb: SkiaRsGlEmitI32SliceCb,
    emit_ctx: *mut c_void,
) {
    let max_sample_cnt = if ms_fbo_type == MSFBO_ES_IMG_MS_TO_TEXTURE {
        gl_get_int(p, iface, glc::GR_GL_MAX_SAMPLES_IMG)
    } else if ms_fbo_type != MSFBO_NONE {
        gl_get_int(p, iface, glc::GR_GL_MAX_SAMPLES)
    } else {
        1
    };

    let has_ext = |e: &str| call_has_ext(has_ext_cb, has_ext_ctx, e);
    let use_ifmt = caps::should_query_internalformat_sample_counts(standard, version, has_ext);

    let mut raw_counts = Vec::new();
    for i in 0..25 {
        raw_counts.clear();
        let flags = format_flags[i];
        if (flags & FORMAT_FLAG_FBO_COLOR_ATTACHMENT_WITH_MSAA) != 0 && use_ifmt {
            let mut count = 0i32;
            if let Some(f) = p.get_internalformativ {
                f(
                    iface,
                    glc::GR_GL_RENDERBUFFER,
                    rb_formats[i],
                    glc::GR_GL_NUM_SAMPLE_COUNTS,
                    1,
                    &mut count,
                );
                if count > 0 {
                    raw_counts.resize(count as usize, 0);
                    f(
                        iface,
                        glc::GR_GL_RENDERBUFFER,
                        rb_formats[i],
                        glc::GR_GL_SAMPLES,
                        count,
                        raw_counts.as_mut_ptr(),
                    );
                }
            }
        }
        let result = caps::compute_format_sample_counts(
            flags,
            use_ifmt,
            ms_fbo_type,
            max_sample_cnt,
            is_ios_simulator,
            &raw_counts,
        );
        if let Some(emit) = emit_i32_cb {
            emit(emit_ctx, i as u32, result.as_ptr(), result.len());
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gl_core_caps_setup_sample_counts(
    procs: *const SkiaRsGlCoreProcs,
    iface: *const c_void,
    standard: u32,
    version: u32,
    ms_fbo_type: u32,
    is_ios_simulator: bool,
    format_flags: *const u32,
    rb_formats: *const u32,
    has_ext_cb: SkiaRsGlHasExtCb,
    has_ext_ctx: *const c_void,
    emit_i32_cb: SkiaRsGlEmitI32SliceCb,
    emit_ctx: *mut c_void,
) {
    if procs.is_null() || iface.is_null() || format_flags.is_null() || rb_formats.is_null() {
        return;
    }
    let mut ff = [0u32; 25];
    let mut rb = [0u32; 25];
    ff.copy_from_slice(slice::from_raw_parts(format_flags, 25));
    rb.copy_from_slice(slice::from_raw_parts(rb_formats, 25));
    query_and_emit_sample_counts(
        &*procs,
        iface,
        GrGLStandard::from_u32(standard),
        version,
        ms_fbo_type,
        is_ios_simulator,
        &ff,
        &rb,
        has_ext_cb,
        has_ext_ctx,
        emit_i32_cb,
        emit_ctx,
    );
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
) -> SkiaRsGlDstCopyRestrictions {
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
    entries: *const SkiaRsGlExternalIoEntry,
    count: usize,
) -> SkiaRsGlSupportedReadWrite {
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
    entries: *const SkiaRsGlExternalIoEntry,
    count: usize,
) -> SkiaRsGlSupportedReadWrite {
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
    out: *mut SkiaRsGlTestingCombination,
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
