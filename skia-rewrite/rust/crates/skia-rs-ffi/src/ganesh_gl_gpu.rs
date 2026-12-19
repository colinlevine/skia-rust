//! C++/Rust FFI exports for Phase 4A Module P4.17 (`skia-rs-ganesh-gl-gpu`).
//!
//! Direct `GrGLInterface::fFunctions` function-pointer execution via opaque [`SkiaRsGlExecutor`],
//! delegating all GL hardware state tracking and decision logic to the `#![forbid(unsafe_code)]`
//! crate `skia_rs_ganesh_gl_gpu`.

use core::ffi::{c_char, c_void, CStr};
use core::ptr;
use core::slice;

use skia_rs_ganesh_gl_gpu::builders;
use skia_rs_ganesh_gl_gpu::executor::{
    GlDriver, GlGpuCapsConfig, GlGpuExecutor, GlStencilDesc,
};
use skia_rs_ganesh_gl_gpu::gl_constants::{
    self as glc, filter_to_gl_mag_filter, GlFormat, GpuBufferType, IRect, LoadOp, NativeRect,
    RegenerateMipmapType, ResolveDirection, SamplerFilter, StoreOp, SurfaceOrigin, TextureType,
    TransferBufferType,
};
use skia_rs_ganesh_gl_gpu::gpu_state::{
    self, CopyAsDrawXforms, CopySurfacePlan, ManualMipmapPostLevels, NonsamplerStateData,
    SamplerOverriddenStateData, SubmitToGpuPlan,
};
use skia_rs_ganesh_gl_gpu::ops_render_pass::{
    self, BindBuffersPlan, DrawIndexedIndirectCommand, DrawIndexedPlan, DrawIndirectCommand,
    DrawInstancedFlags, RebaseVertexPlan,
};
use skia_rs_ganesh_gl_gpu::programs::{self, RtStateUpdatePlan};
use skia_rs_ganesh_gl_gpu::resources::{
    self, FinishCallbackCleanupPlan, RenderbufferStorageKind, RtResolveBindPlan,
};
use skia_rs_ganesh_gl_gpu::vertex_array::CachedAttribSlot;

// ============================================================================
// Public C ABI Aliases & Callback Types
// ============================================================================

pub type SkiaRsGlCapsConfig = GlGpuCapsConfig;
pub type SkiaRsGlStencilDesc = GlStencilDesc;
pub type SkiaRsGlIRect = IRect;
pub type SkiaRsGlNativeRect = NativeRect;
pub type SkiaRsGlSamplerState = SamplerOverriddenStateData;
pub type SkiaRsGlNonsamplerState = NonsamplerStateData;
pub type SkiaRsGlCachedAttribSlot = CachedAttribSlot;
pub type SkiaRsGlBindBuffersPlan = BindBuffersPlan;
pub type SkiaRsGlRebaseVertexPlan = RebaseVertexPlan;
pub type SkiaRsGlDrawIndexedPlan = DrawIndexedPlan;
pub type SkiaRsGlDrawInstancedFlags = DrawInstancedFlags;
pub type SkiaRsGlCopySurfacePlan = CopySurfacePlan;
pub type SkiaRsGlCopyAsDrawXforms = CopyAsDrawXforms;
pub type SkiaRsGlSubmitToGpuPlan = SubmitToGpuPlan;
pub type SkiaRsGlManualMipmapPostLevels = ManualMipmapPostLevels;
pub type SkiaRsGlCStr = *const c_char;
pub type SkiaRsGlRtStateUpdatePlan = RtStateUpdatePlan;
pub type SkiaRsGlRtResolveBindPlan = RtResolveBindPlan;
pub type SkiaRsGlFinishCbCleanupPlan = FinishCallbackCleanupPlan;
pub type SkiaRsGlDrawIndirectCmd = DrawIndirectCommand;
pub type SkiaRsGlDrawIndexedIndirectCmd = DrawIndexedIndirectCommand;

pub type SkiaRsGlOnOomCb = Option<unsafe extern "C" fn(*mut c_void)>;
pub type SkiaRsGlCheckIfaceOomCb = Option<unsafe extern "C" fn(*const c_void) -> bool>;
pub type SkiaRsGlCompileErrCb =
    Option<unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char)>;

/// Complete table of raw GL function pointers wrapping `GrGLInterface::fFunctions`.
#[repr(C)]
#[derive(Copy, Clone)]
pub struct SkiaRsGlProcs {
    pub active_texture: Option<unsafe extern "C" fn(*const c_void, u32)>,
    pub bind_texture: Option<unsafe extern "C" fn(*const c_void, u32, u32)>,
    pub tex_parameteri: Option<unsafe extern "C" fn(*const c_void, u32, u32, i32)>,
    pub tex_parameterf: Option<unsafe extern "C" fn(*const c_void, u32, u32, f32)>,
    pub tex_parameterfv: Option<unsafe extern "C" fn(*const c_void, u32, u32, *const f32)>,
    pub tex_parameteriv: Option<unsafe extern "C" fn(*const c_void, u32, u32, *const i32)>,
    pub tex_image_2d: Option<unsafe extern "C" fn(*const c_void, u32, i32, i32, i32, i32, i32, u32, u32, *const c_void)>,
    pub tex_image_2d_noerr: Option<unsafe extern "C" fn(*const c_void, u32, i32, i32, i32, i32, i32, u32, u32, *const c_void)>,
    pub tex_storage_2d: Option<unsafe extern "C" fn(*const c_void, u32, i32, u32, i32, i32)>,
    pub tex_storage_2d_noerr: Option<unsafe extern "C" fn(*const c_void, u32, i32, u32, i32, i32)>,
    pub tex_sub_image_2d: Option<unsafe extern "C" fn(*const c_void, u32, i32, i32, i32, i32, i32, u32, u32, *const c_void)>,
    pub compressed_tex_image_2d: Option<unsafe extern "C" fn(*const c_void, u32, i32, u32, i32, i32, i32, i32, *const c_void)>,
    pub compressed_tex_image_2d_noerr: Option<unsafe extern "C" fn(*const c_void, u32, i32, u32, i32, i32, i32, i32, *const c_void)>,
    pub compressed_tex_sub_image_2d: Option<unsafe extern "C" fn(*const c_void, u32, i32, i32, i32, i32, i32, u32, i32, *const c_void)>,
    pub compressed_tex_sub_image_2d_noerr: Option<unsafe extern "C" fn(*const c_void, u32, i32, i32, i32, i32, i32, u32, i32, *const c_void)>,
    pub copy_tex_sub_image_2d: Option<unsafe extern "C" fn(*const c_void, u32, i32, i32, i32, i32, i32, i32, i32)>,
    pub clear_tex_image: Option<unsafe extern "C" fn(*const c_void, u32, i32, u32, u32, *const c_void)>,
    pub generate_mipmap: Option<unsafe extern "C" fn(*const c_void, u32)>,
    pub gen_textures: Option<unsafe extern "C" fn(*const c_void, i32, *mut u32)>,
    pub delete_textures: Option<unsafe extern "C" fn(*const c_void, i32, *const u32)>,
    pub is_texture: Option<unsafe extern "C" fn(*const c_void, u32) -> u8>,

    pub pixel_storei: Option<unsafe extern "C" fn(*const c_void, u32, i32)>,
    pub read_pixels: Option<unsafe extern "C" fn(*const c_void, i32, i32, i32, i32, u32, u32, *mut c_void)>,

    pub viewport: Option<unsafe extern "C" fn(*const c_void, i32, i32, i32, i32)>,
    pub scissor: Option<unsafe extern "C" fn(*const c_void, i32, i32, i32, i32)>,
    pub window_rectangles: Option<unsafe extern "C" fn(*const c_void, u32, i32, *const i32)>,
    pub enable: Option<unsafe extern "C" fn(*const c_void, u32)>,
    pub disable: Option<unsafe extern "C" fn(*const c_void, u32)>,
    pub blend_equation: Option<unsafe extern "C" fn(*const c_void, u32)>,
    pub blend_func: Option<unsafe extern "C" fn(*const c_void, u32, u32)>,
    pub blend_color: Option<unsafe extern "C" fn(*const c_void, f32, f32, f32, f32)>,
    pub color_mask: Option<unsafe extern "C" fn(*const c_void, u8, u8, u8, u8)>,
    pub depth_mask: Option<unsafe extern "C" fn(*const c_void, u8)>,
    pub front_face: Option<unsafe extern "C" fn(*const c_void, u32)>,
    pub line_width: Option<unsafe extern "C" fn(*const c_void, f32)>,
    pub polygon_mode: Option<unsafe extern "C" fn(*const c_void, u32, u32)>,

    pub stencil_func: Option<unsafe extern "C" fn(*const c_void, u32, i32, u32)>,
    pub stencil_func_separate: Option<unsafe extern "C" fn(*const c_void, u32, u32, i32, u32)>,
    pub stencil_mask: Option<unsafe extern "C" fn(*const c_void, u32)>,
    pub stencil_mask_separate: Option<unsafe extern "C" fn(*const c_void, u32, u32)>,
    pub stencil_op: Option<unsafe extern "C" fn(*const c_void, u32, u32, u32)>,
    pub stencil_op_separate: Option<unsafe extern "C" fn(*const c_void, u32, u32, u32, u32)>,

    pub gen_framebuffers: Option<unsafe extern "C" fn(*const c_void, i32, *mut u32)>,
    pub delete_framebuffers: Option<unsafe extern "C" fn(*const c_void, i32, *const u32)>,
    pub bind_framebuffer: Option<unsafe extern "C" fn(*const c_void, u32, u32)>,
    pub framebuffer_texture_2d: Option<unsafe extern "C" fn(*const c_void, u32, u32, u32, u32, i32)>,
    pub framebuffer_texture_2d_multisample: Option<unsafe extern "C" fn(*const c_void, u32, u32, u32, u32, i32, i32)>,
    pub framebuffer_renderbuffer: Option<unsafe extern "C" fn(*const c_void, u32, u32, u32, u32)>,
    pub check_framebuffer_status: Option<unsafe extern "C" fn(*const c_void, u32) -> u32>,
    pub blit_framebuffer: Option<unsafe extern "C" fn(*const c_void, i32, i32, i32, i32, i32, i32, i32, i32, u32, u32)>,
    pub resolve_multisample_framebuffer: Option<unsafe extern "C" fn(*const c_void)>,
    pub invalidate_framebuffer: Option<unsafe extern "C" fn(*const c_void, u32, i32, *const u32)>,
    pub discard_framebuffer: Option<unsafe extern "C" fn(*const c_void, u32, i32, *const u32)>,
    pub start_tiling: Option<unsafe extern "C" fn(*const c_void, u32, u32, u32, u32, u32)>,
    pub end_tiling: Option<unsafe extern "C" fn(*const c_void, u32)>,

    pub clear: Option<unsafe extern "C" fn(*const c_void, u32)>,
    pub clear_color: Option<unsafe extern "C" fn(*const c_void, f32, f32, f32, f32)>,
    pub clear_stencil: Option<unsafe extern "C" fn(*const c_void, i32)>,

    pub gen_renderbuffers: Option<unsafe extern "C" fn(*const c_void, i32, *mut u32)>,
    pub delete_renderbuffers: Option<unsafe extern "C" fn(*const c_void, i32, *const u32)>,
    pub bind_renderbuffer: Option<unsafe extern "C" fn(*const c_void, u32, u32)>,
    pub renderbuffer_storage: Option<unsafe extern "C" fn(*const c_void, u32, u32, i32, i32)>,
    pub renderbuffer_storage_noerr: Option<unsafe extern "C" fn(*const c_void, u32, u32, i32, i32)>,
    pub renderbuffer_storage_msaa: Option<unsafe extern "C" fn(*const c_void, u32, i32, u32, i32, i32)>,
    pub renderbuffer_storage_msaa_noerr: Option<unsafe extern "C" fn(*const c_void, u32, i32, u32, i32, i32)>,
    pub renderbuffer_storage_msaa_apple: Option<unsafe extern "C" fn(*const c_void, u32, i32, u32, i32, i32)>,
    pub renderbuffer_storage_msaa_apple_noerr: Option<unsafe extern "C" fn(*const c_void, u32, i32, u32, i32, i32)>,
    pub renderbuffer_storage_msaa_ext: Option<unsafe extern "C" fn(*const c_void, u32, i32, u32, i32, i32)>,
    pub renderbuffer_storage_msaa_ext_noerr: Option<unsafe extern "C" fn(*const c_void, u32, i32, u32, i32, i32)>,

    pub gen_buffers: Option<unsafe extern "C" fn(*const c_void, i32, *mut u32)>,
    pub delete_buffers: Option<unsafe extern "C" fn(*const c_void, i32, *const u32)>,
    pub bind_buffer: Option<unsafe extern "C" fn(*const c_void, u32, u32)>,
    pub buffer_data: Option<unsafe extern "C" fn(*const c_void, u32, isize, *const c_void, u32)>,
    pub buffer_data_noerr: Option<unsafe extern "C" fn(*const c_void, u32, isize, *const c_void, u32)>,
    pub buffer_sub_data: Option<unsafe extern "C" fn(*const c_void, u32, isize, isize, *const c_void)>,
    pub copy_buffer_sub_data: Option<unsafe extern "C" fn(*const c_void, u32, u32, isize, isize, isize)>,
    pub invalidate_buffer_data: Option<unsafe extern "C" fn(*const c_void, u32)>,
    pub map_buffer: Option<unsafe extern "C" fn(*const c_void, u32, u32) -> *mut c_void>,
    pub map_buffer_range: Option<unsafe extern "C" fn(*const c_void, u32, isize, isize, u32) -> *mut c_void>,
    pub map_buffer_sub_data: Option<unsafe extern "C" fn(*const c_void, u32, isize, isize, u32) -> *mut c_void>,
    pub unmap_buffer: Option<unsafe extern "C" fn(*const c_void, u32) -> u8>,
    pub unmap_buffer_sub_data: Option<unsafe extern "C" fn(*const c_void, *const c_void)>,

