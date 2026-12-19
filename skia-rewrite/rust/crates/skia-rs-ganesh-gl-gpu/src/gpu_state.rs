//! Safe Rust port of `src/gpu/ganesh/gl/GrGLGpu.cpp` and `src/gpu/ganesh/gl/GrGLDirectContext.cpp`.
//!
//! Contains GL hardware state-caching & diffing planners (blend, stencil, scissor, viewport,
//! window rects, clear color, SRGB, conservative raster, wireframe, color mask, texture units,
//! sampler parameters & sampler-object LRU cache, buffer bindings), command-buffer / render-pass
//! helpers, copy / blit / resolve / mipmap / upload / readback / backend-texture planners,
//! FBO workarounds, sync / timer-query / submit policies, and internal copy/mipmap SkSL generators.

use skia_rs_gpu_shared::blend::{blend_should_disable, BlendCoeff, BlendEquation};
use skia_rs_gpu_shared::swizzle::Swizzle;

use crate::gl_constants::{
    blend_coeff_to_gl, blend_equation_to_gl, filter_to_gl_mag_filter, filter_to_gl_min_filter,
    primitive_type_to_gl, target_to_binding_index, wrap_mode_to_gl_wrap, FenceType, GlFormat,
    GlStandard, GlVendor, IRect, InvalidateFbType, LoadOp, MsFboType, NativeRect, PrimitiveType,
    RegenerateMipmapType, ResolveDirection, SamplerFilter, SamplerMipmapMode, SamplerWrapMode,
    StoreOp, SurfaceOrigin, TextureType, TimerQueryType, TransferBufferType, TriState,
    GR_GL_ALREADY_SIGNALED, GR_GL_BACKEND_STATE_BLEND, GR_GL_BACKEND_STATE_MISC,
    GR_GL_BACKEND_STATE_MSAA_ENABLE, GR_GL_BACKEND_STATE_PIXEL_STORE, GR_GL_BACKEND_STATE_PROGRAM,
    GR_GL_BACKEND_STATE_RENDER_TARGET, GR_GL_BACKEND_STATE_STENCIL,
    GR_GL_BACKEND_STATE_TEXTURE_BINDING, GR_GL_BACKEND_STATE_VERTEX, GR_GL_BACKEND_STATE_VIEW,
    GR_GL_BGRA8, GR_GL_COLOR, GR_GL_COLOR_ATTACHMENT0, GR_GL_COLOR_BUFFER_BIT,
    GR_GL_COLOR_BUFFER_BIT0, GR_GL_CONDITION_SATISFIED, GR_GL_EXCLUSIVE, GR_GL_INCLUSIVE,
    GR_GL_NONE, GR_GL_NO_ERROR, GR_GL_ONE, GR_GL_OUT_OF_MEMORY, GR_GL_RGBA4, GR_GL_RGBA8,
    GR_GL_STENCIL, GR_GL_STENCIL_ATTACHMENT, GR_GL_STENCIL_BUFFER_BIT, GR_GL_TEXTURE_2D,
    GR_GL_TEXTURE_EXTERNAL, GR_GL_TEXTURE_RECTANGLE, GR_GL_ZERO, SAFE_BOUNDARY_ALPHA_ONE,
    SAFE_BOUNDARY_ALPHA_ZERO,
};

// ============================================================================
// 1. GrGLDirectContext Random OOM Injection
// ============================================================================

/// Exact port of `make_get_error_with_random_oom` decision logic in `GrGLDirectContext.cpp`.
pub const fn random_oom_filter_error(current_error: u32, rand_u32: u32) -> u32 {
    if current_error == GR_GL_NO_ERROR && (rand_u32 % 300) == 0 {
        GR_GL_OUT_OF_MEMORY
    } else {
        current_error
    }
}

// ============================================================================
// 2. Context Reset Planning (`GrGLGpu::onResetContext`)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct ResetContextPlan {
    pub reset_misc: bool,
    pub disable_desktop_legacy_state: bool,
    pub disable_color_table: bool,
    pub disable_polygon_offset_fill: bool,
    pub enable_vertex_program_point_size: bool,
    pub enable_fetch_per_sample: bool,
    pub enable_multisample: bool,
    pub reset_msaa_state: bool,
    pub reset_texture_bindings: bool,
    pub reset_blend: bool,
    pub reset_view: bool,
    pub reset_stencil: bool,
    pub reset_vertex: bool,
    pub reset_render_target: bool,
    pub create_complete_fbo: bool,
    pub reset_unpack_row_length: bool,
    pub reset_pack_row_length: bool,
    pub reset_pack_reverse_row_order: bool,
    pub reset_program: bool,
}

#[allow(clippy::too_many_arguments)]
pub const fn plan_reset_context(
    reset_bits: u32,
    gl_standard: GlStandard,
    is_core_profile: bool,
    imaging_support: bool,
    fb_fetch_requires_enable_per_sample: bool,
    client_can_disable_multisample: bool,
    ensure_prev_fbo_not_deleted: bool,
    tried_create_complete_fbo: bool,
    write_pixels_row_bytes_support: bool,
    transfer_pixels_to_row_bytes_support: bool,
    read_pixels_row_bytes_support: bool,
    pack_flip_y_support: bool,
) -> ResetContextPlan {
    let reset_misc = (reset_bits & GR_GL_BACKEND_STATE_MISC) != 0;
    let is_gl = matches!(gl_standard, GlStandard::GL);
    let is_gles = matches!(gl_standard, GlStandard::GLES);
    let reset_msaa_state = (reset_bits & GR_GL_BACKEND_STATE_MSAA_ENABLE) != 0;
    let reset_rt = (reset_bits & GR_GL_BACKEND_STATE_RENDER_TARGET) != 0;
    let reset_pixel_store = (reset_bits & GR_GL_BACKEND_STATE_PIXEL_STORE) != 0;

    ResetContextPlan {
        reset_misc,
        disable_desktop_legacy_state: reset_misc && is_gl && !is_core_profile,
        disable_color_table: reset_misc && is_gl && imaging_support && !is_core_profile,
        disable_polygon_offset_fill: reset_misc && is_gl,
        enable_vertex_program_point_size: reset_misc && is_gl,
        enable_fetch_per_sample: reset_misc && is_gles && fb_fetch_requires_enable_per_sample,
        enable_multisample: reset_msaa_state && client_can_disable_multisample,
        reset_msaa_state,
        reset_texture_bindings: (reset_bits & GR_GL_BACKEND_STATE_TEXTURE_BINDING) != 0,
        reset_blend: (reset_bits & GR_GL_BACKEND_STATE_BLEND) != 0,
        reset_view: (reset_bits & GR_GL_BACKEND_STATE_VIEW) != 0,
        reset_stencil: (reset_bits & GR_GL_BACKEND_STATE_STENCIL) != 0,
        reset_vertex: (reset_bits & GR_GL_BACKEND_STATE_VERTEX) != 0,
        reset_render_target: reset_rt,
        create_complete_fbo: reset_rt && ensure_prev_fbo_not_deleted && !tried_create_complete_fbo,
        reset_unpack_row_length: reset_pixel_store
            && (write_pixels_row_bytes_support || transfer_pixels_to_row_bytes_support),
        reset_pack_row_length: reset_pixel_store && read_pixels_row_bytes_support,
        reset_pack_reverse_row_order: reset_pixel_store && pack_flip_y_support,
        reset_program: (reset_bits & GR_GL_BACKEND_STATE_PROGRAM) != 0,
    }
}

// ============================================================================
// 3. Blend, ColorMask, ClearColor, Scissor, Viewport, WindowRects, Stencil,
//    SRGB, ConservativeRaster, Wireframe State Planners
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct CachedBlendState {
    pub equation: u8,
    pub src_coeff: u8,
    pub dst_coeff: u8,
    pub const_color: [f32; 4],
    pub const_color_valid: bool,
    pub enabled: TriState,
}

