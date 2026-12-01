//! C++/Rust FFI exports for Phase 4A Module P4.5 (`skia-rs-ganesh-core`).
//!
//! Thin `extern "C"` wrappers delegating all algorithmic logic to
//! `#![forbid(unsafe_code)]` crate `skia_rs_ganesh_core`.

use core::ffi::{c_char, c_void};
use core::slice;
use std::ffi::CStr;

use skia_rs_color::color_space::TransferFunction;
use skia_rs_color::color_space_xform_steps::{ColorSpaceXformSteps, TfType};
use skia_rs_ganesh_core::audit_trail;
use skia_rs_ganesh_core::backend_surface::{self, SurfaceCharacterizationMeta};
use skia_rs_ganesh_core::caps::{
    self, BlendEquationSupport, CapsApplyOptions, CapsDumpState, CapsOverrideState, ContextEnable,
};
use skia_rs_ganesh_core::color_info::{AlphaType, ColorInfoMeta};
use skia_rs_ganesh_core::color_space_xform;
use skia_rs_ganesh_core::data_utils::{self, ConvertPixelsPlan};
use skia_rs_ganesh_core::distance_field::{self, PathEdge, PathFillType};
use skia_rs_ganesh_core::driver_bug_workarounds::GrDriverBugWorkarounds;
use skia_rs_ganesh_core::memory_pool;
use skia_rs_ganesh_core::mock::{self, MockBackendFormatData, MockRenderability, MockSurfaceInfo};
use skia_rs_ganesh_core::persistent_cache::{
    self, CachedNativeShader, CachedShaderMetadata, CachedShaderSettings, ProgramInterface,
};
use skia_rs_ganesh_core::shader_caps::{
    AdvBlendEqInteraction, JsonFieldValue, ShaderCapsOptions, ShaderCapsState,
};
use skia_rs_ganesh_core::shader_var::{self, TypeModifier};
use skia_rs_ganesh_core::skgr;
use skia_rs_ganesh_core::stencil_settings::{StencilFace, StencilSettings, UserStencilFace};
use skia_rs_ganesh_core::style::{self, StyleApply, StyleKeyParams};
use skia_rs_ganesh_core::test_utils::{self, SkRandomState};
use skia_rs_ganesh_core::types::{
    GrBackendApi, GrColorType, GrSurfaceOrigin, GrTextureType, TextureCompressionType,
};
use skia_rs_ganesh_core::util;
use skia_rs_geometry::{Matrix, Point};

#[inline]
unsafe fn cstr_to_str<'a>(p: *const c_char) -> &'a str {
    if p.is_null() {
        ""
    } else {
        CStr::from_ptr(p).to_str().unwrap_or("")
    }
}

#[inline]
unsafe fn matrix_from_ptr(m9: *const f32) -> Matrix {
    let mut m = Matrix::identity();
    if !m9.is_null() {
        let vals = slice::from_raw_parts(m9, 9);
        m.set9(&[
            vals[0], vals[1], vals[2], vals[3], vals[4], vals[5], vals[6], vals[7], vals[8],
        ]);
    }
    m
}