    pub enable_vertex_attrib_array: Option<unsafe extern "C" fn(*const c_void, u32)>,
    pub disable_vertex_attrib_array: Option<unsafe extern "C" fn(*const c_void, u32)>,
    pub vertex_attrib_pointer: Option<unsafe extern "C" fn(*const c_void, u32, i32, u32, u8, i32, *const c_void)>,
    pub vertex_attrib_i_pointer: Option<unsafe extern "C" fn(*const c_void, u32, i32, u32, i32, *const c_void)>,
    pub vertex_attrib_divisor: Option<unsafe extern "C" fn(*const c_void, u32, u32)>,

    pub draw_arrays: Option<unsafe extern "C" fn(*const c_void, u32, i32, i32)>,
    pub draw_elements: Option<unsafe extern "C" fn(*const c_void, u32, i32, u32, *const c_void)>,
    pub draw_range_elements: Option<unsafe extern "C" fn(*const c_void, u32, u32, u32, i32, u32, *const c_void)>,
    pub draw_arrays_instanced: Option<unsafe extern "C" fn(*const c_void, u32, i32, i32, i32)>,
    pub draw_elements_instanced: Option<unsafe extern "C" fn(*const c_void, u32, i32, u32, *const c_void, i32)>,
    pub draw_arrays_instanced_base_instance: Option<unsafe extern "C" fn(*const c_void, u32, i32, i32, i32, u32)>,
    pub draw_elements_instanced_base_vertex_base_instance: Option<unsafe extern "C" fn(*const c_void, u32, i32, u32, *const c_void, i32, i32, u32)>,
    pub draw_arrays_indirect: Option<unsafe extern "C" fn(*const c_void, u32, *const c_void)>,
    pub draw_elements_indirect: Option<unsafe extern "C" fn(*const c_void, u32, u32, *const c_void)>,
    pub multi_draw_arrays_indirect: Option<unsafe extern "C" fn(*const c_void, u32, *const c_void, i32, i32)>,
    pub multi_draw_elements_indirect: Option<unsafe extern "C" fn(*const c_void, u32, u32, *const c_void, i32, i32)>,
    pub multi_draw_arrays_instanced_base_instance: Option<unsafe extern "C" fn(*const c_void, u32, *const i32, *const i32, *const i32, *const u32, i32)>,
    pub multi_draw_elements_instanced_base_vertex_base_instance: Option<unsafe extern "C" fn(*const c_void, u32, *const i32, u32, *const c_void, *const i32, *const i32, *const u32, i32)>,

    pub use_program: Option<unsafe extern "C" fn(*const c_void, u32)>,
    pub create_program: Option<unsafe extern "C" fn(*const c_void) -> u32>,
    pub delete_program: Option<unsafe extern "C" fn(*const c_void, u32)>,
    pub link_program: Option<unsafe extern "C" fn(*const c_void, u32)>,
    pub get_programiv: Option<unsafe extern "C" fn(*const c_void, u32, u32, *mut i32)>,
    pub get_program_info_log: Option<unsafe extern "C" fn(*const c_void, u32, i32, *mut i32, *mut c_char)>,
    pub get_program_binary: Option<unsafe extern "C" fn(*const c_void, u32, i32, *mut i32, *mut u32, *mut c_void)>,
    pub program_binary: Option<unsafe extern "C" fn(*const c_void, u32, u32, *mut c_void, i32)>,
    pub program_parameteri: Option<unsafe extern "C" fn(*const c_void, u32, u32, i32)>,
    pub bind_attrib_location: Option<unsafe extern "C" fn(*const c_void, u32, u32, *const c_char)>,
    pub bind_frag_data_location: Option<unsafe extern "C" fn(*const c_void, u32, u32, *const c_char)>,
    pub bind_frag_data_location_indexed: Option<unsafe extern "C" fn(*const c_void, u32, u32, u32, *const c_char)>,
    pub bind_uniform_location: Option<unsafe extern "C" fn(*const c_void, u32, i32, *const c_char)>,
    pub get_uniform_location: Option<unsafe extern "C" fn(*const c_void, u32, *const c_char) -> i32>,

    pub create_shader: Option<unsafe extern "C" fn(*const c_void, u32) -> u32>,
    pub shader_source: Option<unsafe extern "C" fn(*const c_void, u32, i32, *const c_void, *const i32)>,
    pub compile_shader: Option<unsafe extern "C" fn(*const c_void, u32)>,
    pub get_shaderiv: Option<unsafe extern "C" fn(*const c_void, u32, u32, *mut i32)>,
    pub get_shader_info_log: Option<unsafe extern "C" fn(*const c_void, u32, i32, *mut i32, *mut c_char)>,
    pub attach_shader: Option<unsafe extern "C" fn(*const c_void, u32, u32)>,
    pub delete_shader: Option<unsafe extern "C" fn(*const c_void, u32)>,

    pub uniform1i: Option<unsafe extern "C" fn(*const c_void, i32, i32)>,
    pub uniform1iv: Option<unsafe extern "C" fn(*const c_void, i32, i32, *const i32)>,
    pub uniform1f: Option<unsafe extern "C" fn(*const c_void, i32, f32)>,
    pub uniform1fv: Option<unsafe extern "C" fn(*const c_void, i32, i32, *const f32)>,
    pub uniform2i: Option<unsafe extern "C" fn(*const c_void, i32, i32, i32)>,
    pub uniform2iv: Option<unsafe extern "C" fn(*const c_void, i32, i32, *const i32)>,
    pub uniform2f: Option<unsafe extern "C" fn(*const c_void, i32, f32, f32)>,
    pub uniform2fv: Option<unsafe extern "C" fn(*const c_void, i32, i32, *const f32)>,
    pub uniform3i: Option<unsafe extern "C" fn(*const c_void, i32, i32, i32, i32)>,
    pub uniform3iv: Option<unsafe extern "C" fn(*const c_void, i32, i32, *const i32)>,
    pub uniform3f: Option<unsafe extern "C" fn(*const c_void, i32, f32, f32, f32)>,
    pub uniform3fv: Option<unsafe extern "C" fn(*const c_void, i32, i32, *const f32)>,
    pub uniform4i: Option<unsafe extern "C" fn(*const c_void, i32, i32, i32, i32, i32)>,
    pub uniform4iv: Option<unsafe extern "C" fn(*const c_void, i32, i32, *const i32)>,
    pub uniform4f: Option<unsafe extern "C" fn(*const c_void, i32, f32, f32, f32, f32)>,
    pub uniform4fv: Option<unsafe extern "C" fn(*const c_void, i32, i32, *const f32)>,
    pub uniform_matrix2fv: Option<unsafe extern "C" fn(*const c_void, i32, i32, u8, *const f32)>,
    pub uniform_matrix3fv: Option<unsafe extern "C" fn(*const c_void, i32, i32, u8, *const f32)>,
    pub uniform_matrix4fv: Option<unsafe extern "C" fn(*const c_void, i32, i32, u8, *const f32)>,

    pub gen_samplers: Option<unsafe extern "C" fn(*const c_void, i32, *mut u32)>,
    pub delete_samplers: Option<unsafe extern "C" fn(*const c_void, i32, *const u32)>,
    pub bind_sampler: Option<unsafe extern "C" fn(*const c_void, u32, u32)>,
    pub sampler_parameteri: Option<unsafe extern "C" fn(*const c_void, u32, u32, i32)>,
    pub sampler_parameterf: Option<unsafe extern "C" fn(*const c_void, u32, u32, f32)>,

    pub texture_barrier: Option<unsafe extern "C" fn(*const c_void)>,
    pub blend_barrier: Option<unsafe extern "C" fn(*const c_void)>,
    pub flush: Option<unsafe extern "C" fn(*const c_void)>,
    pub finish: Option<unsafe extern "C" fn(*const c_void)>,
    pub get_error: Option<unsafe extern "C" fn(*const c_void) -> u32>,
    pub get_integerv: Option<unsafe extern "C" fn(*const c_void, u32, *mut i32)>,

    pub fence_sync: Option<unsafe extern "C" fn(*const c_void, u32, u32) -> *mut c_void>,
    pub client_wait_sync: Option<unsafe extern "C" fn(*const c_void, *mut c_void, u32, u64) -> u32>,
    pub wait_sync: Option<unsafe extern "C" fn(*const c_void, *mut c_void, u32, u64)>,
    pub delete_sync: Option<unsafe extern "C" fn(*const c_void, *mut c_void)>,
    pub gen_fences: Option<unsafe extern "C" fn(*const c_void, i32, *mut u32)>,
    pub set_fence: Option<unsafe extern "C" fn(*const c_void, u32, u32)>,
    pub test_fence: Option<unsafe extern "C" fn(*const c_void, u32) -> u8>,
    pub delete_fences: Option<unsafe extern "C" fn(*const c_void, i32, *const u32)>,

    pub gen_queries: Option<unsafe extern "C" fn(*const c_void, i32, *mut u32)>,
    pub delete_queries: Option<unsafe extern "C" fn(*const c_void, i32, *const u32)>,
    pub begin_query: Option<unsafe extern "C" fn(*const c_void, u32, u32)>,
    pub end_query: Option<unsafe extern "C" fn(*const c_void, u32)>,
    pub get_query_object_uiv: Option<unsafe extern "C" fn(*const c_void, u32, u32, *mut u32)>,
    pub get_query_object_ui64v: Option<unsafe extern "C" fn(*const c_void, u32, u32, *mut u64)>,

    pub object_label: Option<unsafe extern "C" fn(*const c_void, u32, u32, i32, *const c_char)>,
}

// ============================================================================
// FfiGlDriver — Unsafe Implementation of Safe `GlDriver` Trait
// ============================================================================

struct FfiGlDriver {
    iface: *const c_void,
    procs: SkiaRsGlProcs,
    gpu_ctx: *mut c_void,
    on_oom: SkiaRsGlOnOomCb,
    check_iface_oom: SkiaRsGlCheckIfaceOomCb,
}

macro_rules! call_proc {
    ($self:expr, $field:ident $(, $arg:expr)*) => {{
        if let Some(f) = $self.procs.$field {
            unsafe { f($self.iface $(, $arg)*) }
        }
    }};
}

impl GlDriver for FfiGlDriver {
    fn active_texture(&mut self, t: u32) { call_proc!(self, active_texture, t); }
    fn bind_texture(&mut self, t: u32, id: u32) { call_proc!(self, bind_texture, t, id); }
    fn tex_parameteri(&mut self, t: u32, p: u32, v: i32) { call_proc!(self, tex_parameteri, t, p, v); }
    fn tex_parameterf(&mut self, t: u32, p: u32, v: f32) { call_proc!(self, tex_parameterf, t, p, v); }
    fn tex_parameterfv(&mut self, t: u32, p: u32, v: &[f32; 4]) { call_proc!(self, tex_parameterfv, t, p, v.as_ptr()); }
    fn tex_parameteriv(&mut self, t: u32, p: u32, v: &[i32; 4]) { call_proc!(self, tex_parameteriv, t, p, v.as_ptr()); }
    fn tex_image_2d_null(&mut self, t: u32, lv: i32, ifmt: i32, w: i32, h: i32, fmt: u32, ty: u32, ce: bool) {
        if ce { call_proc!(self, tex_image_2d, t, lv, ifmt, w, h, 0, fmt, ty, ptr::null()); }
        else { call_proc!(self, tex_image_2d_noerr, t, lv, ifmt, w, h, 0, fmt, ty, ptr::null()); }
    }
    fn tex_storage_2d(&mut self, t: u32, lvs: i32, ifmt: u32, w: i32, h: i32, ce: bool) {
        if ce { call_proc!(self, tex_storage_2d, t, lvs, ifmt, w, h); }
        else { call_proc!(self, tex_storage_2d_noerr, t, lvs, ifmt, w, h); }
    }
    fn tex_sub_image_2d_addr(&mut self, t: u32, lv: i32, x: i32, y: i32, w: i32, h: i32, fmt: u32, ty: u32, addr: usize) {
        call_proc!(self, tex_sub_image_2d, t, lv, x, y, w, h, fmt, ty, addr as *const c_void);
    }
    fn compressed_tex_image_2d_addr(&mut self, t: u32, lv: i32, ifmt: u32, w: i32, h: i32, sz: i32, addr: usize, ce: bool) {
        if ce { call_proc!(self, compressed_tex_image_2d, t, lv, ifmt, w, h, 0, sz, addr as *const c_void); }
        else { call_proc!(self, compressed_tex_image_2d_noerr, t, lv, ifmt, w, h, 0, sz, addr as *const c_void); }
    }
    fn compressed_tex_sub_image_2d_addr(&mut self, t: u32, lv: i32, x: i32, y: i32, w: i32, h: i32, fmt: u32, sz: i32, addr: usize, ce: bool) {
        if ce { call_proc!(self, compressed_tex_sub_image_2d, t, lv, x, y, w, h, fmt, sz, addr as *const c_void); }
        else { call_proc!(self, compressed_tex_sub_image_2d_noerr, t, lv, x, y, w, h, fmt, sz, addr as *const c_void); }
    }
    fn copy_tex_sub_image_2d(&mut self, t: u32, lv: i32, xo: i32, yo: i32, x: i32, y: i32, w: i32, h: i32) {
        call_proc!(self, copy_tex_sub_image_2d, t, lv, xo, yo, x, y, w, h);
    }
    fn clear_tex_image_null(&mut self, tex: u32, lv: i32, fmt: u32, ty: u32) {
        call_proc!(self, clear_tex_image, tex, lv, fmt, ty, ptr::null());
    }
    fn generate_mipmap(&mut self, t: u32) { call_proc!(self, generate_mipmap, t); }
    fn gen_textures(&mut self) -> u32 { let mut id = 0; call_proc!(self, gen_textures, 1, &mut id); id }
    fn delete_textures(&mut self, id: u32) { call_proc!(self, delete_textures, 1, &id); }
    fn is_texture(&mut self, id: u32) -> bool { self.procs.is_texture.map_or(false, |f| unsafe { f(self.iface, id) != 0 }) }