impl CachedBlendState {
    pub const fn invalidated() -> Self {
        Self {
            equation: BlendEquation::Illegal as u8,
            src_coeff: BlendCoeff::Illegal as u8,
            dst_coeff: BlendCoeff::Illegal as u8,
            const_color: [0.0; 4],
            const_color_valid: false,
            enabled: TriState::Unknown,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct BlendFlushPlan {
    pub call_disable_blend: bool,
    pub call_enable_blend: bool,
    pub call_blend_equation: bool,
    pub gl_blend_equation: u32,
    pub call_blend_func: bool,
    pub gl_src_coeff: u32,
    pub gl_dst_coeff: u32,
    pub call_blend_color: bool,
    pub blend_color: [f32; 4],
    pub write_color: bool,
    pub next_state: CachedBlendState,
}

/// Exact port of `GrGLGpu::flushBlendAndColorWrite`, including:
/// - `neverDisableColorWrites` preserve-dst recursion
/// - ARM `KHR_blend_equation_advanced` disable workaround
/// - Adreno 5xx `mustResetBlendFuncBetweenDualSourceAndDisable` workaround
/// - Advanced blend early exit
/// - Swizzled `BlendColor` upload caching
#[allow(clippy::too_many_arguments)]
pub fn plan_blend_and_color_write(
    current: &CachedBlendState,
    equation: BlendEquation,
    src_coeff: BlendCoeff,
    dst_coeff: BlendCoeff,
    blend_constant: [f32; 4],
    writes_color: bool,
    write_swizzle_key: u16,
    never_disable_color_writes: bool,
    vendor: GlVendor,
    must_reset_blend_func_between_dual_source_and_disable: bool,
) -> BlendFlushPlan {
    if never_disable_color_writes && !writes_color {
        // Workaround: preserve dst color via (Zero, One) blend rather than disabling color writes.
        return plan_blend_and_color_write(
            current,
            BlendEquation::Add,
            BlendCoeff::Zero,
            BlendCoeff::One,
            [0.0; 4],
            true,
            write_swizzle_key,
            false,
            vendor,
            must_reset_blend_func_between_dual_source_and_disable,
        );
    }

    let mut next = *current;
    let mut plan = BlendFlushPlan {
        call_disable_blend: false,
        call_enable_blend: false,
        call_blend_equation: false,
        gl_blend_equation: 0,
        call_blend_func: false,
        gl_src_coeff: 0,
        gl_dst_coeff: 0,
        call_blend_color: false,
        blend_color: [0.0; 4],
        write_color: writes_color,
        next_state: next,
    };

    let blend_off = blend_should_disable(equation, src_coeff, dst_coeff) || !writes_color;

    if blend_off {
        if next.enabled != TriState::No {
            plan.call_disable_blend = true;

            let cur_eq = BlendEquation::from_u8(next.equation).unwrap_or(BlendEquation::Illegal);
            if matches!(vendor, GlVendor::ARM) && cur_eq.is_advanced() {
                plan.call_blend_equation = true;
                plan.gl_blend_equation = blend_equation_to_gl(BlendEquation::Add);
                next.equation = BlendEquation::Add as u8;
            }

            let cur_src = BlendCoeff::from_u8(next.src_coeff).unwrap_or(BlendCoeff::Illegal);
            let cur_dst = BlendCoeff::from_u8(next.dst_coeff).unwrap_or(BlendCoeff::Illegal);
            if must_reset_blend_func_between_dual_source_and_disable
                && (cur_src.refs_src2()
                    || cur_dst.refs_src2()
                    || matches!(cur_src, BlendCoeff::Illegal)
                    || matches!(cur_dst, BlendCoeff::Illegal))
            {
                plan.call_blend_func = true;
                plan.gl_src_coeff = GR_GL_ONE;
                plan.gl_dst_coeff = GR_GL_ZERO;
                next.src_coeff = BlendCoeff::One as u8;
                next.dst_coeff = BlendCoeff::Zero as u8;
            }

            next.enabled = TriState::No;
        }
        plan.next_state = next;
        return plan;
    }

    if next.enabled != TriState::Yes {
        plan.call_enable_blend = true;
        next.enabled = TriState::Yes;
    }

    if next.equation != equation as u8 {
        plan.call_blend_equation = true;
        plan.gl_blend_equation = blend_equation_to_gl(equation);
        next.equation = equation as u8;
    }

    if equation.is_advanced() {
        // Advanced equations have no other blend state.
        plan.next_state = next;
        return plan;
    }

    if next.src_coeff != src_coeff as u8 || next.dst_coeff != dst_coeff as u8 {
        plan.call_blend_func = true;
        plan.gl_src_coeff = blend_coeff_to_gl(src_coeff);
        plan.gl_dst_coeff = blend_coeff_to_gl(dst_coeff);
        next.src_coeff = src_coeff as u8;
        next.dst_coeff = dst_coeff as u8;
    }

    if src_coeff.refs_constant() || dst_coeff.refs_constant() {
        let swz = Swizzle::from_key(write_swizzle_key);
        let swizzled = swz.apply_to(blend_constant);
        if !next.const_color_valid || next.const_color != swizzled {
            plan.call_blend_color = true;
            plan.blend_color = swizzled;
            next.const_color = swizzled;
            next.const_color_valid = true;
        }
    }

    plan.next_state = next;
    plan
}

/// Exact port of `GrGLGpu::flushClearColor`, including the `clearToBoundaryValuesIsBroken`
/// IEEE-754 `nextafterf` workaround and NaN-safe dirty check.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ClearColorPlan {
    pub need_update: bool,
    pub rgba: [f32; 4],
}

pub fn plan_clear_color(
    cached: [f32; 4],
    desired: [f32; 4],
    clear_to_boundary_values_is_broken: bool,
) -> ClearColorPlan {
    let r = desired[0];
    let g = desired[1];
    let b = desired[2];
    let mut a = desired[3];

    if clear_to_boundary_values_is_broken
        && (r == 1.0 || r == 0.0)
        && (g == 1.0 || g == 0.0)
        && (b == 1.0 || b == 0.0)
        && (a == 1.0 || a == 0.0)
    {
        a = if a == 1.0 {
            SAFE_BOUNDARY_ALPHA_ONE
        } else {
            SAFE_BOUNDARY_ALPHA_ZERO
        };
    }

    let need_update = r != cached[0] || g != cached[1] || b != cached[2] || a != cached[3];
    ClearColorPlan {
        need_update,
        rgba: [r, g, b, a],
    }
}

/// Generic tri-state enable/disable planner used by scissor test, color mask, SRGB, conservative
/// raster, wireframe, and stencil test.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct TriStateTogglePlan {
    pub need_call: bool,
    pub enable: bool,
    pub next_state: TriState,
}

pub const fn plan_tri_state_toggle(current: TriState, desired_enable: bool) -> TriStateTogglePlan {
    if desired_enable {
        if !matches!(current, TriState::Yes) {
            TriStateTogglePlan {
                need_call: true,
                enable: true,
                next_state: TriState::Yes,
            }
        } else {
            TriStateTogglePlan {
                need_call: false,
                enable: true,
                next_state: current,
            }
        }
    } else if !matches!(current, TriState::No) {
        TriStateTogglePlan {
            need_call: true,
            enable: false,
            next_state: TriState::No,
        }
    } else {
        TriStateTogglePlan {
            need_call: false,
            enable: false,
            next_state: current,
        }
    }
}

/// Plans `GrGLGpu::flushScissorRect` and `GrGLGpu::flushViewport`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct NativeRectUpdatePlan {
    pub need_call: bool,
    pub native_rect: NativeRect,
}

pub const fn plan_native_rect_update(
    cached: NativeRect,
    rect: IRect,
    rt_height: i32,
    origin: SurfaceOrigin,
) -> NativeRectUpdatePlan {
    let native = NativeRect::make_relative_to(origin, rt_height, rect);
    let need_call = cached.x != native.x
        || cached.y != native.y
        || cached.width != native.width
        || cached.height != native.height;
    NativeRectUpdatePlan {
        need_call,
        native_rect: native,
    }
}

/// Converts window rectangles to GL native rects and chooses `GR_GL_EXCLUSIVE`/`GR_GL_INCLUSIVE`.
pub fn convert_window_rects(
    origin: SurfaceOrigin,
    rt_height: i32,
    rects: &[IRect],
    out_native: &mut [NativeRect],
) -> usize {
    let n = rects.len().min(out_native.len());
    for i in 0..n {
        out_native[i] = NativeRect::make_relative_to(origin, rt_height, rects[i]);
    }
    n
}

pub const fn window_rects_mode_to_gl(is_exclusive: bool) -> u32 {
    if is_exclusive {
        GR_GL_EXCLUSIVE
    } else {
        GR_GL_INCLUSIVE
    }
}

// ============================================================================
// 4. Texture Unit Bindings, Sampler Parameters & Sampler Object LRU Cache
// ============================================================================

/// Safe Rust model of `GrGLGpu::TextureUnitBindings`.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct TextureUnitBindings {
    bound_ids: [u32; 3],
    modified: [bool; 3],
}

impl TextureUnitBindings {
    pub fn bound_id(&self, target: u32) -> Option<u32> {
        Some(self.bound_ids[target_to_binding_index(target)?])
    }

