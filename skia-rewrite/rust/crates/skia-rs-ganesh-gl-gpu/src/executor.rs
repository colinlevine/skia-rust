//! Direct-execution OpenGL/GLES GPU state machine and command executor.
//!
//! 100% `#![forbid(unsafe_code)]`: all raw `GrGLInterface::fFunctions` function-pointer
//! invocations are abstracted behind the safe [`GlDriver`] trait, implemented in `skia-rs-ffi`
//! and unit-tested here with a recording mock driver.

use crate::gl_constants::{
    self as glc, filter_to_gl_mag_filter, filter_to_gl_min_filter, stencil_op_to_gl,
    stencil_test_to_gl, target_to_binding_index, wrap_mode_to_gl_wrap, AccessPattern,
    BufferMapType, FenceType, GlFormat, GlStandard, GlVendor, GpuBufferType, IRect,
    InvalidateBufferType, InvalidateFbType, LoadOp, MapBufferType, MsFboType, MultiDrawType,
    NativeRect, PrimitiveType, ResolveDirection, SamplerFilter,
    SamplerMipmapMode, SamplerWrapMode, StencilOp, StoreOp, SurfaceOrigin, TimerQueryType,
    TransferBufferType, TriState,
};
use crate::gpu_state::{
    self, CachedBlendState, NonsamplerStateData, SamplerOverriddenStateData,
};
use crate::ops_render_pass::{
    self, DrawIndexedIndirectCommand, DrawIndirectCommand, IndirectDrawStrategy,
};
use crate::resources::{
    self, BufferInvalidateKind, BufferMapMethod, BufferUnmapMethod, RenderbufferStorageKind,
    RtBindPlan,
};
use crate::vertex_array::{self, CachedAttribSlot, IndexBufferBindAction, PrimitiveRestartAction};
use skia_rs_gpu_shared::blend::{BlendCoeff, BlendEquation};