    fn pixel_storei(&mut self, p: u32, v: i32) { call_proc!(self, pixel_storei, p, v); }
    fn read_pixels_addr(&mut self, x: i32, y: i32, w: i32, h: i32, fmt: u32, ty: u32, addr: usize) {
        call_proc!(self, read_pixels, x, y, w, h, fmt, ty, addr as *mut c_void);
    }
    fn viewport(&mut self, x: i32, y: i32, w: i32, h: i32) { call_proc!(self, viewport, x, y, w, h); }
    fn scissor(&mut self, x: i32, y: i32, w: i32, h: i32) { call_proc!(self, scissor, x, y, w, h); }
    fn window_rectangles(&mut self, mode: u32, rects: &[NativeRect]) {
        let p = if rects.is_empty() { ptr::null() } else { rects.as_ptr() as *const i32 };
        call_proc!(self, window_rectangles, mode, rects.len() as i32, p);
    }
    fn enable(&mut self, c: u32) { call_proc!(self, enable, c); }
    fn disable(&mut self, c: u32) { call_proc!(self, disable, c); }
    fn blend_equation(&mut self, m: u32) { call_proc!(self, blend_equation, m); }
    fn blend_func(&mut self, s: u32, d: u32) { call_proc!(self, blend_func, s, d); }
    fn blend_color(&mut self, r: f32, g: f32, b: f32, a: f32) { call_proc!(self, blend_color, r, g, b, a); }
    fn color_mask(&mut self, r: bool, g: bool, b: bool, a: bool) {
        call_proc!(self, color_mask, r as u8, g as u8, b as u8, a as u8);
    }
    fn depth_mask(&mut self, flag: bool) { call_proc!(self, depth_mask, flag as u8); }
    fn front_face(&mut self, m: u32) { call_proc!(self, front_face, m); }
    fn line_width(&mut self, w: f32) { call_proc!(self, line_width, w); }
    fn polygon_mode(&mut self, f: u32, m: u32) { call_proc!(self, polygon_mode, f, m); }

    fn stencil_func(&mut self, f: u32, r: i32, m: u32) { call_proc!(self, stencil_func, f, r, m); }
    fn stencil_func_separate(&mut self, face: u32, f: u32, r: i32, m: u32) { call_proc!(self, stencil_func_separate, face, f, r, m); }
    fn stencil_mask(&mut self, m: u32) { call_proc!(self, stencil_mask, m); }
    fn stencil_mask_separate(&mut self, face: u32, m: u32) { call_proc!(self, stencil_mask_separate, face, m); }
    fn stencil_op(&mut self, f: u32, zf: u32, zp: u32) { call_proc!(self, stencil_op, f, zf, zp); }
    fn stencil_op_separate(&mut self, face: u32, f: u32, zf: u32, zp: u32) { call_proc!(self, stencil_op_separate, face, f, zf, zp); }

    fn gen_framebuffers(&mut self) -> u32 { let mut id = 0; call_proc!(self, gen_framebuffers, 1, &mut id); id }
    fn delete_framebuffers(&mut self, id: u32) { call_proc!(self, delete_framebuffers, 1, &id); }
    fn bind_framebuffer(&mut self, t: u32, id: u32) { call_proc!(self, bind_framebuffer, t, id); }
    fn framebuffer_texture_2d(&mut self, t: u32, a: u32, tt: u32, tex: u32, lv: i32) { call_proc!(self, framebuffer_texture_2d, t, a, tt, tex, lv); }
    fn framebuffer_texture_2d_multisample(&mut self, t: u32, a: u32, tt: u32, tex: u32, lv: i32, s: i32) { call_proc!(self, framebuffer_texture_2d_multisample, t, a, tt, tex, lv, s); }
    fn framebuffer_renderbuffer(&mut self, t: u32, a: u32, rt: u32, rb: u32) { call_proc!(self, framebuffer_renderbuffer, t, a, rt, rb); }
    fn check_framebuffer_status(&mut self, t: u32) -> u32 { self.procs.check_framebuffer_status.map_or(0, |f| unsafe { f(self.iface, t) }) }
    fn blit_framebuffer(&mut self, sx0: i32, sy0: i32, sx1: i32, sy1: i32, dx0: i32, dy0: i32, dx1: i32, dy1: i32, m: u32, flt: u32) {
        call_proc!(self, blit_framebuffer, sx0, sy0, sx1, sy1, dx0, dy0, dx1, dy1, m, flt);
    }
    fn resolve_multisample_framebuffer(&mut self) { call_proc!(self, resolve_multisample_framebuffer); }
    fn invalidate_framebuffer(&mut self, t: u32, atts: &[u32]) { call_proc!(self, invalidate_framebuffer, t, atts.len() as i32, atts.as_ptr()); }
    fn discard_framebuffer(&mut self, t: u32, atts: &[u32]) { call_proc!(self, discard_framebuffer, t, atts.len() as i32, atts.as_ptr()); }
    fn start_tiling(&mut self, x: u32, y: u32, w: u32, h: u32, m: u32) { call_proc!(self, start_tiling, x, y, w, h, m); }
    fn end_tiling(&mut self, m: u32) { call_proc!(self, end_tiling, m); }

    fn clear(&mut self, m: u32) { call_proc!(self, clear, m); }
    fn clear_color(&mut self, r: f32, g: f32, b: f32, a: f32) { call_proc!(self, clear_color, r, g, b, a); }
    fn clear_stencil(&mut self, s: i32) { call_proc!(self, clear_stencil, s); }

    fn gen_renderbuffers(&mut self) -> u32 { let mut id = 0; call_proc!(self, gen_renderbuffers, 1, &mut id); id }
    fn delete_renderbuffers(&mut self, id: u32) { call_proc!(self, delete_renderbuffers, 1, &id); }
    fn bind_renderbuffer(&mut self, t: u32, id: u32) { call_proc!(self, bind_renderbuffer, t, id); }
    fn renderbuffer_storage(&mut self, t: u32, fmt: u32, w: i32, h: i32, ce: bool) {
        if ce { call_proc!(self, renderbuffer_storage, t, fmt, w, h); }
        else { call_proc!(self, renderbuffer_storage_noerr, t, fmt, w, h); }
    }
    fn renderbuffer_storage_msaa(&mut self, kind: RenderbufferStorageKind, t: u32, s: i32, fmt: u32, w: i32, h: i32, ce: bool) {
        match (kind, ce) {
            (RenderbufferStorageKind::StandardMsaa, true) => call_proc!(self, renderbuffer_storage_msaa, t, s, fmt, w, h),
            (RenderbufferStorageKind::StandardMsaa, false) => call_proc!(self, renderbuffer_storage_msaa_noerr, t, s, fmt, w, h),
            (RenderbufferStorageKind::AppleMsaa, true) => call_proc!(self, renderbuffer_storage_msaa_apple, t, s, fmt, w, h),
            (RenderbufferStorageKind::AppleMsaa, false) => call_proc!(self, renderbuffer_storage_msaa_apple_noerr, t, s, fmt, w, h),
            (RenderbufferStorageKind::ExtMsaa, true) => call_proc!(self, renderbuffer_storage_msaa_ext, t, s, fmt, w, h),
            (RenderbufferStorageKind::ExtMsaa, false) => call_proc!(self, renderbuffer_storage_msaa_ext_noerr, t, s, fmt, w, h),
            _ => {}
        }
    }

    fn gen_buffers(&mut self) -> u32 { let mut id = 0; call_proc!(self, gen_buffers, 1, &mut id); id }
    fn delete_buffers(&mut self, id: u32) { call_proc!(self, delete_buffers, 1, &id); }
    fn bind_buffer(&mut self, t: u32, id: u32) { call_proc!(self, bind_buffer, t, id); }
    fn buffer_data_null(&mut self, t: u32, sz: isize, u: u32, ce: bool) {
        if ce { call_proc!(self, buffer_data, t, sz, ptr::null(), u); }
        else { call_proc!(self, buffer_data_noerr, t, sz, ptr::null(), u); }
    }
    fn buffer_sub_data_addr(&mut self, t: u32, off: isize, sz: isize, addr: usize) { call_proc!(self, buffer_sub_data, t, off, sz, addr as *const c_void); }
    fn copy_buffer_sub_data(&mut self, rt: u32, wt: u32, ro: isize, wo: isize, sz: isize) { call_proc!(self, copy_buffer_sub_data, rt, wt, ro, wo, sz); }
    fn invalidate_buffer_data(&mut self, id: u32) { call_proc!(self, invalidate_buffer_data, id); }
    fn map_buffer(&mut self, t: u32, a: u32) -> usize { self.procs.map_buffer.map_or(0, |f| unsafe { f(self.iface, t, a) as usize }) }
    fn map_buffer_range(&mut self, t: u32, o: isize, l: isize, a: u32) -> usize { self.procs.map_buffer_range.map_or(0, |f| unsafe { f(self.iface, t, o, l, a) as usize }) }
    fn map_buffer_sub_data(&mut self, t: u32, o: isize, s: isize, a: u32) -> usize { self.procs.map_buffer_sub_data.map_or(0, |f| unsafe { f(self.iface, t, o, s, a) as usize }) }
    fn unmap_buffer(&mut self, t: u32) { let _ = self.procs.unmap_buffer.map(|f| unsafe { f(self.iface, t) }); }
    fn unmap_buffer_sub_data(&mut self, p: usize) { call_proc!(self, unmap_buffer_sub_data, p as *const c_void); }

    fn enable_vertex_attrib_array(&mut self, i: u32) { call_proc!(self, enable_vertex_attrib_array, i); }
    fn disable_vertex_attrib_array(&mut self, i: u32) { call_proc!(self, disable_vertex_attrib_array, i); }
    fn vertex_attrib_pointer(&mut self, i: u32, sz: i32, ty: u32, n: bool, st: i32, off: usize) {
        call_proc!(self, vertex_attrib_pointer, i, sz, ty, n as u8, st, off as *const c_void);
    }
    fn vertex_attrib_i_pointer(&mut self, i: u32, sz: i32, ty: u32, st: i32, off: usize) {
        call_proc!(self, vertex_attrib_i_pointer, i, sz, ty, st, off as *const c_void);
    }
    fn vertex_attrib_divisor(&mut self, i: u32, d: u32) { call_proc!(self, vertex_attrib_divisor, i, d); }

    fn draw_arrays(&mut self, m: u32, f: i32, c: i32) { call_proc!(self, draw_arrays, m, f, c); }
    fn draw_elements(&mut self, m: u32, c: i32, t: u32, idx: usize) { call_proc!(self, draw_elements, m, c, t, idx as *const c_void); }
    fn draw_range_elements(&mut self, m: u32, s: u32, e: u32, c: i32, t: u32, idx: usize) { call_proc!(self, draw_range_elements, m, s, e, c, t, idx as *const c_void); }
    fn draw_arrays_instanced(&mut self, m: u32, f: i32, c: i32, pc: i32) { call_proc!(self, draw_arrays_instanced, m, f, c, pc); }
    fn draw_elements_instanced(&mut self, m: u32, c: i32, t: u32, idx: usize, pc: i32) { call_proc!(self, draw_elements_instanced, m, c, t, idx as *const c_void, pc); }
    fn draw_arrays_instanced_base_instance(&mut self, m: u32, f: i32, c: i32, ic: i32, bi: u32) { call_proc!(self, draw_arrays_instanced_base_instance, m, f, c, ic, bi); }
    fn draw_elements_instanced_base_vertex_base_instance(&mut self, m: u32, c: i32, t: u32, idx: usize, ic: i32, bv: i32, bi: u32) {
        call_proc!(self, draw_elements_instanced_base_vertex_base_instance, m, c, t, idx as *const c_void, ic, bv, bi);
    }
    fn draw_arrays_indirect(&mut self, m: u32, a: usize) { call_proc!(self, draw_arrays_indirect, m, a as *const c_void); }
    fn draw_elements_indirect(&mut self, m: u32, t: u32, a: usize) { call_proc!(self, draw_elements_indirect, m, t, a as *const c_void); }
    fn multi_draw_arrays_indirect(&mut self, m: u32, a: usize, dc: i32, st: i32) { call_proc!(self, multi_draw_arrays_indirect, m, a as *const c_void, dc, st); }
    fn multi_draw_elements_indirect(&mut self, m: u32, t: u32, a: usize, dc: i32, st: i32) { call_proc!(self, multi_draw_elements_indirect, m, t, a as *const c_void, dc, st); }
    fn multi_draw_arrays_instanced_base_instance(&mut self, m: u32, f: &[i32], c: &[i32], ic: &[i32], bi: &[u32]) {
        call_proc!(self, multi_draw_arrays_instanced_base_instance, m, f.as_ptr(), c.as_ptr(), ic.as_ptr(), bi.as_ptr(), f.len() as i32);
    }
    fn multi_draw_elements_instanced_base_vertex_base_instance(&mut self, m: u32, c: &[i32], t: u32, idx: &[usize], ic: &[i32], bv: &[i32], bi: &[u32]) {
        call_proc!(self, multi_draw_elements_instanced_base_vertex_base_instance, m, c.as_ptr(), t, idx.as_ptr() as *const c_void, ic.as_ptr(), bv.as_ptr(), bi.as_ptr(), c.len() as i32);
    }