    pub fn has_been_modified(&self, target: u32) -> Option<bool> {
        Some(self.modified[target_to_binding_index(target)?])
    }

    pub fn set_bound_id(&mut self, target: u32, uid: u32) -> bool {
        if let Some(idx) = target_to_binding_index(target) {
            self.bound_ids[idx] = uid;
            self.modified[idx] = true;
            true
        } else {
            false
        }
    }

    pub fn invalidate_for_scratch_use(&mut self, target: u32) -> bool {
        self.set_bound_id(target, 0)
    }

    pub fn invalidate_all_targets(&mut self, mark_unmodified: bool) {
        self.bound_ids = [0; 3];
        if mark_unmodified {
            self.modified = [false; 3];
        }
    }
}

/// C-ABI mirror of `GrGLTextureParameters::SamplerOverriddenState`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct SamplerOverriddenStateData {
    pub min_filter: u32,
    pub mag_filter: u32,
    pub wrap_s: u32,
    pub wrap_t: u32,
    pub min_lod: f32,
    pub max_lod: f32,
    pub max_aniso: f32,
    pub border_color_invalid: bool,
}

/// C-ABI mirror of `GrGLTextureParameters::NonsamplerState`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct NonsamplerStateData {
    pub base_mipmap_level: i32,
    pub max_mipmap_level: i32,
    pub swizzle_is_rgba: bool,
}

/// Complete execution plan for `GrGLGpu::bindTexture`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct BindTextureParamsPlan {
    pub effective_mipmap_mode: SamplerMipmapMode,
    pub use_sampler_object: bool,
    pub set_min_filter_workaround_with_sampler_obj: bool,
    pub set_mag_filter: bool,
    pub set_min_filter: bool,
    pub set_min_lod: bool,
    pub set_max_lod: bool,
    pub set_wrap_s: bool,
    pub set_wrap_t: bool,
    pub set_border_color: bool,
    pub set_max_aniso: bool,
    pub record_sampler_state: bool,
    pub new_sampler_state: SamplerOverriddenStateData,
    pub set_swizzle_rgba_desktop: bool,
    pub set_swizzle_rgba_gles: bool,
    pub set_base_mipmap_level: bool,
    pub set_max_mipmap_level: bool,
    pub new_nonsampler_state: NonsamplerStateData,
}

/// Exact port of parameter diffing in `GrGLGpu::bindTexture`.
#[allow(clippy::too_many_arguments)]
pub fn plan_bind_texture_params(
    filter: SamplerFilter,
    mipmap_mode: SamplerMipmapMode,
    wrap_x: SamplerWrapMode,
    wrap_y: SamplerWrapMode,
    requested_max_aniso: i32,
    mipmap_support: bool,
    tex_has_mipmaps: bool,
    tex_max_mipmap_level: i32,
    tex_is_external: bool,
    param_reset_timestamp: u64,
    gpu_reset_timestamp: u64,
    use_sampler_objects: bool,
    must_set_any_tex_param_to_enable_mipmapping: bool,
    mipmap_lod_control_support: bool,
    clamp_to_border_support: bool,
    aniso_support: bool,
    max_texture_max_anisotropy: f32,
    texture_swizzle_support: bool,
    gl_standard: GlStandard,
    mipmap_level_control_support: bool,
    dont_set_base_or_max_level_for_external: bool,
    old_sampler: &SamplerOverriddenStateData,
    old_nonsampler: &NonsamplerStateData,
) -> BindTextureParamsPlan {
    let effective_mm = if !matches!(mipmap_mode, SamplerMipmapMode::None)
        && (!mipmap_support || !tex_has_mipmaps)
    {
        SamplerMipmapMode::None
    } else {
        mipmap_mode
    };

    let set_all = param_reset_timestamp < gpu_reset_timestamp;
    let mut new_sampler = *old_sampler;
    let mut record_sampler_state = false;
    let mut set_min_filter_workaround = false;
    let mut set_mag_filter = false;
    let mut set_min_filter = false;
    let mut set_min_lod = false;
    let mut set_max_lod = false;
    let mut set_wrap_s = false;
    let mut set_wrap_t = false;
    let mut set_border_color = false;
    let mut set_max_aniso = false;

    if use_sampler_objects {
        if must_set_any_tex_param_to_enable_mipmapping
            && !matches!(effective_mm, SamplerMipmapMode::None)
        {
            let min_filter = filter_to_gl_min_filter(filter, effective_mm);
            new_sampler.min_filter = min_filter;
            set_min_filter_workaround = true;
            record_sampler_state = true;
        }
    } else {
        record_sampler_state = true;
        new_sampler.min_filter = filter_to_gl_min_filter(filter, effective_mm);
        new_sampler.mag_filter = filter_to_gl_mag_filter(filter);
        new_sampler.wrap_s = wrap_mode_to_gl_wrap(wrap_x);
        new_sampler.wrap_t = wrap_mode_to_gl_wrap(wrap_y);
        new_sampler.max_aniso = (requested_max_aniso as f32).min(max_texture_max_anisotropy);
        new_sampler.min_lod = -1000.0;
        new_sampler.max_lod = 1000.0;
        new_sampler.border_color_invalid = false;

        set_mag_filter = set_all || new_sampler.mag_filter != old_sampler.mag_filter;
        set_min_filter = set_all || new_sampler.min_filter != old_sampler.min_filter;
        if mipmap_lod_control_support {
            set_min_lod = set_all || new_sampler.min_lod != old_sampler.min_lod;
            set_max_lod = set_all || new_sampler.max_lod != old_sampler.max_lod;
        }
        set_wrap_s = set_all || new_sampler.wrap_s != old_sampler.wrap_s;
        set_wrap_t = set_all || new_sampler.wrap_t != old_sampler.wrap_t;
        if clamp_to_border_support && (set_all || old_sampler.border_color_invalid) {
            set_border_color = true;
        }
        if aniso_support && (set_all || old_sampler.max_aniso != new_sampler.max_aniso) {
            set_max_aniso = true;
        }
    }

    let new_nonsampler = NonsamplerStateData {
        base_mipmap_level: 0,
        max_mipmap_level: tex_max_mipmap_level,
        swizzle_is_rgba: true,
    };

    let need_swizzle = texture_swizzle_support && (set_all || !old_nonsampler.swizzle_is_rgba);
    let set_swizzle_rgba_desktop = need_swizzle && matches!(gl_standard, GlStandard::GL);
    let set_swizzle_rgba_gles = need_swizzle && matches!(gl_standard, GlStandard::GLES);

    let (set_base_mipmap_level, set_max_mipmap_level) = if mipmap_level_control_support
        && (!tex_is_external || !dont_set_base_or_max_level_for_external)
    {
        (
            new_nonsampler.base_mipmap_level != old_nonsampler.base_mipmap_level,
            new_nonsampler.max_mipmap_level != old_nonsampler.max_mipmap_level,
        )
    } else {
        (false, false)
    };

    BindTextureParamsPlan {
        effective_mipmap_mode: effective_mm,
        use_sampler_object: use_sampler_objects,
        set_min_filter_workaround_with_sampler_obj: set_min_filter_workaround,
        set_mag_filter,
        set_min_filter,
        set_min_lod,
        set_max_lod,
        set_wrap_s,
        set_wrap_t,
        set_border_color,
        set_max_aniso,
        record_sampler_state,
        new_sampler_state: new_sampler,
        set_swizzle_rgba_desktop,
        set_swizzle_rgba_gles,
        set_base_mipmap_level,
        set_max_mipmap_level,
        new_nonsampler_state: new_nonsampler,
    }
}

/// Safe Rust LRU sampler-object cache + per-unit binding state matching `GrGLGpu::SamplerObjectCache`.
///
/// Uses fixed `[u32; 32]` flat MRU-front cache arrays (zero `HashMap`, zero heap allocations for
/// cache entries, fast L1 linear scan with 2-instruction MRU hit).
#[derive(Debug)]
pub struct SamplerObjectCacheState {
    /// Keys ordered from MRU (index 0) to LRU (index `len - 1`).
    keys: [u32; Self::MAX_SAMPLERS],
    /// Parallel GL sampler object IDs corresponding to `keys`.
    ids: [u32; Self::MAX_SAMPLERS],
    /// Number of active entries in `keys[..len]` / `ids[..len]`.
    len: usize,
    unit_states: Vec<Option<u32>>,
}

impl SamplerObjectCacheState {
    pub const MAX_SAMPLERS: usize = 32;

    pub fn new(num_texture_units: usize) -> Self {
        Self {
            keys: [0; Self::MAX_SAMPLERS],
            ids: [0; Self::MAX_SAMPLERS],
            len: 0,
            unit_states: vec![None; num_texture_units],
        }
    }