// ============================================================================
// 1. GrDriverBugWorkarounds
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_workarounds_from_ids(
    ids: *const i32,
    count: usize,
    out_mask: *mut u32,
) -> i32 {
    let slice = if ids.is_null() || count == 0 {
        &[]
    } else {
        slice::from_raw_parts(ids, count)
    };
    match GrDriverBugWorkarounds::from_ids(slice) {
        Ok(w) => {
            if !out_mask.is_null() {
                *out_mask = w.to_mask();
            }
            0
        }
        Err(_) => -1,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_workarounds_apply_overrides(
    dst_mask: u32,
    src_mask: u32,
) -> u32 {
    let mut dst = GrDriverBugWorkarounds::from_mask(dst_mask);
    let src = GrDriverBugWorkarounds::from_mask(src_mask);
    dst.apply_overrides(&src);
    dst.to_mask()
}

// ============================================================================
// 2. GrShaderCaps
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiShaderCapsOptions {
    pub disable_driver_correctness_workarounds: bool,
    pub reduced_shader_variations: bool,
    pub suppress_dual_source_blending: bool,
    pub suppress_framebuffer_fetch: bool,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiShaderCapsState {
    pub shader_derivative_support: bool,
    pub dst_read_in_shader_support: bool,
    pub dual_source_blending_support: bool,
    pub integer_support: bool,
    pub nonsquare_matrix_support: bool,
    pub inverse_hyperbolic_support: bool,
    pub fb_fetch_support: bool,
    pub uses_precision_modifiers: bool,
    pub can_use_void_in_sequence_expressions: bool,
    pub can_use_min_and_abs_together: bool,
    pub can_use_fract_for_negative_values: bool,
    pub must_force_negated_atan_param_to_float: bool,
    pub must_force_negated_ldexp_param_to_multiply: bool,
    pub atan2_implemented_as_atan_y_over_x: bool,
    pub must_do_op_between_floor_and_abs: bool,
    pub requires_local_output_color_for_fb_fetch: bool,
    pub must_obfuscate_uniform_color: bool,
    pub must_guard_division_even_after_explicit_zero_check: bool,
    pub can_use_frag_coord: bool,
    pub rewrite_switch_statements: bool,
    pub must_write_to_frag_color: bool,
    pub no_default_precision_for_external_samplers: bool,
    pub rewrite_matrix_vector_multiply: bool,
    pub rewrite_matrix_comparisons: bool,
    pub perlin_noise_rounding_fix: bool,
    pub must_declare_fragment_front_facing: bool,
    pub cannot_use_relaxed_precision_on_image_sample: bool,
    pub flat_interpolation_support: bool,
    pub prefer_flat_interpolation: bool,
    pub no_perspective_interpolation_support: bool,
    pub sample_mask_support: bool,
    pub external_texture_support: bool,
    pub vertex_id_support: bool,
    pub infinity_support: bool,
    pub nonconstant_array_index_support: bool,
    pub bit_manipulation_support: bool,
    pub float_is_32_bits: bool,
    pub half_is_32_bits: bool,
    pub has_low_fragment_precision: bool,
    pub builtin_fma_support: bool,
    pub builtin_determinant_support: bool,
    pub reduced_shader_mode: bool,
    pub max_fragment_samplers: i32,
    pub adv_blend_eq_interaction: u32,
}

impl FfiShaderCapsState {
    fn to_rust(&self) -> ShaderCapsState {
        ShaderCapsState {
            shader_derivative_support: self.shader_derivative_support,
            dst_read_in_shader_support: self.dst_read_in_shader_support,
            dual_source_blending_support: self.dual_source_blending_support,
            integer_support: self.integer_support,
            nonsquare_matrix_support: self.nonsquare_matrix_support,
            inverse_hyperbolic_support: self.inverse_hyperbolic_support,
            fb_fetch_support: self.fb_fetch_support,
            uses_precision_modifiers: self.uses_precision_modifiers,
            can_use_void_in_sequence_expressions: self.can_use_void_in_sequence_expressions,
            can_use_min_and_abs_together: self.can_use_min_and_abs_together,
            can_use_fract_for_negative_values: self.can_use_fract_for_negative_values,
            must_force_negated_atan_param_to_float: self.must_force_negated_atan_param_to_float,
            must_force_negated_ldexp_param_to_multiply: self
                .must_force_negated_ldexp_param_to_multiply,
            atan2_implemented_as_atan_y_over_x: self.atan2_implemented_as_atan_y_over_x,
            must_do_op_between_floor_and_abs: self.must_do_op_between_floor_and_abs,
            requires_local_output_color_for_fb_fetch: self
                .requires_local_output_color_for_fb_fetch,
            must_obfuscate_uniform_color: self.must_obfuscate_uniform_color,
            must_guard_division_even_after_explicit_zero_check: self
                .must_guard_division_even_after_explicit_zero_check,
            can_use_frag_coord: self.can_use_frag_coord,
            rewrite_switch_statements: self.rewrite_switch_statements,
            must_write_to_frag_color: self.must_write_to_frag_color,
            no_default_precision_for_external_samplers: self
                .no_default_precision_for_external_samplers,
            rewrite_matrix_vector_multiply: self.rewrite_matrix_vector_multiply,
            rewrite_matrix_comparisons: self.rewrite_matrix_comparisons,
            perlin_noise_rounding_fix: self.perlin_noise_rounding_fix,
            must_declare_fragment_front_facing: self.must_declare_fragment_front_facing,
            cannot_use_relaxed_precision_on_image_sample: self
                .cannot_use_relaxed_precision_on_image_sample,
            flat_interpolation_support: self.flat_interpolation_support,
            prefer_flat_interpolation: self.prefer_flat_interpolation,
            no_perspective_interpolation_support: self.no_perspective_interpolation_support,
            sample_mask_support: self.sample_mask_support,
            external_texture_support: self.external_texture_support,
            vertex_id_support: self.vertex_id_support,
            infinity_support: self.infinity_support,
            nonconstant_array_index_support: self.nonconstant_array_index_support,
            bit_manipulation_support: self.bit_manipulation_support,
            float_is_32_bits: self.float_is_32_bits,
            half_is_32_bits: self.half_is_32_bits,
            has_low_fragment_precision: self.has_low_fragment_precision,
            builtin_fma_support: self.builtin_fma_support,
            builtin_determinant_support: self.builtin_determinant_support,
            reduced_shader_mode: self.reduced_shader_mode,
            max_fragment_samplers: self.max_fragment_samplers,
            adv_blend_eq_interaction: AdvBlendEqInteraction::from_u32(
                self.adv_blend_eq_interaction,
            )
            .unwrap_or(AdvBlendEqInteraction::NotSupported),
        }
    }
}

pub type JsonBoolCb = unsafe extern "C" fn(*const c_char, usize, bool, *mut c_void);
pub type JsonS32Cb = unsafe extern "C" fn(*const c_char, usize, i32, *mut c_void);
pub type JsonHexU32Cb = unsafe extern "C" fn(*const c_char, usize, u32, *mut c_void);
pub type JsonStrCb = unsafe extern "C" fn(*const c_char, usize, *const c_char, usize, *mut c_void);

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_shader_caps_apply_overrides(
    state: *mut FfiShaderCapsState,
    opts: *const FfiShaderCapsOptions,
    gpu_test_utils: bool,
) -> bool {
    if state.is_null() || opts.is_null() {
        return false;
    }
    let mut rs = (*state).to_rust();
    let ro = ShaderCapsOptions {
        disable_driver_correctness_workarounds: (*opts).disable_driver_correctness_workarounds,
        reduced_shader_variations: (*opts).reduced_shader_variations,
        suppress_dual_source_blending: (*opts).suppress_dual_source_blending,
        suppress_framebuffer_fetch: (*opts).suppress_framebuffer_fetch,
    };
    let ok = rs.apply_options_overrides(&ro, gpu_test_utils);
    (*state).reduced_shader_mode = rs.reduced_shader_mode;
    (*state).dual_source_blending_support = rs.dual_source_blending_support;
    (*state).fb_fetch_support = rs.fb_fetch_support;
    ok
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_shader_caps_dump_json(
    state: *const FfiShaderCapsState,
    cb_bool: JsonBoolCb,
    cb_s32: JsonS32Cb,
    cb_str: JsonStrCb,
    ctx: *mut c_void,
) {
    if state.is_null() {
        return;
    }
    let rs = (*state).to_rust();
    for (k, v) in rs.dump_json_fields() {
        let kp = k.as_ptr() as *const c_char;
        let kl = k.len();
        match v {
            JsonFieldValue::Bool(b) => cb_bool(kp, kl, b, ctx),
            JsonFieldValue::S32(n) => cb_s32(kp, kl, n, ctx),
            JsonFieldValue::Str(s) => cb_str(kp, kl, s.as_ptr() as *const c_char, s.len(), ctx),
            JsonFieldValue::OwnedString(s) => {
                cb_str(kp, kl, s.as_ptr() as *const c_char, s.len(), ctx)
            }
            JsonFieldValue::HexU32(_) => {}
        }
    }
}

// ============================================================================
// 3. GrCaps
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiCapsApplyOptions {
    pub disable_driver_correctness_workarounds: bool,
    pub use_draw_instead_of_clear: u32,
    pub max_texture_size_override: i32,
    pub suppress_advanced_blend_equations: bool,
    pub clear_all_textures: bool,
    pub disallow_write_and_transfer_pixel_row_bytes: bool,
    pub suppress_mipmap_support: bool,
    pub internal_multisample_count: i32,
    pub avoid_stencil_buffers: bool,
    pub disable_tessellation_path_renderer: bool,
    pub driver_bug_workarounds_mask: u32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiCapsOverrideState {
    pub native_draw_indirect_support: bool,
    pub use_client_side_indirect_buffers: bool,
    pub disable_tessellation_path_renderer: bool,
    pub avoid_stencil_buffers: bool,
    pub avoid_write_pixels_fast_path: bool,
    pub native_draw_indexed_indirect_is_broken: bool,
    pub adv_blend_eq_disable_flags: u32,
    pub perform_color_clears_as_draws: bool,
    pub perform_stencil_clears_as_draws: bool,
    pub max_texture_size: i32,
    pub max_render_target_size: i32,
    pub max_preferred_render_target_size: i32,
    pub blend_equation_support: u32,
    pub should_initialize_textures: bool,
    pub write_pixels_row_bytes_support: bool,
    pub transfer_pixels_to_row_bytes_support: bool,
    pub mipmap_support: bool,
    pub max_window_rectangles: i32,
    pub internal_multisample_count: i32,
    pub driver_bug_workarounds_mask: u32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiCapsOverrideResult {
    pub workarounds_assert_ok: bool,
    pub capped_window_rectangles: bool,
    pub original_window_rectangles: i32,
}

impl FfiCapsOverrideState {
    fn to_rust(&self) -> CapsOverrideState {
        CapsOverrideState {
            native_draw_indirect_support: self.native_draw_indirect_support,
            use_client_side_indirect_buffers: self.use_client_side_indirect_buffers,
            disable_tessellation_path_renderer: self.disable_tessellation_path_renderer,
            avoid_stencil_buffers: self.avoid_stencil_buffers,
            avoid_write_pixels_fast_path: self.avoid_write_pixels_fast_path,
            native_draw_indexed_indirect_is_broken: self.native_draw_indexed_indirect_is_broken,
            adv_blend_eq_disable_flags: self.adv_blend_eq_disable_flags,
            perform_color_clears_as_draws: self.perform_color_clears_as_draws,
            perform_stencil_clears_as_draws: self.perform_stencil_clears_as_draws,
            max_texture_size: self.max_texture_size,
            max_render_target_size: self.max_render_target_size,
            max_preferred_render_target_size: self.max_preferred_render_target_size,
            blend_equation_support: BlendEquationSupport::from_u32(self.blend_equation_support)
                .unwrap_or(BlendEquationSupport::Basic),
            should_initialize_textures: self.should_initialize_textures,
            write_pixels_row_bytes_support: self.write_pixels_row_bytes_support,
            transfer_pixels_to_row_bytes_support: self.transfer_pixels_to_row_bytes_support,
            mipmap_support: self.mipmap_support,
            max_window_rectangles: self.max_window_rectangles,
            internal_multisample_count: self.internal_multisample_count,
            driver_bug_workarounds: GrDriverBugWorkarounds::from_mask(
                self.driver_bug_workarounds_mask,
            ),
        }
    }

    fn write_back(&mut self, rs: &CapsOverrideState) {
        self.native_draw_indirect_support = rs.native_draw_indirect_support;
        self.use_client_side_indirect_buffers = rs.use_client_side_indirect_buffers;
        self.disable_tessellation_path_renderer = rs.disable_tessellation_path_renderer;
        self.avoid_stencil_buffers = rs.avoid_stencil_buffers;
        self.avoid_write_pixels_fast_path = rs.avoid_write_pixels_fast_path;
        self.native_draw_indexed_indirect_is_broken = rs.native_draw_indexed_indirect_is_broken;
        self.adv_blend_eq_disable_flags = rs.adv_blend_eq_disable_flags;
        self.perform_color_clears_as_draws = rs.perform_color_clears_as_draws;
        self.perform_stencil_clears_as_draws = rs.perform_stencil_clears_as_draws;
        self.max_texture_size = rs.max_texture_size;
        self.max_render_target_size = rs.max_render_target_size;
        self.max_preferred_render_target_size = rs.max_preferred_render_target_size;
        self.blend_equation_support = rs.blend_equation_support as u32;
        self.should_initialize_textures = rs.should_initialize_textures;
        self.write_pixels_row_bytes_support = rs.write_pixels_row_bytes_support;
        self.transfer_pixels_to_row_bytes_support = rs.transfer_pixels_to_row_bytes_support;
        self.mipmap_support = rs.mipmap_support;
        self.max_window_rectangles = rs.max_window_rectangles;
        self.internal_multisample_count = rs.internal_multisample_count;
        self.driver_bug_workarounds_mask = rs.driver_bug_workarounds.to_mask();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_caps_prepare_indirect_buffers(
    state: *mut FfiCapsOverrideState,
) {
    if state.is_null() {
        return;
    }
    let mut rs = (*state).to_rust();
    rs.prepare_indirect_buffers();
    (*state).write_back(&rs);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_caps_apply_overrides(
    state: *mut FfiCapsOverrideState,
    opts: *const FfiCapsApplyOptions,
    gpu_test_utils: bool,
) -> FfiCapsOverrideResult {
    if state.is_null() || opts.is_null() {
        return FfiCapsOverrideResult {
            workarounds_assert_ok: false,
            capped_window_rectangles: false,
            original_window_rectangles: 0,
        };
    }
    let mut rs = (*state).to_rust();
    let ro = CapsApplyOptions {
        disable_driver_correctness_workarounds: (*opts).disable_driver_correctness_workarounds,
        use_draw_instead_of_clear: ContextEnable::from_u32((*opts).use_draw_instead_of_clear),
        max_texture_size_override: (*opts).max_texture_size_override,
        suppress_advanced_blend_equations: (*opts).suppress_advanced_blend_equations,
        clear_all_textures: (*opts).clear_all_textures,
        disallow_write_and_transfer_pixel_row_bytes: (*opts)
            .disallow_write_and_transfer_pixel_row_bytes,
        suppress_mipmap_support: (*opts).suppress_mipmap_support,
        internal_multisample_count: (*opts).internal_multisample_count,
        avoid_stencil_buffers: (*opts).avoid_stencil_buffers,
        disable_tessellation_path_renderer: (*opts).disable_tessellation_path_renderer,
        driver_bug_workarounds: GrDriverBugWorkarounds::from_mask(
            (*opts).driver_bug_workarounds_mask,
        ),
    };
    let res = rs.apply_options_overrides(&ro, gpu_test_utils);
    (*state).write_back(&rs);
    FfiCapsOverrideResult {
        workarounds_assert_ok: res.workarounds_assert_ok,
        capped_window_rectangles: res.capped_window_rectangles,
        original_window_rectangles: res.original_window_rectangles,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_caps_clamp_rt_sizes(
    state: *mut FfiCapsOverrideState,
) {
    if state.is_null() {
        return;
    }
    let mut rs = (*state).to_rust();
    rs.clamp_render_target_sizes();
    (*state).write_back(&rs);
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiCapsDumpState {
    pub npot_texture_tile_support: bool,
    pub mipmap_support: bool,
    pub aniso_support: bool,
    pub reuse_scratch_textures: bool,
    pub reuse_scratch_buffers: bool,
    pub gpu_tracing_support: bool,
    pub oversized_stencil_support: bool,
    pub texture_barrier_support: bool,
    pub sample_locations_support: bool,
    pub draw_instanced_support: bool,
    pub native_draw_indirect_support: bool,
    pub use_client_side_indirect_buffers: bool,
    pub conservative_raster_support: bool,
    pub wireframe_support: bool,
    pub msaa_resolves_automatically: bool,
    pub use_primitive_restart: bool,
    pub prefer_client_side_dynamic_buffers: bool,
    pub prefer_fullscreen_clears: bool,
    pub discard_stencil_values_after_render_pass: bool,
    pub clears_are_faster_than_loads: bool,
    pub two_sided_stencil_refs_and_masks_must_match: bool,
    pub must_clear_uploaded_buffer_data: bool,
    pub should_initialize_textures: bool,
    pub buffers_are_initially_zero: bool,
    pub supports_ahardware_buffer_images: bool,
    pub semaphore_support: bool,
    pub backend_semaphore_support: bool,
    pub finished_proc_async_callback_support: bool,
    pub cross_context_texture_support: bool,
    pub half_float_vertex_attribute_support: bool,
    pub dynamic_state_array_geometry_processor_texture_support: bool,
    pub supports_protected_content: bool,
    pub perform_partial_clears_as_draws: bool,
    pub perform_color_clears_as_draws: bool,
    pub avoid_large_index_buffer_draws: bool,
    pub perform_stencil_clears_as_draws: bool,
    pub transfer_from_buffer_to_texture_support: bool,
    pub transfer_from_surface_to_buffer_support: bool,
    pub write_pixels_row_bytes_support: bool,
    pub transfer_pixels_to_row_bytes_support: bool,
    pub read_pixels_row_bytes_support: bool,
    pub disable_tessellation_path_renderer: bool,
    pub clamp_to_border_support: bool,
    pub prefer_vram_use_over_flushes: bool,
    pub avoid_stencil_buffers: bool,
    pub avoid_write_pixels_fast_path: bool,
    pub native_draw_indexed_indirect_is_broken: bool,
    pub avoid_reordering_render_tasks: bool,
    pub avoid_dithering: bool,
    pub disable_perspective_sdf_text: bool,
    pub adv_blend_eq_disable_flags: u32,
    pub max_vertex_attributes: i32,
    pub max_texture_size: i32,
    pub max_render_target_size: i32,
    pub max_preferred_render_target_size: i32,
    pub max_window_rectangles: i32,
    pub internal_multisample_count: i32,
    pub blend_equation_support: u32,
    pub map_buffer_flags: u32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_caps_dump_json(
    state: *const FfiCapsDumpState,
    cb_bool: JsonBoolCb,
    cb_s32: JsonS32Cb,
    cb_hex_u32: JsonHexU32Cb,
    cb_str: JsonStrCb,
    ctx: *mut c_void,
) {
    if state.is_null() {
        return;
    }
    let s = &*state;
    let rs = CapsDumpState {
        npot_texture_tile_support: s.npot_texture_tile_support,
        mipmap_support: s.mipmap_support,
        aniso_support: s.aniso_support,
        reuse_scratch_textures: s.reuse_scratch_textures,
        reuse_scratch_buffers: s.reuse_scratch_buffers,
        gpu_tracing_support: s.gpu_tracing_support,
        oversized_stencil_support: s.oversized_stencil_support,
        texture_barrier_support: s.texture_barrier_support,
        sample_locations_support: s.sample_locations_support,
        draw_instanced_support: s.draw_instanced_support,
        native_draw_indirect_support: s.native_draw_indirect_support,
        use_client_side_indirect_buffers: s.use_client_side_indirect_buffers,
        conservative_raster_support: s.conservative_raster_support,
        wireframe_support: s.wireframe_support,
        msaa_resolves_automatically: s.msaa_resolves_automatically,
        use_primitive_restart: s.use_primitive_restart,
        prefer_client_side_dynamic_buffers: s.prefer_client_side_dynamic_buffers,
        prefer_fullscreen_clears: s.prefer_fullscreen_clears,
        discard_stencil_values_after_render_pass: s.discard_stencil_values_after_render_pass,
        clears_are_faster_than_loads: s.clears_are_faster_than_loads,
        two_sided_stencil_refs_and_masks_must_match: s.two_sided_stencil_refs_and_masks_must_match,
        must_clear_uploaded_buffer_data: s.must_clear_uploaded_buffer_data,
        should_initialize_textures: s.should_initialize_textures,
        buffers_are_initially_zero: s.buffers_are_initially_zero,
        supports_ahardware_buffer_images: s.supports_ahardware_buffer_images,
        semaphore_support: s.semaphore_support,
        backend_semaphore_support: s.backend_semaphore_support,
        finished_proc_async_callback_support: s.finished_proc_async_callback_support,
        cross_context_texture_support: s.cross_context_texture_support,
        half_float_vertex_attribute_support: s.half_float_vertex_attribute_support,
        dynamic_state_array_geometry_processor_texture_support: s
            .dynamic_state_array_geometry_processor_texture_support,
        supports_protected_content: s.supports_protected_content,
        perform_partial_clears_as_draws: s.perform_partial_clears_as_draws,
        perform_color_clears_as_draws: s.perform_color_clears_as_draws,
        avoid_large_index_buffer_draws: s.avoid_large_index_buffer_draws,
        perform_stencil_clears_as_draws: s.perform_stencil_clears_as_draws,
        transfer_from_buffer_to_texture_support: s.transfer_from_buffer_to_texture_support,
        transfer_from_surface_to_buffer_support: s.transfer_from_surface_to_buffer_support,
        write_pixels_row_bytes_support: s.write_pixels_row_bytes_support,
        transfer_pixels_to_row_bytes_support: s.transfer_pixels_to_row_bytes_support,
        read_pixels_row_bytes_support: s.read_pixels_row_bytes_support,
        disable_tessellation_path_renderer: s.disable_tessellation_path_renderer,
        clamp_to_border_support: s.clamp_to_border_support,
        prefer_vram_use_over_flushes: s.prefer_vram_use_over_flushes,
        avoid_stencil_buffers: s.avoid_stencil_buffers,
        avoid_write_pixels_fast_path: s.avoid_write_pixels_fast_path,
        native_draw_indexed_indirect_is_broken: s.native_draw_indexed_indirect_is_broken,
        avoid_reordering_render_tasks: s.avoid_reordering_render_tasks,
        avoid_dithering: s.avoid_dithering,
        disable_perspective_sdf_text: s.disable_perspective_sdf_text,
        adv_blend_eq_disable_flags: s.adv_blend_eq_disable_flags,
        max_vertex_attributes: s.max_vertex_attributes,
        max_texture_size: s.max_texture_size,
        max_render_target_size: s.max_render_target_size,
        max_preferred_render_target_size: s.max_preferred_render_target_size,
        max_window_rectangles: s.max_window_rectangles,
        internal_multisample_count: s.internal_multisample_count,
        blend_equation_support: s.blend_equation_support,
        map_buffer_flags: s.map_buffer_flags,
    };
    for (k, v) in rs.dump_json_fields() {
        let kp = k.as_ptr() as *const c_char;
        let kl = k.len();
        match v {
            JsonFieldValue::Bool(b) => cb_bool(kp, kl, b, ctx),
            JsonFieldValue::S32(n) => cb_s32(kp, kl, n, ctx),
            JsonFieldValue::HexU32(h) => cb_hex_u32(kp, kl, h, ctx),
            JsonFieldValue::Str(st) => cb_str(kp, kl, st.as_ptr() as *const c_char, st.len(), ctx),
            JsonFieldValue::OwnedString(st) => {
                cb_str(kp, kl, st.as_ptr() as *const c_char, st.len(), ctx)
            }
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_caps_image_footprint_fits_32(
    width: i32,
    height: i32,
    format_bytes_per_block: usize,
    stencil_bpp: usize,
    actual_sample_cnt: i32,
) -> bool {
    caps::image_footprint_fits_into_32_bits(
        width,
        height,
        format_bytes_per_block,
        stencil_bpp,
        actual_sample_cnt,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_caps_adjust_rt_sample_count(
    count: i32,
    enforce_32bit_footprint: bool,
    width: i32,
    height: i32,
    format_bytes_per_block: usize,
    stencil_bpp: usize,
) -> i32 {
    caps::adjust_render_target_sample_count_for_dims(
        count,
        enforce_32bit_footprint,
        width,
        height,
        format_bytes_per_block,
        stencil_bpp,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_caps_validate_surface_params(
    width: i32,
    height: i32,
    texture_type: u32,
    is_format_texturable: bool,
    mipped: bool,
    mipmap_support: bool,
    renderable: bool,
    render_target_sample_cnt: i32,
    is_format_renderable: bool,
    max_render_target_size: i32,
    rt_sample_count_for_dims: i32,
    max_texture_size: i32,
) -> bool {
    let tt = GrTextureType::from_u32(texture_type).unwrap_or(GrTextureType::None);
    caps::validate_surface_params(
        width,
        height,
        tt,
        is_format_texturable,
        mipped,
        mipmap_support,
        renderable,
        render_target_sample_cnt,
        is_format_renderable,
        max_render_target_size,
        rt_sample_count_for_dims,
        max_texture_size,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_caps_adjust_read_alignment(
    color_type: u32,
    alignment: usize,
) -> usize {
    let ct = GrColorType::from_u32(color_type).unwrap_or(GrColorType::Unknown);
    caps::adjust_supported_read_alignment(ct, alignment)
}

/// Returns -1 if caller should delegate to virtual, 0 for false, 1 for true.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_caps_ct_format_compat_precheck(
    gr_ct: u32,
    compression: u32,
) -> i32 {
    let ct = GrColorType::from_u32(gr_ct).unwrap_or(GrColorType::Unknown);
    let comp = TextureCompressionType::from_u32(compression).unwrap_or(TextureCompressionType::None);
    match caps::are_color_type_and_format_compatible_precheck(ct, comp) {
        None => -1,
        Some(false) => 0,
        Some(true) => 1,
    }
}

/// Returns true if compressed precheck handled it; sets `out_valid` and `out_swizzle_key`.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_caps_read_swizzle_precheck(
    color_type: u32,
    compression: u32,
    out_valid: *mut bool,
    out_swizzle_key: *mut u16,
) -> bool {
    let ct = GrColorType::from_u32(color_type).unwrap_or(GrColorType::Unknown);
    let comp = TextureCompressionType::from_u32(compression).unwrap_or(TextureCompressionType::None);
    match caps::get_read_swizzle_precheck(ct, comp) {
        Some((valid, swiz)) => {
            if !out_valid.is_null() {
                *out_valid = valid;
            }
            if !out_swizzle_key.is_null() {
                *out_swizzle_key = swiz.as_key();
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_caps_can_copy_surface_precheck(
    dst_read_only: bool,
    formats_equal: bool,
    dst_w: i32,
    dst_h: i32,
    dst_l: i32,
    dst_t: i32,
    dst_r: i32,
    dst_b: i32,
    src_w: i32,
    src_h: i32,
    src_l: i32,
    src_t: i32,
    src_r: i32,
    src_b: i32,
) -> bool {
    caps::can_copy_surface_precheck(
        dst_read_only,
        formats_equal,
        dst_w,
        dst_h,
        dst_l,
        dst_t,
        dst_r,
        dst_b,
        src_w,
        src_h,
        src_l,
        src_t,
        src_r,
        src_b,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_caps_color_type_fallback(ct: u32) -> u32 {
    let gct = GrColorType::from_u32(ct).unwrap_or(GrColorType::Unknown);
    caps::color_type_fallback(gct) as u32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_caps_can_query_dst_sample_flags(
    texture_barrier_support: bool,
    draw_uses_msaa: bool,
    msaa_resolves_automatically: bool,
) -> bool {
    caps::can_query_dst_sample_flags(
        texture_barrier_support,
        draw_uses_msaa,
        msaa_resolves_automatically,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_caps_supports_dynamic_msaa_precheck(
    proxy_num_samples: i32,
    internal_samples: i32,
    enforce_32bit_footprint: bool,
    backing_w: i32,
    backing_h: i32,
    format_bytes_per_block: usize,
    stencil_bpp: usize,
) -> bool {
    caps::supports_dynamic_msaa_precheck(
        proxy_num_samples,
        internal_samples,
        enforce_32bit_footprint,
        backing_w,
        backing_h,
        format_bytes_per_block,
        stencil_bpp,
    )
}

// ============================================================================
// 4. GrAuditTrail
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_audit_trail_compute_combined_ids(
    consumer_ops_task_id: i32,
    consumer_existing_count: usize,
    consumed_child_count: usize,
    out_task_ids: *mut i32,
    out_child_ids: *mut i32,
) {
    if consumed_child_count == 0 || out_task_ids.is_null() || out_child_ids.is_null() {
        return;
    }
    let pairs = audit_trail::compute_combined_child_ids(
        consumer_ops_task_id,
        consumer_existing_count,
        consumed_child_count,
    );
    let dst_tasks = slice::from_raw_parts_mut(out_task_ids, consumed_child_count);
    let dst_children = slice::from_raw_parts_mut(out_child_ids, consumed_child_count);
    for (i, (tid, cid)) in pairs.into_iter().enumerate() {
        dst_tasks[i] = tid;
        dst_children[i] = cid;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_audit_trail_select_client_task_ids(
    in_ids: *const i32,
    count: usize,
    out_ids: *mut i32,
) -> usize {
    if in_ids.is_null() || count == 0 || out_ids.is_null() {
        return 0;
    }
    let src = slice::from_raw_parts(in_ids, count);
    let selected = audit_trail::select_ops_task_ids_for_client(src);
    let dst = slice::from_raw_parts_mut(out_ids, selected.len());
    dst.copy_from_slice(&selected);
    selected.len()
}

// ============================================================================
// 5. GrBackendSemaphore / GrBackendSurface / GrSurfaceCharacterization / YUVA
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_semaphore_copy_action(src_backend: u32) -> u32 {
    let api = GrBackendApi::from_u32(src_backend).unwrap_or(GrBackendApi::Unsupported);
    backend_surface::classify_semaphore_copy(api) as u32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_semaphore_backends_compat(
    dst_backend: u32,
    src_backend: u32,
) -> bool {
    let d = GrBackendApi::from_u32(dst_backend).unwrap_or(GrBackendApi::Unsupported);
    let s = GrBackendApi::from_u32(src_backend).unwrap_or(GrBackendApi::Unsupported);
    backend_surface::semaphore_copy_backends_compatible(d, s)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_backend_format_eq_precheck(
    a_valid: bool,
    a_backend: u32,
    b_valid: bool,
    b_backend: u32,
) -> bool {
    let ab = GrBackendApi::from_u32(a_backend).unwrap_or(GrBackendApi::Unsupported);
    let bb = GrBackendApi::from_u32(b_backend).unwrap_or(GrBackendApi::Unsupported);
    backend_surface::backend_format_equal_precheck(a_valid, ab, b_valid, bb)
}

pub type BytesOutCb = unsafe extern "C" fn(*const u8, usize, *mut c_void);

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_backend_format_to_str(
    valid: bool,
    backend: u32,
    data_ptr: *const u8,
    data_len: usize,
    out_cb: BytesOutCb,
    ctx: *mut c_void,
) {
    let api = GrBackendApi::from_u32(backend).unwrap_or(GrBackendApi::Unsupported);
    let data_str = if data_ptr.is_null() || data_len == 0 {
        ""
    } else {
        core::str::from_utf8(slice::from_raw_parts(data_ptr, data_len)).unwrap_or("")
    };
    let formatted = backend_surface::format_backend_format_str(valid, api, data_str);
    out_cb(formatted.as_ptr(), formatted.len(), ctx);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_backend_tex_same_precheck(
    a_valid: bool,
    a_backend: u32,
    b_valid: bool,
    b_backend: u32,
) -> bool {
    let ab = GrBackendApi::from_u32(a_backend).unwrap_or(GrBackendApi::Unsupported);
    let bb = GrBackendApi::from_u32(b_backend).unwrap_or(GrBackendApi::Unsupported);
    backend_surface::backend_texture_same_precheck(a_valid, ab, b_valid, bb)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_backend_tex_testing_eq_precheck(
    a_valid: bool,
    a_w: i32,
    a_h: i32,
    a_mipped: bool,
    a_backend: u32,
    b_valid: bool,
    b_w: i32,
    b_h: i32,
    b_mipped: bool,
    b_backend: u32,
) -> bool {
    let ab = GrBackendApi::from_u32(a_backend).unwrap_or(GrBackendApi::Unsupported);
    let bb = GrBackendApi::from_u32(b_backend).unwrap_or(GrBackendApi::Unsupported);
    backend_surface::backend_texture_testing_equals_precheck(
        a_valid, a_w, a_h, a_mipped, ab, b_valid, b_w, b_h, b_mipped, bb,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_backend_rt_testing_eq_precheck(
    a_valid: bool,
    a_w: i32,
    a_h: i32,
    a_samples: i32,
    a_stencil_bits: i32,
    a_backend: u32,
    b_valid: bool,
    b_w: i32,
    b_h: i32,
    b_samples: i32,
    b_stencil_bits: i32,
    b_backend: u32,
) -> bool {
    let ab = GrBackendApi::from_u32(a_backend).unwrap_or(GrBackendApi::Unsupported);
    let bb = GrBackendApi::from_u32(b_backend).unwrap_or(GrBackendApi::Unsupported);
    backend_surface::backend_rt_testing_equals_precheck(
        a_valid,
        a_w,
        a_h,
        a_samples,
        a_stencil_bits,
        ab,
        b_valid,
        b_w,
        b_h,
        b_samples,
        b_stencil_bits,
        bb,
    )
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiSurfaceCharMeta {
    pub is_valid: bool,
    pub cache_max_resource_bytes: usize,
    pub origin: i32,
    pub sample_cnt: i32,
    pub is_textureable: bool,
    pub is_mipmapped: bool,
    pub uses_gl_fbo0: bool,
    pub vk_rt_supports_input_attachment: bool,
    pub vulkan_secondary_cb_compatible: bool,
    pub is_protected: bool,
    pub backend: u32,
}

impl FfiSurfaceCharMeta {
    fn to_rust(&self) -> SurfaceCharacterizationMeta {
        SurfaceCharacterizationMeta {
            is_valid: self.is_valid,
            cache_max_resource_bytes: self.cache_max_resource_bytes,
            origin: GrSurfaceOrigin::from_i32(self.origin).unwrap_or(GrSurfaceOrigin::TopLeft),
            sample_cnt: self.sample_cnt,
            is_textureable: self.is_textureable,
            is_mipmapped: self.is_mipmapped,
            uses_gl_fbo0: self.uses_gl_fbo0,
            vk_rt_supports_input_attachment: self.vk_rt_supports_input_attachment,
            vulkan_secondary_cb_compatible: self.vulkan_secondary_cb_compatible,
            is_protected: self.is_protected,
            backend: GrBackendApi::from_u32(self.backend).unwrap_or(GrBackendApi::Unsupported),
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_surface_char_validate_flags(
    meta: *const FfiSurfaceCharMeta,
) -> bool {
    if meta.is_null() {
        return false;
    }
    (*meta).to_rust().validate_flags()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_surface_char_eq_scalars(
    a: *const FfiSurfaceCharMeta,
    b: *const FfiSurfaceCharMeta,
) -> bool {
    if a.is_null() || b.is_null() {
        return false;
    }
    (*a).to_rust().scalar_fields_equal(&(*b).to_rust())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_surface_char_can_resize(
    width: i32,
    height: i32,
    max_rt_size: i32,
) -> bool {
    SurfaceCharacterizationMeta::can_resize(width, height, max_rt_size)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_surface_char_can_create_fbo0(
    meta: *const FfiSurfaceCharMeta,
) -> bool {
    if meta.is_null() {
        return false;
    }
    (*meta).to_rust().can_create_fbo0()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_yuva_num_channels(channel_mask: u32) -> i32 {
    backend_surface::num_channels_from_mask(channel_mask)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_yuva_validate_info(
    yuva_valid: bool,
    num_planes: usize,
    plane_valid: *const bool,
    plane_backends: *const u32,
    plane_channel_masks: *const u32,
    required_channels: *const i32,
) -> bool {
    if !yuva_valid
        || num_planes == 0
        || plane_valid.is_null()
        || plane_backends.is_null()
        || plane_channel_masks.is_null()
        || required_channels.is_null()
    {
        return false;
    }
    backend_surface::validate_yuva_texture_info_planes(
        yuva_valid,
        num_planes,
        slice::from_raw_parts(plane_valid, num_planes),
        slice::from_raw_parts(plane_backends, num_planes),
        slice::from_raw_parts(plane_channel_masks, num_planes),
        slice::from_raw_parts(required_channels, num_planes),
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_yuva_validate_textures(
    yuva_valid: bool,
    num_planes: usize,
    tex_valid: *const bool,
    tex_widths: *const i32,
    tex_heights: *const i32,
    expected_widths: *const i32,
    expected_heights: *const i32,
    tex_backends: *const u32,
    tex_channel_masks: *const u32,
    required_channels: *const i32,
) -> bool {
    if !yuva_valid
        || num_planes == 0
        || tex_valid.is_null()
        || tex_widths.is_null()
        || tex_heights.is_null()
        || expected_widths.is_null()
        || expected_heights.is_null()
        || tex_backends.is_null()
        || tex_channel_masks.is_null()
        || required_channels.is_null()
    {
        return false;
    }
    backend_surface::validate_yuva_textures_planes(
        yuva_valid,
        num_planes,
        slice::from_raw_parts(tex_valid, num_planes),
        slice::from_raw_parts(tex_widths, num_planes),
        slice::from_raw_parts(tex_heights, num_planes),
        slice::from_raw_parts(expected_widths, num_planes),
        slice::from_raw_parts(expected_heights, num_planes),
        slice::from_raw_parts(tex_backends, num_planes),
        slice::from_raw_parts(tex_channel_masks, num_planes),
        slice::from_raw_parts(required_channels, num_planes),
    )
}

// ============================================================================
// 6. GrUtil & GrBackendUtils
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_intel_gpu_family(device_id: u32) -> i32 {
    util::get_intel_gpu_family(device_id) as i32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_is_stroke_hairline_or_equiv(
    has_path_effect: bool,
    stroke_style: i32,
    stroke_width: f32,
    matrix9: *const f32,
    out_coverage: *mut f32,
) -> bool {
    let m = matrix_from_ptr(matrix9);
    match util::is_stroke_hairline_or_equivalent(has_path_effect, stroke_style, stroke_width, &m) {
        Some(cov) => {
            if !out_coverage.is_null() {
                *out_coverage = cov;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_backend_format_bpp(
    compression: u32,
    bytes_per_block: usize,
) -> usize {
    let comp = TextureCompressionType::from_u32(compression).unwrap_or(TextureCompressionType::None);
    util::backend_format_bytes_per_pixel(comp, bytes_per_block)
}

// ============================================================================
// 7. GrColorInfo & GrImageInfo
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_color_info_eq(
    a_ct: u32,
    a_at: i32,
    b_ct: u32,
    b_at: i32,
    cs_equal: bool,
) -> bool {
    let a = ColorInfoMeta::new(
        GrColorType::from_u32(a_ct).unwrap_or(GrColorType::Unknown),
        AlphaType::from_i32(a_at).unwrap_or(AlphaType::Unknown),
    );
    let b = ColorInfoMeta::new(
        GrColorType::from_u32(b_ct).unwrap_or(GrColorType::Unknown),
        AlphaType::from_i32(b_at).unwrap_or(AlphaType::Unknown),
    );
    a.equals(&b, cs_equal)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_color_info_is_linearly_blended(
    has_cs: bool,
    gamma_is_linear: bool,
) -> bool {
    ColorInfoMeta::is_linearly_blended(has_cs, gamma_is_linear)
}

// ============================================================================
// 8. GrColorSpaceXform
// ============================================================================

pub type EvalTfCb = unsafe extern "C" fn(*const TransferFunction, f32) -> f32;

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_xform_is_noop(
    steps: *const ColorSpaceXformSteps,
) -> bool {
    if steps.is_null() {
        return true;
    }
    color_space_xform::xform_is_noop(&*steps)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_xform_key(
    flags_mask: u32,
    linearize: bool,
    src_tf_type: i32,
    encode: bool,
    dst_tf_inv_type: i32,
) -> u32 {
    color_space_xform::xform_key(
        flags_mask,
        linearize,
        TfType::from_i32(src_tf_type),
        encode,
        TfType::from_i32(dst_tf_inv_type),
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_xform_equals(
    a: *const ColorSpaceXformSteps,
    b: *const ColorSpaceXformSteps,
) -> bool {
    if a == b {
        return true;
    }
    if a.is_null() || b.is_null() {
        return false;
    }
    color_space_xform::xform_steps_equals(&*a, &*b)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_xform_apply(
    steps: *const ColorSpaceXformSteps,
    rgba: *mut f32,
    eval_tf: Option<EvalTfCb>,
) {
    if steps.is_null() || rgba.is_null() {
        return;
    }
    let s = &*steps;
    let c = [
        *rgba,
        *rgba.add(1),
        *rgba.add(2),
        *rgba.add(3),
    ];
    let out = match eval_tf {
        Some(cb) => color_space_xform::xform_apply_with_tf(s, c, |tf, x| cb(tf as *const _, x)),
        None => color_space_xform::xform_apply(s, c),
    };
    *rgba = out[0];
    *rgba.add(1) = out[1];
    *rgba.add(2) = out[2];
    *rgba.add(3) = out[3];
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_xform_effect_opt_flags(child_flags: u32) -> u32 {
    color_space_xform::xform_effect_opt_flags(child_flags)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_xform_constant_pm_color(
    steps: *const ColorSpaceXformSteps,
    c0_premul: *const f32,
    eval_tf: Option<EvalTfCb>,
    out_pm: *mut f32,
) {
    if steps.is_null() || c0_premul.is_null() || out_pm.is_null() {
        return;
    }
    let s = &*steps;
    let c0 = [
        *c0_premul,
        *c0_premul.add(1),
        *c0_premul.add(2),
        *c0_premul.add(3),
    ];
    let a = c0[3];
    let unpremul = if a == 0.0 {
        [0.0; 4]
    } else {
        let inv = 1.0 / a;
        [c0[0] * inv, c0[1] * inv, c0[2] * inv, a]
    };
    let xformed = match eval_tf {
        Some(cb) => {
            color_space_xform::xform_apply_with_tf(s, unpremul, |tf, x| cb(tf as *const _, x))
        }
        None => color_space_xform::xform_apply(s, unpremul),
    };
    *out_pm = xformed[0] * xformed[3];
    *out_pm.add(1) = xformed[1] * xformed[3];
    *out_pm.add(2) = xformed[2] * xformed[3];
    *out_pm.add(3) = xformed[3];
}

// ============================================================================
// 9. GrDataUtils
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_compute_combined_buffer_size(
    bytes_per_pixel: usize,
    base_width: i32,
    base_height: i32,
    mip_level_count: i32,
    row_alignment: usize,
    out_offsets: *mut usize,
) -> usize {
    match data_utils::compute_combined_buffer_size(
        bytes_per_pixel,
        base_width,
        base_height,
        mip_level_count,
        row_alignment,
    ) {
        Some((total, offsets)) => {
            if !out_offsets.is_null() {
                let dst = slice::from_raw_parts_mut(out_offsets, offsets.len());
                dst.copy_from_slice(&offsets);
            }
            total
        }
        None => 0,
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiConvertPixelsPlan {
    /// 0 = Invalid, 1 = DstRgb888Pack, 2 = SrcRgb888Unpack, 3 = DirectCopy, 4 = Pipeline
    pub kind: u32,
    pub tight_row_bytes: usize,
    pub flip_y: bool,
    pub load_op: u32,
    pub store_op: u32,
    pub load_swizzle_key: u16,
    pub store_swizzle_key: u16,
    pub combined_swizzle_key: u16,
    pub src_is_srgb: bool,
    pub dst_is_srgb: bool,
    pub alpha_or_cs_conversion: bool,
    pub has_conversion: bool,
    pub lum_mode: u32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_plan_convert_pixels(
    src_w: i32,
    src_h: i32,
    dst_w: i32,
    dst_h: i32,
    src_ct: u32,
    dst_ct: u32,
    src_at: i32,
    dst_at: i32,
    color_spaces_equal: bool,
    has_src_pixels: bool,
    has_dst_pixels: bool,
    flip_y: bool,
) -> FfiConvertPixelsPlan {
    let mut out = FfiConvertPixelsPlan {
        kind: 0,
        tight_row_bytes: 0,
        flip_y,
        load_op: 0,
        store_op: 0,
        load_swizzle_key: 0,
        store_swizzle_key: 0,
        combined_swizzle_key: 0,
        src_is_srgb: false,
        dst_is_srgb: false,
        alpha_or_cs_conversion: false,
        has_conversion: false,
        lum_mode: 0,
    };
    let sct = GrColorType::from_u32(src_ct).unwrap_or(GrColorType::Unknown);
    let dct = GrColorType::from_u32(dst_ct).unwrap_or(GrColorType::Unknown);
    let sat = AlphaType::from_i32(src_at).unwrap_or(AlphaType::Unknown);
    let dat = AlphaType::from_i32(dst_at).unwrap_or(AlphaType::Unknown);

    match data_utils::plan_convert_pixels(
        src_w,
        src_h,
        dst_w,
        dst_h,
        sct,
        dct,
        sat,
        dat,
        color_spaces_equal,
        has_src_pixels,
        has_dst_pixels,
        flip_y,
    ) {
        ConvertPixelsPlan::Invalid => out.kind = 0,
        ConvertPixelsPlan::DstRgb888Pack => out.kind = 1,
        ConvertPixelsPlan::SrcRgb888Unpack => out.kind = 2,
        ConvertPixelsPlan::DirectCopy { tight_row_bytes, flip_y } => {
            out.kind = 3;
            out.tight_row_bytes = tight_row_bytes;
            out.flip_y = flip_y;
        }
        ConvertPixelsPlan::Pipeline {
            load_op,
            store_op,
            load_swizzle,
            store_swizzle,
            combined_swizzle,
            src_is_srgb,
            dst_is_srgb,
            alpha_or_cs_conversion,
            has_conversion,
            lum_mode,
        } => {
            out.kind = 4;
            out.load_op = load_op as u32;
            out.store_op = store_op as u32;
            out.load_swizzle_key = load_swizzle.as_key();
            out.store_swizzle_key = store_swizzle.as_key();
            out.combined_swizzle_key = combined_swizzle.as_key();
            out.src_is_srgb = src_is_srgb;
            out.dst_is_srgb = dst_is_srgb;
            out.alpha_or_cs_conversion = alpha_or_cs_conversion;
            out.has_conversion = has_conversion;
            out.lum_mode = lum_mode as u32;
        }
    }
    out
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiStorePlan {
    pub store_op: u32,
    pub swizzle_key: u16,
    pub lum_mode: u32,
    pub is_normalized: bool,
    pub is_srgb: bool,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_get_dst_swizzle_and_store(
    ct: u32,
    out_plan: *mut FfiStorePlan,
) -> bool {
    let gct = GrColorType::from_u32(ct).unwrap_or(GrColorType::Unknown);
    match data_utils::get_dst_swizzle_and_store(gct) {
        Some(p) => {
            if !out_plan.is_null() {
                *out_plan = FfiStorePlan {
                    store_op: p.op as u32,
                    swizzle_key: p.swizzle.as_key(),
                    lum_mode: p.lum_mode as u32,
                    is_normalized: p.is_normalized,
                    is_srgb: p.is_srgb,
                };
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_pack_rgb888x_to_rgb888(
    src: *const u8,
    src_rb: usize,
    dst: *mut u8,
    dst_rb: usize,
    width: usize,
    height: usize,
) {
    if src.is_null() || dst.is_null() || width == 0 || height == 0 {
        return;
    }
    let src_len = (height - 1) * src_rb + width * 4;
    let dst_len = (height - 1) * dst_rb + width * 3;
    data_utils::pack_rgb888x_to_rgb888(
        slice::from_raw_parts(src, src_len),
        src_rb,
        slice::from_raw_parts_mut(dst, dst_len),
        dst_rb,
        width,
        height,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_unpack_rgb888_to_rgb888x(
    src: *const u8,
    src_rb: usize,
    dst: *mut u8,
    dst_rb: usize,
    width: usize,
    height: usize,
) {
    if src.is_null() || dst.is_null() || width == 0 || height == 0 {
        return;
    }
    let src_len = (height - 1) * src_rb + width * 3;
    let dst_len = (height - 1) * dst_rb + width * 4;
    data_utils::unpack_rgb888_to_rgb888x(
        slice::from_raw_parts(src, src_len),
        src_rb,
        slice::from_raw_parts_mut(dst, dst_len),
        dst_rb,
        width,
        height,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_copy_pixels_rows(
    src: *const u8,
    src_rb: usize,
    dst: *mut u8,
    dst_rb: usize,
    tight_rb: usize,
    height: usize,
    flip_y: bool,
) {
    if src.is_null() || dst.is_null() || tight_rb == 0 || height == 0 {
        return;
    }
    let src_len = (height - 1) * src_rb + tight_rb;
    let dst_len = (height - 1) * dst_rb + tight_rb;
    data_utils::copy_pixels_rows(
        slice::from_raw_parts(src, src_len),
        src_rb,
        slice::from_raw_parts_mut(dst, dst_len),
        dst_rb,
        tight_rb,
        height,
        flip_y,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_clear_rgb888_image(
    dst: *mut u8,
    dst_rb: usize,
    width: usize,
    height: usize,
    color4: *const f32,
) {
    if dst.is_null() || color4.is_null() || width == 0 || height == 0 {
        return;
    }
    let dst_len = (height - 1) * dst_rb + width * 3;
    let c = [*color4, *color4.add(1), *color4.add(2), *color4.add(3)];
    data_utils::clear_rgb888_image(
        slice::from_raw_parts_mut(dst, dst_len),
        dst_rb,
        width,
        height,
        c,
    );
}

// ============================================================================
// 10. GrDistanceFieldGenFromVector
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiPathEdge {
    /// 0 = Line (2 pts), 1 = Quad (3 pts), 2 = Conic (3 pts + weight), 3 = Cubic (4 pts)
    pub kind: u32,
    pub pts: [f32; 8],
    pub weight: f32,
}

pub type ContainsFallbackCb = unsafe extern "C" fn(f32, f32, *mut c_void) -> bool;

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_generate_distance_field(
    dst: *mut u8,
    row_bytes: usize,
    width: i32,
    height: i32,
    fill_type: i32,
    edges: *const FfiPathEdge,
    edge_count: usize,
    fallback_cb: Option<ContainsFallbackCb>,
    fallback_ctx: *mut c_void,
) -> bool {
    let ft = match PathFillType::from_i32(fill_type) {
        Some(f) => f,
        None => return false,
    };
    if !ft.is_distance_field_supported() {
        return false;
    }
    if width <= 0 || height <= 0 {
        return true;
    }
    if dst.is_null() || row_bytes < width as usize {
        return false;
    }
    let dst_len = ((height as usize) - 1) * row_bytes + (width as usize);
    let dst_slice = slice::from_raw_parts_mut(dst, dst_len);

    let mut rust_edges = Vec::with_capacity(edge_count);
    if !edges.is_null() && edge_count > 0 {
        for e in slice::from_raw_parts(edges, edge_count) {
            let p0 = Point::new(e.pts[0], e.pts[1]);
            let p1 = Point::new(e.pts[2], e.pts[3]);
            let p2 = Point::new(e.pts[4], e.pts[5]);
            let p3 = Point::new(e.pts[6], e.pts[7]);
            match e.kind {
                0 => rust_edges.push(PathEdge::Line([p0, p1])),
                1 => rust_edges.push(PathEdge::Quad([p0, p1, p2])),
                2 => rust_edges.push(PathEdge::Conic { pts: [p0, p1, p2], weight: e.weight }),
                3 => rust_edges.push(PathEdge::Cubic([p0, p1, p2, p3])),
                _ => {}
            }
        }
    }

    distance_field::generate_distance_field_from_edges(
        dst_slice,
        row_bytes,
        width,
        height,
        ft,
        &rust_edges,
        |x, y| match fallback_cb {
            Some(cb) => cb(x, y, fallback_ctx),
            None => false,
        },
    )
}

// ============================================================================
// 11. GrMemoryPool
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_memory_pool_pin_sizes(
    prealloc_size: usize,
    min_alloc_size: usize,
    min_allocation_size: usize,
    max_allocation_size: usize,
    out_prealloc: *mut usize,
    out_min_alloc: *mut usize,
) {
    let (pre, min) = memory_pool::pin_pool_sizes(
        prealloc_size,
        min_alloc_size,
        min_allocation_size,
        max_allocation_size,
    );
    if !out_prealloc.is_null() {
        *out_prealloc = pre;
    }
    if !out_min_alloc.is_null() {
        *out_min_alloc = min;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_memory_pool_head_inline_bytes(
    prealloc_size: usize,
    allocator_offset: usize,
    allocator_size: usize,
) -> usize {
    memory_pool::compute_head_inline_bytes(prealloc_size, allocator_offset, allocator_size)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_memory_pool_plan_release(
    alive: i32,
    out_new_alive: *mut i32,
) -> u32 {
    let (action, new_alive) = memory_pool::plan_release(alive);
    if !out_new_alive.is_null() {
        *out_new_alive = new_alive;
    }
    action as u32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_memory_pool_format_leaks(
    ids: *const i32,
    count: usize,
    out_cb: BytesOutCb,
    ctx: *mut c_void,
) -> bool {
    if ids.is_null() || count == 0 {
        return false;
    }
    let slice = slice::from_raw_parts(ids, count);
    if let Some(msg) = memory_pool::format_leak_report(slice) {
        out_cb(msg.as_ptr(), msg.len(), ctx);
        true
    } else {
        false
    }
}

// ============================================================================
// 12. GrPersistentCacheUtils
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_persistent_cache_version() -> i32 {
    persistent_cache::CURRENT_VERSION
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiCachedShaderInput {
    pub is_binary: bool,
    pub ptr: *const u8,
    pub byte_len: usize,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiCachedSettings {
    pub force_no_rt_flip: bool,
    pub frag_color_is_in_out: bool,
    pub force_high_precision: bool,
    pub use_vulkan_push_constants_for_ganesh_rt_adjust: bool,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiByteSlice {
    pub ptr: *const u8,
    pub len: usize,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_persistent_cache_pack(
    shader_type: u32,
    shaders: *const FfiCachedShaderInput,
    interfaces: *const ProgramInterface,
    num_interfaces: usize,
    has_meta: bool,
    has_settings: bool,
    settings: *const FfiCachedSettings,
    attrs: *const FfiByteSlice,
    num_attrs: usize,
    has_secondary_color_output: bool,
    platform_ptr: *const u8,
    platform_len: usize,
    has_platform_data: bool,
    out_cb: BytesOutCb,
    ctx: *mut c_void,
) {
    if shaders.is_null() || interfaces.is_null() || num_interfaces == 0 {
        return;
    }
    let sh_in = slice::from_raw_parts(shaders, persistent_cache::GR_SHADER_TYPE_COUNT);
    let to_shader = |s: &FfiCachedShaderInput| -> CachedNativeShader {
        let bytes = if s.ptr.is_null() || s.byte_len == 0 {
            &[]
        } else {
            slice::from_raw_parts(s.ptr, s.byte_len)
        };
        if s.is_binary {
            let mut words = Vec::with_capacity(bytes.len() / 4);
            for chunk in bytes.chunks_exact(4) {
                words.push(u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
            }
            CachedNativeShader::Binary(words)
        } else {
            CachedNativeShader::Text(bytes.to_vec())
        }
    };
    let rs_shaders = [to_shader(&sh_in[0]), to_shader(&sh_in[1])];
    let rs_ifaces = slice::from_raw_parts(interfaces, num_interfaces);

    let meta_owned = if has_meta {
        let rs_settings = if has_settings && !settings.is_null() {
            let s = &*settings;
            Some(CachedShaderSettings {
                force_no_rt_flip: s.force_no_rt_flip,
                frag_color_is_in_out: s.frag_color_is_in_out,
                force_high_precision: s.force_high_precision,
                use_vulkan_push_constants_for_ganesh_rt_adjust: s
                    .use_vulkan_push_constants_for_ganesh_rt_adjust,
            })
        } else {
            None
        };
        let mut rs_attrs = Vec::with_capacity(num_attrs);
        if !attrs.is_null() && num_attrs > 0 {
            for a in slice::from_raw_parts(attrs, num_attrs) {
                let b = if a.ptr.is_null() || a.len == 0 {
                    &[]
                } else {
                    slice::from_raw_parts(a.ptr, a.len)
                };
                rs_attrs.push(b.to_vec());
            }
        }
        let platform_data = if has_platform_data {
            let b = if platform_ptr.is_null() || platform_len == 0 {
                &[]
            } else {
                slice::from_raw_parts(platform_ptr, platform_len)
            };
            Some(b.to_vec())
        } else {
            None
        };
        Some(CachedShaderMetadata {
            settings: rs_settings,
            attribute_names: rs_attrs,
            has_secondary_color_output,
            platform_data,
        })
    } else {
        None
    };

    let packed = persistent_cache::pack_cached_shaders(
        shader_type,
        &rs_shaders,
        rs_ifaces,
        meta_owned.as_ref(),
    );
    out_cb(packed.as_ptr(), packed.len(), ctx);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_persistent_cache_get_type(
    data: *const u8,
    len: usize,
    offset: usize,
    out_new_offset: *mut usize,
    out_valid: *mut bool,
) -> u32 {
    let slice = if data.is_null() || len == 0 {
        &[]
    } else {
        slice::from_raw_parts(data, len)
    };
    let (tag, new_off, valid) = persistent_cache::get_type(slice, offset);
    if !out_new_offset.is_null() {
        *out_new_offset = new_off;
    }
    if !out_valid.is_null() {
        *out_valid = valid;
    }
    tag
}

pub type UnpackShaderCb = unsafe extern "C" fn(usize, bool, *const u8, usize, *mut c_void);
pub type UnpackAttrCb = unsafe extern "C" fn(*const u8, usize, *mut c_void);

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_persistent_cache_unpack(
    data: *const u8,
    len: usize,
    offset: usize,
    are_shaders_binary: bool,
    out_interfaces: *mut ProgramInterface,
    num_interfaces: usize,
    want_meta: bool,
    out_has_meta: *mut bool,
    out_has_settings: *mut bool,
    out_settings: *mut FfiCachedSettings,
    out_has_secondary_color: *mut bool,
    out_bytes_consumed: *mut usize,
    shader_cb: UnpackShaderCb,
    attr_cb: UnpackAttrCb,
    ctx: *mut c_void,
) -> bool {
    let slice = if data.is_null() || len == 0 {
        &[]
    } else {
        slice::from_raw_parts(data, len)
    };
    let Some(unpacked) = persistent_cache::unpack_cached_shaders(
        slice,
        offset,
        are_shaders_binary,
        num_interfaces,
        want_meta,
    ) else {
        return false;
    };

    for (i, sh) in unpacked.shaders.iter().enumerate() {
        match sh {
            CachedNativeShader::Text(bytes) => {
                shader_cb(i, false, bytes.as_ptr(), bytes.len(), ctx);
            }
            CachedNativeShader::Binary(words) => {
                let mut raw = Vec::with_capacity(words.len() * 4);
                for &w in words {
                    raw.extend_from_slice(&w.to_le_bytes());
                }
                shader_cb(i, true, raw.as_ptr(), raw.len(), ctx);
            }
        }
    }

    if !out_interfaces.is_null() && num_interfaces > 0 {
        let dst = slice::from_raw_parts_mut(out_interfaces, num_interfaces);
        dst.copy_from_slice(&unpacked.interfaces[..num_interfaces]);
    }
    if !out_has_meta.is_null() {
        *out_has_meta = unpacked.has_meta;
    }
    if unpacked.has_meta {
        if !out_has_settings.is_null() {
            *out_has_settings = unpacked.meta.settings.is_some();
        }
        if let (Some(s), false) = (unpacked.meta.settings, out_settings.is_null()) {
            *out_settings = FfiCachedSettings {
                force_no_rt_flip: s.force_no_rt_flip,
                frag_color_is_in_out: s.frag_color_is_in_out,
                force_high_precision: s.force_high_precision,
                use_vulkan_push_constants_for_ganesh_rt_adjust: s
                    .use_vulkan_push_constants_for_ganesh_rt_adjust,
            };
        }
        for attr in &unpacked.meta.attribute_names {
            attr_cb(attr.as_ptr(), attr.len(), ctx);
        }
        if !out_has_secondary_color.is_null() {
            *out_has_secondary_color = unpacked.meta.has_secondary_color_output;
        }
    }
    if !out_bytes_consumed.is_null() {
        *out_bytes_consumed = unpacked.bytes_consumed;
    }
    true
}

// ============================================================================
// 13. GrShaderVar
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_shader_var_format_decl(
    layout_qualifier: *const c_char,
    extra_modifiers: *const c_char,
    type_modifier: i32,
    type_string: *const c_char,
    name: *const c_char,
    array_count: i32,
    out_cb: BytesOutCb,
    ctx: *mut c_void,
) {
    let tm = TypeModifier::from_i32(type_modifier).unwrap_or(TypeModifier::None);
    let decl = shader_var::format_shader_var_decl(
        cstr_to_str(layout_qualifier),
        cstr_to_str(extra_modifiers),
        tm,
        cstr_to_str(type_string),
        cstr_to_str(name),
        array_count,
    );
    out_cb(decl.as_ptr(), decl.len(), ctx);
}

// ============================================================================
// 14. GrStencilSettings
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_stencil_face_reset(
    face: *mut StencilFace,
    user: *const UserStencilFace,
    has_stencil_clip: bool,
    num_stencil_bits: i32,
) {
    if face.is_null() || user.is_null() {
        return;
    }
    (*face).reset(&*user, has_stencil_clip, num_stencil_bits);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_stencil_face_set_disabled(face: *mut StencilFace) {
    if !face.is_null() {
        (*face).set_disabled();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_stencil_settings_reset_from_user(
    settings: *mut StencilSettings,
    cw_flags: *const u16,
    cw_user: *const UserStencilFace,
    ccw_flags: *const u16,
    ccw_user: *const UserStencilFace,
    has_stencil_clip: bool,
    num_stencil_bits: i32,
) {
    if settings.is_null()
        || cw_flags.is_null()
        || cw_user.is_null()
        || ccw_flags.is_null()
        || ccw_user.is_null()
    {
        return;
    }
    let cwf = [*cw_flags, *cw_flags.add(1)];
    let ccwf = [*ccw_flags, *ccw_flags.add(1)];
    (*settings).reset_from_user(cwf, &*cw_user, ccwf, &*ccw_user, has_stencil_clip, num_stencil_bits);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_stencil_settings_reset_from_other(
    dst: *mut StencilSettings,
    src: *const StencilSettings,
) {
    if dst.is_null() || src.is_null() {
        return;
    }
    (*dst).reset_from_other(&*src);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_stencil_settings_equals(
    a: *const StencilSettings,
    b: *const StencilSettings,
) -> bool {
    if a.is_null() || b.is_null() {
        return false;
    }
    (*a).equals(&*b)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_stencil_settings_gen_key_parts(
    settings: *const StencilSettings,
    include_refs: bool,
    out_flags: *mut u32,
    out_face_count: *mut usize,
    out_cw10: *mut u8,
    out_ccw10: *mut u8,
) {
    if settings.is_null() {
        return;
    }
    let (flags, cnt, cw, ccw) = (*settings).gen_key_parts(include_refs);
    if !out_flags.is_null() {
        *out_flags = flags;
    }
    if !out_face_count.is_null() {
        *out_face_count = cnt;
    }
    if !out_cw10.is_null() {
        slice::from_raw_parts_mut(out_cw10, 10).copy_from_slice(&cw);
    }
    if !out_ccw10.is_null() {
        slice::from_raw_parts_mut(out_ccw10, 10).copy_from_slice(&ccw);
    }
}

// ============================================================================
// 15. GrStyle
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiStyleKeyParams {
    pub is_dashed: bool,
    pub has_path_effect: bool,
    pub has_non_dash_path_effect: bool,
    pub dash_phase: f32,
    pub dash_intervals: *const f32,
    pub dash_interval_count: usize,
    pub stroke_need_to_apply: bool,
    pub stroke_style: u32,
    pub stroke_cap: u32,
    pub stroke_join: u32,
    pub stroke_miter: f32,
    pub stroke_width: f32,
}

impl FfiStyleKeyParams {
    unsafe fn to_rust(&self) -> StyleKeyParams<'_> {
        let intervals = if self.dash_intervals.is_null() || self.dash_interval_count == 0 {
            &[]
        } else {
            slice::from_raw_parts(self.dash_intervals, self.dash_interval_count)
        };
        StyleKeyParams {
            is_dashed: self.is_dashed,
            has_path_effect: self.has_path_effect,
            has_non_dash_path_effect: self.has_non_dash_path_effect,
            dash_phase: self.dash_phase,
            dash_intervals: intervals,
            stroke_need_to_apply: self.stroke_need_to_apply,
            stroke_style: self.stroke_style,
            stroke_cap: self.stroke_cap,
            stroke_join: self.stroke_join,
            stroke_miter: self.stroke_miter,
            stroke_width: self.stroke_width,
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_style_key_size(
    params: *const FfiStyleKeyParams,
    apply: i32,
    flags: u32,
) -> i32 {
    if params.is_null() {
        return -1;
    }
    let a = StyleApply::from_i32(apply).unwrap_or(StyleApply::PathEffectAndStrokeRec);
    style::key_size(&(*params).to_rust(), a, flags)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_style_write_key(
    params: *const FfiStyleKeyParams,
    apply: i32,
    scale: f32,
    flags: u32,
    out_key: *mut u32,
) -> i32 {
    if params.is_null() || out_key.is_null() {
        return -1;
    }
    let a = StyleApply::from_i32(apply).unwrap_or(StyleApply::PathEffectAndStrokeRec);
    match style::write_key(&(*params).to_rust(), a, scale, flags) {
        Some(words) => {
            let dst = slice::from_raw_parts_mut(out_key, words.len());
            dst.copy_from_slice(&words);
            words.len() as i32
        }
        None => -1,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_style_should_extract_dash(stroke_style: i32) -> bool {
    style::should_extract_dash_for_stroke_style(stroke_style)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_style_decide_apply_to_path(
    has_path_effect: bool,
    path_effect_applied: bool,
    stroke_need_to_apply: bool,
    remaining_stroke_style: i32,
) -> u32 {
    style::decide_apply_to_path(
        has_path_effect,
        path_effect_applied,
        stroke_need_to_apply,
        remaining_stroke_style,
    ) as u32
}

// ============================================================================
// 16. GrTestUtils
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_test_random_color(rng: *mut SkRandomState) -> u32 {
    if rng.is_null() {
        return 0;
    }
    test_utils::random_color(&mut *rng)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_test_random_coverage(rng: *mut SkRandomState) -> u8 {
    if rng.is_null() {
        return 0;
    }
    test_utils::random_coverage(&mut *rng)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_test_wrap_modes(
    rng: *mut SkRandomState,
    out2: *mut u32,
) {
    if rng.is_null() || out2.is_null() {
        return;
    }
    let modes = test_utils::test_wrap_modes(&mut *rng);
    *out2 = modes[0];
    *out2.add(1) = modes[1];
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_test_select_matrix_index(
    rng: *mut SkRandomState,
    include_non_perspective: bool,
    include_perspective: bool,
) -> usize {
    if rng.is_null() {
        return 0;
    }
    test_utils::select_test_matrix_index(&mut *rng, include_non_perspective, include_perspective)
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiRandomStrokeRec {
    pub init_style: i32,
    pub stroke_width: f32,
    pub stroke_and_fill: bool,
    pub cap: u32,
    pub join: u32,
    pub miter_limit: f32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_test_random_stroke_rec(
    rng: *mut SkRandomState,
    out: *mut FfiRandomStrokeRec,
) {
    if rng.is_null() || out.is_null() {
        return;
    }
    let p = test_utils::random_stroke_rec_params(&mut *rng);
    *out = FfiRandomStrokeRec {
        init_style: p.init_style,
        stroke_width: p.stroke_width,
        stroke_and_fill: p.stroke_and_fill,
        cap: p.cap,
        join: p.join,
        miter_limit: p.miter_limit,
    };
}

pub type DashIntervalsCb = unsafe extern "C" fn(*const f32, usize, f32, *mut c_void);

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_test_random_style(
    rng: *mut SkRandomState,
    out_stroke: *mut FfiRandomStrokeRec,
    dash_cb: DashIntervalsCb,
    ctx: *mut c_void,
) -> bool {
    if rng.is_null() || out_stroke.is_null() {
        return false;
    }
    let st = test_utils::random_style_params(&mut *rng);
    *out_stroke = FfiRandomStrokeRec {
        init_style: st.stroke.init_style,
        stroke_width: st.stroke.stroke_width,
        stroke_and_fill: st.stroke.stroke_and_fill,
        cap: st.stroke.cap,
        join: st.stroke.join,
        miter_limit: st.stroke.miter_limit,
    };
    if let Some((intervals, phase)) = st.dash_intervals {
        dash_cb(intervals.as_ptr(), intervals.len(), phase, ctx);
        true
    } else {
        false
    }
}

// ============================================================================
// 17. SkGr
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_skgr_image_id_key_words(
    image_id: u32,
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    out5: *mut u32,
) {
    if out5.is_null() {
        return;
    }
    let words = skgr::make_key_from_image_id_words(image_id, left, top, right, bottom);
    slice::from_raw_parts_mut(out5, 5).copy_from_slice(&words);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_skgr_adjust_mipmapped(
    requested: bool,
    caps_mipmap_support: bool,
    width: i32,
    height: i32,
) -> bool {
    skgr::adjust_mipmapped(requested, caps_mipmap_support, width, height)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_skgr_choose_bmp_colortype(
    src_ct: u32,
    default_format_valid: bool,
) -> u32 {
    let ct = GrColorType::from_u32(src_ct).unwrap_or(GrColorType::Unknown);
    skgr::choose_bmp_texture_colortype(ct, default_format_valid) as u32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_skgr_color_to_pm4f(
    sk_color: u32,
    steps: *const ColorSpaceXformSteps,
    eval_tf: Option<EvalTfCb>,
    out4: *mut f32,
) {
    if out4.is_null() {
        return;
    }
    let mut c = skgr::sk_color_to_color4f(sk_color);
    if !steps.is_null() {
        let s = &*steps;
        c = match eval_tf {
            Some(cb) => {
                color_space_xform::xform_apply_with_tf(s, c, |tf, x| cb(tf as *const _, x))
            }
            None => color_space_xform::xform_apply(s, c),
        };
    }
    let a = c[3];
    *out4 = c[0] * a;
    *out4.add(1) = c[1] * a;
    *out4.add(2) = c[2] * a;
    *out4.add(3) = a;
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_skgr_color4f_prep_for_dst(
    color4: *const f32,
    steps: *const ColorSpaceXformSteps,
    eval_tf: Option<EvalTfCb>,
    out4: *mut f32,
) {
    if color4.is_null() || out4.is_null() {
        return;
    }
    let mut c = [*color4, *color4.add(1), *color4.add(2), *color4.add(3)];
    if !steps.is_null() {
        let s = &*steps;
        c = match eval_tf {
            Some(cb) => {
                color_space_xform::xform_apply_with_tf(s, c, |tf, x| cb(tf as *const _, x))
            }
            None => color_space_xform::xform_apply(s, c),
        };
    }
    *out4 = c[0];
    *out4.add(1) = c[1];
    *out4.add(2) = c[2];
    *out4.add(3) = c[3];
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_skgr_blender_requires_shader(
    has_mode: bool,
    mode: i32,
) -> bool {
    skgr::blender_requires_shader(if has_mode { Some(mode) } else { None })
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_skgr_dither_sksl() -> *const c_char {
    skgr::DITHER_EFFECT_SKSL_CSTR.as_ptr() as *const c_char
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_skgr_clamp_pm4f(in4: *const f32, out4: *mut f32) {
    if in4.is_null() || out4.is_null() {
        return;
    }
    let c = skgr::clamp_pm_color4f([*in4, *in4.add(1), *in4.add(2), *in4.add(3)]);
    *out4 = c[0];
    *out4.add(1) = c[1];
    *out4.add(2) = c[2];
    *out4.add(3) = c[3];
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_skgr_needs_manual_clamp(ct: u32) -> bool {
    let gct = GrColorType::from_u32(ct).unwrap_or(GrColorType::Unknown);
    skgr::needs_manual_clamp(gct)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_skgr_should_apply_dither(
    has_input_fp: bool,
    range: f32,
    avoid_dithering: bool,
) -> bool {
    skgr::should_apply_dither_effect(has_input_fp, range, avoid_dithering)
}

// ============================================================================
// 18. Mock (GrMockBackendSurface, GrMockCaps, GrMockGpu, GrMockTypes)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_mock_format_validate(
    color_type: u32,
    compression: u32,
    is_stencil: bool,
) -> bool {
    let data = MockBackendFormatData {
        color_type: GrColorType::from_u32(color_type).unwrap_or(GrColorType::Unknown),
        compression: TextureCompressionType::from_u32(compression)
            .unwrap_or(TextureCompressionType::None),
        is_stencil_format: is_stencil,
    };
    data.validate()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_mock_format_bpb(
    color_type: u32,
    compression: u32,
    is_stencil: bool,
) -> usize {
    let data = MockBackendFormatData {
        color_type: GrColorType::from_u32(color_type).unwrap_or(GrColorType::Unknown),
        compression: TextureCompressionType::from_u32(compression)
            .unwrap_or(TextureCompressionType::None),
        is_stencil_format: is_stencil,
    };
    data.bytes_per_block()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_mock_format_stencil_bits(is_stencil: bool) -> i32 {
    let data = MockBackendFormatData {
        color_type: GrColorType::Unknown,
        compression: TextureCompressionType::None,
        is_stencil_format: is_stencil,
    };
    data.stencil_bits()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_mock_format_channel_mask(color_type: u32) -> u32 {
    GrColorType::from_u32(color_type)
        .unwrap_or(GrColorType::Unknown)
        .channel_flags()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_mock_format_to_string(
    color_type: u32,
    compression: u32,
    is_stencil: bool,
    out_cb: BytesOutCb,
    ctx: *mut c_void,
) {
    let data = MockBackendFormatData {
        color_type: GrColorType::from_u32(color_type).unwrap_or(GrColorType::Unknown),
        compression: TextureCompressionType::from_u32(compression)
            .unwrap_or(TextureCompressionType::None),
        is_stencil_format: is_stencil,
    };
    let s = data.to_string_formatted();
    out_cb(s.as_ptr(), s.len(), ctx);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_mock_rt_sample_count(
    request_count: i32,
    renderability: i32,
) -> i32 {
    let r = MockRenderability::from_i32(renderability).unwrap_or(MockRenderability::No);
    mock::mock_render_target_sample_count(request_count, r)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_mock_compute_format_key(color_type: u32) -> u64 {
    let ct = GrColorType::from_u32(color_type).unwrap_or(GrColorType::Unknown);
    mock::mock_compute_format_key(ct)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_mock_testing_combos_count() -> usize {
    mock::MOCK_TESTING_COMBINATIONS.len()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_mock_testing_combo_at(
    idx: usize,
    out_color_type: *mut u32,
    out_compression: *mut u32,
) -> bool {
    let Some(entry) = mock::MOCK_TESTING_COMBINATIONS.get(idx) else {
        return false;
    };
    if !out_color_type.is_null() {
        *out_color_type = entry.color_type as u32;
    }
    if !out_compression.is_null() {
        *out_compression = entry.compression as u32;
    }
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_mock_next_internal_tex_id() -> i32 {
    mock::next_internal_texture_id()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_mock_next_external_tex_id() -> i32 {
    mock::next_external_texture_id()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_mock_next_internal_rt_id() -> i32 {
    mock::next_internal_render_target_id()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_mock_next_external_rt_id() -> i32 {
    mock::next_external_render_target_id()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_mock_mipmap_status_for_create(
    mip_level_count: i32,
) -> u32 {
    mock::mipmap_status_for_create_texture(mip_level_count) as u32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_mock_mipmap_status_for_flag(has_mips: bool) -> u32 {
    mock::mipmap_status_for_mipped_flag(has_mips) as u32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_core_mock_spec_to_surface_info(
    color_type: u32,
    compression: u32,
    sample_count: u32,
    level_count: u32,
    is_protected: bool,
) -> MockSurfaceInfo {
    let ct = GrColorType::from_u32(color_type).unwrap_or(GrColorType::Unknown);
    let comp = TextureCompressionType::from_u32(compression).unwrap_or(TextureCompressionType::None);
    mock::mock_texture_spec_to_surface_info(ct, comp, sample_count, level_count, is_protected)
}