    fn use_program(&mut self, id: u32) { call_proc!(self, use_program, id); }
    fn delete_program(&mut self, id: u32) { call_proc!(self, delete_program, id); }
    fn delete_shader(&mut self, id: u32) { call_proc!(self, delete_shader, id); }

    fn gen_samplers(&mut self) -> u32 { let mut id = 0; call_proc!(self, gen_samplers, 1, &mut id); id }
    fn delete_samplers(&mut self, id: u32) { call_proc!(self, delete_samplers, 1, &id); }
    fn bind_sampler(&mut self, u: u32, id: u32) { call_proc!(self, bind_sampler, u, id); }
    fn sampler_parameteri(&mut self, s: u32, p: u32, v: i32) { call_proc!(self, sampler_parameteri, s, p, v); }
    fn sampler_parameterf(&mut self, s: u32, p: u32, v: f32) { call_proc!(self, sampler_parameterf, s, p, v); }

    fn texture_barrier(&mut self) { call_proc!(self, texture_barrier); }
    fn blend_barrier(&mut self) { call_proc!(self, blend_barrier); }
    fn flush(&mut self) { call_proc!(self, flush); }
    fn finish(&mut self) { call_proc!(self, finish); }
    fn get_error(&mut self) -> u32 { self.procs.get_error.map_or(0, |f| unsafe { f(self.iface) }) }
    fn get_integerv(&mut self, p: u32) -> i32 { let mut v = 0; call_proc!(self, get_integerv, p, &mut v); v }

    fn fence_sync(&mut self, c: u32, fl: u32) -> usize { self.procs.fence_sync.map_or(0, |f| unsafe { f(self.iface, c, fl) as usize }) }
    fn client_wait_sync(&mut self, s: usize, fl: u32, t: u64) -> u32 { self.procs.client_wait_sync.map_or(0, |f| unsafe { f(self.iface, s as *mut c_void, fl, t) }) }
    fn wait_sync(&mut self, s: usize, fl: u32, t: u64) { call_proc!(self, wait_sync, s as *mut c_void, fl, t); }
    fn delete_sync(&mut self, s: usize) { call_proc!(self, delete_sync, s as *mut c_void); }
    fn gen_fences(&mut self) -> u32 { let mut id = 0; call_proc!(self, gen_fences, 1, &mut id); id }
    fn set_fence(&mut self, f: u32, c: u32) { call_proc!(self, set_fence, f, c); }
    fn test_fence(&mut self, id: u32) -> bool { self.procs.test_fence.map_or(false, |f| unsafe { f(self.iface, id) != 0 }) }
    fn delete_fences(&mut self, id: u32) { call_proc!(self, delete_fences, 1, &id); }

    fn gen_queries(&mut self) -> u32 { let mut id = 0; call_proc!(self, gen_queries, 1, &mut id); id }
    fn delete_queries(&mut self, id: u32) { call_proc!(self, delete_queries, 1, &id); }
    fn begin_query(&mut self, t: u32, id: u32) { call_proc!(self, begin_query, t, id); }
    fn end_query(&mut self, t: u32) { call_proc!(self, end_query, t); }
    fn get_query_object_uiv(&mut self, id: u32, p: u32) -> u32 { let mut v = 0; call_proc!(self, get_query_object_uiv, id, p, &mut v); v }
    fn get_query_object_ui64v(&mut self, id: u32, p: u32) -> u64 { let mut v = 0; call_proc!(self, get_query_object_ui64v, id, p, &mut v); v }

    fn object_label(&mut self, id_ty: u32, name: u32, label: &str) {
        if let Some(f) = self.procs.object_label {
            let mut buf = Vec::with_capacity(label.len() + 1);
            buf.extend_from_slice(label.as_bytes());
            buf.push(0);
            unsafe { f(self.iface, id_ty, name, -1, buf.as_ptr() as *const c_char); }
        }
    }
    fn check_and_reset_iface_oom(&mut self) -> bool { self.check_iface_oom.map_or(false, |f| unsafe { f(self.iface) }) }
    fn notify_oom(&mut self) { if let Some(f) = self.on_oom { unsafe { f(self.gpu_ctx); } } }
}

/// Opaque Rust-owned GL execution & hardware-state handle stored on `GrGLGpu`.
pub struct SkiaRsGlExecutor {
    exec: GlGpuExecutor,
    drv: FfiGlDriver,
}

#[inline]
unsafe fn cstr_opt<'a>(p: *const c_char) -> Option<&'a str> {
    if p.is_null() { None } else { CStr::from_ptr(p).to_str().ok() }
}