    #[inline]
    pub fn lookup(&mut self, key: u32) -> Option<u32> {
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
                return Some(id);
            }
            i += 1;
        }
        None
    }

    /// Inserts `(key, sampler_id)`, returning an evicted `sampler_id` if capacity was exceeded
    /// (or the previous `sampler_id` if `key` was already present).
    pub fn insert(&mut self, key: u32, sampler_id: u32) -> Option<u32> {
        let len = self.len;
        let mut i = 0;
        while i < len {
            if self.keys[i] == key {
                let old_id = self.ids[i];
                if i > 0 {
                    self.keys.copy_within(0..i, 1);
                    self.ids.copy_within(0..i, 1);
                }
                self.keys[0] = key;
                self.ids[0] = sampler_id;
                return Some(old_id);
            }
            i += 1;
        }
        let evicted = if len >= Self::MAX_SAMPLERS {
            let ev_id = self.ids[Self::MAX_SAMPLERS - 1];
            self.keys.copy_within(0..Self::MAX_SAMPLERS - 1, 1);
            self.ids.copy_within(0..Self::MAX_SAMPLERS - 1, 1);
            Some(ev_id)
        } else {
            if len > 0 {
                self.keys.copy_within(0..len, 1);
                self.ids.copy_within(0..len, 1);
            }
            self.len = len + 1;
            None
        };
        self.keys[0] = key;
        self.ids[0] = sampler_id;
        evicted
    }

    /// Returns true if `glBindSampler(unit, sampler_id)` must be emitted.
    pub fn should_bind_unit(&mut self, unit_idx: usize, sampler_id: u32) -> bool {
        if unit_idx >= self.unit_states.len() {
            return false;
        }
        if self.unit_states[unit_idx] == Some(sampler_id) {
            false
        } else {
            self.unit_states[unit_idx] = Some(sampler_id);
            true
        }
    }

    pub fn invalidate_bindings(&mut self) {
        for s in &mut self.unit_states {
            *s = None;
        }
    }

    pub fn clear_all_ids(&mut self) -> Vec<u32> {
        let ids = self.ids[..self.len].to_vec();
        self.len = 0;
        self.invalidate_bindings();
        ids
    }
}

// ============================================================================
// 5. CommandBuffer Begin / End, ClearStencilClip, Resolve, PrepareToDraw
// ============================================================================

/// Exact port of `use_tiled_rendering` in `GrGLGpu.cpp`.
pub const fn use_tiled_rendering(
    tiled_rendering_support: bool,
    stencil_load_op: LoadOp,
    stencil_store_op: StoreOp,
) -> bool {
    tiled_rendering_support
        && matches!(stencil_load_op, LoadOp::Clear)
        && matches!(stencil_store_op, StoreOp::Discard)
}

#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct BeginCommandBufferPlan {
    pub start_tiling: bool,
    pub tiling_bounds: NativeRect,
    pub tiling_preserve_mask: u32,
    pub clear_color: bool,
    pub clear_stencil: bool,
    pub clear_mask: u32,
}