/// Immutable per-context capabilities and workaround flags snapshot uploaded ONCE when
/// constructing `GlGpuExecutor` (eliminating 15-25 capability params on every draw/flush FFI call).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct GlGpuCapsConfig {
    pub gl_standard: u32,
    pub vendor: u32,
    pub num_texture_units: i32,
    pub max_vertex_attributes: i32,
    pub max_window_rectangles: i32,
    pub max_texture_max_anisotropy: f32,
    pub ms_fbo_type: u32,
    pub invalidate_fb_type: u32,
    pub invalidate_buffer_type: u32,
    pub map_buffer_type: u32,
    pub transfer_buffer_type: u32,
    pub fence_type: u32,
    pub timer_query_type: u32,
    pub multi_draw_type: u32,
    pub regenerate_mipmap_type: u32,
    pub max_instances_per_draw_without_crashing: i32,
    pub is_debug: bool,
    pub is_tsan: bool,
    pub is_core_profile: bool,
    pub imaging_support: bool,
    pub vertex_array_object_support: bool,
    pub debug_support: bool,
    pub fb_fetch_requires_enable_per_sample: bool,
    pub client_can_disable_multisample: bool,
    pub write_pixels_row_bytes_support: bool,
    pub transfer_pixels_to_row_bytes_support: bool,
    pub read_pixels_row_bytes_support: bool,
    pub pack_flip_y_support: bool,
    pub mipmap_support: bool,
    pub mipmap_level_control_support: bool,
    pub mipmap_lod_control_support: bool,
    pub clamp_to_border_support: bool,
    pub aniso_support: bool,
    pub texture_swizzle_support: bool,
    pub use_sampler_objects: bool,
    pub tiled_rendering_support: bool,
    pub srgb_write_control: bool,
    pub conservative_raster_support: bool,
    pub wireframe_support: bool,
    pub wireframe_mode: bool,
    pub skip_error_checks: bool,
    pub draw_instanced_support: bool,
    pub draw_range_elements_support: bool,
    pub base_vertex_base_instance_support: bool,
    pub use_primitive_restart: bool,
    pub texture_usage_support: bool,
    pub supports_protected_content: bool,
    pub clear_texture_support: bool,
    pub perform_color_clears_as_draws: bool,
    pub fence_sync_support: bool,
    pub rgba8_renderable: bool,
    pub bind_frag_data_location_support: bool,
    pub bind_uniform_location_support: bool,
    pub program_binary_support: bool,
    pub program_parameter_support: bool,
    pub uses_implicit_msaa_resolve: bool,
    pub uses_msaa_render_buffers: bool,
    pub framebuffer_resolves_must_be_full_size: bool,
    pub can_resolve_single_to_msaa: bool,
    pub clear_to_boundary_values_is_broken: bool,
    pub draw_arrays_base_vertex_is_broken: bool,
    pub requires_cull_face_toggle: bool,
    pub dont_set_base_or_max_level_for_external_textures: bool,
    pub never_disable_color_writes: bool,
    pub must_set_any_tex_param_to_enable_mipmapping: bool,
    pub must_reset_blend_func_between_dual_source_and_disable: bool,
    pub bind_texture0_when_changing_texture_fbo_multisample_count: bool,
    pub rebind_color_attachment_after_check_framebuffer_status: bool,
    pub bind_default_framebuffer_on_present: bool,
    pub flush_before_write_pixels: bool,
    pub flush_queries_before_deleting_or_unbinding_fbo: bool,
    pub unbind_attachments_on_bound_render_fbo_delete: bool,
    pub ensure_previous_framebuffer_not_deleted: bool,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct GlStencilFaceDesc {
    pub test: u16,
    pub fail_op: u8,
    pub pass_op: u8,
    pub ref_val: i32,
    pub test_mask: u32,
    pub write_mask: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct GlStencilDesc {
    pub disabled: bool,
    pub two_sided: bool,
    pub front: GlStencilFaceDesc,
    pub back: GlStencilFaceDesc,
}

/// Safe trait encapsulating direct OpenGL / GLES function-pointer calls.
pub trait GlDriver {
    fn active_texture(&mut self, texture: u32);
    fn bind_texture(&mut self, target: u32, texture: u32);
    fn tex_parameteri(&mut self, target: u32, pname: u32, param: i32);
    fn tex_parameterf(&mut self, target: u32, pname: u32, param: f32);
    fn tex_parameterfv(&mut self, target: u32, pname: u32, params: &[f32; 4]);
    fn tex_parameteriv(&mut self, target: u32, pname: u32, params: &[i32; 4]);
    fn tex_image_2d_null(
        &mut self,
        target: u32,
        level: i32,
        internal_format: i32,
        width: i32,
        height: i32,
        format: u32,
        ty: u32,
        check_err: bool,
    );
    fn tex_storage_2d(
        &mut self,
        target: u32,
        levels: i32,
        internal_format: u32,
        width: i32,
        height: i32,
        check_err: bool,
    );
    fn tex_sub_image_2d_addr(
        &mut self,
        target: u32,
        level: i32,
        xoffset: i32,
        yoffset: i32,
        width: i32,
        height: i32,
        format: u32,
        ty: u32,
        pixels_addr: usize,
    );
    fn compressed_tex_image_2d_addr(
        &mut self,
        target: u32,
        level: i32,
        internal_format: u32,
        width: i32,
        height: i32,
        image_size: i32,
        data_addr: usize,
        check_err: bool,
    );
    fn compressed_tex_sub_image_2d_addr(
        &mut self,
        target: u32,
        level: i32,
        xoffset: i32,
        yoffset: i32,
        width: i32,
        height: i32,
        format: u32,
        image_size: i32,
        data_addr: usize,
        check_err: bool,
    );
    fn copy_tex_sub_image_2d(
        &mut self,
        target: u32,
        level: i32,
        xoffset: i32,
        yoffset: i32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    );
    fn clear_tex_image_null(&mut self, texture: u32, level: i32, format: u32, ty: u32);
    fn generate_mipmap(&mut self, target: u32);
    fn gen_textures(&mut self) -> u32;
    fn delete_textures(&mut self, id: u32);
    fn is_texture(&mut self, id: u32) -> bool;

    fn pixel_storei(&mut self, pname: u32, param: i32);
    fn read_pixels_addr(
        &mut self,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        format: u32,
        ty: u32,
        pixels_addr: usize,
    );

    fn viewport(&mut self, x: i32, y: i32, w: i32, h: i32);
    fn scissor(&mut self, x: i32, y: i32, w: i32, h: i32);
    fn window_rectangles(&mut self, mode: u32, rects: &[NativeRect]);
    fn enable(&mut self, cap: u32);
    fn disable(&mut self, cap: u32);
    fn blend_equation(&mut self, mode: u32);
    fn blend_func(&mut self, sfactor: u32, dfactor: u32);
    fn blend_color(&mut self, r: f32, g: f32, b: f32, a: f32);
    fn color_mask(&mut self, r: bool, g: bool, b: bool, a: bool);
    fn depth_mask(&mut self, flag: bool);
    fn front_face(&mut self, mode: u32);
    fn line_width(&mut self, width: f32);
    fn polygon_mode(&mut self, face: u32, mode: u32);

    fn stencil_func(&mut self, func: u32, ref_val: i32, mask: u32);
    fn stencil_func_separate(&mut self, face: u32, func: u32, ref_val: i32, mask: u32);
    fn stencil_mask(&mut self, mask: u32);
    fn stencil_mask_separate(&mut self, face: u32, mask: u32);
    fn stencil_op(&mut self, fail: u32, zfail: u32, zpass: u32);
    fn stencil_op_separate(&mut self, face: u32, fail: u32, zfail: u32, zpass: u32);

    fn gen_framebuffers(&mut self) -> u32;
    fn delete_framebuffers(&mut self, id: u32);
    fn bind_framebuffer(&mut self, target: u32, fbo: u32);
    fn framebuffer_texture_2d(&mut self, target: u32, attachment: u32, textarget: u32, tex: u32, level: i32);
    fn framebuffer_texture_2d_multisample(
        &mut self,
        target: u32,
        attachment: u32,
        textarget: u32,
        tex: u32,
        level: i32,
        samples: i32,
    );
    fn framebuffer_renderbuffer(&mut self, target: u32, attachment: u32, rbtarget: u32, rb: u32);
    fn check_framebuffer_status(&mut self, target: u32) -> u32;
    fn blit_framebuffer(
        &mut self,
        sx0: i32,
        sy0: i32,
        sx1: i32,
        sy1: i32,
        dx0: i32,
        dy0: i32,
        dx1: i32,
        dy1: i32,
        mask: u32,
        filter: u32,
    );
    fn resolve_multisample_framebuffer(&mut self);
    fn invalidate_framebuffer(&mut self, target: u32, attachments: &[u32]);
    fn discard_framebuffer(&mut self, target: u32, attachments: &[u32]);
    fn start_tiling(&mut self, x: u32, y: u32, w: u32, h: u32, mask: u32);
    fn end_tiling(&mut self, mask: u32);

    fn clear(&mut self, mask: u32);
    fn clear_color(&mut self, r: f32, g: f32, b: f32, a: f32);
    fn clear_stencil(&mut self, s: i32);

    fn gen_renderbuffers(&mut self) -> u32;
    fn delete_renderbuffers(&mut self, id: u32);
    fn bind_renderbuffer(&mut self, target: u32, rb: u32);
    fn renderbuffer_storage(&mut self, target: u32, fmt: u32, w: i32, h: i32, check_err: bool);
    fn renderbuffer_storage_msaa(
        &mut self,
        kind: RenderbufferStorageKind,
        target: u32,
        samples: i32,
        fmt: u32,
        w: i32,
        h: i32,
        check_err: bool,
    );

    fn gen_buffers(&mut self) -> u32;
    fn delete_buffers(&mut self, id: u32);
    fn bind_buffer(&mut self, target: u32, buffer: u32);
    fn buffer_data_null(&mut self, target: u32, size: isize, usage: u32, check_err: bool);
    fn buffer_sub_data_addr(&mut self, target: u32, offset: isize, size: isize, data_addr: usize);
    fn copy_buffer_sub_data(
        &mut self,
        read_target: u32,
        write_target: u32,
        read_offset: isize,
        write_offset: isize,
        size: isize,
    );
    fn invalidate_buffer_data(&mut self, buffer: u32);
    fn map_buffer(&mut self, target: u32, access: u32) -> usize;
    fn map_buffer_range(&mut self, target: u32, offset: isize, len: isize, access: u32) -> usize;
    fn map_buffer_sub_data(&mut self, target: u32, offset: isize, size: isize, access: u32) -> usize;
    fn unmap_buffer(&mut self, target: u32);
    fn unmap_buffer_sub_data(&mut self, ptr_addr: usize);

    fn enable_vertex_attrib_array(&mut self, index: u32);
    fn disable_vertex_attrib_array(&mut self, index: u32);
    fn vertex_attrib_pointer(
        &mut self,
        index: u32,
        size: i32,
        ty: u32,
        normalized: bool,
        stride: i32,
        offset: usize,
    );
    fn vertex_attrib_i_pointer(
        &mut self,
        index: u32,
        size: i32,
        ty: u32,
        stride: i32,
        offset: usize,
    );
    fn vertex_attrib_divisor(&mut self, index: u32, divisor: u32);

    fn draw_arrays(&mut self, mode: u32, first: i32, count: i32);
    fn draw_elements(&mut self, mode: u32, count: i32, ty: u32, indices_addr: usize);
    fn draw_range_elements(
        &mut self,
        mode: u32,
        start: u32,
        end: u32,
        count: i32,
        ty: u32,
        indices_addr: usize,
    );
    fn draw_arrays_instanced(&mut self, mode: u32, first: i32, count: i32, primcount: i32);
    fn draw_elements_instanced(
        &mut self,
        mode: u32,
        count: i32,
        ty: u32,
        indices_addr: usize,
        primcount: i32,
    );
    fn draw_arrays_instanced_base_instance(
        &mut self,
        mode: u32,
        first: i32,
        count: i32,
        instance_count: i32,
        base_instance: u32,
    );
    fn draw_elements_instanced_base_vertex_base_instance(
        &mut self,
        mode: u32,
        count: i32,
        ty: u32,
        indices_addr: usize,
        instance_count: i32,
        base_vertex: i32,
        base_instance: u32,
    );
    fn draw_arrays_indirect(&mut self, mode: u32, indirect_addr: usize);
    fn draw_elements_indirect(&mut self, mode: u32, ty: u32, indirect_addr: usize);
    fn multi_draw_arrays_indirect(&mut self, mode: u32, indirect_addr: usize, drawcount: i32, stride: i32);
    fn multi_draw_elements_indirect(
        &mut self,
        mode: u32,
        ty: u32,
        indirect_addr: usize,
        drawcount: i32,
        stride: i32,
    );
    fn multi_draw_arrays_instanced_base_instance(
        &mut self,
        mode: u32,
        firsts: &[i32],
        counts: &[i32],
        instance_counts: &[i32],
        base_instances: &[u32],
    );
    fn multi_draw_elements_instanced_base_vertex_base_instance(
        &mut self,
        mode: u32,
        counts: &[i32],
        ty: u32,
        indices: &[usize],
        instance_counts: &[i32],
        base_vertices: &[i32],
        base_instances: &[u32],
    );

    fn use_program(&mut self, program: u32);
    fn delete_program(&mut self, program: u32);
    fn delete_shader(&mut self, shader: u32);

    fn gen_samplers(&mut self) -> u32;
    fn delete_samplers(&mut self, id: u32);
    fn bind_sampler(&mut self, unit: u32, sampler: u32);
    fn sampler_parameteri(&mut self, sampler: u32, pname: u32, param: i32);
    fn sampler_parameterf(&mut self, sampler: u32, pname: u32, param: f32);

    fn texture_barrier(&mut self);
    fn blend_barrier(&mut self);
    fn flush(&mut self);
    fn finish(&mut self);
    fn get_error(&mut self) -> u32;
    fn get_integerv(&mut self, pname: u32) -> i32;

    fn fence_sync(&mut self, condition: u32, flags: u32) -> usize;
    fn client_wait_sync(&mut self, sync: usize, flags: u32, timeout: u64) -> u32;
    fn wait_sync(&mut self, sync: usize, flags: u32, timeout: u64);
    fn delete_sync(&mut self, sync: usize);
    fn gen_fences(&mut self) -> u32;
    fn set_fence(&mut self, fence: u32, condition: u32);
    fn test_fence(&mut self, fence: u32) -> bool;
    fn delete_fences(&mut self, fence: u32);

    fn gen_queries(&mut self) -> u32;
    fn delete_queries(&mut self, id: u32);
    fn begin_query(&mut self, target: u32, id: u32);
    fn end_query(&mut self, target: u32);
    fn get_query_object_uiv(&mut self, id: u32, pname: u32) -> u32;
    fn get_query_object_ui64v(&mut self, id: u32, pname: u32) -> u64;

    fn object_label(&mut self, identifier: u32, name: u32, label: &str);

    fn check_and_reset_iface_oom(&mut self) -> bool;
    fn notify_oom(&mut self);
}

// ============================================================================
// Internal Hardware State Substructures
// ============================================================================

#[derive(Copy, Clone, Default)]
struct BufferBindingState {
    gl_target: u32,
    bound_uid: u32,
    zero_known_bound: bool,
}

impl BufferBindingState {
    fn invalidate(&mut self) {
        self.bound_uid = 0;
        self.zero_known_bound = false;
    }
}

#[derive(Copy, Clone, Default)]
struct TexUnitBinding {
    bound_uid: [u32; 3],
    modified: [bool; 3],
}

impl TexUnitBinding {
    fn invalidate_all(&mut self, mark_unmodified: bool) {
        self.bound_uid = [0; 3];
        if mark_unmodified {
            self.modified = [false; 3];
        }
    }
}

struct SamplerCache {
    /// Flat MRU-at-front LRU arrays (max 32 entries, matching `kMaxSamplers = 32`, zero heap allocs).
    keys: [u32; Self::MAX_SAMPLERS],
    ids: [u32; Self::MAX_SAMPLERS],
    len: usize,
    unit_known: Vec<bool>,
    unit_sampler_id: Vec<u32>,
}

impl SamplerCache {
    const MAX_SAMPLERS: usize = 32;

    fn new(num_units: usize) -> Self {
        Self {
            keys: [0; Self::MAX_SAMPLERS],
            ids: [0; Self::MAX_SAMPLERS],
            len: 0,
            unit_known: vec![false; num_units],
            unit_sampler_id: vec![0; num_units],
        }
    }

    fn bind_sampler<D: GlDriver>(
        &mut self,
        drv: &mut D,
        unit: usize,
        filter: SamplerFilter,
        mm: SamplerMipmapMode,
        wx: SamplerWrapMode,
        wy: SamplerWrapMode,
        max_aniso: i32,
        aniso_support: bool,
        max_caps_aniso: f32,
    ) {
        if unit >= self.unit_known.len() {
            return;
        }
        let key = (filter as u32)
            | ((mm as u32) << 2)
            | ((wx as u32) << 4)
            | ((wy as u32) << 6)
            | (((max_aniso.max(1) as u32) & 0xFFFF) << 8);

        let mut hit = None;
        let len = self.len;
        let mut i = 0;
        while i < len {
            if self.keys[i] == key {
                let id = self.ids[i];
                if i > 0 {
                    self.keys.copy_within(0..i, 1);
                    self.ids.copy_within(0..i, 1);
                    self.keys[0] = key;
                    self.ids[0] = id;
                }
                hit = Some(id);
                break;
            }
            i += 1;
        }

        let sampler_id = if let Some(id) = hit {
            id
        } else {
            let s = drv.gen_samplers();
            if s == 0 {
                return;
            }
            if len >= Self::MAX_SAMPLERS {
                let evicted = self.ids[Self::MAX_SAMPLERS - 1];
                if evicted != 0 {
                    drv.delete_samplers(evicted);
                }
                self.keys.copy_within(0..Self::MAX_SAMPLERS - 1, 1);
                self.ids.copy_within(0..Self::MAX_SAMPLERS - 1, 1);
            } else {
                if len > 0 {
                    self.keys.copy_within(0..len, 1);
                    self.ids.copy_within(0..len, 1);
                }
                self.len = len + 1;
            }
            self.keys[0] = key;
            self.ids[0] = s;
            drv.sampler_parameteri(
                s,
                glc::GR_GL_TEXTURE_MIN_FILTER,
                filter_to_gl_min_filter(filter, mm) as i32,
            );
            drv.sampler_parameteri(
                s,
                glc::GR_GL_TEXTURE_MAG_FILTER,
                filter_to_gl_mag_filter(filter) as i32,
            );
            drv.sampler_parameteri(s, glc::GR_GL_TEXTURE_WRAP_S, wrap_mode_to_gl_wrap(wx) as i32);
            drv.sampler_parameteri(s, glc::GR_GL_TEXTURE_WRAP_T, wrap_mode_to_gl_wrap(wy) as i32);
            if aniso_support {
                let clamped = (max_aniso as f32).min(max_caps_aniso);
                drv.sampler_parameterf(s, glc::GR_GL_TEXTURE_MAX_ANISOTROPY, clamped);
            }
            s
        };

        if !self.unit_known[unit] || self.unit_sampler_id[unit] != sampler_id {
            drv.bind_sampler(unit as u32, sampler_id);
            self.unit_sampler_id[unit] = sampler_id;
            self.unit_known[unit] = true;
        }
    }

    fn unbind_sampler<D: GlDriver>(&mut self, drv: &mut D, unit: usize) {
        if unit < self.unit_known.len()
            && (!self.unit_known[unit] || self.unit_sampler_id[unit] != 0)
        {
            drv.bind_sampler(unit as u32, 0);
            self.unit_sampler_id[unit] = 0;
            self.unit_known[unit] = true;
        }
    }

    fn invalidate_bindings(&mut self) {
        self.unit_known.fill(false);
        self.unit_sampler_id.fill(0);
    }

    fn release<D: GlDriver>(&mut self, drv: &mut D) {
        for i in 0..self.len {
            let id = self.ids[i];
            if id != 0 {
                drv.delete_samplers(id);
            }
        }
        self.len = 0;
        self.invalidate_bindings();
    }

    fn abandon(&mut self) {
        self.len = 0;
        self.unit_known.clear();
        self.unit_sampler_id.clear();
    }
}

#[derive(Clone)]
struct WindowRectsCache {
    rt_origin: i32, // -1 = invalid
    width: i32,
    height: i32,
    is_exclusive: bool,
    count: usize,
    rects: [IRect; 8],
}

impl WindowRectsCache {
    fn invalid() -> Self {
        Self {
            rt_origin: -1,
            width: 0,
            height: 0,
            is_exclusive: true,
            count: 0,
            rects: [IRect::default(); 8],
        }
    }
    fn valid(&self) -> bool {
        self.rt_origin != -1
    }
    fn invalidate(&mut self) {
        self.rt_origin = -1;
    }
    fn known_disabled(&self) -> bool {
        self.valid() && self.is_exclusive && self.count == 0
    }
    fn set_disabled(&mut self) {
        self.rt_origin = SurfaceOrigin::TopLeft as i32;
        self.is_exclusive = true;
        self.count = 0;
    }
    fn known_equal(&self, origin: i32, w: i32, h: i32, is_exclusive: bool, rects: &[IRect]) -> bool {
        if !self.valid() {
            return false;
        }
        if self.count > 0 && (self.rt_origin != origin || self.width != w || self.height != h) {
            return false;
        }
        self.is_exclusive == is_exclusive
            && self.count == rects.len()
            && self.rects[..self.count] == *rects
    }
    fn set(&mut self, origin: i32, w: i32, h: i32, is_exclusive: bool, rects: &[IRect]) {
        self.rt_origin = origin;
        self.width = w;
        self.height = h;
        self.is_exclusive = is_exclusive;
        self.count = rects.len().min(8);
        self.rects[..self.count].copy_from_slice(&rects[..self.count]);
    }
}

// ============================================================================
// GlGpuExecutor — Complete Rust-Owned GL State & Direct Execution Engine
// ============================================================================

pub struct GlGpuExecutor {
    pub caps: GlGpuCapsConfig,
    active_tex_unit: i32,
    tex_units: Vec<TexUnitBinding>,
    sampler_cache: Option<SamplerCache>,
    buffers: [BufferBindingState; 6],

    hw_program_id: u32,
    temp_src_fbo_id: u32,
    temp_dst_fbo_id: u32,
    stencil_clear_fbo_id: u32,
    complete_fbo_id: u32,
    tried_create_complete_fbo: bool,
    bound_draw_fbo: u32,
    bound_rt_uid: u32,
    bound_fbo_is_msaa: bool,

    blend_state: CachedBlendState,
    scissor_enabled: TriState,
    scissor_rect: NativeRect,
    viewport: NativeRect,
    window_rects: WindowRectsCache,
    stencil_test_enabled: TriState,
    stencil_valid: bool,
    stencil_desc: GlStencilDesc,
    stencil_origin: i32,

    write_to_color: TriState,
    clear_color: [f32; 4],
    srgb_framebuffer: TriState,
    conservative_raster: TriState,
    wireframe: TriState,

    last_prim_valid: bool,
    last_prim_type: PrimitiveType,
    reset_timestamp: u64,
    needs_gl_flush: bool,
    has_unflushed_queries: bool,
}

impl GlGpuExecutor {
    pub fn new(caps: GlGpuCapsConfig) -> Self {
        let num_units = caps.num_texture_units.max(1) as usize;
        let xfer = TransferBufferType::from_u32(caps.transfer_buffer_type);
        let mut buffers = [BufferBindingState::default(); 6];
        for (i, bt) in [
            GpuBufferType::Vertex,
            GpuBufferType::Index,
            GpuBufferType::DrawIndirect,
            GpuBufferType::XferCpuToGpu,
            GpuBufferType::XferGpuToCpu,
        ]
        .iter()
        .enumerate()
        {
            buffers[i].gl_target = resources::buffer_target_enum(*bt, xfer);
            buffers[i].invalidate();
        }
        let sampler_cache = if caps.use_sampler_objects {
            Some(SamplerCache::new(num_units))
        } else {
            None
        };
        Self {
            caps,
            active_tex_unit: -1,
            tex_units: vec![TexUnitBinding::default(); num_units],
            sampler_cache,
            buffers,
            hw_program_id: 0,
            temp_src_fbo_id: 0,
            temp_dst_fbo_id: 0,
            stencil_clear_fbo_id: 0,
            complete_fbo_id: 0,
            tried_create_complete_fbo: false,
            bound_draw_fbo: 0,
            bound_rt_uid: 0,
            bound_fbo_is_msaa: false,
            blend_state: CachedBlendState::invalidated(),
            scissor_enabled: TriState::Unknown,
            scissor_rect: NativeRect::invalidated(),
            viewport: NativeRect::invalidated(),
            window_rects: WindowRectsCache::invalid(),
            stencil_test_enabled: TriState::Unknown,
            stencil_valid: false,
            stencil_desc: GlStencilDesc::default(),
            stencil_origin: 0,
            write_to_color: TriState::Unknown,
            clear_color: [f32::NAN; 4],
            srgb_framebuffer: TriState::Unknown,
            conservative_raster: TriState::Unknown,
            wireframe: TriState::Unknown,
            last_prim_valid: false,
            last_prim_type: PrimitiveType::Triangles,
            reset_timestamp: 0,
            needs_gl_flush: false,
            has_unflushed_queries: false,
        }
    }

    // ---- OOM & Alloc Call Helpers ----

    pub fn get_error_and_check_oom<D: GlDriver>(&self, drv: &mut D) -> u32 {
        if drv.check_and_reset_iface_oom() {
            drv.notify_oom();
        }
        let err = drv.get_error();
        if err == glc::GR_GL_OUT_OF_MEMORY {
            drv.notify_oom();
        }
        err
    }

    pub fn clear_errors_and_check_oom<D: GlDriver>(&self, drv: &mut D) {
        while self.get_error_and_check_oom(drv) != glc::GR_GL_NO_ERROR {}
    }

    fn alloc_call<D: GlDriver, F: FnOnce(&mut D, bool)>(&self, drv: &mut D, f: F) -> u32 {
        if self.caps.skip_error_checks {
            f(drv, true);
            glc::GR_GL_NO_ERROR
        } else {
            self.clear_errors_and_check_oom(drv);
            f(drv, false);
            self.get_error_and_check_oom(drv)
        }
    }

    // ---- Lifecycle / Disconnect / Cleanup ----

    pub fn cleanup_or_abandon<D: GlDriver>(&mut self, drv: &mut D, cleanup: bool) {
        if cleanup {
            if self.hw_program_id != 0 {
                drv.use_program(0);
            }
            if self.temp_src_fbo_id != 0 {
                let id = self.temp_src_fbo_id;
                self.delete_framebuffer(drv, id);
            }
            if self.temp_dst_fbo_id != 0 {
                let id = self.temp_dst_fbo_id;
                self.delete_framebuffer(drv, id);
            }
            if self.stencil_clear_fbo_id != 0 {
                let id = self.stencil_clear_fbo_id;
                self.delete_framebuffer(drv, id);
            }
            if let Some(sc) = &mut self.sampler_cache {
                sc.release(drv);
            }
        } else if let Some(sc) = &mut self.sampler_cache {
            sc.abandon();
        }
        self.hw_program_id = 0;
        self.temp_src_fbo_id = 0;
        self.temp_dst_fbo_id = 0;
        self.stencil_clear_fbo_id = 0;
    }

    // ---- Context Reset ----

    pub fn reset_context<D: GlDriver>(&mut self, drv: &mut D, reset_bits: u32) {
        let plan = gpu_state::plan_reset_context(
            reset_bits,
            GlStandard::from_u32(self.caps.gl_standard),
            self.caps.is_core_profile,
            self.caps.imaging_support,
            self.caps.fb_fetch_requires_enable_per_sample,
            self.caps.client_can_disable_multisample,
            self.caps.ensure_previous_framebuffer_not_deleted,
            self.tried_create_complete_fbo,
            self.caps.write_pixels_row_bytes_support,
            self.caps.transfer_pixels_to_row_bytes_support,
            self.caps.read_pixels_row_bytes_support,
            self.caps.pack_flip_y_support,
        );

        if plan.reset_misc {
            drv.disable(glc::GR_GL_DEPTH_TEST);
            drv.depth_mask(false);
            drv.disable(glc::GR_GL_CULL_FACE);
            drv.front_face(glc::GR_GL_CCW);
            self.buffers[GpuBufferType::XferCpuToGpu as usize].invalidate();
            self.buffers[GpuBufferType::XferGpuToCpu as usize].invalidate();

            if plan.disable_desktop_legacy_state {
                drv.disable(glc::GR_GL_POINT_SMOOTH);
                drv.disable(glc::GR_GL_LINE_SMOOTH);
                drv.disable(glc::GR_GL_POLYGON_SMOOTH);
                drv.disable(glc::GR_GL_POLYGON_STIPPLE);
                drv.disable(glc::GR_GL_COLOR_LOGIC_OP);
                drv.disable(glc::GR_GL_INDEX_LOGIC_OP);
            }
            if plan.disable_color_table {
                drv.disable(glc::GR_GL_COLOR_TABLE);
            }
            if plan.disable_polygon_offset_fill {
                drv.disable(glc::GR_GL_POLYGON_OFFSET_FILL);
                self.wireframe = TriState::Unknown;
            }
            if plan.enable_vertex_program_point_size {
                drv.enable(glc::GR_GL_VERTEX_PROGRAM_POINT_SIZE);
            }
            if plan.enable_fetch_per_sample {
                drv.enable(glc::GR_GL_FETCH_PER_SAMPLE);
            }
            self.write_to_color = TriState::Unknown;
            drv.line_width(1.0);
            drv.disable(glc::GR_GL_DITHER);
            self.clear_color = [f32::NAN; 4];
        }

        if plan.reset_msaa_state {
            if plan.enable_multisample {
                drv.enable(glc::GR_GL_MULTISAMPLE);
            }
            self.conservative_raster = TriState::Unknown;
        }

        self.active_tex_unit = -1;
        self.last_prim_valid = false;

        if plan.reset_texture_bindings {
            for u in &mut self.tex_units {
                u.invalidate_all(false);
            }
            if let Some(sc) = &mut self.sampler_cache {
                sc.invalidate_bindings();
            }
        }
        if plan.reset_blend {
            self.blend_state = CachedBlendState::invalidated();
        }
        if plan.reset_view {
            self.scissor_enabled = TriState::Unknown;
            self.scissor_rect = NativeRect::invalidated();
            self.window_rects.invalidate();
            self.viewport = NativeRect::invalidated();
        }
        if plan.reset_stencil {
            self.stencil_valid = false;
            self.stencil_test_enabled = TriState::Unknown;
        }
        if plan.reset_vertex {
            self.buffers[GpuBufferType::Vertex as usize].invalidate();
            self.buffers[GpuBufferType::Index as usize].invalidate();
            self.buffers[GpuBufferType::DrawIndirect as usize].invalidate();
        }
        if plan.reset_render_target {
            self.bound_rt_uid = 0;
            self.srgb_framebuffer = TriState::Unknown;
            self.bound_draw_fbo = 0;
            if plan.create_complete_fbo {
                self.create_complete_framebuffer(drv);
            }
        }
        if plan.reset_unpack_row_length {
            drv.pixel_storei(glc::GR_GL_UNPACK_ROW_LENGTH, 0);
        }
        if plan.reset_pack_row_length {
            drv.pixel_storei(glc::GR_GL_PACK_ROW_LENGTH, 0);
        }
        if plan.reset_pack_reverse_row_order {
            drv.pixel_storei(glc::GR_GL_PACK_REVERSE_ROW_ORDER, glc::GR_GL_FALSE as i32);
        }
        if plan.reset_program {
            self.hw_program_id = 0;
        }
        self.reset_timestamp = self.reset_timestamp.wrapping_add(1);
    }

    pub fn reset_timestamp(&self) -> u64 {
        self.reset_timestamp
    }

    // ---- State Flushing ----

    pub fn flush_program_id<D: GlDriver>(&mut self, drv: &mut D, id: u32) {
        if id == 0 {
            self.hw_program_id = 0;
            return;
        }
        if self.hw_program_id != id {
            drv.use_program(id);
            self.hw_program_id = id;
        }
    }

    pub fn flush_color_write<D: GlDriver>(&mut self, drv: &mut D, write_color: bool) {
        let p = gpu_state::plan_tri_state_toggle(self.write_to_color, write_color);
        if p.need_call {
            drv.color_mask(p.enable, p.enable, p.enable, p.enable);
            self.write_to_color = p.next_state;
        }
    }

    pub fn is_writing_to_color(&self) -> bool {
        self.write_to_color == TriState::Yes
    }

    pub fn flush_clear_color<D: GlDriver>(&mut self, drv: &mut D, color: [f32; 4]) {
        let p = gpu_state::plan_clear_color(
            self.clear_color,
            color,
            self.caps.clear_to_boundary_values_is_broken,
        );
        if p.need_update {
            drv.clear_color(p.rgba[0], p.rgba[1], p.rgba[2], p.rgba[3]);
            self.clear_color = p.rgba;
        }
    }

    pub fn flush_scissor_test<D: GlDriver>(&mut self, drv: &mut D, enabled: bool) {
        let p = gpu_state::plan_tri_state_toggle(self.scissor_enabled, enabled);
        if p.need_call {
            if p.enable {
                drv.enable(glc::GR_GL_SCISSOR_TEST);
            } else {
                drv.disable(glc::GR_GL_SCISSOR_TEST);
            }
            self.scissor_enabled = p.next_state;
        }
    }

    pub fn flush_scissor_rect<D: GlDriver>(
        &mut self,
        drv: &mut D,
        rect: IRect,
        rt_height: i32,
        origin: SurfaceOrigin,
    ) {
        let p = gpu_state::plan_native_rect_update(self.scissor_rect, rect, rt_height, origin);
        if p.need_call {
            drv.scissor(
                p.native_rect.x,
                p.native_rect.y,
                p.native_rect.width,
                p.native_rect.height,
            );
            self.scissor_rect = p.native_rect;
        }
    }

    pub fn flush_viewport<D: GlDriver>(
        &mut self,
        drv: &mut D,
        rect: IRect,
        rt_height: i32,
        origin: SurfaceOrigin,
    ) {
        let p = gpu_state::plan_native_rect_update(self.viewport, rect, rt_height, origin);
        if p.need_call {
            drv.viewport(
                p.native_rect.x,
                p.native_rect.y,
                p.native_rect.width,
                p.native_rect.height,
            );
            self.viewport = p.native_rect;
        }
    }

    pub fn flush_window_rectangles<D: GlDriver>(
        &mut self,
        drv: &mut D,
        origin: SurfaceOrigin,
        rt_w: i32,
        rt_h: i32,
        is_exclusive: bool,
        rects: &[IRect],
    ) {
        if self.caps.max_window_rectangles == 0
            || self
                .window_rects
                .known_equal(origin as i32, rt_w, rt_h, is_exclusive, rects)
        {
            return;
        }
        let n = rects.len().min(8);
        let mut native = [NativeRect::invalidated(); 8];
        gpu_state::convert_window_rects(origin, rt_h, &rects[..n], &mut native[..n]);
        let mode = gpu_state::window_rects_mode_to_gl(is_exclusive);
        drv.window_rectangles(mode, &native[..n]);
        self.window_rects
            .set(origin as i32, rt_w, rt_h, is_exclusive, &rects[..n]);
    }

    pub fn disable_window_rectangles<D: GlDriver>(&mut self, drv: &mut D) {
        if self.caps.max_window_rectangles == 0 || self.window_rects.known_disabled() {
            return;
        }
        drv.window_rectangles(glc::GR_GL_EXCLUSIVE, &[]);
        self.window_rects.set_disabled();
    }

    pub fn flush_framebuffer_srgb<D: GlDriver>(&mut self, drv: &mut D, enable: bool) {
        let p = gpu_state::plan_tri_state_toggle(self.srgb_framebuffer, enable);
        if p.need_call {
            if p.enable {
                drv.enable(glc::GR_GL_FRAMEBUFFER_SRGB);
            } else {
                drv.disable(glc::GR_GL_FRAMEBUFFER_SRGB);
            }
            self.srgb_framebuffer = p.next_state;
        }
    }

    pub fn flush_conservative_raster<D: GlDriver>(&mut self, drv: &mut D, enabled: bool) {
        if !self.caps.conservative_raster_support {
            return;
        }
        let p = gpu_state::plan_tri_state_toggle(self.conservative_raster, enabled);
        if p.need_call {
            if p.enable {
                drv.enable(glc::GR_GL_CONSERVATIVE_RASTERIZATION);
            } else {
                drv.disable(glc::GR_GL_CONSERVATIVE_RASTERIZATION);
            }
            self.conservative_raster = p.next_state;
        }
    }

    pub fn flush_wireframe<D: GlDriver>(&mut self, drv: &mut D, enabled: bool) {
        if !self.caps.wireframe_support {
            return;
        }
        let p = gpu_state::plan_tri_state_toggle(self.wireframe, self.caps.wireframe_mode || enabled);
        if p.need_call {
            drv.polygon_mode(
                glc::GR_GL_FRONT_AND_BACK,
                if p.enable { glc::GR_GL_LINE } else { glc::GR_GL_FILL },
            );
            self.wireframe = p.next_state;
        }
    }

    fn set_gl_stencil<D: GlDriver>(drv: &mut D, face: &GlStencilFaceDesc, gl_face: u32) {
        let gl_func = stencil_test_to_gl(face.test);
        let gl_fail = stencil_op_to_gl(StencilOp::from_u8(face.fail_op).unwrap_or(StencilOp::Keep));
        let gl_pass = stencil_op_to_gl(StencilOp::from_u8(face.pass_op).unwrap_or(StencilOp::Keep));
        if gl_face == glc::GR_GL_FRONT_AND_BACK {
            drv.stencil_func(gl_func, face.ref_val, face.test_mask);
            drv.stencil_mask(face.write_mask);
            drv.stencil_op(gl_fail, glc::GR_GL_KEEP, gl_pass);
        } else {
            drv.stencil_func_separate(gl_face, gl_func, face.ref_val, face.test_mask);
            drv.stencil_mask_separate(gl_face, face.write_mask);
            drv.stencil_op_separate(gl_face, gl_fail, glc::GR_GL_KEEP, gl_pass);
        }
    }

    pub fn flush_stencil<D: GlDriver>(&mut self, drv: &mut D, desc: &GlStencilDesc, origin: i32) {
        if desc.disabled {
            self.disable_stencil(drv);
        } else if !self.stencil_valid
            || self.stencil_desc != *desc
            || (desc.two_sided && self.stencil_origin != origin)
        {
            let p = gpu_state::plan_tri_state_toggle(self.stencil_test_enabled, true);
            if p.need_call {
                drv.enable(glc::GR_GL_STENCIL_TEST);
                self.stencil_test_enabled = p.next_state;
            }
            if !desc.two_sided {
                Self::set_gl_stencil(drv, &desc.front, glc::GR_GL_FRONT_AND_BACK);
            } else {
                Self::set_gl_stencil(drv, &desc.front, glc::GR_GL_FRONT);
                Self::set_gl_stencil(drv, &desc.back, glc::GR_GL_BACK);
            }
            self.stencil_desc = *desc;
            self.stencil_origin = origin;
            self.stencil_valid = true;
        }
    }

    pub fn disable_stencil<D: GlDriver>(&mut self, drv: &mut D) {
        let p = gpu_state::plan_tri_state_toggle(self.stencil_test_enabled, false);
        if p.need_call {
            drv.disable(glc::GR_GL_STENCIL_TEST);
            self.stencil_test_enabled = p.next_state;
            self.stencil_valid = false;
        }
    }

    pub fn flush_blend_and_color_write<D: GlDriver>(
        &mut self,
        drv: &mut D,
        equation: u8,
        src_coeff: u8,
        dst_coeff: u8,
        blend_constant: [f32; 4],
        writes_color: bool,
        write_swizzle_key: u16,
    ) {
        let plan = gpu_state::plan_blend_and_color_write(
            &self.blend_state,
            BlendEquation::from_u8(equation).unwrap_or(BlendEquation::Illegal),
            BlendCoeff::from_u8(src_coeff).unwrap_or(BlendCoeff::Illegal),
            BlendCoeff::from_u8(dst_coeff).unwrap_or(BlendCoeff::Illegal),
            blend_constant,
            writes_color,
            write_swizzle_key,
            self.caps.never_disable_color_writes,
            GlVendor::from_u32(self.caps.vendor),
            self.caps.must_reset_blend_func_between_dual_source_and_disable,
        );
        if plan.call_disable_blend {
            drv.disable(glc::GR_GL_BLEND);
        }
        if plan.call_enable_blend {
            drv.enable(glc::GR_GL_BLEND);
        }
        if plan.call_blend_equation {
            drv.blend_equation(plan.gl_blend_equation);
        }
        if plan.call_blend_func {
            drv.blend_func(plan.gl_src_coeff, plan.gl_dst_coeff);
        }
        if plan.call_blend_color {
            drv.blend_color(
                plan.blend_color[0],
                plan.blend_color[1],
                plan.blend_color[2],
                plan.blend_color[3],
            );
        }
        self.blend_state = plan.next_state;
        self.flush_color_write(drv, plan.write_color);
    }

    /// Fused per-draw GL state flush for `GrGLGpu::flushGLState()`.
    ///
    /// Executes program bind, blend/color-write, stencil, window rectangles, conservative raster,
    /// wireframe, and (when the render target is already bound) framebuffer sRGB control in one
    /// single Rust call. Returns `true` if C++ still needs to call `flushRenderTarget` (i.e. RT
    /// not yet bound or `rt_must_rebind`).
    #[allow(clippy::too_many_arguments)]
    pub fn flush_draw_state<D: GlDriver>(
        &mut self,
        drv: &mut D,
        program_id: u32,
        blend_equation: u8,
        blend_src_coeff: u8,
        blend_dst_coeff: u8,
        blend_constant: [f32; 4],
        writes_color: bool,
        write_swizzle_key: u16,
        stencil_desc: &GlStencilDesc,
        origin: i32,
        rt_w: i32,
        rt_h: i32,
        win_is_exclusive: bool,
        win_rects: &[IRect],
        conservative_raster: bool,
        wireframe: bool,
        rt_uid: u32,
        use_msaa_fbo: bool,
        rt_must_rebind: bool,
        srgb_write_control: bool,
        is_format_srgb: bool,
    ) -> bool {
        if program_id != 0 {
            self.flush_program_id(drv, program_id);
        }
        self.flush_blend_and_color_write(
            drv,
            blend_equation,
            blend_src_coeff,
            blend_dst_coeff,
            blend_constant,
            writes_color,
            write_swizzle_key,
        );
        self.flush_stencil(drv, stencil_desc, origin);
        self.flush_window_rectangles(
            drv,
            SurfaceOrigin::from_i32(origin),
            rt_w,
            rt_h,
            win_is_exclusive,
            win_rects,
        );
        self.flush_conservative_raster(drv, conservative_raster);
        self.flush_wireframe(drv, wireframe);

        let need_rt_rebind = !self.is_rt_bound(rt_uid, use_msaa_fbo) || rt_must_rebind;
        if !need_rt_rebind && srgb_write_control {
            self.flush_framebuffer_srgb(drv, is_format_srgb);
        }
        need_rt_rebind
    }

    /// Fused scissor enable/disable + rect update for `GrGLGpu::flushScissor()`.
    pub fn flush_scissor<D: GlDriver>(
        &mut self,
        drv: &mut D,
        enabled: bool,
        rect: IRect,
        rt_height: i32,
        origin: SurfaceOrigin,
    ) {
        self.flush_scissor_test(drv, enabled);
        if enabled {
            self.flush_scissor_rect(drv, rect, rt_height, origin);
        }
    }

    /// Fused `compute_pipeline_bounds` + optional scissor flush for
    /// `GrGLOpsRenderPass::onBindPipeline()`.
    pub fn bind_pipeline_bounds_and_scissor<D: GlDriver>(
        &mut self,
        drv: &mut D,
        rt_width: i32,
        rt_height: i32,
        origin: SurfaceOrigin,
        has_dst_read_bounds: bool,
        dst_read_bounds: IRect,
        flush_scissor_now: bool,
    ) -> IRect {
        let bounds = ops_render_pass::compute_pipeline_bounds(
            rt_width,
            rt_height,
            has_dst_read_bounds,
            dst_read_bounds,
        );
        if flush_scissor_now {
            let enabled = bounds.left > 0
                || bounds.top > 0
                || bounds.right < rt_width
                || bounds.bottom < rt_height;
            self.flush_scissor(drv, enabled, bounds, rt_height, origin);
        }
        bounds
    }

    // ---- Texture Units & Binding ----

    pub fn set_texture_unit<D: GlDriver>(&mut self, drv: &mut D, unit: i32) {
        if unit != self.active_tex_unit {
            drv.active_texture(glc::GR_GL_TEXTURE0 + unit as u32);
            self.active_tex_unit = unit;
        }
    }

    pub fn bind_texture_to_scratch_unit<D: GlDriver>(&mut self, drv: &mut D, target: u32, tex_id: u32) {
        let last = self.tex_units.len() as i32 - 1;
        self.set_texture_unit(drv, last);
        if let Some(ti) = target_to_binding_index(target) {
            self.tex_units[last as usize].bound_uid[ti] = 0;
            self.tex_units[last as usize].modified[ti] = true;
        }
        drv.bind_texture(target, tex_id);
    }

    pub fn reset_texture_bindings<D: GlDriver>(&mut self, drv: &mut D) {
        const TARGETS: [u32; 3] = [
            glc::GR_GL_TEXTURE_2D,
            glc::GR_GL_TEXTURE_RECTANGLE,
            glc::GR_GL_TEXTURE_EXTERNAL,
        ];
        for i in 0..self.tex_units.len() {
            self.set_texture_unit(drv, i as i32);
            for (ti, &target) in TARGETS.iter().enumerate() {
                if self.tex_units[i].modified[ti] {
                    drv.bind_texture(target, 0);
                }
            }
            self.tex_units[i].invalidate_all(true);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn bind_texture<D: GlDriver>(
        &mut self,
        drv: &mut D,
        unit: i32,
        target: u32,
        tex_gl_id: u32,
        tex_uid: u32,
        filter: u32,
        mipmap_mode: u32,
        wrap_x: u32,
        wrap_y: u32,
        max_aniso: i32,
        tex_has_mipmaps: bool,
        tex_max_mipmap_level: i32,
        tex_is_external: bool,
        param_reset_ts: &mut u64,
        sampler_state: &mut SamplerOverriddenStateData,
        nonsampler_state: &mut NonsamplerStateData,
    ) {
        let uidx = unit as usize;
        if let Some(ti) = target_to_binding_index(target) {
            if uidx < self.tex_units.len() && self.tex_units[uidx].bound_uid[ti] != tex_uid {
                self.set_texture_unit(drv, unit);
                drv.bind_texture(target, tex_gl_id);
                self.tex_units[uidx].bound_uid[ti] = tex_uid;
                self.tex_units[uidx].modified[ti] = true;
            }
        }

        let sf = SamplerFilter::from_u32(filter);
        let smm = SamplerMipmapMode::from_u32(mipmap_mode);
        let swx = SamplerWrapMode::from_u32(wrap_x);
        let swy = SamplerWrapMode::from_u32(wrap_y);

        let plan = gpu_state::plan_bind_texture_params(
            sf,
            smm,
            swx,
            swy,
            max_aniso,
            self.caps.mipmap_support,
            tex_has_mipmaps,
            tex_max_mipmap_level,
            tex_is_external,
            *param_reset_ts,
            self.reset_timestamp,
            self.caps.use_sampler_objects,
            self.caps.must_set_any_tex_param_to_enable_mipmapping,
            self.caps.mipmap_lod_control_support,
            self.caps.clamp_to_border_support,
            self.caps.aniso_support,
            self.caps.max_texture_max_anisotropy,
            self.caps.texture_swizzle_support,
            GlStandard::from_u32(self.caps.gl_standard),
            self.caps.mipmap_level_control_support,
            self.caps.dont_set_base_or_max_level_for_external_textures,
            sampler_state,
            nonsampler_state,
        );

        let eff_mm = plan.effective_mipmap_mode;
        if plan.use_sampler_object {
            if let Some(sc) = &mut self.sampler_cache {
                let eff_aniso = if eff_mm != smm { 1 } else { max_aniso };
                sc.bind_sampler(
                    drv,
                    uidx,
                    sf,
                    eff_mm,
                    swx,
                    swy,
                    eff_aniso,
                    self.caps.aniso_support,
                    self.caps.max_texture_max_anisotropy,
                );
            }
            if plan.set_min_filter_workaround_with_sampler_obj {
                self.set_texture_unit(drv, unit);
                drv.tex_parameteri(
                    target,
                    glc::GR_GL_TEXTURE_MIN_FILTER,
                    plan.new_sampler_state.min_filter as i32,
                );
                sampler_state.min_filter = plan.new_sampler_state.min_filter;
            }
        } else {
            if let Some(sc) = &mut self.sampler_cache {
                sc.unbind_sampler(drv, uidx);
            }
            *sampler_state = plan.new_sampler_state;
            if plan.set_mag_filter {
                self.set_texture_unit(drv, unit);
                drv.tex_parameteri(target, glc::GR_GL_TEXTURE_MAG_FILTER, sampler_state.mag_filter as i32);
            }
            if plan.set_min_filter {
                self.set_texture_unit(drv, unit);
                drv.tex_parameteri(target, glc::GR_GL_TEXTURE_MIN_FILTER, sampler_state.min_filter as i32);
            }
            if plan.set_min_lod {
                self.set_texture_unit(drv, unit);
                drv.tex_parameterf(target, glc::GR_GL_TEXTURE_MIN_LOD, sampler_state.min_lod);
            }
            if plan.set_max_lod {
                self.set_texture_unit(drv, unit);
                drv.tex_parameterf(target, glc::GR_GL_TEXTURE_MAX_LOD, sampler_state.max_lod);
            }
            if plan.set_wrap_s {
                self.set_texture_unit(drv, unit);
                drv.tex_parameteri(target, glc::GR_GL_TEXTURE_WRAP_S, sampler_state.wrap_s as i32);
            }
            if plan.set_wrap_t {
                self.set_texture_unit(drv, unit);
                drv.tex_parameteri(target, glc::GR_GL_TEXTURE_WRAP_T, sampler_state.wrap_t as i32);
            }
            if plan.set_border_color {
                self.set_texture_unit(drv, unit);
                drv.tex_parameterfv(target, glc::GR_GL_TEXTURE_BORDER_COLOR, &[0.0, 0.0, 0.0, 0.0]);
            }
            if plan.set_max_aniso {
                drv.tex_parameterf(target, glc::GR_GL_TEXTURE_MAX_ANISOTROPY, sampler_state.max_aniso);
            }
        }

        *nonsampler_state = plan.new_nonsampler_state;
        if plan.set_swizzle_rgba_desktop || plan.set_swizzle_rgba_gles {
            const RGBA: [i32; 4] = [
                glc::GR_GL_RED as i32,
                glc::GR_GL_GREEN as i32,
                glc::GR_GL_BLUE as i32,
                glc::GR_GL_ALPHA as i32,
            ];
            self.set_texture_unit(drv, unit);
            if plan.set_swizzle_rgba_desktop {
                drv.tex_parameteriv(target, glc::GR_GL_TEXTURE_SWIZZLE_RGBA, &RGBA);
            } else {
                drv.tex_parameteri(target, glc::GR_GL_TEXTURE_SWIZZLE_R, RGBA[0]);
                drv.tex_parameteri(target, glc::GR_GL_TEXTURE_SWIZZLE_G, RGBA[1]);
                drv.tex_parameteri(target, glc::GR_GL_TEXTURE_SWIZZLE_B, RGBA[2]);
                drv.tex_parameteri(target, glc::GR_GL_TEXTURE_SWIZZLE_A, RGBA[3]);
            }
        }
        if plan.set_base_mipmap_level {
            self.set_texture_unit(drv, unit);
            drv.tex_parameteri(target, glc::GR_GL_TEXTURE_BASE_LEVEL, nonsampler_state.base_mipmap_level);
        }
        if plan.set_max_mipmap_level {
            self.set_texture_unit(drv, unit);
            drv.tex_parameteri(target, glc::GR_GL_TEXTURE_MAX_LEVEL, nonsampler_state.max_mipmap_level);
        }
        *param_reset_ts = self.reset_timestamp;
    }

    // ---- Buffers ----

    pub fn bind_buffer<D: GlDriver>(
        &mut self,
        drv: &mut D,
        buf_type: u32,
        is_cpu: bool,
        gl_id: u32,
        uid: u32,
    ) -> u32 {
        let idx = (buf_type as usize).min(self.buffers.len() - 1);
        let st = &mut self.buffers[idx];
        if is_cpu {
            if !st.zero_known_bound {
                drv.bind_buffer(st.gl_target, 0);
                st.zero_known_bound = true;
                st.bound_uid = 0;
            }
        } else if uid != st.bound_uid {
            drv.bind_buffer(st.gl_target, gl_id);
            st.zero_known_bound = false;
            st.bound_uid = uid;
        }
        st.gl_target
    }

    pub fn unbind_xfer_buffer<D: GlDriver>(&mut self, drv: &mut D, buf_type: u32) {
        let idx = (buf_type as usize).min(self.buffers.len() - 1);
        let xfer = TransferBufferType::from_u32(self.caps.transfer_buffer_type);
        if gpu_state::should_unbind_xfer_buffer(xfer, self.buffers[idx].zero_known_bound) {
            let target = self.buffers[idx].gl_target;
            drv.bind_buffer(target, 0);
            self.buffers[idx].bound_uid = 0;
            self.buffers[idx].zero_known_bound = true;
        }
    }

    fn exec_invalidate_buffer<D: GlDriver>(
        &self,
        drv: &mut D,
        kind: BufferInvalidateKind,
        target: u32,
        usage: u32,
        buf_id: u32,
        buf_size: usize,
    ) -> u32 {
        match kind {
            BufferInvalidateKind::None => glc::GR_GL_NO_ERROR,
            BufferInvalidateKind::NullBufferData => {
                self.alloc_call(drv, |d, ce| d.buffer_data_null(target, buf_size as isize, usage, ce))
            }
            BufferInvalidateKind::InvalidateBufferData => {
                drv.invalidate_buffer_data(buf_id);
                glc::GR_GL_NO_ERROR
            }
        }
    }

    pub fn create_buffer<D: GlDriver>(
        &mut self,
        drv: &mut D,
        size: usize,
        intended_type: u32,
        access_pattern: u32,
        uid: u32,
    ) -> (u32, u32) {
        let bt = GpuBufferType::from_u32(intended_type).unwrap_or(GpuBufferType::Vertex);
        let ap = AccessPattern::from_u32(access_pattern).unwrap_or(AccessPattern::Dynamic);
        let xfer = TransferBufferType::from_u32(self.caps.transfer_buffer_type);
        let usage = resources::buffer_usage_enum(bt, ap, xfer);
        let id = drv.gen_buffers();
        if id == 0 {
            return (0, usage);
        }
        let target = self.bind_buffer(drv, intended_type, false, id, uid);
        let err = self.alloc_call(drv, |d, ce| d.buffer_data_null(target, size as isize, usage, ce));
        if err != glc::GR_GL_NO_ERROR {
            drv.delete_buffers(id);
            return (0, usage);
        }
        (id, usage)
    }

    pub fn map_buffer<D: GlDriver>(
        &mut self,
        drv: &mut D,
        intended_type: u32,
        buf_id: u32,
        uid: u32,
        usage: u32,
        size: usize,
        map_type: u32,
    ) -> usize {
        let plan = resources::plan_buffer_map(
            MapBufferType::from_u32(self.caps.map_buffer_type),
            InvalidateBufferType::from_u32(self.caps.invalidate_buffer_type),
            BufferMapType::from_u32(map_type),
        );
        match plan.method {
            BufferMapMethod::None => 0,
            BufferMapMethod::MapBuffer => {
                let target = self.bind_buffer(drv, intended_type, false, buf_id, uid);
                if plan.invalidate_kind != BufferInvalidateKind::None {
                    if self.exec_invalidate_buffer(drv, plan.invalidate_kind, target, usage, buf_id, size)
                        != glc::GR_GL_NO_ERROR
                    {
                        return 0;
                    }
                }
                drv.map_buffer(target, plan.access_flags)
            }
            BufferMapMethod::MapBufferRange => {
                let target = self.bind_buffer(drv, intended_type, false, buf_id, uid);
                drv.map_buffer_range(target, 0, size as isize, plan.access_flags)
            }
            BufferMapMethod::MapBufferSubData => {
                let target = self.bind_buffer(drv, intended_type, false, buf_id, uid);
                drv.map_buffer_sub_data(target, 0, size as isize, plan.access_flags)
            }
        }
    }

    pub fn unmap_buffer<D: GlDriver>(
        &mut self,
        drv: &mut D,
        intended_type: u32,
        buf_id: u32,
        uid: u32,
        map_ptr: usize,
    ) {
        let method = resources::plan_buffer_unmap(MapBufferType::from_u32(self.caps.map_buffer_type));
        let target = self.bind_buffer(drv, intended_type, false, buf_id, uid);
        match method {
            BufferUnmapMethod::UnmapBuffer => drv.unmap_buffer(target),
            BufferUnmapMethod::UnmapBufferSubData => drv.unmap_buffer_sub_data(map_ptr),
            BufferUnmapMethod::None => {}
        }
    }

    pub fn update_buffer_data<D: GlDriver>(
        &mut self,
        drv: &mut D,
        intended_type: u32,
        buf_id: u32,
        uid: u32,
        usage: u32,
        buf_size: usize,
        src_addr: usize,
        offset: usize,
        size: usize,
        preserve: bool,
    ) -> bool {
        let target = self.bind_buffer(drv, intended_type, false, buf_id, uid);
        let inv = resources::plan_buffer_update_invalidate(
            preserve,
            InvalidateBufferType::from_u32(self.caps.invalidate_buffer_type),
        );
        if inv != BufferInvalidateKind::None
            && self.exec_invalidate_buffer(drv, inv, target, usage, buf_id, buf_size)
                != glc::GR_GL_NO_ERROR
        {
            return false;
        }
        drv.buffer_sub_data_addr(target, offset as isize, size as isize, src_addr);
        true
    }

    // ---- Framebuffers & Render Targets ----

    pub fn invalidate_bound_rt(&mut self) {
        self.bound_rt_uid = 0;
    }

    pub fn set_bound_rt(&mut self, uid: u32, is_msaa: bool) {
        self.bound_rt_uid = uid;
        self.bound_fbo_is_msaa = is_msaa;
    }

    pub fn is_rt_bound(&self, uid: u32, is_msaa: bool) -> bool {
        self.bound_rt_uid == uid && self.bound_fbo_is_msaa == is_msaa
    }

    fn on_fbo_changed<D: GlDriver>(&mut self, drv: &mut D) {
        if self.has_unflushed_queries && self.caps.flush_queries_before_deleting_or_unbinding_fbo {
            self.forcefully_flush_queries(drv);
        }
    }

    fn create_complete_framebuffer<D: GlDriver>(&mut self, drv: &mut D) {
        self.tried_create_complete_fbo = true;
        let fboid = drv.gen_framebuffers();
        let rbid = drv.gen_renderbuffers();
        if fboid == 0 || rbid == 0 {
            if fboid != 0 {
                drv.delete_framebuffers(fboid);
            }
            if rbid != 0 {
                drv.delete_renderbuffers(rbid);
            }
            return;
        }
        let fmt = gpu_state::complete_fbo_renderbuffer_format(self.caps.rgba8_renderable);
        drv.bind_renderbuffer(glc::GR_GL_RENDERBUFFER, rbid);
        drv.renderbuffer_storage(glc::GR_GL_RENDERBUFFER, fmt, 1, 1, true);
        self.bound_rt_uid = 0;
        drv.bind_framebuffer(glc::GR_GL_FRAMEBUFFER, fboid);
        self.bound_draw_fbo = fboid;
        self.on_fbo_changed(drv);
        drv.framebuffer_renderbuffer(
            glc::GR_GL_FRAMEBUFFER,
            glc::GR_GL_COLOR_ATTACHMENT0,
            glc::GR_GL_RENDERBUFFER,
            rbid,
        );
        if self.caps.is_debug && !self.caps.is_tsan && !self.caps.skip_error_checks {
            let _ = drv.check_framebuffer_status(glc::GR_GL_FRAMEBUFFER);
            if self.caps.rebind_color_attachment_after_check_framebuffer_status {
                drv.framebuffer_renderbuffer(
                    glc::GR_GL_FRAMEBUFFER,
                    glc::GR_GL_COLOR_ATTACHMENT0,
                    glc::GR_GL_RENDERBUFFER,
                    rbid,
                );
            }
        }
        self.complete_fbo_id = fboid;
    }

    pub fn bind_framebuffer<D: GlDriver>(&mut self, drv: &mut D, target: u32, fboid: u32) {
        if self.complete_fbo_id != 0 && fboid != self.complete_fbo_id {
            drv.bind_framebuffer(target, self.complete_fbo_id);
        }
        drv.bind_framebuffer(target, fboid);
        if target == glc::GR_GL_FRAMEBUFFER || target == glc::GR_GL_DRAW_FRAMEBUFFER {
            self.bound_draw_fbo = fboid;
        }
        self.on_fbo_changed(drv);
    }

    pub fn delete_framebuffer<D: GlDriver>(&mut self, drv: &mut D, fboid: u32) {
        let plan = gpu_state::plan_delete_framebuffer_workarounds(
            fboid,
            self.bound_draw_fbo,
            self.has_unflushed_queries,
            self.caps.flush_queries_before_deleting_or_unbinding_fbo,
            self.caps.unbind_attachments_on_bound_render_fbo_delete,
            self.caps.ensure_previous_framebuffer_not_deleted,
        );
        if plan.flush_queries {
            self.forcefully_flush_queries(drv);
        }
        if plan.unbind_attachments {
            drv.framebuffer_renderbuffer(glc::GR_GL_FRAMEBUFFER, glc::GR_GL_COLOR_ATTACHMENT0, glc::GR_GL_RENDERBUFFER, 0);
            drv.framebuffer_renderbuffer(glc::GR_GL_FRAMEBUFFER, glc::GR_GL_STENCIL_ATTACHMENT, glc::GR_GL_RENDERBUFFER, 0);
            drv.framebuffer_renderbuffer(glc::GR_GL_FRAMEBUFFER, glc::GR_GL_DEPTH_ATTACHMENT, glc::GR_GL_RENDERBUFFER, 0);
        }
        if plan.rebind_zero_first {
            self.bound_rt_uid = 0;
            self.bind_framebuffer(drv, glc::GR_GL_FRAMEBUFFER, 0);
        }
        drv.delete_framebuffers(fboid);
        if plan.clear_bound_draw_fbo {
            self.bound_draw_fbo = 0;
            self.on_fbo_changed(drv);
        }
    }

    pub fn bind_temp_fbo_for_tex<D: GlDriver>(
        &mut self,
        drv: &mut D,
        is_src: bool,
        fbo_target: u32,
        tex_target: u32,
        tex_id: u32,
        mip_level: i32,
    ) {
        let fbo_id = if is_src {
            if self.temp_src_fbo_id == 0 {
                self.temp_src_fbo_id = drv.gen_framebuffers();
            }
            self.temp_src_fbo_id
        } else {
            if self.temp_dst_fbo_id == 0 {
                self.temp_dst_fbo_id = drv.gen_framebuffers();
            }
            self.temp_dst_fbo_id
        };
        self.bind_framebuffer(drv, fbo_target, fbo_id);
        drv.framebuffer_texture_2d(fbo_target, glc::GR_GL_COLOR_ATTACHMENT0, tex_target, tex_id, mip_level);
    }

    pub fn ensure_temp_dst_fbo<D: GlDriver>(&mut self, drv: &mut D) -> u32 {
        if self.temp_dst_fbo_id == 0 {
            self.temp_dst_fbo_id = drv.gen_framebuffers();
        }
        self.temp_dst_fbo_id
    }

    #[allow(clippy::too_many_arguments)]
    pub fn rt_bind_internal<D: GlDriver>(
        &mut self,
        drv: &mut D,
        fbo_target: u32,
        single_fbo: u32,
        msaa_fbo: u32,
        use_msaa: bool,
        dmsaa_is_msaa: &mut bool,
        rt_num_samples: i32,
        internal_msaa_cnt: i32,
        tex_target: u32,
        tex_id: u32,
        needs_stencil_bind: &mut bool,
        has_stencil: bool,
        stencil_rb_id: u32,
        stencil_is_packed: bool,
    ) {
        let plan: RtBindPlan = resources::plan_rt_bind_internal(
            single_fbo,
            msaa_fbo,
            use_msaa,
            *dmsaa_is_msaa,
            self.caps.bind_texture0_when_changing_texture_fbo_multisample_count,
            rt_num_samples,
            internal_msaa_cnt,
            *needs_stencil_bind,
            has_stencil,
            stencil_is_packed,
        );
        self.bind_framebuffer(drv, fbo_target, plan.fbo_id);
        if plan.reconfigure_dmsaa_tex_attachment {
            if plan.bind_texture0_first {
                drv.framebuffer_texture_2d(fbo_target, glc::GR_GL_COLOR_ATTACHMENT0, glc::GR_GL_TEXTURE_2D, 0, 0);
            }
            if plan.attach_tex_multisample {
                drv.framebuffer_texture_2d_multisample(
                    fbo_target,
                    glc::GR_GL_COLOR_ATTACHMENT0,
                    tex_target,
                    tex_id,
                    0,
                    plan.tex_sample_count,
                );
            } else {
                drv.framebuffer_texture_2d(fbo_target, glc::GR_GL_COLOR_ATTACHMENT0, tex_target, tex_id, 0);
            }
            *dmsaa_is_msaa = plan.new_dmsaa_is_multisample;
            *needs_stencil_bind = true;
        }
        if plan.bind_stencil {
            if has_stencil {
                drv.framebuffer_renderbuffer(fbo_target, glc::GR_GL_STENCIL_ATTACHMENT, glc::GR_GL_RENDERBUFFER, stencil_rb_id);
                drv.framebuffer_renderbuffer(
                    fbo_target,
                    glc::GR_GL_DEPTH_ATTACHMENT,
                    glc::GR_GL_RENDERBUFFER,
                    if plan.attach_packed_depth { stencil_rb_id } else { 0 },
                );
            } else {
                drv.framebuffer_renderbuffer(fbo_target, glc::GR_GL_STENCIL_ATTACHMENT, glc::GR_GL_RENDERBUFFER, 0);
                drv.framebuffer_renderbuffer(fbo_target, glc::GR_GL_DEPTH_ATTACHMENT, glc::GR_GL_RENDERBUFFER, 0);
            }
            if self.caps.is_debug
                && !self.caps.skip_error_checks
                && !self.caps.rebind_color_attachment_after_check_framebuffer_status
            {
                let _ = drv.check_framebuffer_status(fbo_target);
            }
            *needs_stencil_bind = false;
        }
    }

    pub fn rt_release<D: GlDriver>(
        &mut self,
        drv: &mut D,
        is_borrowed: bool,
        single_fbo: u32,
        msaa_fbo: u32,
        ms_color_rb: u32,
    ) {
        let plan = resources::plan_rt_release(is_borrowed, single_fbo, msaa_fbo, ms_color_rb);
        if plan.delete_single_fbo {
            self.delete_framebuffer(drv, single_fbo);
        }
        if plan.delete_multisample_fbo {
            self.delete_framebuffer(drv, msaa_fbo);
        }
        if plan.delete_ms_color_rb {
            drv.delete_renderbuffers(ms_color_rb);
        }
    }

    pub fn renderbuffer_storage_msaa<D: GlDriver>(
        &self,
        drv: &mut D,
        sample_count: i32,
        fmt: u32,
        w: i32,
        h: i32,
    ) -> bool {
        let kind = resources::plan_msaa_renderbuffer_storage(MsFboType::from_u32(self.caps.ms_fbo_type));
        self.alloc_call(drv, |d, ce| {
            d.renderbuffer_storage_msaa(kind, glc::GR_GL_RENDERBUFFER, sample_count, fmt, w, h, ce)
        }) == glc::GR_GL_NO_ERROR
    }

    pub fn create_attachment_rb<D: GlDriver>(
        &self,
        drv: &mut D,
        is_stencil: bool,
        sample_cnt: i32,
        gl_fmt: u32,
        w: i32,
        h: i32,
    ) -> u32 {
        let rb = drv.gen_renderbuffers();
        if rb == 0 {
            return 0;
        }
        drv.bind_renderbuffer(glc::GR_GL_RENDERBUFFER, rb);
        let ms = MsFboType::from_u32(self.caps.ms_fbo_type);
        let kind = if is_stencil || sample_cnt <= 1 {
            resources::plan_stencil_renderbuffer_storage(sample_cnt, ms)
        } else {
            resources::plan_msaa_renderbuffer_storage(ms)
        };
        let err = self.alloc_call(drv, |d, ce| {
            if kind == RenderbufferStorageKind::SingleSample {
                d.renderbuffer_storage(glc::GR_GL_RENDERBUFFER, gl_fmt, w, h, ce);
            } else {
                d.renderbuffer_storage_msaa(kind, glc::GR_GL_RENDERBUFFER, sample_cnt, gl_fmt, w, h, ce);
            }
        });
        if err != glc::GR_GL_NO_ERROR {
            drv.delete_renderbuffers(rb);
            return 0;
        }
        rb
    }

    // ---- Command Buffer, Clear, Resolve, PrepareToDraw ----

    #[allow(clippy::too_many_arguments)]
    pub fn begin_command_buffer<D: GlDriver>(
        &mut self,
        drv: &mut D,
        origin: SurfaceOrigin,
        rt_h: i32,
        bounds: IRect,
        color_load_op: u32,
        clear_color: [f32; 4],
        stencil_load_op: u32,
        stencil_store_op: u32,
    ) -> bool {
        let plan = gpu_state::plan_begin_command_buffer(
            self.caps.tiled_rendering_support,
            origin,
            rt_h,
            bounds,
            LoadOp::from_u32(color_load_op),
            LoadOp::from_u32(stencil_load_op),
            StoreOp::from_u32(stencil_store_op),
        );
        if plan.start_tiling {
            drv.start_tiling(
                plan.tiling_bounds.x as u32,
                plan.tiling_bounds.y as u32,
                plan.tiling_bounds.width as u32,
                plan.tiling_bounds.height as u32,
                plan.tiling_preserve_mask,
            );
        }
        if plan.clear_color {
            self.flush_clear_color(drv, clear_color);
            self.flush_color_write(drv, true);
        }
        if plan.clear_stencil {
            drv.stencil_mask(0xFFFF_FFFF);
            drv.clear_stencil(0);
        }
        if plan.clear_mask != 0 {
            self.flush_scissor_test(drv, false);
            self.disable_window_rectangles(drv);
            drv.clear(plan.clear_mask);
            return plan.clear_color;
        }
        false
    }

    pub fn end_command_buffer<D: GlDriver>(
        &mut self,
        drv: &mut D,
        rt_uid: u32,
        use_msaa: bool,
        is_fbo0: bool,
        color_store_op: u32,
        stencil_load_op: u32,
        stencil_store_op: u32,
    ) -> bool {
        if rt_uid != self.bound_rt_uid || use_msaa != self.bound_fbo_is_msaa {
            return false;
        }
        let plan = gpu_state::plan_end_command_buffer(
            InvalidateFbType::from_u32(self.caps.invalidate_fb_type),
            self.caps.tiled_rendering_support,
            is_fbo0,
            StoreOp::from_u32(color_store_op),
            LoadOp::from_u32(stencil_load_op),
            StoreOp::from_u32(stencil_store_op),
        );
        if plan.discard_count > 0 {
            let atts = &plan.discard_attachments[..plan.discard_count as usize];
            if plan.invalidate_fb_type == InvalidateFbType::Invalidate {
                drv.invalidate_framebuffer(glc::GR_GL_FRAMEBUFFER, atts);
            } else {
                drv.discard_framebuffer(glc::GR_GL_FRAMEBUFFER, atts);
            }
        }
        if plan.end_tiling {
            drv.end_tiling(plan.tiling_preserve_mask);
        }
        true
    }

    pub fn clear_color_pass<D: GlDriver>(
        &mut self,
        drv: &mut D,
        scissor_enabled: bool,
        scissor_rect: IRect,
        rt_h: i32,
        origin: SurfaceOrigin,
        color: [f32; 4],
    ) {
        self.flush_scissor_test(drv, scissor_enabled);
        if scissor_enabled {
            self.flush_scissor_rect(drv, scissor_rect, rt_h, origin);
        }
        self.disable_window_rectangles(drv);
        self.flush_color_write(drv, true);
        self.flush_clear_color(drv, color);
        drv.clear(glc::GR_GL_COLOR_BUFFER_BIT);
    }

    pub fn clear_stencil_clip<D: GlDriver>(
        &mut self,
        drv: &mut D,
        scissor_enabled: bool,
        scissor_rect: IRect,
        rt_h: i32,
        origin: SurfaceOrigin,
        stencil_bits: i32,
        inside_mask: bool,
    ) {
        let plan = gpu_state::plan_clear_stencil_clip(stencil_bits, inside_mask);
        self.flush_scissor_test(drv, scissor_enabled);
        if scissor_enabled {
            self.flush_scissor_rect(drv, scissor_rect, rt_h, origin);
        }
        self.disable_window_rectangles(drv);
        drv.stencil_mask(plan.stencil_mask);
        drv.clear_stencil(plan.clear_value);
        drv.clear(glc::GR_GL_STENCIL_BUFFER_BIT);
        self.stencil_valid = false;
    }

    /// Executes resolve blit/resolve; returns `Some((read_is_msaa, discard_attachment))` only if
    /// the `kDiscard` path needs the caller to bind `rt` before `glDiscardFramebuffer`.
    pub fn resolve_render_fbos<D: GlDriver>(
        &mut self,
        drv: &mut D,
        resolve_rect: IRect,
        rt_h: i32,
        direction: u8,
        invalidate_read: bool,
        read_is_fbo0: bool,
    ) -> (bool, bool, u32) {
        self.bound_rt_uid = 0;
        let plan = gpu_state::plan_resolve_render_fbos(
            MsFboType::from_u32(self.caps.ms_fbo_type),
            InvalidateFbType::from_u32(self.caps.invalidate_fb_type),
            ResolveDirection::from_u8(direction),
            invalidate_read,
            read_is_fbo0,
        );
        if plan.use_apple_resolve {
            self.flush_scissor_test(drv, true);
            self.flush_scissor_rect(drv, resolve_rect, rt_h, SurfaceOrigin::TopLeft);
            self.disable_window_rectangles(drv);
            drv.resolve_multisample_framebuffer();
        } else {
            self.flush_scissor_test(drv, false);
            self.disable_window_rectangles(drv);
            drv.blit_framebuffer(
                resolve_rect.left,
                resolve_rect.top,
                resolve_rect.right,
                resolve_rect.bottom,
                resolve_rect.left,
                resolve_rect.top,
                resolve_rect.right,
                resolve_rect.bottom,
                glc::GR_GL_COLOR_BUFFER_BIT,
                glc::GR_GL_NEAREST,
            );
        }
        if plan.invalidate_read_buffer {
            if plan.invalidate_fb_type == InvalidateFbType::Invalidate {
                drv.invalidate_framebuffer(glc::GR_GL_READ_FRAMEBUFFER, &[plan.discard_attachment]);
            } else {
                return (true, plan.read_buffer_is_msaa, plan.discard_attachment);
            }
        }
        (false, false, 0)
    }

    pub fn prepare_to_draw<D: GlDriver>(&mut self, drv: &mut D, prim_type: u8) -> u32 {
        let prim = PrimitiveType::from_u8(prim_type).unwrap_or(PrimitiveType::Triangles);
        let plan = gpu_state::plan_prepare_to_draw(
            prim,
            self.last_prim_valid,
            self.last_prim_type,
            self.caps.requires_cull_face_toggle,
        );
        if plan.toggle_cull_face {
            drv.enable(glc::GR_GL_CULL_FACE);
            drv.disable(glc::GR_GL_CULL_FACE);
        }
        self.last_prim_type = prim;
        self.last_prim_valid = true;
        plan.gl_primitive_type
    }

    // ---- Vertex Attrib / VAO Execution ----

    #[allow(clippy::too_many_arguments)]
    pub fn attrib_set<D: GlDriver>(
        &mut self,
        drv: &mut D,
        slot: &mut CachedAttribSlot,
        index: u32,
        is_cpu: bool,
        cpu_addr: usize,
        gpu_buf_gl_id: u32,
        gpu_buf_uid: u32,
        cpu_type: u32,
        gpu_type: i32,
        gpu_type_is_float: bool,
        stride: i32,
        offset_in_bytes: usize,
        divisor: i32,
    ) -> bool {
        let Some(plan) = vertex_array::plan_attrib_set(
            slot,
            is_cpu,
            cpu_addr,
            gpu_buf_uid,
            cpu_type,
            gpu_type,
            gpu_type_is_float,
            stride,
            offset_in_bytes,
            divisor,
            self.caps.draw_instanced_support,
        ) else {
            return false;
        };
        slot.using_cpu_buffer = plan.updated_slot.using_cpu_buffer;
        if !plan.updated_slot.using_cpu_buffer {
            slot.vertex_buffer_unique_id = if is_cpu { 0 } else { gpu_buf_uid };
        }
        if plan.need_pointer_update {
            self.bind_buffer(drv, GpuBufferType::Vertex as u32, is_cpu, gpu_buf_gl_id, gpu_buf_uid);
            if plan.use_float_pointer {
                drv.vertex_attrib_pointer(
                    index,
                    plan.layout.count as i32,
                    plan.layout.gl_type as u32,
                    plan.layout.normalized,
                    stride,
                    plan.effective_offset,
                );
            } else {
                drv.vertex_attrib_i_pointer(
                    index,
                    plan.layout.count as i32,
                    plan.layout.gl_type as u32,
                    stride,
                    plan.effective_offset,
                );
            }
            slot.cpu_type = cpu_type;
            slot.gpu_type = gpu_type;
            slot.stride = stride;
            slot.offset = plan.effective_offset;
        }
        if plan.need_divisor_update {
            drv.vertex_attrib_divisor(index, divisor as u32);
            slot.divisor = plan.updated_slot.divisor;
        }
        true
    }

    pub fn enable_vertex_arrays<D: GlDriver>(
        &self,
        drv: &mut D,
        enable_state_valid: &mut bool,
        cur_num_enabled: &mut i32,
        total_attrib_count: i32,
        desired_enabled: i32,
        cur_prim_restart: &mut bool,
        desired_prim_restart: bool,
    ) {
        let plan = vertex_array::plan_enable_vertex_arrays(
            *enable_state_valid,
            *cur_num_enabled,
            total_attrib_count,
            desired_enabled,
            self.caps.use_primitive_restart,
            *cur_prim_restart,
            desired_prim_restart,
        );
        for i in plan.enable_start..plan.enable_end {
            drv.enable_vertex_attrib_array(i as u32);
        }
        for i in plan.disable_start..plan.disable_end {
            drv.disable_vertex_attrib_array(i as u32);
        }
        *cur_num_enabled = plan.new_num_enabled;
        match plan.primitive_restart_action {
            PrimitiveRestartAction::Enable => drv.enable(glc::GR_GL_PRIMITIVE_RESTART_FIXED_INDEX),
            PrimitiveRestartAction::Disable => drv.disable(glc::GR_GL_PRIMITIVE_RESTART_FIXED_INDEX),
            PrimitiveRestartAction::NoChange => {}
        }
        *cur_prim_restart = plan.new_primitive_restart_enabled;
        *enable_state_valid = true;
    }

    pub fn vao_bind_index_buffer<D: GlDriver>(
        &self,
        drv: &mut D,
        is_cpu: bool,
        cur_idx_uid: &mut u32,
        new_gpu_uid: u32,
        new_gpu_gl_id: u32,
    ) {
        let (action, next_uid) =
            vertex_array::plan_vao_bind_index_buffer(is_cpu, *cur_idx_uid, new_gpu_uid);
        match action {
            IndexBufferBindAction::BindZero => drv.bind_buffer(glc::GR_GL_ELEMENT_ARRAY_BUFFER, 0),
            IndexBufferBindAction::BindGpuBuffer => {
                drv.bind_buffer(glc::GR_GL_ELEMENT_ARRAY_BUFFER, new_gpu_gl_id);
                *cur_idx_uid = next_uid;
            }
            IndexBufferBindAction::NoChange => {}
        }
    }

    // ---- Draw Execution (`GrGLOpsRenderPass`) ----

    pub fn draw_arrays<D: GlDriver>(&mut self, drv: &mut D, prim_type: u8, base_vertex: i32, vertex_count: i32) {
        let mode = self.prepare_to_draw(drv, prim_type);
        drv.draw_arrays(mode, base_vertex, vertex_count);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_indexed<D: GlDriver>(
        &mut self,
        drv: &mut D,
        prim_type: u8,
        method: u32,
        index_count: i32,
        min_index: u16,
        max_index: u16,
        base_vertex: i32,
        index_addr: usize,
    ) {
        let mode = self.prepare_to_draw(drv, prim_type);
        match method {
            0 => drv.draw_elements_instanced_base_vertex_base_instance(
                mode,
                index_count,
                glc::GR_GL_UNSIGNED_SHORT as u32,
                index_addr,
                1,
                base_vertex,
                0,
            ),
            1 => drv.draw_range_elements(
                mode,
                min_index as u32,
                max_index as u32,
                index_count,
                glc::GR_GL_UNSIGNED_SHORT as u32,
                index_addr,
            ),
            _ => drv.draw_elements(mode, index_count, glc::GR_GL_UNSIGNED_SHORT as u32, index_addr),
        }
    }

    pub fn draw_arrays_instanced<D: GlDriver>(
        &mut self,
        drv: &mut D,
        prim_type: u8,
        base_vertex: i32,
        vertex_count: i32,
        instance_count: i32,
        base_instance: u32,
        use_base_instance: bool,
    ) {
        let mode = self.prepare_to_draw(drv, prim_type);
        if use_base_instance {
            drv.draw_arrays_instanced_base_instance(
                mode,
                base_vertex,
                vertex_count,
                instance_count,
                base_instance,
            );
        } else {
            drv.draw_arrays_instanced(mode, base_vertex, vertex_count, instance_count);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_elements_instanced<D: GlDriver>(
        &mut self,
        drv: &mut D,
        prim_type: u8,
        index_count: i32,
        index_addr: usize,
        instance_count: i32,
        base_vertex: i32,
        base_instance: u32,
        use_base_instance: bool,
    ) {
        let mode = self.prepare_to_draw(drv, prim_type);
        if use_base_instance {
            drv.draw_elements_instanced_base_vertex_base_instance(
                mode,
                index_count,
                glc::GR_GL_UNSIGNED_SHORT as u32,
                index_addr,
                instance_count,
                base_vertex,
                base_instance,
            );
        } else if base_vertex != 0 {
            drv.draw_elements_instanced_base_vertex_base_instance(
                mode,
                index_count,
                glc::GR_GL_UNSIGNED_SHORT as u32,
                index_addr,
                instance_count,
                base_vertex,
                0,
            );
        } else {
            drv.draw_elements_instanced(
                mode,
                index_count,
                glc::GR_GL_UNSIGNED_SHORT as u32,
                index_addr,
                instance_count,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_indirect<D: GlDriver>(
        &mut self,
        drv: &mut D,
        prim_type: u8,
        indexed: bool,
        is_cpu: bool,
        buf_gl_id: u32,
        buf_uid: u32,
        cpu_addr: usize,
        offset: usize,
        draw_count: i32,
        cmds_arrays: &[DrawIndirectCommand],
        cmds_indexed: &[DrawIndexedIndirectCommand],
        has_idx_buf: bool,
        idx_is_cpu: bool,
        cpu_idx_addr: usize,
    ) -> i32 {
        let strategy = ops_render_pass::plan_indirect_draw_strategy(
            MultiDrawType::from_u32(self.caps.multi_draw_type),
            draw_count,
        );
        if strategy == IndirectDrawStrategy::AngleOrWebGL {
            let mode = self.prepare_to_draw(drv, prim_type);
            if !indexed {
                let mut firsts = [0i32; 128];
                let mut counts = [0i32; 128];
                let mut insts = [0i32; 128];
                let mut bases = [0u32; 128];
                let mut pos = 0usize;
                while pos < cmds_arrays.len() {
                    let n = ops_render_pass::unpack_indirect_arrays_batch(
                        &cmds_arrays[pos..],
                        &mut firsts,
                        &mut counts,
                        &mut insts,
                        &mut bases,
                    );
                    if n == 1 {
                        drv.draw_arrays_instanced_base_instance(
                            mode, firsts[0], counts[0], insts[0], bases[0],
                        );
                    } else if n > 1 {
                        drv.multi_draw_arrays_instanced_base_instance(
                            mode,
                            &firsts[..n],
                            &counts[..n],
                            &insts[..n],
                            &bases[..n],
                        );
                    }
                    pos += n;
                }
            } else {
                let mut counts = [0i32; 128];
                let mut indices = [0usize; 128];
                let mut insts = [0i32; 128];
                let mut bverts = [0i32; 128];
                let mut binsts = [0u32; 128];
                let mut pos = 0usize;
                while pos < cmds_indexed.len() {
                    let n = ops_render_pass::unpack_indexed_indirect_batch(
                        &cmds_indexed[pos..],
                        has_idx_buf,
                        idx_is_cpu,
                        cpu_idx_addr,
                        &mut counts,
                        &mut indices,
                        &mut insts,
                        &mut bverts,
                        &mut binsts,
                    );
                    if n == 1 {
                        drv.draw_elements_instanced_base_vertex_base_instance(
                            mode,
                            counts[0],
                            glc::GR_GL_UNSIGNED_SHORT as u32,
                            indices[0],
                            insts[0],
                            bverts[0],
                            binsts[0],
                        );
                    } else if n > 1 {
                        drv.multi_draw_elements_instanced_base_vertex_base_instance(
                            mode,
                            &counts[..n],
                            glc::GR_GL_UNSIGNED_SHORT as u32,
                            &indices[..n],
                            &insts[..n],
                            &bverts[..n],
                            &binsts[..n],
                        );
                    }
                    pos += n;
                }
            }
            return 1; // 1 draw stats increment
        }

        self.bind_buffer(drv, GpuBufferType::DrawIndirect as u32, is_cpu, buf_gl_id, buf_uid);
        let cmd_size = if indexed {
            core::mem::size_of::<DrawIndexedIndirectCommand>()
        } else {
            core::mem::size_of::<DrawIndirectCommand>()
        };
        if strategy == IndirectDrawStrategy::MultiDrawIndirect {
            let mode = self.prepare_to_draw(drv, prim_type);
            let addr = ops_render_pass::compute_indirect_buffer_address(is_cpu, cpu_addr, offset);
            if indexed {
                drv.multi_draw_elements_indirect(
                    mode,
                    glc::GR_GL_UNSIGNED_SHORT as u32,
                    addr,
                    draw_count,
                    cmd_size as i32,
                );
            } else {
                drv.multi_draw_arrays_indirect(mode, addr, draw_count, cmd_size as i32);
            }
            return -1; // original code returns early before didDrawTo (1 draw)
        }
        let mut cur_off = offset;
        for _ in 0..draw_count {
            let mode = self.prepare_to_draw(drv, prim_type);
            let addr = ops_render_pass::compute_indirect_buffer_address(is_cpu, cpu_addr, cur_off);
            if indexed {
                drv.draw_elements_indirect(mode, glc::GR_GL_UNSIGNED_SHORT as u32, addr);
            } else {
                drv.draw_arrays_indirect(mode, addr);
            }
            cur_off += cmd_size;
        }
        draw_count
    }

    // ---- Texture Creation, Upload, Readback & Copy ----

    fn set_initial_tex_params<D: GlDriver>(drv: &mut D, target: u32) -> SamplerOverriddenStateData {
        let s = SamplerOverriddenStateData {
            min_filter: glc::GR_GL_NEAREST,
            mag_filter: glc::GR_GL_NEAREST,
            wrap_s: glc::GR_GL_CLAMP_TO_EDGE,
            wrap_t: glc::GR_GL_CLAMP_TO_EDGE,
            min_lod: -1000.0,
            max_lod: 1000.0,
            max_aniso: 1.0,
            border_color_invalid: false,
        };
        drv.tex_parameteri(target, glc::GR_GL_TEXTURE_MAG_FILTER, s.mag_filter as i32);
        drv.tex_parameteri(target, glc::GR_GL_TEXTURE_MIN_FILTER, s.min_filter as i32);
        drv.tex_parameteri(target, glc::GR_GL_TEXTURE_WRAP_S, s.wrap_s as i32);
        drv.tex_parameteri(target, glc::GR_GL_TEXTURE_WRAP_T, s.wrap_t as i32);
        s
    }

    #[allow(clippy::too_many_arguments)]
    pub fn create_texture<D: GlDriver>(
        &mut self,
        drv: &mut D,
        w: i32,
        h: i32,
        target: u32,
        is_renderable: bool,
        mip_levels: i32,
        is_protected: bool,
        internal_format: u32,
        use_tex_storage: bool,
        external_format: u32,
        external_type: u32,
        label: &str,
        out_initial_state: Option<&mut SamplerOverriddenStateData>,
    ) -> u32 {
        let id = drv.gen_textures();
        if id == 0 {
            return 0;
        }
        self.bind_texture_to_scratch_unit(drv, target, id);
        if self.caps.debug_support {
            drv.object_label(glc::GR_GL_TEXTURE, id, if label.is_empty() { "Skia" } else { label });
        }
        if is_renderable && self.caps.texture_usage_support {
            drv.tex_parameteri(target, glc::GR_GL_TEXTURE_USAGE, glc::GR_GL_FRAMEBUFFER_ATTACHMENT as i32);
        }
        let init_state = Self::set_initial_tex_params(drv, target);
        if let Some(out) = out_initial_state {
            *out = init_state;
        }
        if is_protected {
            if self.caps.supports_protected_content {
                drv.tex_parameteri(target, glc::GR_GL_TEXTURE_PROTECTED_EXT, glc::GR_GL_TRUE as i32);
            } else {
                drv.delete_textures(id);
                return 0;
            }
        }

        let mut success = false;
        if internal_format != 0 {
            if use_tex_storage {
                let lc = mip_levels.max(1);
                success = self.alloc_call(drv, |d, ce| {
                    d.tex_storage_2d(target, lc, internal_format, w, h, ce)
                }) == glc::GR_GL_NO_ERROR;
            } else if external_format != 0 && external_type != 0 {
                self.unbind_xfer_buffer(drv, GpuBufferType::XferCpuToGpu as u32);
                let mut err = glc::GR_GL_NO_ERROR;
                for level in 0..mip_levels {
                    if err != glc::GR_GL_NO_ERROR {
                        break;
                    }
                    let cw = (w >> level).max(1);
                    let ch = (h >> level).max(1);
                    err = self.alloc_call(drv, |d, ce| {
                        d.tex_image_2d_null(
                            target,
                            level,
                            internal_format as i32,
                            cw,
                            ch,
                            external_format,
                            external_type,
                            ce,
                        )
                    });
                }
                success = err == glc::GR_GL_NO_ERROR;
            }
        }
        if success {
            id
        } else {
            drv.delete_textures(id);
            0
        }
    }

    pub fn create_compressed_texture_2d<D: GlDriver>(
        &mut self,
        drv: &mut D,
        is_protected: bool,
        out_initial_state: &mut SamplerOverriddenStateData,
    ) -> u32 {
        let id = drv.gen_textures();
        if id == 0 {
            return 0;
        }
        self.bind_texture_to_scratch_unit(drv, glc::GR_GL_TEXTURE_2D, id);
        if self.caps.debug_support {
            drv.object_label(glc::GR_GL_TEXTURE, id, "Skia");
        }
        *out_initial_state = Self::set_initial_tex_params(drv, glc::GR_GL_TEXTURE_2D);
        if is_protected {
            if self.caps.supports_protected_content {
                drv.tex_parameteri(
                    glc::GR_GL_TEXTURE_2D,
                    glc::GR_GL_TEXTURE_PROTECTED_EXT,
                    glc::GR_GL_TRUE as i32,
                );
            } else {
                drv.delete_textures(id);
                return 0;
            }
        }
        id
    }

    #[allow(clippy::too_many_arguments)]
    pub fn upload_tex_data<D: GlDriver>(
        &mut self,
        drv: &mut D,
        target: u32,
        dst_rect: IRect,
        external_format: u32,
        external_type: u32,
        bpp: usize,
        pixel_addrs: &[usize],
        row_bytes: &[usize],
    ) {
        let mut restore_row_length = false;
        self.unbind_xfer_buffer(drv, GpuBufferType::XferCpuToGpu as u32);
        drv.pixel_storei(glc::GR_GL_UNPACK_ALIGNMENT, 1);

        let mut w = dst_rect.width();
        let mut h = dst_rect.height();
        for level in 0..pixel_addrs.len() {
            if pixel_addrs[level] != 0 {
                let trim_rb = (w as usize) * bpp;
                let plan = gpu_state::plan_upload_tex_row_length(
                    self.caps.write_pixels_row_bytes_support,
                    row_bytes[level],
                    trim_rb,
                    bpp,
                    restore_row_length,
                );
                if plan.set_unpack_row_length {
                    drv.pixel_storei(glc::GR_GL_UNPACK_ROW_LENGTH, plan.row_length);
                    restore_row_length = true;
                }
                drv.tex_sub_image_2d_addr(
                    target,
                    level as i32,
                    dst_rect.left,
                    dst_rect.top,
                    w,
                    h,
                    external_format,
                    external_type,
                    pixel_addrs[level],
                );
            }
            w = (w >> 1).max(1);
            h = (h >> 1).max(1);
        }
        if restore_row_length {
            drv.pixel_storei(glc::GR_GL_UNPACK_ROW_LENGTH, 0);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn upload_compressed_tex_data<D: GlDriver>(
        &mut self,
        drv: &mut D,
        target: u32,
        internal_format: u32,
        use_tex_storage: bool,
        w0: i32,
        h0: i32,
        data_addr: usize,
        level_sizes: &[usize],
    ) -> bool {
        self.unbind_xfer_buffer(drv, GpuBufferType::XferCpuToGpu as u32);
        let num_levels = level_sizes.len() as i32;
        if use_tex_storage {
            if self.alloc_call(drv, |d, ce| {
                d.tex_storage_2d(target, num_levels, internal_format, w0, h0, ce)
            }) != glc::GR_GL_NO_ERROR
            {
                return false;
            }
        }
        let mut w = w0;
        let mut h = h0;
        let mut off = 0usize;
        for (level, &sz) in level_sizes.iter().enumerate() {
            let err = if use_tex_storage {
                self.alloc_call(drv, |d, ce| {
                    d.compressed_tex_sub_image_2d_addr(
                        target,
                        level as i32,
                        0,
                        0,
                        w,
                        h,
                        internal_format,
                        sz as i32,
                        data_addr + off,
                        ce,
                    )
                })
            } else {
                self.alloc_call(drv, |d, ce| {
                    d.compressed_tex_image_2d_addr(
                        target,
                        level as i32,
                        internal_format,
                        w,
                        h,
                        sz as i32,
                        data_addr + off,
                        ce,
                    )
                })
            };
            if err != glc::GR_GL_NO_ERROR {
                return false;
            }
            off += sz;
            w = (w / 2).max(1);
            h = (h / 2).max(1);
        }
        true
    }

    #[allow(clippy::too_many_arguments)]
    pub fn create_rt_objects<D: GlDriver>(
        &mut self,
        drv: &mut D,
        gl_format: u32,
        tex_target: u32,
        tex_id: u32,
        w: i32,
        h: i32,
        sample_count: i32,
        color_rb_format: u32,
        out_single_fbo: &mut u32,
        out_msaa_fbo: &mut u32,
        out_ms_color_rb: &mut u32,
        out_total_samples: &mut i32,
    ) -> bool {
        const UNRESOLVABLE: u32 = 0; // Matches GrGLRenderTarget::kUnresolvableFBOID == 0.
        *out_single_fbo = 0;
        *out_msaa_fbo = 0;
        *out_ms_color_rb = 0;
        *out_total_samples = 0;

        let msaa_mode = gpu_state::plan_create_rt_msaa_mode(
            GlFormat::from_u32(gl_format),
            sample_count,
            MsFboType::from_u32(self.caps.ms_fbo_type),
            self.caps.uses_implicit_msaa_resolve,
        );
        if matches!(msaa_mode, gpu_state::CreateRtMsaaMode::Invalid) {
            return false;
        }

        let single_fbo = drv.gen_framebuffers();
        if single_fbo == 0 {
            return false;
        }
        *out_single_fbo = single_fbo;

        let fail_cleanup = |exec: &mut Self, d: &mut D, s_fbo: u32, m_fbo: u32, rb: u32| {
            if rb != 0 {
                d.delete_renderbuffers(rb);
            }
            if m_fbo != s_fbo && m_fbo != 0 && m_fbo != UNRESOLVABLE {
                exec.delete_framebuffer(d, m_fbo);
            }
            if s_fbo != 0 {
                exec.delete_framebuffer(d, s_fbo);
            }
        };

        let msaa_fbo: u32;
        let mut ms_rb = 0u32;
        match msaa_mode {
            gpu_state::CreateRtMsaaMode::SingleSample => msaa_fbo = UNRESOLVABLE,
            gpu_state::CreateRtMsaaMode::ImplicitMsaaResolve => msaa_fbo = single_fbo,
            gpu_state::CreateRtMsaaMode::SeparateMsaaRenderbuffer => {
                msaa_fbo = drv.gen_framebuffers();
                if msaa_fbo == 0 {
                    fail_cleanup(self, drv, single_fbo, msaa_fbo, ms_rb);
                    return false;
                }
                ms_rb = drv.gen_renderbuffers();
                if ms_rb == 0 {
                    fail_cleanup(self, drv, single_fbo, msaa_fbo, ms_rb);
                    return false;
                }
            }
            gpu_state::CreateRtMsaaMode::Invalid => unreachable!(),
        }

        self.bound_rt_uid = 0;
        let mut total_samples = 0i32;
        if ms_rb != 0 {
            drv.bind_renderbuffer(glc::GR_GL_RENDERBUFFER, ms_rb);
            if !self.renderbuffer_storage_msaa(drv, sample_count, color_rb_format, w, h) {
                fail_cleanup(self, drv, single_fbo, msaa_fbo, ms_rb);
                return false;
            }
            self.bind_framebuffer(drv, glc::GR_GL_FRAMEBUFFER, msaa_fbo);
            drv.framebuffer_renderbuffer(
                glc::GR_GL_FRAMEBUFFER,
                glc::GR_GL_COLOR_ATTACHMENT0,
                glc::GR_GL_RENDERBUFFER,
                ms_rb,
            );
            if !self.caps.is_tsan && !self.caps.skip_error_checks {
                if drv.check_framebuffer_status(glc::GR_GL_FRAMEBUFFER) != glc::GR_GL_FRAMEBUFFER_COMPLETE {
                    fail_cleanup(self, drv, single_fbo, msaa_fbo, ms_rb);
                    return false;
                }
                if self.caps.rebind_color_attachment_after_check_framebuffer_status {
                    drv.framebuffer_renderbuffer(glc::GR_GL_FRAMEBUFFER, glc::GR_GL_COLOR_ATTACHMENT0, glc::GR_GL_RENDERBUFFER, 0);
                    drv.framebuffer_renderbuffer(glc::GR_GL_FRAMEBUFFER, glc::GR_GL_COLOR_ATTACHMENT0, glc::GR_GL_RENDERBUFFER, ms_rb);
                }
            }
            total_samples += sample_count;
        }

        self.bind_framebuffer(drv, glc::GR_GL_FRAMEBUFFER, single_fbo);
        drv.framebuffer_texture_2d(glc::GR_GL_FRAMEBUFFER, glc::GR_GL_COLOR_ATTACHMENT0, tex_target, tex_id, 0);
        if !self.caps.is_tsan && !self.caps.skip_error_checks {
            if drv.check_framebuffer_status(glc::GR_GL_FRAMEBUFFER) != glc::GR_GL_FRAMEBUFFER_COMPLETE {
                fail_cleanup(self, drv, single_fbo, msaa_fbo, ms_rb);
                return false;
            }
            if self.caps.rebind_color_attachment_after_check_framebuffer_status {
                drv.framebuffer_texture_2d(glc::GR_GL_FRAMEBUFFER, glc::GR_GL_COLOR_ATTACHMENT0, tex_target, 0, 0);
                drv.framebuffer_texture_2d(glc::GR_GL_FRAMEBUFFER, glc::GR_GL_COLOR_ATTACHMENT0, tex_target, tex_id, 0);
            }
        }
        total_samples += 1;

        *out_single_fbo = single_fbo;
        *out_msaa_fbo = msaa_fbo;
        *out_ms_color_rb = ms_rb;
        *out_total_samples = total_samples;
        true
    }

    pub fn probe_compatible_stencil_index<D: GlDriver>(
        &mut self,
        drv: &mut D,
        color_id: u32,
        stencil_gl_enums: &[u32],
        stencil_is_packed: &[bool],
    ) -> i32 {
        const K_SIZE: i32 = 16;
        drv.bind_texture(glc::GR_GL_TEXTURE_2D, 0);
        let fb = drv.gen_framebuffers();
        self.bind_framebuffer(drv, glc::GR_GL_FRAMEBUFFER, fb);
        self.bound_rt_uid = 0;
        drv.framebuffer_texture_2d(
            glc::GR_GL_FRAMEBUFFER,
            glc::GR_GL_COLOR_ATTACHMENT0,
            glc::GR_GL_TEXTURE_2D,
            color_id,
            0,
        );
        let sb_rb = drv.gen_renderbuffers();
        let mut first_working = -1i32;
        if sb_rb != 0 {
            drv.bind_renderbuffer(glc::GR_GL_RENDERBUFFER, sb_rb);
            for i in 0..stencil_gl_enums.len() {
                let err = self.alloc_call(drv, |d, ce| {
                    d.renderbuffer_storage(
                        glc::GR_GL_RENDERBUFFER,
                        stencil_gl_enums[i],
                        K_SIZE,
                        K_SIZE,
                        ce,
                    )
                });
                if err == glc::GR_GL_NO_ERROR {
                    drv.framebuffer_renderbuffer(
                        glc::GR_GL_FRAMEBUFFER,
                        glc::GR_GL_STENCIL_ATTACHMENT,
                        glc::GR_GL_RENDERBUFFER,
                        sb_rb,
                    );
                    drv.framebuffer_renderbuffer(
                        glc::GR_GL_FRAMEBUFFER,
                        glc::GR_GL_DEPTH_ATTACHMENT,
                        glc::GR_GL_RENDERBUFFER,
                        if stencil_is_packed[i] { sb_rb } else { 0 },
                    );
                    if drv.check_framebuffer_status(glc::GR_GL_FRAMEBUFFER)
                        == glc::GR_GL_FRAMEBUFFER_COMPLETE
                    {
                        first_working = i as i32;
                        break;
                    }
                    drv.framebuffer_renderbuffer(
                        glc::GR_GL_FRAMEBUFFER,
                        glc::GR_GL_STENCIL_ATTACHMENT,
                        glc::GR_GL_RENDERBUFFER,
                        0,
                    );
                    if stencil_is_packed[i] {
                        drv.framebuffer_renderbuffer(
                            glc::GR_GL_FRAMEBUFFER,
                            glc::GR_GL_DEPTH_ATTACHMENT,
                            glc::GR_GL_RENDERBUFFER,
                            0,
                        );
                    }
                }
            }
            drv.delete_renderbuffers(sb_rb);
        }
        drv.delete_textures(color_id);
        self.bind_framebuffer(drv, glc::GR_GL_FRAMEBUFFER, 0);
        self.delete_framebuffer(drv, fb);
        first_working
    }

    pub fn read_pixels_exec<D: GlDriver>(
        &self,
        drv: &mut D,
        rect: IRect,
        row_width_px: i32,
        external_format: u32,
        external_type: u32,
        offset_or_ptr: usize,
    ) {
        let custom_row = row_width_px != rect.width();
        if custom_row {
            drv.pixel_storei(glc::GR_GL_PACK_ROW_LENGTH, row_width_px);
        }
        drv.pixel_storei(glc::GR_GL_PACK_ALIGNMENT, 1);
        drv.read_pixels_addr(
            rect.left,
            rect.top,
            rect.width(),
            rect.height(),
            external_format,
            external_type,
            offset_or_ptr,
        );
        if custom_row {
            drv.pixel_storei(glc::GR_GL_PACK_ROW_LENGTH, 0);
        }
    }

    // ---- Sync, Flush, Barriers, Timer Queries ----

    pub fn set_needs_flush(&mut self) {
        self.needs_gl_flush = true;
    }

    pub fn flush<D: GlDriver>(&mut self, drv: &mut D, force: bool) {
        if self.needs_gl_flush || force {
            drv.flush();
            self.needs_gl_flush = false;
        }
    }

    pub fn xfer_barrier<D: GlDriver>(&self, drv: &mut D, is_blend: bool) {
        if is_blend {
            drv.blend_barrier();
        } else {
            drv.texture_barrier();
        }
    }

    pub fn insert_sync<D: GlDriver>(&mut self, drv: &mut D) -> usize {
        let sync = match FenceType::from_u32(self.caps.fence_type) {
            FenceType::None => return 0,
            FenceType::NvFence => {
                let f = drv.gen_fences();
                drv.set_fence(f, glc::GR_GL_ALL_COMPLETED);
                f as usize
            }
            FenceType::SyncObject => drv.fence_sync(glc::GR_GL_SYNC_GPU_COMMANDS_COMPLETE, 0),
        };
        self.needs_gl_flush = true;
        sync
    }

    pub fn test_sync<D: GlDriver>(&self, drv: &mut D, sync: usize) -> bool {
        match FenceType::from_u32(self.caps.fence_type) {
            FenceType::None => false,
            FenceType::NvFence => drv.test_fence(sync as u32),
            FenceType::SyncObject => {
                let r = drv.client_wait_sync(sync, 0, 0);
                gpu_state::sync_object_wait_signaled(r)
            }
        }
    }

    pub fn delete_sync<D: GlDriver>(&self, drv: &mut D, sync: usize) {
        match FenceType::from_u32(self.caps.fence_type) {
            FenceType::None => {}
            FenceType::NvFence => drv.delete_fences(sync as u32),
            FenceType::SyncObject => drv.delete_sync(sync),
        }
    }

    pub fn insert_semaphore<D: GlDriver>(&mut self, drv: &mut D) -> usize {
        let sync = drv.fence_sync(glc::GR_GL_SYNC_GPU_COMMANDS_COMPLETE, 0);
        self.needs_gl_flush = true;
        sync
    }

    pub fn wait_semaphore<D: GlDriver>(&self, drv: &mut D, sync: usize) {
        drv.wait_sync(sync, 0, glc::GR_GL_TIMEOUT_IGNORED);
    }

    pub fn forcefully_flush_queries<D: GlDriver>(&mut self, drv: &mut D) {
        if !self.has_unflushed_queries {
            return;
        }
        if gpu_state::should_use_sync_for_query_flush(FenceType::from_u32(self.caps.fence_type)) {
            let sync = drv.fence_sync(glc::GR_GL_SYNC_GPU_COMMANDS_COMPLETE, 0);
            if sync != 0 {
                drv.client_wait_sync(sync, glc::GR_GL_SYNC_FLUSH_COMMANDS_BIT, 0);
                drv.delete_sync(sync);
                self.has_unflushed_queries = false;
                return;
            }
        }
        drv.finish();
        self.has_unflushed_queries = false;
    }

    pub fn start_timer_query<D: GlDriver>(&mut self, drv: &mut D) -> u32 {
        let tq = TimerQueryType::from_u32(self.caps.timer_query_type);
        if tq == TimerQueryType::None {
            return 0;
        }
        let q = drv.gen_queries();
        if q == 0 {
            return 0;
        }
        if tq == TimerQueryType::Disjoint {
            let _ = drv.get_integerv(glc::GR_GL_GPU_DISJOINT);
        }
        drv.begin_query(glc::GR_GL_TIME_ELAPSED, q);
        self.has_unflushed_queries = true;
        q
    }

    pub fn end_timer_query<D: GlDriver>(&mut self, drv: &mut D) {
        drv.end_query(glc::GR_GL_TIME_ELAPSED);
        self.has_unflushed_queries = true;
    }

    pub fn get_timer_query_result<D: GlDriver>(&self, drv: &mut D, query: u32) -> u64 {
        let tq = TimerQueryType::from_u32(self.caps.timer_query_type);
        let avail = drv.get_query_object_uiv(query, glc::GR_GL_QUERY_RESULT_AVAILABLE);
        let disjoint = if tq == TimerQueryType::Disjoint {
            drv.get_integerv(glc::GR_GL_GPU_DISJOINT)
        } else {
            0
        };
        let res = if gpu_state::should_read_timer_query_result(avail, tq, disjoint) {
            drv.get_query_object_ui64v(query, glc::GR_GL_QUERY_RESULT)
        } else {
            0
        };
        drv.delete_queries(query);
        res
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct MockDriver {
        log: Vec<String>,
        next_id: u32,
        next_err: u32,
        oom_count: u32,
    }

    impl MockDriver {
        fn alloc_id(&mut self) -> u32 {
            self.next_id += 1;
            self.next_id
        }
    }

    impl GlDriver for MockDriver {
        fn active_texture(&mut self, t: u32) { self.log.push(format!("ActiveTexture({t:#x})")); }
        fn bind_texture(&mut self, t: u32, id: u32) { self.log.push(format!("BindTexture({t:#x},{id})")); }
        fn tex_parameteri(&mut self, t: u32, p: u32, v: i32) { self.log.push(format!("TexParami({t:#x},{p:#x},{v})")); }
        fn tex_parameterf(&mut self, t: u32, p: u32, v: f32) { self.log.push(format!("TexParamf({t:#x},{p:#x},{v})")); }
        fn tex_parameterfv(&mut self, _: u32, _: u32, _: &[f32; 4]) {}
        fn tex_parameteriv(&mut self, _: u32, _: u32, _: &[i32; 4]) {}
        fn tex_image_2d_null(&mut self, _: u32, _: i32, _: i32, _: i32, _: i32, _: u32, _: u32, _: bool) {}
        fn tex_storage_2d(&mut self, _: u32, _: i32, _: u32, _: i32, _: i32, _: bool) {}
        fn tex_sub_image_2d_addr(&mut self, _: u32, _: i32, _: i32, _: i32, _: i32, _: i32, _: u32, _: u32, _: usize) {}
        fn compressed_tex_image_2d_addr(&mut self, _: u32, _: i32, _: u32, _: i32, _: i32, _: i32, _: usize, _: bool) {}
        fn compressed_tex_sub_image_2d_addr(&mut self, _: u32, _: i32, _: i32, _: i32, _: i32, _: i32, _: u32, _: i32, _: usize, _: bool) {}
        fn copy_tex_sub_image_2d(&mut self, _: u32, _: i32, _: i32, _: i32, _: i32, _: i32, _: i32, _: i32) {}
        fn clear_tex_image_null(&mut self, _: u32, _: i32, _: u32, _: u32) {}
        fn generate_mipmap(&mut self, _: u32) {}
        fn gen_textures(&mut self) -> u32 { self.alloc_id() }
        fn delete_textures(&mut self, _: u32) {}
        fn is_texture(&mut self, _: u32) -> bool { true }
        fn pixel_storei(&mut self, p: u32, v: i32) { self.log.push(format!("PixelStorei({p:#x},{v})")); }
        fn read_pixels_addr(&mut self, _: i32, _: i32, _: i32, _: i32, _: u32, _: u32, _: usize) {}
        fn viewport(&mut self, x: i32, y: i32, w: i32, h: i32) { self.log.push(format!("Viewport({x},{y},{w},{h})")); }
        fn scissor(&mut self, x: i32, y: i32, w: i32, h: i32) { self.log.push(format!("Scissor({x},{y},{w},{h})")); }
        fn window_rectangles(&mut self, _: u32, _: &[NativeRect]) {}
        fn enable(&mut self, c: u32) { self.log.push(format!("Enable({c:#x})")); }
        fn disable(&mut self, c: u32) { self.log.push(format!("Disable({c:#x})")); }
        fn blend_equation(&mut self, m: u32) { self.log.push(format!("BlendEq({m:#x})")); }
        fn blend_func(&mut self, s: u32, d: u32) { self.log.push(format!("BlendFunc({s:#x},{d:#x})")); }
        fn blend_color(&mut self, _: f32, _: f32, _: f32, _: f32) {}
        fn color_mask(&mut self, r: bool, _: bool, _: bool, _: bool) { self.log.push(format!("ColorMask({r})")); }
        fn depth_mask(&mut self, _: bool) {}
        fn front_face(&mut self, _: u32) {}
        fn line_width(&mut self, _: f32) {}
        fn polygon_mode(&mut self, _: u32, _: u32) {}
        fn stencil_func(&mut self, _: u32, _: i32, _: u32) {}
        fn stencil_func_separate(&mut self, _: u32, _: u32, _: i32, _: u32) {}
        fn stencil_mask(&mut self, _: u32) {}
        fn stencil_mask_separate(&mut self, _: u32, _: u32) {}
        fn stencil_op(&mut self, _: u32, _: u32, _: u32) {}
        fn stencil_op_separate(&mut self, _: u32, _: u32, _: u32, _: u32) {}
        fn gen_framebuffers(&mut self) -> u32 { self.alloc_id() }
        fn delete_framebuffers(&mut self, id: u32) { self.log.push(format!("DeleteFBO({id})")); }
        fn bind_framebuffer(&mut self, t: u32, id: u32) { self.log.push(format!("BindFBO({t:#x},{id})")); }
        fn framebuffer_texture_2d(&mut self, _: u32, _: u32, _: u32, _: u32, _: i32) {}
        fn framebuffer_texture_2d_multisample(&mut self, _: u32, _: u32, _: u32, _: u32, _: i32, _: i32) {}
        fn framebuffer_renderbuffer(&mut self, _: u32, _: u32, _: u32, _: u32) {}
        fn check_framebuffer_status(&mut self, _: u32) -> u32 { glc::GR_GL_FRAMEBUFFER_COMPLETE }
        fn blit_framebuffer(&mut self, _: i32, _: i32, _: i32, _: i32, _: i32, _: i32, _: i32, _: i32, _: u32, _: u32) {}
        fn resolve_multisample_framebuffer(&mut self) {}
        fn invalidate_framebuffer(&mut self, _: u32, _: &[u32]) {}
        fn discard_framebuffer(&mut self, _: u32, _: &[u32]) {}
        fn start_tiling(&mut self, _: u32, _: u32, _: u32, _: u32, _: u32) {}
        fn end_tiling(&mut self, _: u32) {}
        fn clear(&mut self, m: u32) { self.log.push(format!("Clear({m:#x})")); }
        fn clear_color(&mut self, _: f32, _: f32, _: f32, _: f32) {}
        fn clear_stencil(&mut self, _: i32) {}
        fn gen_renderbuffers(&mut self) -> u32 { self.alloc_id() }
        fn delete_renderbuffers(&mut self, _: u32) {}
        fn bind_renderbuffer(&mut self, _: u32, _: u32) {}
        fn renderbuffer_storage(&mut self, _: u32, _: u32, _: i32, _: i32, _: bool) {}
        fn renderbuffer_storage_msaa(&mut self, _: RenderbufferStorageKind, _: u32, _: i32, _: u32, _: i32, _: i32, _: bool) {}
        fn gen_buffers(&mut self) -> u32 { self.alloc_id() }
        fn delete_buffers(&mut self, _: u32) {}
        fn bind_buffer(&mut self, t: u32, id: u32) { self.log.push(format!("BindBuf({t:#x},{id})")); }
        fn buffer_data_null(&mut self, _: u32, _: isize, _: u32, _: bool) {}
        fn buffer_sub_data_addr(&mut self, _: u32, _: isize, _: isize, _: usize) {}
        fn copy_buffer_sub_data(&mut self, _: u32, _: u32, _: isize, _: isize, _: isize) {}
        fn invalidate_buffer_data(&mut self, _: u32) {}
        fn map_buffer(&mut self, _: u32, _: u32) -> usize { 0x1000 }
        fn map_buffer_range(&mut self, _: u32, _: isize, _: isize, _: u32) -> usize { 0x2000 }
        fn map_buffer_sub_data(&mut self, _: u32, _: isize, _: isize, _: u32) -> usize { 0x3000 }
        fn unmap_buffer(&mut self, _: u32) {}
        fn unmap_buffer_sub_data(&mut self, _: usize) {}
        fn enable_vertex_attrib_array(&mut self, _: u32) {}
        fn disable_vertex_attrib_array(&mut self, _: u32) {}
        fn vertex_attrib_pointer(&mut self, _: u32, _: i32, _: u32, _: bool, _: i32, _: usize) {}
        fn vertex_attrib_i_pointer(&mut self, _: u32, _: i32, _: u32, _: i32, _: usize) {}
        fn vertex_attrib_divisor(&mut self, _: u32, _: u32) {}
        fn draw_arrays(&mut self, _: u32, _: i32, _: i32) {}
        fn draw_elements(&mut self, _: u32, _: i32, _: u32, _: usize) {}
        fn draw_range_elements(&mut self, _: u32, _: u32, _: u32, _: i32, _: u32, _: usize) {}
        fn draw_arrays_instanced(&mut self, _: u32, _: i32, _: i32, _: i32) {}
        fn draw_elements_instanced(&mut self, _: u32, _: i32, _: u32, _: usize, _: i32) {}
        fn draw_arrays_instanced_base_instance(&mut self, _: u32, _: i32, _: i32, _: i32, _: u32) {}
        fn draw_elements_instanced_base_vertex_base_instance(&mut self, _: u32, _: i32, _: u32, _: usize, _: i32, _: i32, _: u32) {}
        fn draw_arrays_indirect(&mut self, _: u32, _: usize) {}
        fn draw_elements_indirect(&mut self, _: u32, _: u32, _: usize) {}
        fn multi_draw_arrays_indirect(&mut self, _: u32, _: usize, _: i32, _: i32) {}
        fn multi_draw_elements_indirect(&mut self, _: u32, _: u32, _: usize, _: i32, _: i32) {}
        fn multi_draw_arrays_instanced_base_instance(&mut self, _: u32, _: &[i32], _: &[i32], _: &[i32], _: &[u32]) {}
        fn multi_draw_elements_instanced_base_vertex_base_instance(&mut self, _: u32, _: &[i32], _: u32, _: &[usize], _: &[i32], _: &[i32], _: &[u32]) {}
        fn use_program(&mut self, id: u32) { self.log.push(format!("UseProgram({id})")); }
        fn delete_program(&mut self, _: u32) {}
        fn delete_shader(&mut self, _: u32) {}
        fn gen_samplers(&mut self) -> u32 { self.alloc_id() }
        fn delete_samplers(&mut self, id: u32) { self.log.push(format!("DeleteSampler({id})")); }
        fn bind_sampler(&mut self, u: u32, id: u32) { self.log.push(format!("BindSampler({u},{id})")); }
        fn sampler_parameteri(&mut self, _: u32, _: u32, _: i32) {}
        fn sampler_parameterf(&mut self, _: u32, _: u32, _: f32) {}
        fn texture_barrier(&mut self) {}
        fn blend_barrier(&mut self) {}
        fn flush(&mut self) { self.log.push("Flush".into()); }
        fn finish(&mut self) { self.log.push("Finish".into()); }
        fn get_error(&mut self) -> u32 { core::mem::take(&mut self.next_err) }
        fn get_integerv(&mut self, _: u32) -> i32 { 0 }
        fn fence_sync(&mut self, _: u32, _: u32) -> usize { self.alloc_id() as usize }
        fn client_wait_sync(&mut self, _: usize, _: u32, _: u64) -> u32 { glc::GR_GL_ALREADY_SIGNALED }
        fn wait_sync(&mut self, _: usize, _: u32, _: u64) {}
        fn delete_sync(&mut self, _: usize) {}
        fn gen_fences(&mut self) -> u32 { self.alloc_id() }
        fn set_fence(&mut self, _: u32, _: u32) {}
        fn test_fence(&mut self, _: u32) -> bool { true }
        fn delete_fences(&mut self, _: u32) {}
        fn gen_queries(&mut self) -> u32 { self.alloc_id() }
        fn delete_queries(&mut self, _: u32) {}
        fn begin_query(&mut self, _: u32, _: u32) {}
        fn end_query(&mut self, _: u32) {}
        fn get_query_object_uiv(&mut self, _: u32, _: u32) -> u32 { 1 }
        fn get_query_object_ui64v(&mut self, _: u32, _: u32) -> u64 { 42 }
        fn object_label(&mut self, _: u32, _: u32, _: &str) {}
        fn check_and_reset_iface_oom(&mut self) -> bool { false }
        fn notify_oom(&mut self) { self.oom_count += 1; }
    }

    #[test]
    fn test_executor_state_caching_and_fbo_workaround() {
        let mut caps = GlGpuCapsConfig::default();
        caps.num_texture_units = 8;
        caps.ensure_previous_framebuffer_not_deleted = true;
        caps.rgba8_renderable = true;
        let mut exec = GlGpuExecutor::new(caps);
        let mut drv = MockDriver::default();

        exec.reset_context(&mut drv, glc::GR_GL_BACKEND_STATE_RENDER_TARGET);
        assert!(exec.complete_fbo_id != 0);
        drv.log.clear();

        exec.bind_framebuffer(&mut drv, glc::GR_GL_FRAMEBUFFER, 10);
        assert_eq!(drv.log.len(), 2); // complete FBO then target FBO
        drv.log.clear();

        exec.flush_viewport(&mut drv, IRect::make_wh(100, 50), 50, SurfaceOrigin::TopLeft);
        exec.flush_viewport(&mut drv, IRect::make_wh(100, 50), 50, SurfaceOrigin::TopLeft);
        assert_eq!(drv.log.len(), 1); // cached second call skipped
    }

    #[test]
    fn test_executor_blend_and_sampler_cache_and_oom() {
        let mut caps = GlGpuCapsConfig::default();
        caps.num_texture_units = 4;
        caps.use_sampler_objects = true;
        let mut exec = GlGpuExecutor::new(caps);
        let mut drv = MockDriver::default();

        exec.flush_blend_and_color_write(
            &mut drv,
            BlendEquation::Add as u8,
            BlendCoeff::One as u8,
            BlendCoeff::ISA as u8,
            [0.0; 4],
            true,
            0,
        );
        assert!(drv.log.iter().any(|s| s.starts_with("Enable(0xbe2)")));
        assert!(drv.log.iter().any(|s| s.starts_with("BlendFunc(")));

        drv.next_err = glc::GR_GL_OUT_OF_MEMORY;
        exec.clear_errors_and_check_oom(&mut drv);
        assert_eq!(drv.oom_count, 1);

        let mut ts = 0u64;
        let mut ss = SamplerOverriddenStateData {
            min_filter: glc::GR_GL_NEAREST,
            mag_filter: glc::GR_GL_NEAREST,
            wrap_s: glc::GR_GL_CLAMP_TO_EDGE,
            wrap_t: glc::GR_GL_CLAMP_TO_EDGE,
            min_lod: -1000.0,
            max_lod: 1000.0,
            max_aniso: 1.0,
            border_color_invalid: false,
        };
        let mut ns = NonsamplerStateData {
            base_mipmap_level: 0,
            max_mipmap_level: 1000,
            swizzle_is_rgba: true,
        };
        exec.bind_texture(
            &mut drv, 0, glc::GR_GL_TEXTURE_2D, 7, 100, 1, 0, 0, 0, 1, false, 0, false,
            &mut ts, &mut ss, &mut ns,
        );
        assert!(drv.log.iter().any(|s| s.starts_with("BindSampler(0,")));
        exec.cleanup_or_abandon(&mut drv, true);
        assert!(drv.log.iter().any(|s| s.starts_with("DeleteSampler(")));
    }

    #[test]
    fn test_executor_fused_draw_state_and_scissor() {
        let mut caps = GlGpuCapsConfig::default();
        caps.num_texture_units = 4;
        caps.max_window_rectangles = 8;
        caps.conservative_raster_support = true;
        caps.wireframe_support = true;
        let mut exec = GlGpuExecutor::new(caps);
        let mut drv = MockDriver::default();

        let stencil = GlStencilDesc {
            disabled: true,
            two_sided: false,
            front: GlStencilFaceDesc::default(),
            back: GlStencilFaceDesc::default(),
        };
        // First draw: RT not yet bound -> returns need_rt_rebind = true
        let need_rebind = exec.flush_draw_state(
            &mut drv,
            7,
            BlendEquation::Add as u8,
            BlendCoeff::One as u8,
            BlendCoeff::Zero as u8,
            [0.0; 4],
            true,
            0,
            &stencil,
            SurfaceOrigin::TopLeft as i32,
            100,
            100,
            true,
            &[],
            false,
            false,
            42,
            false,
            false,
            true,
            false,
        );
        assert!(need_rebind);
        exec.set_bound_rt(42, false);
        drv.log.clear();

        // Second draw with same RT & same state: need_rt_rebind = false and sRGB flushed once
        let need_rebind2 = exec.flush_draw_state(
            &mut drv,
            7,
            BlendEquation::Add as u8,
            BlendCoeff::One as u8,
            BlendCoeff::Zero as u8,
            [0.0; 4],
            true,
            0,
            &stencil,
            SurfaceOrigin::TopLeft as i32,
            100,
            100,
            true,
            &[],
            false,
            false,
            42,
            false,
            false,
            true,
            false,
        );
        assert!(!need_rebind2);
        // sRGB disable emitted once; program/blend/stencil/window/cr/wireframe all cached!
        assert_eq!(drv.log.len(), 1);
        drv.log.clear();

        // Third draw with identical state: ZERO GL calls!
        let need_rebind3 = exec.flush_draw_state(
            &mut drv,
            7,
            BlendEquation::Add as u8,
            BlendCoeff::One as u8,
            BlendCoeff::Zero as u8,
            [0.0; 4],
            true,
            0,
            &stencil,
            SurfaceOrigin::TopLeft as i32,
            100,
            100,
            true,
            &[],
            false,
            false,
            42,
            false,
            false,
            true,
            false,
        );
        assert!(!need_rebind3);
        assert!(drv.log.is_empty());

        // Fused pipeline bounds + scissor
        let b = exec.bind_pipeline_bounds_and_scissor(
            &mut drv,
            100,
            80,
            SurfaceOrigin::TopLeft,
            true,
            IRect { left: 10, top: 20, right: 50, bottom: 60 },
            true,
        );
        assert_eq!(b, IRect { left: 10, top: 20, right: 50, bottom: 60 });
        assert!(drv.log.iter().any(|s| s.starts_with("Enable(0xc11)")));
        assert!(drv.log.iter().any(|s| s.starts_with("Scissor(")));
    }
}