// ============================================================================
// 1. Executor Lifecycle & Direct GL State / Command Execution
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_executor_new(
    iface: *const c_void,
    procs: *const SkiaRsGlProcs,
    caps: *const SkiaRsGlCapsConfig,
    gpu_ctx: *mut c_void,
    on_oom: SkiaRsGlOnOomCb,
    check_iface_oom: SkiaRsGlCheckIfaceOomCb,
) -> *mut SkiaRsGlExecutor {
    if iface.is_null() || procs.is_null() || caps.is_null() {
        return ptr::null_mut();
    }
    Box::into_raw(Box::new(SkiaRsGlExecutor {
        exec: GlGpuExecutor::new(*caps),
        drv: FfiGlDriver { iface, procs: *procs, gpu_ctx, on_oom, check_iface_oom },
    }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_executor_destroy(h: *mut SkiaRsGlExecutor) {
    if !h.is_null() { drop(Box::from_raw(h)); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_cleanup_or_abandon(h: *mut SkiaRsGlExecutor, cleanup: bool) {
    if let Some(s) = h.as_mut() { s.exec.cleanup_or_abandon(&mut s.drv, cleanup); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_reset_context(h: *mut SkiaRsGlExecutor, reset_bits: u32) {
    if let Some(s) = h.as_mut() { s.exec.reset_context(&mut s.drv, reset_bits); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_reset_timestamp(h: *const SkiaRsGlExecutor) -> u64 {
    h.as_ref().map_or(0, |s| s.exec.reset_timestamp())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_flush_program_id(h: *mut SkiaRsGlExecutor, id: u32) {
    if let Some(s) = h.as_mut() { s.exec.flush_program_id(&mut s.drv, id); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_flush_color_write(h: *mut SkiaRsGlExecutor, write_color: bool) {
    if let Some(s) = h.as_mut() { s.exec.flush_color_write(&mut s.drv, write_color); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_is_writing_to_color(h: *const SkiaRsGlExecutor) -> bool {
    h.as_ref().map_or(false, |s| s.exec.is_writing_to_color())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_flush_clear_color(h: *mut SkiaRsGlExecutor, rgba: *const f32) {
    if let Some(s) = h.as_mut() {
        if !rgba.is_null() {
            let c = slice::from_raw_parts(rgba, 4);
            s.exec.flush_clear_color(&mut s.drv, [c[0], c[1], c[2], c[3]]);
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_flush_scissor_test(h: *mut SkiaRsGlExecutor, enabled: bool) {
    if let Some(s) = h.as_mut() { s.exec.flush_scissor_test(&mut s.drv, enabled); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_flush_scissor_rect(h: *mut SkiaRsGlExecutor, rect: SkiaRsGlIRect, rt_h: i32, origin: i32) {
    if let Some(s) = h.as_mut() { s.exec.flush_scissor_rect(&mut s.drv, rect, rt_h, SurfaceOrigin::from_i32(origin)); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_flush_scissor(
    h: *mut SkiaRsGlExecutor,
    enabled: bool,
    rect: SkiaRsGlIRect,
    rt_h: i32,
    origin: i32,
) {
    if let Some(s) = h.as_mut() {
        s.exec.flush_scissor(&mut s.drv, enabled, rect, rt_h, SurfaceOrigin::from_i32(origin));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_bind_pipeline_bounds_and_scissor(
    h: *mut SkiaRsGlExecutor,
    rt_w: i32,
    rt_h: i32,
    origin: i32,
    has_dst_read_bounds: bool,
    dst_read_bounds: SkiaRsGlIRect,
    flush_scissor_now: bool,
) -> SkiaRsGlIRect {
    if let Some(s) = h.as_mut() {
        s.exec.bind_pipeline_bounds_and_scissor(
            &mut s.drv,
            rt_w,
            rt_h,
            SurfaceOrigin::from_i32(origin),
            has_dst_read_bounds,
            dst_read_bounds,
            flush_scissor_now,
        )
    } else {
        ops_render_pass::compute_pipeline_bounds(rt_w, rt_h, has_dst_read_bounds, dst_read_bounds)
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_flush_viewport(h: *mut SkiaRsGlExecutor, rect: SkiaRsGlIRect, rt_h: i32, origin: i32) {
    if let Some(s) = h.as_mut() { s.exec.flush_viewport(&mut s.drv, rect, rt_h, SurfaceOrigin::from_i32(origin)); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_flush_window_rectangles(
    h: *mut SkiaRsGlExecutor, origin: i32, rt_w: i32, rt_h: i32, is_exclusive: bool,
    rects: *const SkiaRsGlIRect, count: usize,
) {
    if let Some(s) = h.as_mut() {
        let sl = if count == 0 || rects.is_null() { &[] } else { slice::from_raw_parts(rects, count) };
        s.exec.flush_window_rectangles(&mut s.drv, SurfaceOrigin::from_i32(origin), rt_w, rt_h, is_exclusive, sl);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_disable_window_rectangles(h: *mut SkiaRsGlExecutor) {
    if let Some(s) = h.as_mut() { s.exec.disable_window_rectangles(&mut s.drv); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_flush_framebuffer_srgb(h: *mut SkiaRsGlExecutor, enable: bool) {
    if let Some(s) = h.as_mut() { s.exec.flush_framebuffer_srgb(&mut s.drv, enable); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_flush_conservative_raster(h: *mut SkiaRsGlExecutor, enable: bool) {
    if let Some(s) = h.as_mut() { s.exec.flush_conservative_raster(&mut s.drv, enable); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_flush_wireframe(h: *mut SkiaRsGlExecutor, enable: bool) {
    if let Some(s) = h.as_mut() { s.exec.flush_wireframe(&mut s.drv, enable); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_flush_stencil(h: *mut SkiaRsGlExecutor, desc: *const SkiaRsGlStencilDesc, origin: i32) {
    if let (Some(s), Some(d)) = (h.as_mut(), desc.as_ref()) { s.exec.flush_stencil(&mut s.drv, d, origin); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_disable_stencil(h: *mut SkiaRsGlExecutor) {
    if let Some(s) = h.as_mut() { s.exec.disable_stencil(&mut s.drv); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_flush_blend_and_color_write(
    h: *mut SkiaRsGlExecutor, eq: u8, src: u8, dst: u8, bc: *const f32, writes_color: bool, swizzle_key: u16,
) {
    if let Some(s) = h.as_mut() {
        let c = if bc.is_null() { [0.0; 4] } else { let sl = slice::from_raw_parts(bc, 4); [sl[0], sl[1], sl[2], sl[3]] };
        s.exec.flush_blend_and_color_write(&mut s.drv, eq, src, dst, c, writes_color, swizzle_key);
    }
}

/// Fused per-draw GL state flush for `GrGLGpu::flushGLState()`.
/// Returns `true` if C++ still needs to bind the render target (`flushRenderTarget`).
#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gl_gpu_flush_draw_state(
    h: *mut SkiaRsGlExecutor,
    program_id: u32,
    blend_eq: u8,
    blend_src: u8,
    blend_dst: u8,
    blend_const: *const f32,
    writes_color: bool,
    swizzle_key: u16,
    stencil_desc: *const SkiaRsGlStencilDesc,
    origin: i32,
    rt_w: i32,
    rt_h: i32,
    win_is_exclusive: bool,
    win_rects: *const SkiaRsGlIRect,
    win_count: usize,
    conservative_raster: bool,
    wireframe: bool,
    rt_uid: u32,
    use_msaa_fbo: bool,
    rt_must_rebind: bool,
    srgb_write_control: bool,
    is_format_srgb: bool,
) -> bool {
    let Some(s) = h.as_mut() else {
        return true;
    };
    let bc = if blend_const.is_null() {
        [0.0; 4]
    } else {
        let sl = slice::from_raw_parts(blend_const, 4);
        [sl[0], sl[1], sl[2], sl[3]]
    };
    let default_stencil = SkiaRsGlStencilDesc::default();
    let sd = stencil_desc.as_ref().unwrap_or(&default_stencil);
    let rects = if win_count == 0 || win_rects.is_null() {
        &[]
    } else {
        slice::from_raw_parts(win_rects, win_count)
    };
    s.exec.flush_draw_state(
        &mut s.drv,
        program_id,
        blend_eq,
        blend_src,
        blend_dst,
        bc,
        writes_color,
        swizzle_key,
        sd,
        origin,
        rt_w,
        rt_h,
        win_is_exclusive,
        rects,
        conservative_raster,
        wireframe,
        rt_uid,
        use_msaa_fbo,
        rt_must_rebind,
        srgb_write_control,
        is_format_srgb,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_set_texture_unit(h: *mut SkiaRsGlExecutor, unit: i32) {
    if let Some(s) = h.as_mut() { s.exec.set_texture_unit(&mut s.drv, unit); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_bind_texture_to_scratch_unit(h: *mut SkiaRsGlExecutor, target: u32, tex_id: u32) {
    if let Some(s) = h.as_mut() { s.exec.bind_texture_to_scratch_unit(&mut s.drv, target, tex_id); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_reset_texture_bindings(h: *mut SkiaRsGlExecutor) {
    if let Some(s) = h.as_mut() { s.exec.reset_texture_bindings(&mut s.drv); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_bind_texture(
    h: *mut SkiaRsGlExecutor, unit: i32, target: u32, tex_gl_id: u32, tex_uid: u32,
    filter: u32, mipmap_mode: u32, wrap_x: u32, wrap_y: u32, max_aniso: i32,
    tex_has_mipmaps: bool, tex_max_mipmap_level: i32, tex_is_external: bool,
    param_reset_ts: *mut u64, sampler_state: *mut SkiaRsGlSamplerState, nonsampler_state: *mut SkiaRsGlNonsamplerState,
) {
    if let (Some(s), Some(ts), Some(ss), Some(ns)) =
        (h.as_mut(), param_reset_ts.as_mut(), sampler_state.as_mut(), nonsampler_state.as_mut())
    {
        s.exec.bind_texture(
            &mut s.drv, unit, target, tex_gl_id, tex_uid, filter, mipmap_mode, wrap_x, wrap_y,
            max_aniso, tex_has_mipmaps, tex_max_mipmap_level, tex_is_external, ts, ss, ns,
        );
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_bind_buffer(
    h: *mut SkiaRsGlExecutor, buf_type: u32, is_cpu: bool, gl_id: u32, uid: u32,
) -> u32 {
    h.as_mut().map_or(0, |s| s.exec.bind_buffer(&mut s.drv, buf_type, is_cpu, gl_id, uid))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_unbind_xfer_buffer(h: *mut SkiaRsGlExecutor, buf_type: u32) {
    if let Some(s) = h.as_mut() { s.exec.unbind_xfer_buffer(&mut s.drv, buf_type); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_create_buffer(
    h: *mut SkiaRsGlExecutor, size: usize, intended_type: u32, access_pattern: u32, uid: u32,
    out_usage: *mut u32,
) -> u32 {
    let Some(s) = h.as_mut() else { return 0; };
    let (id, usage) = s.exec.create_buffer(&mut s.drv, size, intended_type, access_pattern, uid);
    if !out_usage.is_null() { *out_usage = usage; }
    id
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_delete_buffer(h: *mut SkiaRsGlExecutor, id: u32) {
    if let Some(s) = h.as_mut() { s.drv.delete_buffers(id); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_map_buffer(
    h: *mut SkiaRsGlExecutor, intended_type: u32, buf_id: u32, uid: u32, usage: u32, size: usize, map_type: u32,
) -> *mut c_void {
    h.as_mut().map_or(ptr::null_mut(), |s| {
        s.exec.map_buffer(&mut s.drv, intended_type, buf_id, uid, usage, size, map_type) as *mut c_void
    })
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_unmap_buffer(
    h: *mut SkiaRsGlExecutor, intended_type: u32, buf_id: u32, uid: u32, map_ptr: *const c_void,
) {
    if let Some(s) = h.as_mut() { s.exec.unmap_buffer(&mut s.drv, intended_type, buf_id, uid, map_ptr as usize); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_update_buffer_data(
    h: *mut SkiaRsGlExecutor, intended_type: u32, buf_id: u32, uid: u32, usage: u32,
    buf_size: usize, src: *const c_void, offset: usize, size: usize, preserve: bool,
) -> bool {
    h.as_mut().map_or(false, |s| {
        s.exec.update_buffer_data(&mut s.drv, intended_type, buf_id, uid, usage, buf_size, src as usize, offset, size, preserve)
    })
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_copy_buffer_sub_data(
    h: *mut SkiaRsGlExecutor, src_id: u32, src_uid: u32, src_off: usize,
    dst_id: u32, dst_uid: u32, dst_off: usize, size: usize,
) {
    if let Some(s) = h.as_mut() {
        s.exec.bind_buffer(&mut s.drv, GpuBufferType::XferCpuToGpu as u32, false, src_id, src_uid);
        s.exec.bind_buffer(&mut s.drv, GpuBufferType::XferGpuToCpu as u32, false, dst_id, dst_uid);
        s.drv.copy_buffer_sub_data(glc::GR_GL_PIXEL_UNPACK_BUFFER, glc::GR_GL_PIXEL_PACK_BUFFER, src_off as isize, dst_off as isize, size as isize);
    }
}

// ---- Framebuffers, RenderTargets, Attachments ----

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_invalidate_bound_rt(h: *mut SkiaRsGlExecutor) {
    if let Some(s) = h.as_mut() { s.exec.invalidate_bound_rt(); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_set_bound_rt(h: *mut SkiaRsGlExecutor, uid: u32, is_msaa: bool) {
    if let Some(s) = h.as_mut() { s.exec.set_bound_rt(uid, is_msaa); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_is_rt_bound(h: *const SkiaRsGlExecutor, uid: u32, is_msaa: bool) -> bool {
    h.as_ref().map_or(false, |s| s.exec.is_rt_bound(uid, is_msaa))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_bind_framebuffer(h: *mut SkiaRsGlExecutor, target: u32, fboid: u32) {
    if let Some(s) = h.as_mut() { s.exec.bind_framebuffer(&mut s.drv, target, fboid); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_delete_framebuffer(h: *mut SkiaRsGlExecutor, fboid: u32) {
    if let Some(s) = h.as_mut() { s.exec.delete_framebuffer(&mut s.drv, fboid); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_bind_temp_fbo_for_tex(
    h: *mut SkiaRsGlExecutor, is_src: bool, fbo_target: u32, tex_target: u32, tex_id: u32, mip_level: i32,
) {
    if let Some(s) = h.as_mut() { s.exec.bind_temp_fbo_for_tex(&mut s.drv, is_src, fbo_target, tex_target, tex_id, mip_level); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_unbind_temp_fbo(h: *mut SkiaRsGlExecutor, fbo_target: u32, tex_target: u32) {
    if let Some(s) = h.as_mut() {
        s.drv.framebuffer_texture_2d(fbo_target, glc::GR_GL_COLOR_ATTACHMENT0, tex_target, 0, 0);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_ensure_temp_dst_fbo(h: *mut SkiaRsGlExecutor) -> u32 {
    h.as_mut().map_or(0, |s| s.exec.ensure_temp_dst_fbo(&mut s.drv))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_rt_bind_internal(
    h: *mut SkiaRsGlExecutor, fbo_target: u32, single_fbo: u32, msaa_fbo: u32, use_msaa: bool,
    dmsaa_is_msaa: *mut bool, rt_num_samples: i32, internal_msaa_cnt: i32,
    tex_target: u32, tex_id: u32, needs_stencil_bind: *mut bool,
    has_stencil: bool, stencil_rb_id: u32, stencil_is_packed: bool,
) {
    if let (Some(s), Some(dm), Some(nsb)) = (h.as_mut(), dmsaa_is_msaa.as_mut(), needs_stencil_bind.as_mut()) {
        s.exec.rt_bind_internal(
            &mut s.drv, fbo_target, single_fbo, msaa_fbo, use_msaa, dm, rt_num_samples,
            internal_msaa_cnt, tex_target, tex_id, nsb, has_stencil, stencil_rb_id, stencil_is_packed,
        );
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_rt_release(
    h: *mut SkiaRsGlExecutor, is_borrowed: bool, single_fbo: u32, msaa_fbo: u32, ms_color_rb: u32,
) {
    if let Some(s) = h.as_mut() { s.exec.rt_release(&mut s.drv, is_borrowed, single_fbo, msaa_fbo, ms_color_rb); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_gen_and_bind_fbo(h: *mut SkiaRsGlExecutor) -> u32 {
    let Some(s) = h.as_mut() else { return 0; };
    let id = s.drv.gen_framebuffers();
    if id != 0 { s.exec.bind_framebuffer(&mut s.drv, glc::GR_GL_FRAMEBUFFER, id); }
    id
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_fbo_attach_rb(h: *mut SkiaRsGlExecutor, attachment: u32, rb_id: u32) {
    if let Some(s) = h.as_mut() {
        s.drv.framebuffer_renderbuffer(glc::GR_GL_FRAMEBUFFER, attachment, glc::GR_GL_RENDERBUFFER, rb_id);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_fbo_attach_tex2d(h: *mut SkiaRsGlExecutor, tex_target: u32, tex_id: u32, level: i32, samples: i32) {
    if let Some(s) = h.as_mut() {
        if samples <= 1 {
            s.drv.framebuffer_texture_2d(glc::GR_GL_FRAMEBUFFER, glc::GR_GL_COLOR_ATTACHMENT0, tex_target, tex_id, level);
        } else {
            s.drv.framebuffer_texture_2d_multisample(glc::GR_GL_FRAMEBUFFER, glc::GR_GL_COLOR_ATTACHMENT0, tex_target, tex_id, level, samples);
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_check_fbo_status(h: *mut SkiaRsGlExecutor, target: u32) -> u32 {
    h.as_mut().map_or(0, |s| s.drv.check_framebuffer_status(target))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_create_attachment_rb(
    h: *mut SkiaRsGlExecutor, is_stencil: bool, sample_cnt: i32, gl_fmt: u32, w: i32, h_px: i32,
) -> u32 {
    h.as_mut().map_or(0, |s| s.exec.create_attachment_rb(&mut s.drv, is_stencil, sample_cnt, gl_fmt, w, h_px))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_delete_renderbuffer(h: *mut SkiaRsGlExecutor, id: u32) {
    if let Some(s) = h.as_mut() { s.drv.delete_renderbuffers(id); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_renderbuffer_storage_msaa(
    h: *mut SkiaRsGlExecutor, sample_cnt: i32, fmt: u32, w: i32, h_px: i32,
) -> bool {
    h.as_mut().map_or(false, |s| s.exec.renderbuffer_storage_msaa(&mut s.drv, sample_cnt, fmt, w, h_px))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_create_rt_objects(
    h: *mut SkiaRsGlExecutor, gl_format: u32, tex_target: u32, tex_id: u32, w: i32, h_px: i32,
    sample_count: i32, color_rb_format: u32,
    out_single_fbo: *mut u32, out_msaa_fbo: *mut u32, out_ms_color_rb: *mut u32, out_total_samples: *mut i32,
) -> bool {
    if let (Some(s), Some(sf), Some(mf), Some(rb), Some(ts)) =
        (h.as_mut(), out_single_fbo.as_mut(), out_msaa_fbo.as_mut(), out_ms_color_rb.as_mut(), out_total_samples.as_mut())
    {
        s.exec.create_rt_objects(&mut s.drv, gl_format, tex_target, tex_id, w, h_px, sample_count, color_rb_format, sf, mf, rb, ts)
    } else {
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_probe_compatible_stencil_index(
    h: *mut SkiaRsGlExecutor, color_id: u32, stencil_enums: *const u32, stencil_packed: *const bool, count: usize,
) -> i32 {
    let Some(s) = h.as_mut() else { return -1; };
    let e = if count == 0 || stencil_enums.is_null() { &[] } else { slice::from_raw_parts(stencil_enums, count) };
    let p = if count == 0 || stencil_packed.is_null() { &[] } else { slice::from_raw_parts(stencil_packed, count) };
    s.exec.probe_compatible_stencil_index(&mut s.drv, color_id, e, p)
}

// ---- Texture Creation, Upload, Readback & Copy ----

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_create_texture(
    h: *mut SkiaRsGlExecutor, w: i32, h_px: i32, target: u32, is_renderable: bool, mip_levels: i32,
    is_protected: bool, internal_format: u32, use_tex_storage: bool, external_format: u32, external_type: u32,
    label_ptr: *const u8, label_len: usize, out_initial_state: *mut SkiaRsGlSamplerState,
) -> u32 {
    let Some(s) = h.as_mut() else { return 0; };
    let label = if label_ptr.is_null() || label_len == 0 { "" } else {
        core::str::from_utf8(slice::from_raw_parts(label_ptr, label_len)).unwrap_or("")
    };
    s.exec.create_texture(
        &mut s.drv, w, h_px, target, is_renderable, mip_levels, is_protected, internal_format,
        use_tex_storage, external_format, external_type, label, out_initial_state.as_mut(),
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_create_compressed_texture_2d(
    h: *mut SkiaRsGlExecutor, is_protected: bool, out_initial_state: *mut SkiaRsGlSamplerState,
) -> u32 {
    if let (Some(s), Some(out)) = (h.as_mut(), out_initial_state.as_mut()) {
        s.exec.create_compressed_texture_2d(&mut s.drv, is_protected, out)
    } else {
        0
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_upload_tex_data(
    h: *mut SkiaRsGlExecutor, target: u32, dst_rect: SkiaRsGlIRect,
    external_format: u32, external_type: u32, bpp: usize,
    pixel_addrs: *const usize, row_bytes: *const usize, mip_level_count: usize,
) {
    if let Some(s) = h.as_mut() {
        if !pixel_addrs.is_null() && !row_bytes.is_null() && mip_level_count > 0 {
            s.exec.upload_tex_data(
                &mut s.drv, target, dst_rect, external_format, external_type, bpp,
                slice::from_raw_parts(pixel_addrs, mip_level_count),
                slice::from_raw_parts(row_bytes, mip_level_count),
            );
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_upload_compressed_tex_data(
    h: *mut SkiaRsGlExecutor, target: u32, internal_format: u32, use_tex_storage: bool,
    w: i32, h_px: i32, data: *const c_void, level_sizes: *const usize, num_levels: usize,
) -> bool {
    let Some(s) = h.as_mut() else { return false; };
    if level_sizes.is_null() || num_levels == 0 { return false; }
    s.exec.upload_compressed_tex_data(
        &mut s.drv, target, internal_format, use_tex_storage, w, h_px,
        data as usize, slice::from_raw_parts(level_sizes, num_levels),
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_transfer_pixels_to(
    h: *mut SkiaRsGlExecutor, target: u32, tex_id: u32, buf_id: u32, buf_uid: u32,
    rect: SkiaRsGlIRect, offset: usize, row_bytes: usize, bpp: usize,
    external_format: u32, external_type: u32,
) {
    if let Some(s) = h.as_mut() {
        s.exec.bind_texture_to_scratch_unit(&mut s.drv, target, tex_id);
        s.exec.bind_buffer(&mut s.drv, GpuBufferType::XferCpuToGpu as u32, false, buf_id, buf_uid);
        let trim_rb = (rect.width() as usize) * bpp;
        let custom = trim_rb != row_bytes;
        if custom {
            s.drv.pixel_storei(glc::GR_GL_UNPACK_ROW_LENGTH, (row_bytes / bpp) as i32);
        }
        s.drv.pixel_storei(glc::GR_GL_UNPACK_ALIGNMENT, 1);
        s.drv.tex_sub_image_2d_addr(target, 0, rect.left, rect.top, rect.width(), rect.height(), external_format, external_type, offset);
        if custom {
            s.drv.pixel_storei(glc::GR_GL_UNPACK_ROW_LENGTH, 0);
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_clear_tex_image_levels(
    h: *mut SkiaRsGlExecutor, tex_id: u32, mip_count: i32, level_mask: u32, ext_fmt: u32, ext_ty: u32,
) {
    if let Some(s) = h.as_mut() {
        for i in 0..mip_count {
            if (level_mask & (1u32 << i)) != 0 {
                s.drv.clear_tex_image_null(tex_id, i, ext_fmt, ext_ty);
            }
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_delete_texture(h: *mut SkiaRsGlExecutor, id: u32) {
    if let Some(s) = h.as_mut() { s.drv.delete_textures(id); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_is_texture(h: *mut SkiaRsGlExecutor, id: u32) -> bool {
    h.as_mut().map_or(false, |s| s.drv.is_texture(id))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_generate_mipmap(h: *mut SkiaRsGlExecutor, target: u32, tex_id: u32) {
    if let Some(s) = h.as_mut() {
        s.exec.bind_texture_to_scratch_unit(&mut s.drv, target, tex_id);
        s.drv.generate_mipmap(target);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_tex_parameteri(h: *mut SkiaRsGlExecutor, target: u32, pname: u32, param: i32) {
    if let Some(s) = h.as_mut() { s.drv.tex_parameteri(target, pname, param); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_copy_tex_sub_image_2d(
    h: *mut SkiaRsGlExecutor, dst_target: u32, dst_tex_id: u32, dst_x: i32, dst_y: i32, src_rect: SkiaRsGlIRect,
) {
    if let Some(s) = h.as_mut() {
        s.exec.invalidate_bound_rt();
        s.exec.bind_texture_to_scratch_unit(&mut s.drv, dst_target, dst_tex_id);
        s.drv.copy_tex_sub_image_2d(dst_target, 0, dst_x, dst_y, src_rect.left, src_rect.top, src_rect.width(), src_rect.height());
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_blit_framebuffer_copy(
    h: *mut SkiaRsGlExecutor, src_rect: SkiaRsGlIRect, dst_rect: SkiaRsGlIRect, filter: u32,
) {
    if let Some(s) = h.as_mut() {
        s.exec.invalidate_bound_rt();
        s.exec.flush_scissor_test(&mut s.drv, false);
        s.exec.disable_window_rectangles(&mut s.drv);
        s.drv.blit_framebuffer(
            src_rect.left, src_rect.top, src_rect.right, src_rect.bottom,
            dst_rect.left, dst_rect.top, dst_rect.right, dst_rect.bottom,
            glc::GR_GL_COLOR_BUFFER_BIT, filter_to_gl_mag_filter(SamplerFilter::from_u32(filter)),
        );
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_read_pixels_exec(
    h: *mut SkiaRsGlExecutor, rect: SkiaRsGlIRect, row_width_px: i32, ext_fmt: u32, ext_ty: u32, dst: *mut c_void,
) {
    if let Some(s) = h.as_mut() { s.exec.read_pixels_exec(&mut s.drv, rect, row_width_px, ext_fmt, ext_ty, dst as usize); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_object_label(
    h: *mut SkiaRsGlExecutor, identifier: u32, name: u32, label_ptr: *const u8, label_len: usize,
) {
    if let Some(s) = h.as_mut() {
        if s.exec.caps.debug_support && !label_ptr.is_null() && label_len > 0 {
            if let Ok(lbl) = core::str::from_utf8(slice::from_raw_parts(label_ptr, label_len)) {
                let mut prefixed = String::with_capacity(6 + lbl.len());
                prefixed.push_str("_Skia_");
                prefixed.push_str(lbl);
                s.drv.object_label(identifier, name, &prefixed);
            }
        }
    }
}

// ---- Command Buffer, Clear, Resolve, VAO & Draw ----

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_begin_command_buffer(
    h: *mut SkiaRsGlExecutor, origin: i32, rt_h: i32, bounds: SkiaRsGlIRect,
    color_load_op: u32, clear_color: *const f32, stencil_load_op: u32, stencil_store_op: u32,
) -> bool {
    let Some(s) = h.as_mut() else { return false; };
    let cc = if clear_color.is_null() { [0.0; 4] } else { let c = slice::from_raw_parts(clear_color, 4); [c[0], c[1], c[2], c[3]] };
    s.exec.begin_command_buffer(&mut s.drv, SurfaceOrigin::from_i32(origin), rt_h, bounds, color_load_op, cc, stencil_load_op, stencil_store_op)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_end_command_buffer(
    h: *mut SkiaRsGlExecutor, rt_uid: u32, use_msaa: bool, is_fbo0: bool,
    color_store_op: u32, stencil_load_op: u32, stencil_store_op: u32,
) -> bool {
    h.as_mut().map_or(false, |s| {
        s.exec.end_command_buffer(&mut s.drv, rt_uid, use_msaa, is_fbo0, color_store_op, stencil_load_op, stencil_store_op)
    })
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_clear_color_pass(
    h: *mut SkiaRsGlExecutor, scissor_enabled: bool, scissor_rect: SkiaRsGlIRect, rt_h: i32, origin: i32, color: *const f32,
) {
    if let Some(s) = h.as_mut() {
        let cc = if color.is_null() { [0.0; 4] } else { let c = slice::from_raw_parts(color, 4); [c[0], c[1], c[2], c[3]] };
        s.exec.clear_color_pass(&mut s.drv, scissor_enabled, scissor_rect, rt_h, SurfaceOrigin::from_i32(origin), cc);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_clear_color_only(h: *mut SkiaRsGlExecutor) {
    if let Some(s) = h.as_mut() { s.drv.clear(glc::GR_GL_COLOR_BUFFER_BIT); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_clear_stencil_clip(
    h: *mut SkiaRsGlExecutor, scissor_enabled: bool, scissor_rect: SkiaRsGlIRect, rt_h: i32, origin: i32,
    stencil_bits: i32, inside_mask: bool,
) {
    if let Some(s) = h.as_mut() {
        s.exec.clear_stencil_clip(&mut s.drv, scissor_enabled, scissor_rect, rt_h, SurfaceOrigin::from_i32(origin), stencil_bits, inside_mask);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_resolve_render_fbos(
    h: *mut SkiaRsGlExecutor, resolve_rect: SkiaRsGlIRect, rt_h: i32, direction: u8,
    invalidate_read: bool, read_is_fbo0: bool, out_read_is_msaa: *mut bool, out_discard_att: *mut u32,
) -> bool {
    let Some(s) = h.as_mut() else { return false; };
    let (need_discard, is_msaa, att) = s.exec.resolve_render_fbos(&mut s.drv, resolve_rect, rt_h, direction, invalidate_read, read_is_fbo0);
    if !out_read_is_msaa.is_null() { *out_read_is_msaa = is_msaa; }
    if !out_discard_att.is_null() { *out_discard_att = att; }
    need_discard
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_discard_framebuffer_single(h: *mut SkiaRsGlExecutor, attachment: u32) {
    if let Some(s) = h.as_mut() { s.drv.discard_framebuffer(glc::GR_GL_FRAMEBUFFER, &[attachment]); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_prepare_to_draw(h: *mut SkiaRsGlExecutor, prim_type: u8) -> u32 {
    h.as_mut().map_or(glc::GR_GL_TRIANGLES, |s| s.exec.prepare_to_draw(&mut s.drv, prim_type))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_attrib_set(
    h: *mut SkiaRsGlExecutor, slot: *mut SkiaRsGlCachedAttribSlot, index: u32,
    is_cpu: bool, cpu_addr: usize, gpu_buf_gl_id: u32, gpu_buf_uid: u32,
    cpu_type: u32, gpu_type: i32, gpu_type_is_float: bool, stride: i32, offset_in_bytes: usize, divisor: i32,
) -> bool {
    if let (Some(s), Some(sl)) = (h.as_mut(), slot.as_mut()) {
        s.exec.attrib_set(&mut s.drv, sl, index, is_cpu, cpu_addr, gpu_buf_gl_id, gpu_buf_uid, cpu_type, gpu_type, gpu_type_is_float, stride, offset_in_bytes, divisor)
    } else { false }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_enable_vertex_arrays(
    h: *mut SkiaRsGlExecutor, enable_state_valid: *mut bool, cur_num_enabled: *mut i32,
    total_attrib_count: i32, desired_enabled: i32, cur_prim_restart: *mut bool, desired_prim_restart: bool,
) {
    if let (Some(s), Some(v), Some(n), Some(pr)) = (h.as_mut(), enable_state_valid.as_mut(), cur_num_enabled.as_mut(), cur_prim_restart.as_mut()) {
        s.exec.enable_vertex_arrays(&mut s.drv, v, n, total_attrib_count, desired_enabled, pr, desired_prim_restart);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_vao_bind_index_buffer(
    h: *mut SkiaRsGlExecutor, is_cpu: bool, cur_idx_uid: *mut u32, new_gpu_uid: u32, new_gpu_gl_id: u32,
) {
    if let (Some(s), Some(u)) = (h.as_mut(), cur_idx_uid.as_mut()) {
        s.exec.vao_bind_index_buffer(&mut s.drv, is_cpu, u, new_gpu_uid, new_gpu_gl_id);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_draw_arrays(h: *mut SkiaRsGlExecutor, prim_type: u8, base_vertex: i32, count: i32) {
    if let Some(s) = h.as_mut() { s.exec.draw_arrays(&mut s.drv, prim_type, base_vertex, count); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_draw_arrays_raw(h: *mut SkiaRsGlExecutor, gl_mode: u32, first: i32, count: i32) {
    if let Some(s) = h.as_mut() { s.drv.draw_arrays(gl_mode, first, count); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_draw_indexed(
    h: *mut SkiaRsGlExecutor, prim_type: u8, method: u32, index_count: i32,
    min_idx: u16, max_idx: u16, base_vertex: i32, index_addr: usize,
) {
    if let Some(s) = h.as_mut() {
        s.exec.draw_indexed(&mut s.drv, prim_type, method, index_count, min_idx, max_idx, base_vertex, index_addr);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_draw_arrays_instanced(
    h: *mut SkiaRsGlExecutor, prim_type: u8, base_vertex: i32, vertex_count: i32,
    instance_count: i32, base_instance: u32, use_base_instance: bool,
) {
    if let Some(s) = h.as_mut() {
        s.exec.draw_arrays_instanced(&mut s.drv, prim_type, base_vertex, vertex_count, instance_count, base_instance, use_base_instance);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_draw_elements_instanced(
    h: *mut SkiaRsGlExecutor, prim_type: u8, index_count: i32, index_addr: usize,
    instance_count: i32, base_vertex: i32, base_instance: u32, use_base_instance: bool,
) {
    if let Some(s) = h.as_mut() {
        s.exec.draw_elements_instanced(&mut s.drv, prim_type, index_count, index_addr, instance_count, base_vertex, base_instance, use_base_instance);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_draw_indirect(
    h: *mut SkiaRsGlExecutor, prim_type: u8, indexed: bool, is_cpu: bool,
    buf_gl_id: u32, buf_uid: u32, cpu_addr: usize, offset: usize, draw_count: i32,
    cmds_arrays: *const SkiaRsGlDrawIndirectCmd, cmds_indexed: *const SkiaRsGlDrawIndexedIndirectCmd,
    has_idx_buf: bool, idx_is_cpu: bool, cpu_idx_addr: usize,
) -> i32 {
    let Some(s) = h.as_mut() else { return 0; };
    let n = draw_count.max(0) as usize;
    let ca = if !indexed && !cmds_arrays.is_null() && n > 0 { slice::from_raw_parts(cmds_arrays, n) } else { &[] };
    let ci = if indexed && !cmds_indexed.is_null() && n > 0 { slice::from_raw_parts(cmds_indexed, n) } else { &[] };
    s.exec.draw_indirect(&mut s.drv, prim_type, indexed, is_cpu, buf_gl_id, buf_uid, cpu_addr, offset, draw_count, ca, ci, has_idx_buf, idx_is_cpu, cpu_idx_addr)
}

// ---- Sync, Flush, Barriers, Queries & OOM ----

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_flush(h: *mut SkiaRsGlExecutor, force: bool) {
    if let Some(s) = h.as_mut() { s.exec.flush(&mut s.drv, force); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_finish(h: *mut SkiaRsGlExecutor) {
    if let Some(s) = h.as_mut() { s.drv.finish(); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_xfer_barrier(h: *mut SkiaRsGlExecutor, is_blend: bool) {
    if let Some(s) = h.as_mut() { s.exec.xfer_barrier(&mut s.drv, is_blend); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_insert_sync(h: *mut SkiaRsGlExecutor) -> *mut c_void {
    h.as_mut().map_or(ptr::null_mut(), |s| s.exec.insert_sync(&mut s.drv) as *mut c_void)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_test_sync(h: *mut SkiaRsGlExecutor, sync: *mut c_void) -> bool {
    h.as_mut().map_or(false, |s| s.exec.test_sync(&mut s.drv, sync as usize))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_delete_sync(h: *mut SkiaRsGlExecutor, sync: *mut c_void) {
    if let Some(s) = h.as_mut() { s.exec.delete_sync(&mut s.drv, sync as usize); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_insert_semaphore(h: *mut SkiaRsGlExecutor) -> *mut c_void {
    h.as_mut().map_or(ptr::null_mut(), |s| s.exec.insert_semaphore(&mut s.drv) as *mut c_void)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_wait_semaphore(h: *mut SkiaRsGlExecutor, sync: *mut c_void) {
    if let Some(s) = h.as_mut() { s.exec.wait_semaphore(&mut s.drv, sync as usize); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_start_timer_query(h: *mut SkiaRsGlExecutor) -> u32 {
    h.as_mut().map_or(0, |s| s.exec.start_timer_query(&mut s.drv))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_end_timer_query(h: *mut SkiaRsGlExecutor) {
    if let Some(s) = h.as_mut() { s.exec.end_timer_query(&mut s.drv); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_get_timer_query_result(h: *mut SkiaRsGlExecutor, q: u32) -> u64 {
    h.as_mut().map_or(0, |s| s.exec.get_timer_query_result(&mut s.drv, q))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_clear_errors_and_check_oom(h: *mut SkiaRsGlExecutor) {
    if let Some(s) = h.as_mut() { s.exec.clear_errors_and_check_oom(&mut s.drv); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_get_error_and_check_oom(h: *mut SkiaRsGlExecutor) -> u32 {
    h.as_mut().map_or(0, |s| s.exec.get_error_and_check_oom(&mut s.drv))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_query_impl_color_read(
    h: *mut SkiaRsGlExecutor, out_fmt: *mut i32, out_ty: *mut i32,
) {
    if let Some(s) = h.as_mut() {
        if !out_fmt.is_null() { *out_fmt = s.drv.get_integerv(glc::GR_GL_IMPLEMENTATION_COLOR_READ_FORMAT); }
        if !out_ty.is_null() { *out_ty = s.drv.get_integerv(glc::GR_GL_IMPLEMENTATION_COLOR_READ_TYPE); }
    }
}

// ============================================================================
// 2. Direct Uniform Upload, Shader Compile & Program Link Execution
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_set_uniform_i(
    h: *mut SkiaRsGlExecutor, loc: i32, n: u8, v0: i32, v1: i32, v2: i32, v3: i32,
) {
    if !programs::uniform_location_is_active(loc) { return; }
    let Some(s) = h.as_mut() else { return; };
    match n {
        1 => call_proc!(s.drv, uniform1i, loc, v0),
        2 => call_proc!(s.drv, uniform2i, loc, v0, v1),
        3 => call_proc!(s.drv, uniform3i, loc, v0, v1, v2),
        4 => call_proc!(s.drv, uniform4i, loc, v0, v1, v2, v3),
        _ => {}
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_set_uniform_iv(
    h: *mut SkiaRsGlExecutor, loc: i32, n: u8, count: i32, v: *const i32,
) {
    if !programs::uniform_location_is_active(loc) { return; }
    let Some(s) = h.as_mut() else { return; };
    match n {
        1 => call_proc!(s.drv, uniform1iv, loc, count, v),
        2 => call_proc!(s.drv, uniform2iv, loc, count, v),
        3 => call_proc!(s.drv, uniform3iv, loc, count, v),
        4 => call_proc!(s.drv, uniform4iv, loc, count, v),
        _ => {}
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_set_uniform_f(
    h: *mut SkiaRsGlExecutor, loc: i32, n: u8, v0: f32, v1: f32, v2: f32, v3: f32,
) {
    if !programs::uniform_location_is_active(loc) { return; }
    let Some(s) = h.as_mut() else { return; };
    match n {
        1 => call_proc!(s.drv, uniform1f, loc, v0),
        2 => call_proc!(s.drv, uniform2f, loc, v0, v1),
        3 => call_proc!(s.drv, uniform3f, loc, v0, v1, v2),
        4 => call_proc!(s.drv, uniform4f, loc, v0, v1, v2, v3),
        _ => {}
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_set_uniform_fv(
    h: *mut SkiaRsGlExecutor, loc: i32, n: u8, count: i32, v: *const f32,
) {
    if !programs::uniform_location_is_active(loc) { return; }
    let Some(s) = h.as_mut() else { return; };
    match n {
        1 => call_proc!(s.drv, uniform1fv, loc, count, v),
        2 => call_proc!(s.drv, uniform2fv, loc, count, v),
        3 => call_proc!(s.drv, uniform3fv, loc, count, v),
        4 => call_proc!(s.drv, uniform4fv, loc, count, v),
        _ => {}
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_set_uniform_matrix_fv(
    h: *mut SkiaRsGlExecutor, loc: i32, dim: u8, count: i32, m: *const f32,
) {
    if !programs::uniform_location_is_active(loc) { return; }
    let Some(s) = h.as_mut() else { return; };
    match dim {
        2 => call_proc!(s.drv, uniform_matrix2fv, loc, count, 0, m),
        3 => call_proc!(s.drv, uniform_matrix3fv, loc, count, 0, m),
        4 => call_proc!(s.drv, uniform_matrix4fv, loc, count, 0, m),
        _ => {}
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_compile_and_attach_shader(
    iface: *const c_void,
    procs: *const SkiaRsGlProcs,
    program_id: u32,
    shader_type: u32,
    glsl_src: *const c_char,
    glsl_len: i32,
    err_cb: SkiaRsGlCompileErrCb,
    err_ctx: *mut c_void,
) -> u32 {
    if iface.is_null() || procs.is_null() || glsl_src.is_null() { return 0; }
    let p = &*procs;
    let shader_id = p.create_shader.map_or(0, |f| f(iface, shader_type));
    if shader_id == 0 { return 0; }
    if let Some(f) = p.shader_source {
        f(iface, shader_id, 1, (&glsl_src as *const *const c_char) as *const c_void, &glsl_len);
    }
    if let Some(f) = p.compile_shader {
        f(iface, shader_id);
    }
    let mut compiled = 0i32;
    if let Some(f) = p.get_shaderiv {
        f(iface, shader_id, glc::GR_GL_COMPILE_STATUS, &mut compiled);
    }
    if compiled == 0 {
        let mut info_len = 0i32;
        if let Some(f) = p.get_shaderiv {
            f(iface, shader_id, glc::GR_GL_INFO_LOG_LENGTH, &mut info_len);
        }
        let mut log_buf = vec![0u8; (info_len.max(0) as usize) + 1];
        if info_len > 0 {
            let mut out_len = 0i32;
            if let Some(f) = p.get_shader_info_log {
                f(iface, shader_id, info_len + 1, &mut out_len, log_buf.as_mut_ptr() as *mut c_char);
            }
        }
        if let Some(cb) = err_cb {
            let msg = if info_len > 0 { log_buf.as_ptr() as *const c_char } else { b"\0".as_ptr() as *const c_char };
            cb(err_ctx, glsl_src, msg);
        }
        if let Some(f) = p.delete_shader { f(iface, shader_id); }
        return 0;
    }
    if let Some(f) = p.attach_shader { f(iface, program_id, shader_id); }
    shader_id
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_check_link_status(
    h: *mut SkiaRsGlExecutor,
    program_id: u32,
    is_debug: bool,
    sksl_vs: *const c_char,
    sksl_fs: *const c_char,
    glsl_vs: *const c_char,
    glsl_fs: *const c_char,
    err_cb: SkiaRsGlCompileErrCb,
    err_ctx: *mut c_void,
) -> bool {
    let Some(s) = h.as_mut() else { return false; };
    let mut linked = 0i32;
    call_proc!(s.drv, get_programiv, program_id, glc::GR_GL_LINK_STATUS, &mut linked);
    if linked == 0 && err_cb.is_some() {
        let formatted = builders::format_link_error_shaders(
            is_debug, cstr_opt(sksl_vs), cstr_opt(sksl_fs), cstr_opt(glsl_vs), cstr_opt(glsl_fs),
        );
        let mut shaders_c = Vec::with_capacity(formatted.len() + 1);
        shaders_c.extend_from_slice(formatted.as_bytes());
        shaders_c.push(0);

        let mut info_len = 0i32;
        call_proc!(s.drv, get_programiv, program_id, glc::GR_GL_INFO_LOG_LENGTH, &mut info_len);
        let mut log_buf = vec![0u8; (info_len.max(0) as usize) + 1];
        if info_len > 0 {
            let mut out_len = 0i32;
            call_proc!(s.drv, get_program_info_log, program_id, info_len + 1, &mut out_len, log_buf.as_mut_ptr() as *mut c_char);
        }
        let fallback = b"link failed but did not provide an info log\0";
        let msg = if info_len > 0 { log_buf.as_ptr() as *const c_char } else { fallback.as_ptr() as *const c_char };
        if let Some(cb) = err_cb {
            cb(err_ctx, shaders_c.as_ptr() as *const c_char, msg);
        }
    }
    linked != 0
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_program_create(
    h: *mut SkiaRsGlExecutor, has_persistent_cache: bool, has_precompiled: bool,
) -> u32 {
    let Some(s) = h.as_mut() else { return 0; };
    let id = s.drv.procs.create_program.map_or(0, |f| f(s.drv.iface));
    if id != 0
        && builders::should_set_binary_retrievable_hint(
            s.exec.caps.program_binary_support,
            s.exec.caps.program_parameter_support,
            has_persistent_cache,
            has_precompiled,
        )
    {
        call_proc!(s.drv, program_parameteri, id, glc::GR_GL_PROGRAM_BINARY_RETRIEVABLE_HINT, glc::GR_GL_TRUE as i32);
    }
    id
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_program_delete(h: *mut SkiaRsGlExecutor, id: u32) {
    if let Some(s) = h.as_mut() { if id != 0 { s.drv.delete_program(id); } }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_cleanup_shaders(h: *mut SkiaRsGlExecutor, ids: *const u32, count: usize) {
    if let Some(s) = h.as_mut() {
        if !ids.is_null() && count > 0 {
            for &id in slice::from_raw_parts(ids, count) {
                if id != 0 { s.drv.delete_shader(id); }
            }
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_program_link(h: *mut SkiaRsGlExecutor, id: u32) {
    if let Some(s) = h.as_mut() { call_proc!(s.drv, link_program, id); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_program_bind_attrib(h: *mut SkiaRsGlExecutor, prog: u32, idx: u32, name: *const c_char) {
    if let Some(s) = h.as_mut() { call_proc!(s.drv, bind_attrib_location, prog, idx, name); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_program_bind_frag_data(
    h: *mut SkiaRsGlExecutor, prog: u32, primary: *const c_char, secondary: *const c_char,
) {
    if let Some(s) = h.as_mut() {
        if s.exec.caps.bind_frag_data_location_support {
            call_proc!(s.drv, bind_frag_data_location, prog, 0, primary);
            if !secondary.is_null() {
                call_proc!(s.drv, bind_frag_data_location_indexed, prog, 0, 1, secondary);
            }
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_program_bind_uniforms(
    h: *mut SkiaRsGlExecutor, prog: u32, names: *const SkiaRsGlCStr, out_locs: *mut i32, count: usize,
) {
    if let Some(s) = h.as_mut() {
        if programs::should_bind_uniform_locations(s.exec.caps.bind_uniform_location_support)
            && !names.is_null() && !out_locs.is_null()
        {
            for i in 0..count {
                call_proc!(s.drv, bind_uniform_location, prog, i as i32, *names.add(i));
                *out_locs.add(i) = i as i32;
            }
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_program_get_uniforms(
    h: *mut SkiaRsGlExecutor, prog: u32, force: bool, names: *const SkiaRsGlCStr, out_locs: *mut i32, count: usize,
) {
    if let Some(s) = h.as_mut() {
        if programs::should_get_uniform_locations(s.exec.caps.bind_uniform_location_support, force)
            && !names.is_null() && !out_locs.is_null()
        {
            for i in 0..count {
                let loc = s.drv.procs.get_uniform_location.map_or(-1, |f| f(s.drv.iface, prog, *names.add(i)));
                *out_locs.add(i) = loc;
            }
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_program_get_uniform_loc(h: *mut SkiaRsGlExecutor, prog: u32, name: *const c_char) -> i32 {
    h.as_mut().map_or(-1, |s| s.drv.procs.get_uniform_location.map_or(-1, |f| f(s.drv.iface, prog, name)))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_program_get_binary_length(h: *mut SkiaRsGlExecutor, prog: u32) -> i32 {
    let Some(s) = h.as_mut() else { return 0; };
    let mut len = 0i32;
    call_proc!(s.drv, get_programiv, prog, glc::GR_GL_PROGRAM_BINARY_LENGTH, &mut len);
    len
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_program_get_binary(
    h: *mut SkiaRsGlExecutor, prog: u32, buf_size: i32, out_len: *mut i32, out_fmt: *mut u32, out_bin: *mut c_void,
) {
    if let Some(s) = h.as_mut() { call_proc!(s.drv, get_program_binary, prog, buf_size, out_len, out_fmt, out_bin); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gl_program_load_binary(
    h: *mut SkiaRsGlExecutor, prog: u32, fmt: u32, bin: *const c_void, len: i32,
) {
    if let Some(s) = h.as_mut() { call_proc!(s.drv, program_binary, prog, fmt, bin as *mut c_void, len); }
}

// ============================================================================
// 3. Compact Pure-Logic Helpers (Resources / OpsRenderPass / Programs / Builders)
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_can_create_buffer(xfer: u32, ty: u32) -> bool {
    GpuBufferType::from_u32(ty).map_or(false, |bt| resources::can_create_gl_buffer(TransferBufferType::from_u32(xfer), bt))
}
#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_texture_type_from_target(t: u32) -> i32 {
    glc::texture_type_from_target(t).map_or(-1, |x| x as i32)
}
#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_target_from_texture_type(ty: u32) -> u32 {
    glc::target_from_texture_type(TextureType::from_u32(ty)).unwrap_or(0)
}
#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_should_delete_texture_on_release(id: u32, borrowed: bool) -> bool {
    resources::should_delete_texture_on_release(id, borrowed)
}
#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_stencil_bits_to_format(bits: i32) -> u32 {
    resources::stencil_bits_to_gl_format(bits) as u32
}
#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_rt_is_fbo0_flag(ms: u32, ss: u32) -> bool {
    resources::rt_is_fbo0_flag(ms, ss)
}
#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_rt_can_attempt_stencil(owned: bool, samples: i32, msaa: bool) -> bool {
    resources::rt_can_attempt_stencil(owned, samples, msaa)
}
#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_rt_samples_not_in_texture(total: i32, has_tex: bool) -> i32 {
    resources::rt_samples_not_in_texture(total, has_tex)
}
#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_ensure_dynamic_msaa(fbo: u32, cnt: i32, auto_res: bool, has_tex: bool) -> u32 {
    resources::plan_ensure_dynamic_msaa(fbo, cnt, auto_res, has_tex) as u32
}
#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_rt_bind_for_resolve(dir: u8) -> SkiaRsGlRtResolveBindPlan {
    resources::plan_rt_bind_for_resolve(ResolveDirection::from_u8(dir))
}
#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_should_delete_semaphore_sync(has: bool, owned: bool) -> bool {
    resources::should_delete_semaphore_sync(has, owned)
}
#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_finish_cb_check_cleanup(has: bool, tq: i32) -> SkiaRsGlFinishCbCleanupPlan {
    resources::plan_finish_callback_check_cleanup(has, tq)
}
#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_finish_cb_call_all_cleanup(del: bool, has: bool, tq: i32) -> SkiaRsGlFinishCbCleanupPlan {
    resources::plan_finish_callback_call_all_cleanup(del, has, tq)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gl_gpu_valid_uniform_name(name: *const c_char) -> bool {
    cstr_opt(name).map_or(false, programs::valid_uniform_name)
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gl_gpu_uniform_name_prefix(name: *const c_char) -> u8 {
    cstr_opt(name).map_or(b'u', programs::uniform_name_prefix)
}
#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_rt_state_update(co: i32, cw: i32, ch: i32, no: i32, nw: i32, nh: i32) -> SkiaRsGlRtStateUpdatePlan {
    programs::plan_rt_state_update(co, cw, ch, SurfaceOrigin::from_i32(no), nw, nh)
}
#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_program_cache_lookup(exists: bool, has_prog: bool) -> u32 {
    programs::plan_program_cache_lookup(exists, has_prog) as u32
}
#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_should_add_rt_flip_uniform(rtf: u8, can_fc: bool) -> bool {
    builders::should_add_rt_flip_uniform(rtf, can_fc)
}
#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_classify_persistent_cache_tag(tag: u32) -> u32 {
    builders::classify_persistent_cache_tag(tag) as u32
}
#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_can_load_program_binary(pb: bool, ok: bool, len: i32, fmt_ok: bool) -> bool {
    builders::can_load_program_binary(pb, ok, len, fmt_ok)
}
#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_should_store_in_persistent_cache(c: bool, pre: bool, has_pc: bool) -> bool {
    builders::should_store_in_persistent_cache(c, pre, has_pc)
}
#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_cache_store_kind(has_pc: bool, pb: bool, is_sksl: bool) -> u32 {
    builders::plan_cache_store_kind(has_pc, pb, is_sksl) as u32
}
#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_precompile_accepts_tag(tag: u32) -> bool {
    builders::precompile_accepts_cache_tag(tag)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_dmsaa_load_store_bounds(o: i32, w: i32, h: i32, b: SkiaRsGlIRect, full: bool) -> SkiaRsGlNativeRect {
    ops_render_pass::dmsaa_load_store_bounds(SurfaceOrigin::from_i32(o), w, h, b, full)
}
#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_begin_dmsaa_load(ms: bool, op: u32, dmsaa: bool, s2m: bool) -> u32 {
    ops_render_pass::plan_begin_dmsaa_load(ms, LoadOp::from_u32(op), dmsaa, s2m) as u32
}
#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_should_end_dmsaa_resolve(ms: bool, op: u32, dmsaa: bool) -> bool {
    ops_render_pass::should_end_dmsaa_resolve(ms, StoreOp::from_u32(op), dmsaa)
}
#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_compute_pipeline_bounds(w: i32, h: i32, has: bool, b: SkiaRsGlIRect) -> SkiaRsGlIRect {
    ops_render_pass::compute_pipeline_bounds(w, h, has, b)
}
#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_bind_buffers(bvbi: bool, broken: bool, hi: bool, hins: bool, icpu: bool, hv: bool, vcpu: bool) -> SkiaRsGlBindBuffersPlan {
    ops_render_pass::plan_bind_buffers(bvbi, broken, hi, hins, icpu, hv, vcpu)
}
#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_rebase_vertex_for_draw_arrays(hv: bool, vcpu: bool, broken: bool, bv: i32) -> SkiaRsGlRebaseVertexPlan {
    ops_render_pass::plan_rebase_vertex_for_draw_arrays(hv, vcpu, broken, bv)
}
#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_compute_index_buffer_address(hi: bool, icpu: bool, addr: usize, bi: i32) -> usize {
    ops_render_pass::compute_index_buffer_address(hi, icpu, addr, bi)
}
#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_draw_indexed(bvbi: bool, hv: bool, vcpu: bool, bv: i32, dre: bool) -> SkiaRsGlDrawIndexedPlan {
    ops_render_pass::plan_draw_indexed(bvbi, hv, vcpu, bv, dre)
}
#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_draw_instanced_flags(bvbi: bool, hv: bool, vcpu: bool, hins: bool, icpu: bool, bv: i32) -> SkiaRsGlDrawInstancedFlags {
    ops_render_pass::plan_draw_instanced_flags(bvbi, hv, vcpu, hins, icpu, bv)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_random_oom_filter_error(err: u32, r: u32) -> u32 {
    gpu_state::random_oom_filter_error(err, r)
}
#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_copy_surface(drt: bool, sc: bool, cd: bool, cts: bool, cb: bool) -> SkiaRsGlCopySurfacePlan {
    gpu_state::plan_copy_surface(drt, sc, cd, cts, cb)
}
#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_rt_has_msaa_render_buffer(ns: i32, mrb: bool, f0: bool) -> bool {
    gpu_state::rt_has_msaa_render_buffer(ns, mrb, f0)
}
#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_compute_copy_as_draw_xforms(dw: i32, dh: i32, dr: SkiaRsGlIRect, sw: i32, sh: i32, sr: SkiaRsGlIRect, rect: bool) -> SkiaRsGlCopyAsDrawXforms {
    gpu_state::compute_copy_as_draw_xforms(dw, dh, dr, sw, sh, sr, rect)
}
#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_texture_to_copy_program_idx(ty: u32) -> i32 {
    gpu_state::texture_to_copy_program_idx(TextureType::from_u32(ty))
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gl_gpu_compute_mipmap_texcoord_xform(w: i32, h: i32, out: *mut f32) {
    if !out.is_null() { ptr::copy_nonoverlapping(gpu_state::compute_mipmap_texcoord_xform(w, h).as_ptr(), out, 4); }
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gl_gpu_copy_program_sksl_body(is_fs: bool, p: *mut *const u8, l: *mut usize) {
    let (vs, fs) = gpu_state::copy_program_sksl_bodies();
    let s = if is_fs { fs } else { vs };
    if !p.is_null() { *p = s.as_ptr(); }
    if !l.is_null() { *l = s.len(); }
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gl_gpu_mipmap_program_sksl_body(idx: i32, is_fs: bool, p: *mut *const u8, l: *mut usize) {
    let (vs, fs) = gpu_state::mipmap_program_sksl_bodies(idx);
    let s = if is_fs { fs } else { vs };
    if !p.is_null() { *p = s.as_ptr(); }
    if !l.is_null() { *l = s.len(); }
}
#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_mipmap_program_num_taps(idx: i32) -> i32 {
    gpu_state::mipmap_program_num_taps(idx)
}
#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_validate_backend_texture(
    hi: bool, id: u32, rf: u32, gf: u32, t: u32, prot: bool, sp: bool, ext: bool, rect: bool, skip_r: bool, comp: bool,
) -> bool {
    gpu_state::validate_backend_texture(hi, id, rf, GlFormat::from_u32(gf), t, prot, sp, ext, rect, skip_r, comp)
}
#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_create_texture_target(ty: u32, mips: i32, rect: bool) -> u32 {
    gpu_state::plan_create_texture_target(TextureType::from_u32(ty), mips, rect)
}
#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_create_texture_clear_strategy(mask: u32, ct: bool, fbo: bool, draw: bool) -> u32 {
    gpu_state::plan_create_texture_clear_strategy(mask, ct, fbo, draw) as u32
}
#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_compute_read_pixels_row_width(w: i32, rb: usize, bpp: usize) -> i32 {
    gpu_state::compute_read_pixels_row_width(w, rb, bpp)
}
#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_submit_to_gpu(sc: bool, hfc: bool, fs: bool, se: bool) -> SkiaRsGlSubmitToGpuPlan {
    gpu_state::plan_submit_to_gpu(sc, hfc, fs, se)
}
#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_testing_rt_storage(sc: i32, mrb: bool, fmt: u32, bgra: u32) -> u32 {
    gpu_state::plan_testing_rt_storage(sc, mrb, GlFormat::from_u32(fmt), bgra) as u32
}
#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_manual_mipmap_post_levels(lc: i32, rt: u32) -> SkiaRsGlManualMipmapPostLevels {
    gpu_state::plan_manual_mipmap_post_levels(lc, RegenerateMipmapType::from_u32(rt))
}