pub const fn plan_begin_command_buffer(
    tiled_rendering_support: bool,
    origin: SurfaceOrigin,
    rt_height: i32,
    bounds: IRect,
    color_load_op: LoadOp,
    stencil_load_op: LoadOp,
    stencil_store_op: StoreOp,
) -> BeginCommandBufferPlan {
    let start_tiling = use_tiled_rendering(tiled_rendering_support, stencil_load_op, stencil_store_op);
    let tiling_bounds = if start_tiling {
        NativeRect::make_relative_to(origin, rt_height, bounds)
    } else {
        NativeRect::invalidated()
    };
    let tiling_preserve_mask = if matches!(color_load_op, LoadOp::Load) {
        GR_GL_COLOR_BUFFER_BIT0
    } else {
        GR_GL_NONE
    };
    let clear_color = matches!(color_load_op, LoadOp::Clear);
    let clear_stencil = matches!(stencil_load_op, LoadOp::Clear);
    let mut clear_mask = 0u32;
    if clear_color {
        clear_mask |= GR_GL_COLOR_BUFFER_BIT;
    }
    if clear_stencil {
        clear_mask |= GR_GL_STENCIL_BUFFER_BIT;
    }
    BeginCommandBufferPlan {
        start_tiling,
        tiling_bounds,
        tiling_preserve_mask,
        clear_color,
        clear_stencil,
        clear_mask,
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct EndCommandBufferPlan {
    pub invalidate_fb_type: InvalidateFbType,
    pub discard_count: i32,
    pub discard_attachments: [u32; 2],
    pub end_tiling: bool,
    pub tiling_preserve_mask: u32,
}

pub const fn plan_end_command_buffer(
    invalidate_fb_type: InvalidateFbType,
    tiled_rendering_support: bool,
    is_fbo0: bool,
    color_store_op: StoreOp,
    stencil_load_op: LoadOp,
    stencil_store_op: StoreOp,
) -> EndCommandBufferPlan {
    let mut attachments = [0u32; 2];
    let mut count = 0i32;
    if !matches!(invalidate_fb_type, InvalidateFbType::None) {
        if matches!(color_store_op, StoreOp::Discard) {
            attachments[count as usize] = if is_fbo0 {
                GR_GL_COLOR
            } else {
                GR_GL_COLOR_ATTACHMENT0
            };
            count += 1;
        }
        if matches!(stencil_store_op, StoreOp::Discard) {
            attachments[count as usize] = if is_fbo0 {
                GR_GL_STENCIL
            } else {
                GR_GL_STENCIL_ATTACHMENT
            };
            count += 1;
        }
    }
    let end_tiling = use_tiled_rendering(tiled_rendering_support, stencil_load_op, stencil_store_op);
    let preserve = if matches!(color_store_op, StoreOp::Store) {
        GR_GL_COLOR_BUFFER_BIT0
    } else {
        GR_GL_NONE
    };
    EndCommandBufferPlan {
        invalidate_fb_type,
        discard_count: count,
        discard_attachments: attachments,
        end_tiling,
        tiling_preserve_mask: preserve,
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ClearStencilClipPlan {
    pub stencil_mask: u32,
    pub clear_value: i32,
}

pub const fn plan_clear_stencil_clip(
    stencil_bit_count: i32,
    inside_stencil_mask: bool,
) -> ClearStencilClipPlan {
    let clear_value = if inside_stencil_mask && stencil_bit_count > 0 && stencil_bit_count < 32 {
        1i32 << (stencil_bit_count - 1)
    } else {
        0
    };
    ClearStencilClipPlan {
        stencil_mask: 0xFFFF_FFFF,
        clear_value,
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ResolveFboPlan {
    pub use_apple_resolve: bool,
    pub invalidate_read_buffer: bool,
    pub read_buffer_is_msaa: bool,
    pub invalidate_fb_type: InvalidateFbType,
    pub discard_attachment: u32,
}

pub const fn plan_resolve_render_fbos(
    ms_fbo_type: MsFboType,
    invalidate_fb_type: InvalidateFbType,
    resolve_direction: ResolveDirection,
    invalidate_read_buffer_after_blit: bool,
    read_fbo_is_fbo0: bool,
) -> ResolveFboPlan {
    let read_buffer_is_msaa = matches!(resolve_direction, ResolveDirection::MsaaToSingle);
    let invalidate = !matches!(invalidate_fb_type, InvalidateFbType::None)
        && invalidate_read_buffer_after_blit;
    let discard_attachment = if read_fbo_is_fbo0 {
        GR_GL_COLOR
    } else {
        GR_GL_COLOR_ATTACHMENT0
    };
    ResolveFboPlan {
        use_apple_resolve: matches!(ms_fbo_type, MsFboType::EsApple),
        invalidate_read_buffer: invalidate,
        read_buffer_is_msaa,
        invalidate_fb_type,
        discard_attachment,
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct PrepareToDrawPlan {
    pub toggle_cull_face: bool,
    pub gl_primitive_type: u32,
}

pub const fn plan_prepare_to_draw(
    prim: PrimitiveType,
    last_prim_valid: bool,
    last_prim: PrimitiveType,
    requires_cull_face_toggle: bool,
) -> PrepareToDrawPlan {
    let last_is_lines = last_prim_valid && last_prim.is_lines();
    let toggle_cull_face = requires_cull_face_toggle && prim.is_lines() && !last_is_lines;
    PrepareToDrawPlan {
        toggle_cull_face,
        gl_primitive_type: primitive_type_to_gl(prim),
    }
}

// ============================================================================
// 6. CopySurface, Copy Programs & Mipmap Programs
// ============================================================================

#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum CopySurfaceMethod {
    None = 0,
    CopyAsDraw = 1,
    CopyTexSubImage = 2,
    BlitFramebuffer = 3,
}

/// Exact priority selection of `GrGLGpu::onCopySurface` (returns primary & fallback order).
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct CopySurfacePlan {
    pub steps: [CopySurfaceMethod; 4],
    pub count: usize,
}

pub const fn plan_copy_surface(
    dst_is_rt: bool,
    scaling_copy: bool,
    can_copy_as_draw: bool,
    can_copy_tex_sub_image: bool,
    can_blit_framebuffer: bool,
) -> CopySurfacePlan {
    let mut steps = [CopySurfaceMethod::None; 4];
    let mut count = 0;

    if dst_is_rt && can_copy_as_draw {
        steps[count] = CopySurfaceMethod::CopyAsDraw;
        count += 1;
    }
    if !scaling_copy && can_copy_tex_sub_image {
        steps[count] = CopySurfaceMethod::CopyTexSubImage;
        count += 1;
    }
    if can_blit_framebuffer {
        steps[count] = CopySurfaceMethod::BlitFramebuffer;
        count += 1;
    }
    if !dst_is_rt && can_copy_as_draw {
        steps[count] = CopySurfaceMethod::CopyAsDraw;
        count += 1;
    }

    CopySurfacePlan { steps, count }
}

/// Exact port of `rt_has_msaa_render_buffer` in `GrGLGpu.cpp`.
pub const fn rt_has_msaa_render_buffer(
    num_samples: i32,
    uses_msaa_render_buffers: bool,
    is_msaa_fbo0: bool,
) -> bool {
    num_samples > 1 && uses_msaa_render_buffers && !is_msaa_fbo0
}

#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct CopyAsDrawXforms {
    pub pos_xform: [f32; 4],
    pub tex_coord_xform: [f32; 4],
}

/// Exact port of NDC position & texture-coordinate transform computation in `copySurfaceAsDraw`.
pub fn compute_copy_as_draw_xforms(
    dst_w: i32,
    dst_h: i32,
    dst_rect: IRect,
    src_w: i32,
    src_h: i32,
    src_rect: IRect,
    src_is_rectangle_tex: bool,
) -> CopyAsDrawXforms {
    let dw = dst_w as f32;
    let dh = dst_h as f32;
    let dx0 = 2.0_f32 * (dst_rect.left as f32) / dw - 1.0_f32;
    let dx1 = 2.0_f32 * (dst_rect.right as f32) / dw - 1.0_f32;
    let dy0 = 2.0_f32 * (dst_rect.top as f32) / dh - 1.0_f32;
    let dy1 = 2.0_f32 * (dst_rect.bottom as f32) / dh - 1.0_f32;

    let mut sx0 = src_rect.left as f32;
    let mut sx1 = src_rect.right as f32;
    let mut sy0 = src_rect.top as f32;
    let mut sy1 = src_rect.bottom as f32;
    if !src_is_rectangle_tex {
        let sw = src_w as f32;
        let sh = src_h as f32;
        sx0 /= sw;
        sx1 /= sw;
        sy0 /= sh;
        sy1 /= sh;
    }

    CopyAsDrawXforms {
        pos_xform: [dx1 - dx0, dy1 - dy0, dx0, dy0],
        tex_coord_xform: [sx1 - sx0, sy1 - sy0, sx0, sy0],
    }
}

/// Exact port of `GrGLGpu::TextureToCopyProgramIdx`.
pub const fn texture_to_copy_program_idx(texture_type: TextureType) -> i32 {
    match texture_type {
        TextureType::Tex2D => 0,
        TextureType::Rectangle => 1,
        TextureType::External => 2,
        TextureType::None => -1,
    }
}

/// Exact port of `GrGLGpu::TextureSizeToMipmapProgramIdx`.
pub const fn texture_size_to_mipmap_program_idx(width: i32, height: i32) -> i32 {
    let wide = (width > 1) && ((width & 1) != 0);
    let tall = (height > 1) && ((height & 1) != 0);
    (if wide { 0x2 } else { 0x0 }) | (if tall { 0x1 } else { 0x0 })
}

/// Exact port of `u_texCoordXform` uniform values in `GrGLGpu::onRegenerateMipMapLevels`.
pub fn compute_mipmap_texcoord_xform(width: i32, height: i32) -> [f32; 4] {
    let inv_w = 1.0_f32 / (width as f32);
    let inv_h = 1.0_f32 / (height as f32);
    [
        inv_w,
        ((width - 1) as f32) * inv_w,
        inv_h,
        ((height - 1) as f32) * inv_h,
    ]
}

/// Exact port of the copy-program SkSL vertex and fragment shader bodies in `GrGLGpu::createCopyProgram`.
pub fn copy_program_sksl_bodies() -> (&'static str, &'static str) {
    (
        "void main() {\
         v_texCoord = half2(a_vertex.xy * u_texCoordXform.xy + u_texCoordXform.zw);\
         sk_Position.xy = a_vertex * u_posXform.xy + u_posXform.zw;\
         sk_Position.zw = half2(0, 1);\
         }",
        "void main() {\
         sk_FragColor = sample(u_texture, v_texCoord);\
         }",
    )
}

/// Exact port of the mipmap-program SkSL vertex and fragment shader bodies in `GrGLGpu::createMipmapProgram`.
pub fn mipmap_program_sksl_bodies(prog_idx: i32) -> (&'static str, &'static str) {
    let odd_w = (prog_idx & 0x2) != 0;
    let odd_h = (prog_idx & 0x1) != 0;
    match (odd_w, odd_h) {
        (true, true) => (
            "void main() {\
             sk_Position.xy = a_vertex * half2(2) - half2(1);\
             sk_Position.zw = half2(0, 1);\
             v_texCoord0 = a_vertex.xy * u_texCoordXform.yw;\
             v_texCoord1 = a_vertex.xy * u_texCoordXform.yw + half2(u_texCoordXform.x, 0);\
             v_texCoord2 = a_vertex.xy * u_texCoordXform.yw + half2(0, u_texCoordXform.z);\
             v_texCoord3 = a_vertex.xy * u_texCoordXform.yw + u_texCoordXform.xz;\
             }",
            "void main() {\
             sk_FragColor = (sample(u_texture, v_texCoord0) + \
             sample(u_texture, v_texCoord1) + \
             sample(u_texture, v_texCoord2) + \
             sample(u_texture, v_texCoord3)) * 0.25;\
             }",
        ),
        (true, false) => (
            "void main() {\
             sk_Position.xy = a_vertex * half2(2) - half2(1);\
             sk_Position.zw = half2(0, 1);\
             v_texCoord0 = a_vertex.xy * half2(u_texCoordXform.y, 1);\
             v_texCoord1 = a_vertex.xy * half2(u_texCoordXform.y, 1) + half2(u_texCoordXform.x, 0);\
             }",
            "void main() {\
             sk_FragColor = (sample(u_texture, v_texCoord0) + \
             sample(u_texture, v_texCoord1)) * 0.5;\
             }",
        ),
        (false, true) => (
            "void main() {\
             sk_Position.xy = a_vertex * half2(2) - half2(1);\
             sk_Position.zw = half2(0, 1);\
             v_texCoord0 = a_vertex.xy * half2(1, u_texCoordXform.w);\
             v_texCoord1 = a_vertex.xy * half2(1, u_texCoordXform.w) + half2(0, u_texCoordXform.z);\
             }",
            "void main() {\
             sk_FragColor = (sample(u_texture, v_texCoord0) + \
             sample(u_texture, v_texCoord1)) * 0.5;\
             }",
        ),
        (false, false) => (
            "void main() {\
             sk_Position.xy = a_vertex * half2(2) - half2(1);\
             sk_Position.zw = half2(0, 1);\
             v_texCoord0 = a_vertex.xy;\
             }",
            "void main() {\
             sk_FragColor = sample(u_texture, v_texCoord0);\
             }",
        ),
    }
}

pub const fn mipmap_program_num_taps(prog_idx: i32) -> i32 {
    let odd_w = (prog_idx & 0x2) != 0;
    let odd_h = (prog_idx & 0x1) != 0;
    (if odd_w { 2 } else { 1 }) * (if odd_h { 2 } else { 1 })
}

// ============================================================================
// 7. Texture / RenderTarget Creation, Uploads, Readbacks, FBO Workarounds,
//    Sync / TimerQuery / Submit
// ============================================================================

/// Validates backend texture parameters (`check_backend_texture` & `check_compressed_backend_texture`).
#[allow(clippy::too_many_arguments)]
pub const fn validate_backend_texture(
    has_info: bool,
    tex_id: u32,
    raw_format: u32,
    gl_format: GlFormat,
    target: u32,
    is_protected: bool,
    supports_protected: bool,
    external_texture_support: bool,
    rectangle_texture_support: bool,
    skip_rect_support_check: bool,
    compressed_only: bool,
) -> bool {
    if !has_info || tex_id == 0 || raw_format == 0 {
        return false;
    }
    if is_protected && !supports_protected {
        return false;
    }
    if matches!(gl_format, GlFormat::Unknown) {
        return false;
    }
    if compressed_only {
        return target == GR_GL_TEXTURE_2D;
    }
    match target {
        GR_GL_TEXTURE_EXTERNAL => external_texture_support,
        GR_GL_TEXTURE_RECTANGLE => rectangle_texture_support || skip_rect_support_check,
        GR_GL_TEXTURE_2D => true,
        _ => false,
    }
}

/// Validates and maps `GrTextureType` to GL target for `onCreateTexture` & `onCreateBackendTexture`.
pub const fn plan_create_texture_target(
    texture_type: TextureType,
    mip_level_count: i32,
    rectangle_texture_support: bool,
) -> u32 {
    match texture_type {
        TextureType::Tex2D => GR_GL_TEXTURE_2D,
        TextureType::Rectangle => {
            if mip_level_count > 1 || !rectangle_texture_support {
                0
            } else {
                GR_GL_TEXTURE_RECTANGLE
            }
        }
        TextureType::External | TextureType::None => 0,
    }
}

#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TextureClearStrategy {
    None = 0,
    ClearTexImage = 1,
    FboClear = 2,
    UploadColorToTex = 3,
}

/// Exact port of the `levelClearMask` clear dispatch in `GrGLGpu::onCreateTexture`.
pub const fn plan_create_texture_clear_strategy(
    level_clear_mask: u32,
    clear_texture_support: bool,
    can_format_be_fbo_color_attachment: bool,
    perform_color_clears_as_draws: bool,
) -> TextureClearStrategy {
    if level_clear_mask == 0 {
        TextureClearStrategy::None
    } else if clear_texture_support {
        TextureClearStrategy::ClearTexImage
    } else if can_format_be_fbo_color_attachment && !perform_color_clears_as_draws {
        TextureClearStrategy::FboClear
    } else {
        TextureClearStrategy::UploadColorToTex
    }
}

#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum CreateRtMsaaMode {
    Invalid = 0,
    SingleSample = 1,
    ImplicitMsaaResolve = 2,
    SeparateMsaaRenderbuffer = 3,
}

/// Exact port of MSAA FBO mode decision in `GrGLGpu::createRenderTargetObjects`.
pub const fn plan_create_rt_msaa_mode(
    gl_format: GlFormat,
    sample_count: i32,
    ms_fbo_type: MsFboType,
    uses_implicit_msaa_resolve: bool,
) -> CreateRtMsaaMode {
    if matches!(gl_format, GlFormat::Unknown) {
        return CreateRtMsaaMode::Invalid;
    }
    if sample_count > 1 && matches!(ms_fbo_type, MsFboType::None) {
        return CreateRtMsaaMode::Invalid;
    }
    if sample_count <= 1 {
        CreateRtMsaaMode::SingleSample
    } else if uses_implicit_msaa_resolve {
        CreateRtMsaaMode::ImplicitMsaaResolve
    } else {
        CreateRtMsaaMode::SeparateMsaaRenderbuffer
    }
}

/// Exact port of `uploadTexData` row-length pixel-store decision.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct UploadRowLengthPlan {
    pub set_unpack_row_length: bool,
    pub row_length: i32,
}

pub const fn plan_upload_tex_row_length(
    write_pixels_row_bytes_support: bool,
    row_bytes: usize,
    trim_row_bytes: usize,
    bpp: usize,
    restore_gl_row_length: bool,
) -> UploadRowLengthPlan {
    if write_pixels_row_bytes_support && (row_bytes != trim_row_bytes || restore_gl_row_length) {
        UploadRowLengthPlan {
            set_unpack_row_length: true,
            row_length: if bpp > 0 { (row_bytes / bpp) as i32 } else { 0 },
        }
    } else {
        UploadRowLengthPlan {
            set_unpack_row_length: false,
            row_length: 0,
        }
    }
}

/// Exact port of `GrGLGpu::onReadPixels` row-pixel-width computation.
pub const fn compute_read_pixels_row_width(
    rect_width: i32,
    row_bytes: usize,
    bpp: usize,
) -> i32 {
    if bpp == 0 {
        return rect_width;
    }
    if row_bytes == (rect_width as usize) * bpp {
        rect_width
    } else {
        (row_bytes / bpp) as i32
    }
}

/// Exact port of `unbindXferBuffer` eligibility check.
pub const fn should_unbind_xfer_buffer(
    transfer_buffer_type: TransferBufferType,
    buffer_zero_known_bound: bool,
) -> bool {
    matches!(
        transfer_buffer_type,
        TransferBufferType::ArbPbo | TransferBufferType::NvPbo
    ) && !buffer_zero_known_bound
}

/// Exact port of `createCompleteFramebuffer` renderbuffer format choice.
pub const fn complete_fbo_renderbuffer_format(rgba8_renderable: bool) -> u32 {
    if rgba8_renderable {
        GR_GL_RGBA8
    } else {
        GR_GL_RGBA4
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct DeleteFboWorkaroundPlan {
    pub flush_queries: bool,
    pub unbind_attachments: bool,
    pub rebind_zero_first: bool,
    pub clear_bound_draw_fbo: bool,
}

/// Exact port of workarounds in `GrGLGpu::deleteFramebuffer`.
pub const fn plan_delete_framebuffer_workarounds(
    fbo_id: u32,
    bound_draw_fbo: u32,
    has_unflushed_queries: bool,
    flush_queries_before_delete: bool,
    unbind_attachments_on_bound_delete: bool,
    ensure_prev_fbo_not_deleted: bool,
) -> DeleteFboWorkaroundPlan {
    let is_bound = fbo_id == bound_draw_fbo;
    DeleteFboWorkaroundPlan {
        flush_queries: has_unflushed_queries && flush_queries_before_delete,
        unbind_attachments: is_bound && unbind_attachments_on_bound_delete,
        rebind_zero_first: ensure_prev_fbo_not_deleted,
        clear_bound_draw_fbo: is_bound && !ensure_prev_fbo_not_deleted,
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct SubmitToGpuPlan {
    pub finish_and_call_all_callbacks: bool,
    pub flush_and_check_callbacks: bool,
    pub clear_errors_and_check_oom: bool,
}

/// Exact port of `GrGLGpu::onSubmitToGpu`.
pub const fn plan_submit_to_gpu(
    sync_cpu: bool,
    has_finish_callbacks: bool,
    fence_sync_support: bool,
    skip_error_checks: bool,
) -> SubmitToGpuPlan {
    let finish = sync_cpu || (has_finish_callbacks && !fence_sync_support);
    SubmitToGpuPlan {
        finish_and_call_all_callbacks: finish,
        flush_and_check_callbacks: !finish,
        clear_errors_and_check_oom: !skip_error_checks,
    }
}

/// Evaluates `glClientWaitSync` return status (`GrGLGpu::testSync`).
pub const fn sync_object_wait_signaled(wait_result: u32) -> bool {
    wait_result == GR_GL_CONDITION_SATISFIED || wait_result == GR_GL_ALREADY_SIGNALED
}

/// Evaluates whether a timer query result should be read (`GrGLGpu::getTimerQueryResult`).
pub const fn should_read_timer_query_result(
    available: u32,
    timer_query_type: TimerQueryType,
    disjoint: i32,
) -> bool {
    if available == 0 {
        return false;
    }
    if matches!(timer_query_type, TimerQueryType::Disjoint) && disjoint != 0 {
        return false;
    }
    true
}

/// Evaluates whether `forcefullyFlushQueries` should attempt the FenceSync fast path.
pub const fn should_use_sync_for_query_flush(fence_type: FenceType) -> bool {
    matches!(fence_type, FenceType::SyncObject)
}

#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TestingRtStorageKind {
    Unsupported = 0,
    Renderbuffer = 1,
    Texture = 2,
}

/// Exact port of `useTexture` decision in `GrGLGpu::createTestingOnlyBackendRenderTarget`.
pub const fn plan_testing_rt_storage(
    sample_cnt: i32,
    uses_msaa_render_buffers: bool,
    format: GlFormat,
    bgra8_rb_internal_format: u32,
) -> TestingRtStorageKind {
    if sample_cnt <= 0 {
        return TestingRtStorageKind::Unsupported;
    }
    if sample_cnt > 1 && !uses_msaa_render_buffers {
        return TestingRtStorageKind::Texture;
    }
    if matches!(format, GlFormat::BGRA8) && bgra8_rb_internal_format != GR_GL_BGRA8 {
        if sample_cnt > 1 {
            return TestingRtStorageKind::Unsupported;
        }
        return TestingRtStorageKind::Texture;
    }
    TestingRtStorageKind::Renderbuffer
}

/// Exact port of `onRegenerateMipMapLevels` post-loop base/max mip level tracking.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ManualMipmapPostLevels {
    pub base_mipmap_level: i32,
    pub update_max_mipmap_level: bool,
    pub max_mipmap_level: i32,
}

pub const fn plan_manual_mipmap_post_levels(
    level_count: i32,
    regen_type: RegenerateMipmapType,
) -> ManualMipmapPostLevels {
    let last_src = level_count - 2;
    let update_max = matches!(regen_type, RegenerateMipmapType::BasePlusMaxLevel);
    ManualMipmapPostLevels {
        base_mipmap_level: last_src,
        update_max_mipmap_level: update_max,
        max_mipmap_level: last_src,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gl_constants::{GR_GL_FUNC_ADD, GR_GL_MULTIPLY, GR_GL_SRC1_COLOR};

    #[test]
    fn test_random_oom_filter() {
        assert_eq!(random_oom_filter_error(GR_GL_NO_ERROR, 0), GR_GL_OUT_OF_MEMORY);
        assert_eq!(random_oom_filter_error(GR_GL_NO_ERROR, 600), GR_GL_OUT_OF_MEMORY);
        assert_eq!(random_oom_filter_error(GR_GL_NO_ERROR, 1), GR_GL_NO_ERROR);
        assert_eq!(random_oom_filter_error(0x0500, 0), 0x0500);
    }

    #[test]
    fn test_blend_state_workarounds() {
        // 1) neverDisableColorWrites recurses into (Zero, One) blend with write_color=true
        let init = CachedBlendState::invalidated();
        let p = plan_blend_and_color_write(
            &init,
            BlendEquation::Add,
            BlendCoeff::One,
            BlendCoeff::Zero,
            [0.0; 4],
            false,
            Swizzle::RGBA().as_key(),
            true,
            GlVendor::Other,
            false,
        );
        assert!(p.call_enable_blend);
        assert!(p.write_color);
        assert_eq!(p.gl_src_coeff, GR_GL_ZERO);
        assert_eq!(p.gl_dst_coeff, GR_GL_ONE);

        // 2) ARM advanced blend disable workaround resets equation to FUNC_ADD
        let arm_adv = CachedBlendState {
            equation: BlendEquation::Multiply as u8,
            src_coeff: BlendCoeff::One as u8,
            dst_coeff: BlendCoeff::Zero as u8,
            const_color: [0.0; 4],
            const_color_valid: false,
            enabled: TriState::Yes,
        };
        let p_arm = plan_blend_and_color_write(
            &arm_adv,
            BlendEquation::Add,
            BlendCoeff::One,
            BlendCoeff::Zero,
            [0.0; 4],
            true,
            Swizzle::RGBA().as_key(),
            false,
            GlVendor::ARM,
            false,
        );
        assert!(p_arm.call_disable_blend);
        assert!(p_arm.call_blend_equation);
        assert_eq!(p_arm.gl_blend_equation, GR_GL_FUNC_ADD);

        // 3) Adreno 5xx dual-source disable workaround resets BlendFunc(ONE, ZERO)
        let dual_src = CachedBlendState {
            equation: BlendEquation::Add as u8,
            src_coeff: BlendCoeff::S2C as u8,
            dst_coeff: BlendCoeff::Zero as u8,
            const_color: [0.0; 4],
            const_color_valid: false,
            enabled: TriState::Yes,
        };
        let p_adreno = plan_blend_and_color_write(
            &dual_src,
            BlendEquation::Add,
            BlendCoeff::One,
            BlendCoeff::Zero,
            [0.0; 4],
            true,
            Swizzle::RGBA().as_key(),
            false,
            GlVendor::Qualcomm,
            true,
        );
        assert!(p_adreno.call_disable_blend);
        assert!(p_adreno.call_blend_func);
        assert_eq!(p_adreno.gl_src_coeff, GR_GL_ONE);
        assert_eq!(p_adreno.gl_dst_coeff, GR_GL_ZERO);

        // 4) Advanced blend sets equation and skips BlendFunc / BlendColor
        let p_adv = plan_blend_and_color_write(
            &init,
            BlendEquation::Multiply,
            BlendCoeff::S2C,
            BlendCoeff::ConstC,
            [1.0, 0.5, 0.25, 1.0],
            true,
            Swizzle::RGBA().as_key(),
            false,
            GlVendor::Other,
            false,
        );
        assert!(p_adv.call_enable_blend);
        assert!(p_adv.call_blend_equation);
        assert_eq!(p_adv.gl_blend_equation, GR_GL_MULTIPLY);
        assert!(!p_adv.call_blend_func);
        assert!(!p_adv.call_blend_color);
        let _ = GR_GL_SRC1_COLOR;
    }

    #[test]
    fn test_clear_color_boundary_workaround() {
        let nan_cached = [f32::NAN; 4];
        let p = plan_clear_color(nan_cached, [0.0, 1.0, 0.0, 1.0], true);
        assert!(p.need_update);
        assert_eq!(p.rgba[3].to_bits(), SAFE_BOUNDARY_ALPHA_ONE.to_bits());

        let p2 = plan_clear_color(p.rgba, [0.0, 1.0, 0.0, 1.0], true);
        assert!(!p2.need_update);

        let p0 = plan_clear_color(nan_cached, [0.0, 0.0, 0.0, 0.0], true);
        assert_eq!(p0.rgba[3].to_bits(), SAFE_BOUNDARY_ALPHA_ZERO.to_bits());
    }

    #[test]
    fn test_copy_surface_priority_and_xforms() {
        let plan_rt = plan_copy_surface(true, false, true, true, true);
        assert_eq!(plan_rt.count, 3);
        assert_eq!(
            &plan_rt.steps[..3],
            &[
                CopySurfaceMethod::CopyAsDraw,
                CopySurfaceMethod::CopyTexSubImage,
                CopySurfaceMethod::BlitFramebuffer,
            ]
        );

        let plan_tex = plan_copy_surface(false, true, true, true, true);
        assert_eq!(plan_tex.count, 2);
        assert_eq!(
            &plan_tex.steps[..2],
            &[
                CopySurfaceMethod::BlitFramebuffer,
                CopySurfaceMethod::CopyAsDraw,
            ]
        );

        let x = compute_copy_as_draw_xforms(
            100,
            200,
            IRect::make_xywh(0, 0, 100, 200),
            50,
            100,
            IRect::make_xywh(0, 0, 50, 100),
            false,
        );
        assert_eq!(x.pos_xform, [2.0, 2.0, -1.0, -1.0]);
        assert_eq!(x.tex_coord_xform, [1.0, 1.0, 0.0, 0.0]);
    }

    #[test]
    fn test_mipmap_program_idx_and_sksl() {
        assert_eq!(texture_size_to_mipmap_program_idx(8, 8), 0);
        assert_eq!(texture_size_to_mipmap_program_idx(8, 9), 1);
        assert_eq!(texture_size_to_mipmap_program_idx(9, 8), 2);
        assert_eq!(texture_size_to_mipmap_program_idx(9, 9), 3);
        assert_eq!(texture_size_to_mipmap_program_idx(1, 1), 0);

        for idx in 0..4 {
            let (vs, fs) = mipmap_program_sksl_bodies(idx);
            assert!(vs.contains("void main()"));
            assert!(fs.contains("sk_FragColor"));
            assert!(mipmap_program_num_taps(idx) >= 1);
        }
    }

    #[test]
    fn test_sampler_object_cache_lru_and_texture_unit_bindings() {
        let mut cache = SamplerObjectCacheState::new(4);
        assert!(cache.should_bind_unit(0, 11));
        assert!(!cache.should_bind_unit(0, 11));
        assert!(cache.should_bind_unit(0, 12));

        for k in 0..32u32 {
            assert!(cache.insert(k, k + 100).is_none());
        }
        // Touch key 0 so key 1 is LRU
        assert_eq!(cache.lookup(0), Some(100));
        assert_eq!(cache.insert(999, 500), Some(101));
        assert_eq!(cache.lookup(1), None);
        assert_eq!(cache.lookup(999), Some(500));
        // Replace existing key returns previous id and keeps length bounded
        assert_eq!(cache.insert(999, 501), Some(500));
        assert_eq!(cache.lookup(999), Some(501));
        assert_eq!(cache.clear_all_ids().len(), 32);
        assert_eq!(cache.lookup(999), None);

        let mut tu = TextureUnitBindings::default();
        assert_eq!(tu.bound_id(GR_GL_TEXTURE_2D), Some(0));
        assert_eq!(tu.has_been_modified(GR_GL_TEXTURE_2D), Some(false));
        assert!(tu.set_bound_id(GR_GL_TEXTURE_2D, 77));
        assert_eq!(tu.bound_id(GR_GL_TEXTURE_2D), Some(77));
        assert_eq!(tu.has_been_modified(GR_GL_TEXTURE_2D), Some(true));
        tu.invalidate_all_targets(true);
        assert_eq!(tu.bound_id(GR_GL_TEXTURE_2D), Some(0));
        assert_eq!(tu.has_been_modified(GR_GL_TEXTURE_2D), Some(false));
    }

    #[test]
    fn test_command_buffer_and_fbo_workarounds() {
        let begin = plan_begin_command_buffer(
            true,
            SurfaceOrigin::BottomLeft,
            100,
            IRect::make_xywh(10, 20, 30, 40),
            LoadOp::Load,
            LoadOp::Clear,
            StoreOp::Discard,
        );
        assert!(begin.start_tiling);
        assert_eq!(begin.tiling_preserve_mask, GR_GL_COLOR_BUFFER_BIT0);
        assert_eq!(begin.clear_mask, GR_GL_STENCIL_BUFFER_BIT);

        let end = plan_end_command_buffer(
            InvalidateFbType::Invalidate,
            true,
            false,
            StoreOp::Discard,
            LoadOp::Clear,
            StoreOp::Discard,
        );
        assert_eq!(end.discard_count, 2);
        assert_eq!(
            end.discard_attachments,
            [GR_GL_COLOR_ATTACHMENT0, GR_GL_STENCIL_ATTACHMENT]
        );
        assert!(end.end_tiling);
        assert_eq!(end.tiling_preserve_mask, GR_GL_NONE);

        let del = plan_delete_framebuffer_workarounds(5, 5, true, true, true, true);
        assert!(del.flush_queries);
        assert!(del.unbind_attachments);
        assert!(del.rebind_zero_first);
        assert!(!del.clear_bound_draw_fbo);
    }

    #[test]
    fn test_bind_texture_params_sampler_vs_non_sampler() {
        let old_s = SamplerOverriddenStateData {
            min_filter: 0,
            mag_filter: 0,
            wrap_s: 0,
            wrap_t: 0,
            min_lod: 0.0,
            max_lod: 0.0,
            max_aniso: 1.0,
            border_color_invalid: true,
        };
        let old_n = NonsamplerStateData {
            base_mipmap_level: -1,
            max_mipmap_level: -1,
            swizzle_is_rgba: false,
        };

        // Non-sampler-object path with expired timestamp updates all parameters
        let p = plan_bind_texture_params(
            SamplerFilter::Linear,
            SamplerMipmapMode::Linear,
            SamplerWrapMode::Repeat,
            SamplerWrapMode::ClampToBorder,
            8,
            true,
            true,
            5,
            false,
            0,
            1,
            false,
            false,
            true,
            true,
            true,
            4.0,
            true,
            GlStandard::GLES,
            true,
            true,
            &old_s,
            &old_n,
        );
        assert!(!p.use_sampler_object);
        assert!(p.set_mag_filter);
        assert!(p.set_min_filter);
        assert!(p.set_min_lod);
        assert!(p.set_max_lod);
        assert!(p.set_wrap_s);
        assert!(p.set_wrap_t);
        assert!(p.set_border_color);
        assert!(p.set_max_aniso);
        assert_eq!(p.new_sampler_state.max_aniso, 4.0);
        assert!(!p.set_swizzle_rgba_desktop);
        assert!(p.set_swizzle_rgba_gles);
        assert!(p.set_base_mipmap_level);
        assert!(p.set_max_mipmap_level);

        // Sampler-object path with mipmap workaround & external texture
        let p_so = plan_bind_texture_params(
            SamplerFilter::Linear,
            SamplerMipmapMode::Linear,
            SamplerWrapMode::Clamp,
            SamplerWrapMode::Clamp,
            1,
            true,
            true,
            3,
            true,
            1,
            1,
            true,
            true,
            false,
            false,
            false,
            1.0,
            true,
            GlStandard::GL,
            true,
            true,
            &old_s,
            &old_n,
        );
        assert!(p_so.use_sampler_object);
        assert!(p_so.set_min_filter_workaround_with_sampler_obj);
        assert!(p_so.set_swizzle_rgba_desktop);
        assert!(!p_so.set_base_mipmap_level);
        assert!(!p_so.set_max_mipmap_level);
    }

    #[test]
    fn test_reset_context_and_backend_validation_and_submit() {
        let rc = plan_reset_context(
            GR_GL_BACKEND_STATE_MISC
                | GR_GL_BACKEND_STATE_RENDER_TARGET
                | GR_GL_BACKEND_STATE_PIXEL_STORE,
            GlStandard::GL,
            false,
            true,
            false,
            true,
            true,
            false,
            true,
            false,
            true,
            true,
        );
        assert!(rc.disable_desktop_legacy_state);
        assert!(rc.disable_color_table);
        assert!(rc.enable_vertex_program_point_size);
        assert!(rc.create_complete_fbo);
        assert!(rc.reset_unpack_row_length);
        assert!(rc.reset_pack_row_length);
        assert!(rc.reset_pack_reverse_row_order);

        assert!(validate_backend_texture(
            true,
            10,
            GR_GL_RGBA8,
            GlFormat::RGBA8,
            GR_GL_TEXTURE_2D,
            false,
            false,
            false,
            false,
            false,
            false
        ));
        assert!(!validate_backend_texture(
            true,
            10,
            GR_GL_RGBA8,
            GlFormat::RGBA8,
            GR_GL_TEXTURE_RECTANGLE,
            false,
            false,
            false,
            false,
            false,
            true
        ));

        assert_eq!(
            plan_create_texture_clear_strategy(0b1, true, true, false),
            TextureClearStrategy::ClearTexImage
        );
        assert_eq!(
            plan_create_texture_clear_strategy(0b1, false, true, false),
            TextureClearStrategy::FboClear
        );
        assert_eq!(
            plan_create_texture_clear_strategy(0b1, false, true, true),
            TextureClearStrategy::UploadColorToTex
        );

        assert_eq!(
            plan_create_rt_msaa_mode(GlFormat::RGBA8, 4, MsFboType::Standard, false),
            CreateRtMsaaMode::SeparateMsaaRenderbuffer
        );
        assert_eq!(
            plan_create_rt_msaa_mode(GlFormat::RGBA8, 4, MsFboType::EsExtMsToTexture, true),
            CreateRtMsaaMode::ImplicitMsaaResolve
        );
        assert_eq!(
            plan_create_rt_msaa_mode(GlFormat::RGBA8, 4, MsFboType::None, false),
            CreateRtMsaaMode::Invalid
        );

        assert_eq!(
            plan_testing_rt_storage(4, false, GlFormat::RGBA8, GR_GL_RGBA8),
            TestingRtStorageKind::Texture
        );
        assert_eq!(
            plan_testing_rt_storage(1, true, GlFormat::BGRA8, GR_GL_RGBA8),
            TestingRtStorageKind::Texture
        );
        assert_eq!(
            plan_testing_rt_storage(4, true, GlFormat::BGRA8, GR_GL_RGBA8),
            TestingRtStorageKind::Unsupported
        );

        let sub = plan_submit_to_gpu(false, true, false, false);
        assert!(sub.finish_and_call_all_callbacks);
        assert!(!sub.flush_and_check_callbacks);
        assert!(sub.clear_errors_and_check_oom);

        let rl = plan_upload_tex_row_length(true, 64, 48, 4, false);
        assert!(rl.set_unpack_row_length);
        assert_eq!(rl.row_length, 16);
        assert_eq!(compute_read_pixels_row_width(12, 64, 4), 16);

        let post = plan_manual_mipmap_post_levels(5, RegenerateMipmapType::BasePlusMaxLevel);
        assert_eq!(post.base_mipmap_level, 3);
        assert!(post.update_max_mipmap_level);
        assert_eq!(post.max_mipmap_level, 3);
    }
}
