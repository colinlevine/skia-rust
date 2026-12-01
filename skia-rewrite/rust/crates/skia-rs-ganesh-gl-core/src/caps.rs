//! Safe Rust port of `src/gpu/ganesh/gl/GrGLCaps.cpp`.

use skia_rs_ganesh_core::types::{
    GrColorType, GrTextureType, TextureCompressionType, ALPHA_CHANNEL_FLAG,
    GRAY_ALPHA_CHANNEL_FLAGS, GRAY_CHANNEL_FLAG, GR_COLOR_TYPE_COUNT,
};

use crate::caps_formats::{
    build_format_table, FormatInfoSpec, FormatWorkarounds, FORMAT_FLAG_FBO_COLOR_ATTACHMENT,
    FORMAT_FLAG_FBO_COLOR_ATTACHMENT_WITH_MSAA, FORMAT_FLAG_TRANSFERS,
};
use crate::gl_constants::{
    gl_driver_ver, gl_ver, GlslGeneration, GrGLAngleBackend, GrGLDriver, GrGLFormat, GrGLRenderer,
    GrGLStandard, GrGLVendor, GrGLVersion, BLEND_EQUATION_COLOR_BURN_BIT,
    BLEND_EQUATION_COLOR_DODGE_BIT, GPU_STATS_FLAG_ELAPSED_TIME, GPU_STATS_FLAG_NONE,
    GR_CAPS_BLEND_EQUATION_ADVANCED, GR_CAPS_BLEND_EQUATION_ADVANCED_COHERENT,
    GR_CAPS_BLEND_EQUATION_BASIC, GR_CAPS_MAP_CAN_MAP, GR_CAPS_MAP_NONE, GR_CAPS_MAP_SUBSET,
    GR_DST_SAMPLE_FLAG_NONE, GR_DST_SAMPLE_FLAG_REQUIRES_TEXTURE_BARRIER, GR_GL_ALPHA8,
    GR_GL_BGRA8, GR_GL_BYTE, GR_GL_COLOR_FORMAT_COUNT, GR_GL_COMPRESSED_ETC1_RGB8,
    GR_GL_COMPRESSED_RGB8_ETC2, GR_GL_COMPRESSED_RGBA_S3TC_DXT1_EXT,
    GR_GL_COMPRESSED_RGB_S3TC_DXT1_EXT, GR_GL_CONTEXT_CORE_PROFILE_BIT,
    GR_GL_CONTEXT_FLAG_PROTECTED_CONTENT_BIT_EXT, GR_GL_FLOAT, GR_GL_HALF_FLOAT,
    GR_GL_HALF_FLOAT_OES, GR_GL_INT, GR_GL_LUMINANCE16F, GR_GL_LUMINANCE8,
    GR_GL_LUMINANCE8_ALPHA8, GR_GL_R16, GR_GL_R16F, GR_GL_R8, GR_GL_RG16, GR_GL_RG16F, GR_GL_RG8,
    GR_GL_RGB10_A2, GR_GL_RGB565, GR_GL_RGB8, GR_GL_RGBA16, GR_GL_RGBA16F, GR_GL_RGBA4,
    GR_GL_RGBA8, GR_GL_SHORT, GR_GL_SRGB8_ALPHA8, GR_GL_TEXTURE_2D, GR_GL_TEXTURE_RECTANGLE,
    GR_GL_UNSIGNED_BYTE, GR_GL_UNSIGNED_INT, GR_GL_UNSIGNED_INT_2_10_10_10_REV,
    GR_GL_UNSIGNED_SHORT, GR_GL_UNSIGNED_SHORT_4_4_4_4, GR_GL_UNSIGNED_SHORT_5_5_5_1,
    GR_GL_UNSIGNED_SHORT_5_6_5, GR_SHADER_CAPS_ADV_BLEND_AUTOMATIC,
    GR_SHADER_CAPS_ADV_BLEND_GENERAL_ENABLE, GR_SHADER_CAPS_ADV_BLEND_NOT_SUPPORTED,
};
use crate::util::{
    gl_format_bytes_per_block, gl_format_channels, gl_format_is_compressed, gl_format_is_srgb,
    GrGLDriverInfo,
};

// ============================================================================
// GrGLCaps Enumerations & Flags (exact discriminant parity with GrGLCaps.h)
// ============================================================================

pub const MSFBO_NONE: u32 = 0;
pub const MSFBO_STANDARD: u32 = 1;
pub const MSFBO_ES_APPLE: u32 = 2;
pub const MSFBO_ES_IMG_MS_TO_TEXTURE: u32 = 3;
pub const MSFBO_ES_EXT_MS_TO_TEXTURE: u32 = 4;

pub const BLIT_NO_SUPPORT: u32 = 1 << 0;
pub const BLIT_NO_SCALING_OR_MIRRORING: u32 = 1 << 1;
pub const BLIT_RESOLVE_MUST_BE_FULL: u32 = 1 << 2;
pub const BLIT_NO_MSAA_DST: u32 = 1 << 3;
pub const BLIT_NO_FORMAT_CONVERSION: u32 = 1 << 4;
pub const BLIT_NO_FORMAT_CONVERSION_FOR_MSAA_SRC: u32 = 1 << 5;
pub const BLIT_RECTS_MUST_MATCH_FOR_MSAA_SRC: u32 = 1 << 6;

pub const INVALIDATE_FB_NONE: u32 = 0;
pub const INVALIDATE_FB_DISCARD: u32 = 1;
pub const INVALIDATE_FB_INVALIDATE: u32 = 2;

pub const INVALIDATE_BUFFER_NONE: u32 = 0;
pub const INVALIDATE_BUFFER_NULL_DATA: u32 = 1;
pub const INVALIDATE_BUFFER_INVALIDATE: u32 = 2;

pub const MAP_BUFFER_NONE: u32 = 0;
pub const MAP_BUFFER_MAP_BUFFER: u32 = 1;
pub const MAP_BUFFER_MAP_BUFFER_RANGE: u32 = 2;
pub const MAP_BUFFER_CHROMIUM: u32 = 3;

pub const TRANSFER_BUFFER_NONE: u32 = 0;
pub const TRANSFER_BUFFER_NV_PBO: u32 = 1;
pub const TRANSFER_BUFFER_ARB_PBO: u32 = 2;
pub const TRANSFER_BUFFER_CHROMIUM: u32 = 3;

pub const FENCE_NONE: u32 = 0;
pub const FENCE_SYNC_OBJECT: u32 = 1;
pub const FENCE_NV_FENCE: u32 = 2;

pub const MULTI_DRAW_NONE: u32 = 0;
pub const MULTI_DRAW_INDIRECT: u32 = 1;
pub const MULTI_DRAW_ANGLE_OR_WEBGL: u32 = 2;

pub const REGEN_MIPMAP_BASE_LEVEL: u32 = 0;
pub const REGEN_MIPMAP_BASE_PLUS_MAX_LEVEL: u32 = 1;
pub const REGEN_MIPMAP_BASE_PLUS_SYNC: u32 = 2;

pub const TIMER_QUERY_NONE: u32 = 0;
pub const TIMER_QUERY_REGULAR: u32 = 1;
pub const TIMER_QUERY_DISJOINT: u32 = 2;

pub const SURFACE_READ_SUPPORTED: u32 = 0;
pub const SURFACE_READ_COPY_TO_TEXTURE_2D: u32 = 1;
pub const SURFACE_READ_UNSUPPORTED: u32 = 2;

// ShaderCaps static string IDs
pub const STR_NONE: u8 = 0;
pub const STR_LAST_FRAG_DATA_0: u8 = 1;
pub const STR_LAST_FRAG_COLOR_ARM: u8 = 2;
pub const STR_EXT_SHADER_FB_FETCH: u8 = 3;
pub const STR_NV_SHADER_FB_FETCH: u8 = 4;
pub const STR_ARM_SHADER_FB_FETCH: u8 = 5;
pub const STR_NV_NOPERSPECTIVE: u8 = 6;
pub const STR_OES_SAMPLE_VARIABLES: u8 = 7;
pub const STR_OES_STANDARD_DERIVATIVES: u8 = 8;
pub const STR_EXT_BLEND_FUNC_EXTENDED: u8 = 9;
pub const STR_OES_EGL_IMAGE_EXTERNAL: u8 = 10;
pub const STR_OES_EGL_IMAGE_EXTERNAL_ESSL3: u8 = 11;

/// Resolves a shader-caps static string tag to its NUL-terminated C string bytes, or `None`.
pub const fn shader_caps_static_str(id: u8) -> Option<&'static [u8]> {
    match id {
        STR_LAST_FRAG_DATA_0 => Some(b"gl_LastFragData[0]\0"),
        STR_LAST_FRAG_COLOR_ARM => Some(b"gl_LastFragColorARM\0"),
        STR_EXT_SHADER_FB_FETCH => Some(b"GL_EXT_shader_framebuffer_fetch\0"),
        STR_NV_SHADER_FB_FETCH => Some(b"GL_NV_shader_framebuffer_fetch\0"),
        STR_ARM_SHADER_FB_FETCH => Some(b"GL_ARM_shader_framebuffer_fetch\0"),
        STR_NV_NOPERSPECTIVE => Some(b"GL_NV_shader_noperspective_interpolation\0"),
        STR_OES_SAMPLE_VARIABLES => Some(b"GL_OES_sample_variables\0"),
        STR_OES_STANDARD_DERIVATIVES => Some(b"GL_OES_standard_derivatives\0"),
        STR_EXT_BLEND_FUNC_EXTENDED => Some(b"GL_EXT_blend_func_extended\0"),
        STR_OES_EGL_IMAGE_EXTERNAL => Some(b"GL_OES_EGL_image_external\0"),
        STR_OES_EGL_IMAGE_EXTERNAL_ESSL3 => Some(b"GL_OES_EGL_image_external_essl3\0"),
        _ => None,
    }
}

// ============================================================================
// Exported helper functions from GrGLCaps.cpp
// ============================================================================

/// Mirrors `get_glsl_version_decl_string` in `GrGLCaps.cpp` (NUL-terminated).
pub const fn get_glsl_version_decl_string_nul(
    standard: GrGLStandard,
    generation: GlslGeneration,
    is_core_profile: bool,
) -> &'static [u8] {
    if standard.is_gl() {
        match generation {
            GlslGeneration::G110 => b"#version 110\n\0",
            GlslGeneration::G130 => b"#version 130\n\0",
            GlslGeneration::G140 => b"#version 140\n\0",
            GlslGeneration::G150 => {
                if is_core_profile {
                    b"#version 150\n\0"
                } else {
                    b"#version 150 compatibility\n\0"
                }
            }
            GlslGeneration::G330 => {
                if is_core_profile {
                    b"#version 330\n\0"
                } else {
                    b"#version 330 compatibility\n\0"
                }
            }
            GlslGeneration::G400 => {
                if is_core_profile {
                    b"#version 400\n\0"
                } else {
                    b"#version 400 compatibility\n\0"
                }
            }
            GlslGeneration::G420 => {
                if is_core_profile {
                    b"#version 420\n\0"
                } else {
                    b"#version 420 compatibility\n\0"
                }
            }
            _ => b"<no version>\0",
        }
    } else if standard.is_gles() || standard.is_webgl() {
        match generation {
            GlslGeneration::G110 => b"#version 100\n\0",
            GlslGeneration::G330 => b"#version 300 es\n\0",
            GlslGeneration::G310Es => b"#version 310 es\n\0",
            GlslGeneration::G320Es => b"#version 320 es\n\0",
            _ => b"<no version>\0",
        }
    } else {
        b"<no version>\0"
    }
}

pub fn get_glsl_version_decl_string(
    standard: GrGLStandard,
    generation: GlslGeneration,
    is_core_profile: bool,
) -> &'static str {
    let b = get_glsl_version_decl_string_nul(standard, generation, is_core_profile);
    core::str::from_utf8(&b[..b.len() - 1]).unwrap_or("<no version>")
}

/// Mirrors `is_float_fp32` decision logic in `GrGLCaps.cpp`.
#[inline]
pub const fn should_query_shader_precision(
    standard: GrGLStandard,
    version: GrGLVersion,
    has_arb_es2_compat: bool,
) -> bool {
    !(standard.is_gl() && version < gl_ver(4, 1) && !has_arb_es2_compat)
}

/// Evaluates precision ranges/bits returned by `glGetShaderPrecisionFormat`.
#[inline]
pub const fn eval_float_fp32(
    frag_range: [i32; 2],
    frag_bits: i32,
    vert_range: [i32; 2],
    vert_bits: i32,
) -> bool {
    frag_range[0] >= 127
        && frag_range[1] >= 127
        && frag_bits >= 23
        && vert_range[0] >= 127
        && vert_range[1] >= 127
        && vert_bits >= 23
}

/// Mirrors `offset_alignment_for_transfer_buffer` in `GrGLCaps.cpp`.
#[inline]
pub const fn offset_alignment_for_transfer_buffer(external_type: u32) -> usize {
    match external_type {
        GR_GL_UNSIGNED_BYTE | GR_GL_BYTE => 1,
        GR_GL_UNSIGNED_SHORT
        | GR_GL_SHORT
        | GR_GL_HALF_FLOAT
        | GR_GL_HALF_FLOAT_OES
        | GR_GL_UNSIGNED_SHORT_5_6_5
        | GR_GL_UNSIGNED_SHORT_4_4_4_4
        | GR_GL_UNSIGNED_SHORT_5_5_5_1 => 2,
        GR_GL_UNSIGNED_INT
        | GR_GL_INT
        | GR_GL_FLOAT
        | GR_GL_UNSIGNED_INT_2_10_10_10_REV => 4,
        _ => 0,
    }
}

/// Pre-query helper: whether `GR_GL_MAX_TEXTURE_MAX_ANISOTROPY` should be queried.
pub fn should_query_aniso<F: Fn(&str) -> bool>(
    standard: GrGLStandard,
    version: GrGLVersion,
    has_ext: F,
) -> bool {
    if standard.is_gl() {
        version >= gl_ver(4, 6)
            || has_ext("GL_ARB_texture_filter_anisotropic")
            || has_ext("GL_EXT_texture_filter_anisotropic")
    } else if standard.is_gles() {
        has_ext("GL_EXT_texture_filter_anisotropic")
    } else if standard.is_webgl() {
        has_ext("GL_EXT_texture_filter_anisotropic") || has_ext("EXT_texture_filter_anisotropic")
    } else {
        false
    }
}

/// Pre-query helper: whether `GR_GL_NUM_PROGRAM_BINARY_FORMATS` should be queried.
pub fn should_query_program_binary<F: Fn(&str) -> bool>(
    standard: GrGLStandard,
    version: GrGLVersion,
    has_ext: F,
) -> bool {
    if standard.is_gl() {
        version >= gl_ver(4, 1)
    } else if standard.is_gles() {
        version >= gl_ver(3, 0) || has_ext("GL_OES_get_program_binary")
    } else {
        false
    }
}

/// Pre-query helper: whether `glGetInternalformativ` is used for sample counts.
pub fn should_query_internalformat_sample_counts<F: Fn(&str) -> bool>(
    standard: GrGLStandard,
    version: GrGLVersion,
    has_ext: F,
) -> bool {
    (standard.is_gl() && (version >= gl_ver(4, 2) || has_ext("GL_ARB_internalformat_query")))
        || (standard.is_gles() && version >= gl_ver(3, 0))
}

// ============================================================================
// Main Caps Resolution Input & Output Structs
// ============================================================================

/// Inputs collected from GL context + driver info + GL queries + GrContextOptions.
#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct GlCapsInitInput {
    pub driver_info: GrGLDriverInfo,
    pub glsl_generation: u32,

    // GL queried integers/floats
    pub max_fragment_uniform_raw: i32,
    pub context_profile_mask: i32,
    pub max_vertex_attributes: i32,
    pub context_flags: i32,
    pub max_texture_image_units: i32,
    pub client_arrays_enabled: i32,
    pub max_texture_max_anisotropy: f32,
    pub max_texture_size: i32,
    pub max_renderbuffer_size: i32,
    pub max_window_rectangles: i32,
    pub num_program_binary_formats: i32,
    pub high_float_is_fp32: bool,
    pub medium_float_is_fp32: bool,
    pub has_start_and_end_tiling_funcs: bool,

    // GrContextOptions & GrDriverBugWorkarounds inputs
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

    // Platform compile-time flags
    pub is_android: bool,
    pub android_api_at_least_26: bool,
    pub is_android_framework: bool,
    pub is_mac: bool,
    pub is_mac_tsan: bool,
    pub is_ios: bool,
    pub is_win: bool,
}

impl Default for GlCapsInitInput {
    fn default() -> Self {
        Self {
            driver_info: GrGLDriverInfo::default(),
            glsl_generation: GlslGeneration::G110 as u32,
            max_fragment_uniform_raw: 0,
            context_profile_mask: 0,
            max_vertex_attributes: 16,
            context_flags: 0,
            max_texture_image_units: 16,
            client_arrays_enabled: 1,
            max_texture_max_anisotropy: 1.0,
            max_texture_size: 4096,
            max_renderbuffer_size: 4096,
            max_window_rectangles: 0,
            num_program_binary_formats: 0,
            high_float_is_fp32: true,
            medium_float_is_fp32: true,
            has_start_and_end_tiling_funcs: false,
            initial_buffer_map_threshold: -1,
            avoid_stencil_buffers: false,
            disable_driver_correctness_workarounds: false,
            do_manual_mipmapping_option: false,
            always_use_tex_storage_when_available: false,
            allow_msaa_on_new_intel: false,
            wb_pack_parameters_workaround_with_pack_buffer: false,
            wb_disable_discard_framebuffer: false,
            wb_gl_clear_broken: false,
            wb_disallow_large_instanced_draw: false,
            wb_disable_blend_equation_advanced: false,
            is_android: false,
            android_api_at_least_26: false,
            is_android_framework: false,
            is_mac: false,
            is_mac_tsan: false,
            is_ios: false,
            is_win: false,
        }
    }
}

impl GlCapsInitInput {
    /// Mirrors `GrGLContextInfo::vendor()`.
    #[inline]
    pub fn effective_vendor(&self) -> GrGLVendor {
        if self.driver_info.angle_backend == GrGLAngleBackend::OpenGL {
            self.driver_info.angle_vendor
        } else {
            self.driver_info.vendor
        }
    }

    /// Mirrors `GrGLContextInfo::renderer()`.
    #[inline]
    pub fn effective_renderer(&self) -> GrGLRenderer {
        if self.driver_info.angle_backend == GrGLAngleBackend::OpenGL {
            self.driver_info.angle_renderer
        } else {
            self.driver_info.renderer
        }
    }
}

/// Complete resolved output for `GrGLCaps`, `GrCaps`, `GrShaderCaps`, and `fFormatTable`.
#[repr(C)]
#[derive(Clone, Debug)]
pub struct GlCapsResolved {
    // GrGLCaps scalar/enum fields
    pub standard: u32,
    pub max_fragment_uniform_vectors: i32,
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
    pub blit_framebuffer_flags: u32,
    pub max_instances_per_draw_without_crashing: i32,

    // GrGLCaps boolean flags
    pub pack_flip_y_support: bool,
    pub texture_usage_support: bool,
    pub imaging_support: bool,
    pub vertex_array_object_support: bool,
    pub debug_support: bool,
    pub es2_compatibility_support: bool,
    pub strict_protectedness: bool,
    pub draw_range_elements_support: bool,
    pub base_vertex_base_instance_support: bool,
    pub is_core_profile: bool,
    pub bind_frag_data_location_support: bool,
    pub bind_uniform_location_support: bool,
    pub rectangle_texture_support: bool,
    pub mipmap_level_control_support: bool,
    pub mipmap_lod_control_support: bool,
    pub clear_texture_support: bool,
    pub program_binary_support: bool,
    pub program_parameter_support: bool,
    pub sampler_object_support: bool,
    pub use_sampler_objects: bool,
    pub texture_swizzle_support: bool,
    pub tiled_rendering_support: bool,
    pub fence_sync_support: bool,
    pub fb_fetch_requires_enable_per_sample: bool,
    pub srgb_write_control: bool,
    pub skip_error_checks: bool,
    pub client_can_disable_multisample: bool,

    // GrGLCaps driver workaround booleans
    pub do_manual_mipmapping: bool,
    pub clear_to_boundary_values_is_broken: bool,
    pub draw_arrays_base_vertex_is_broken: bool,
    pub disallow_tex_sub_image_for_unorm_config_textures_ever_bound_to_fbo: bool,
    pub use_draw_instead_of_all_render_target_writes: bool,
    pub requires_cull_face_enable_disable_when_drawing_lines_after_non_lines: bool,
    pub dont_set_base_or_max_level_for_external_textures: bool,
    pub never_disable_color_writes: bool,
    pub must_set_any_tex_parameter_to_enable_mipmapping: bool,
    pub allow_bgra8_copy_tex_sub_image: bool,
    pub allow_srgb_copy_tex_sub_image: bool,
    pub disallow_dynamic_msaa: bool,
    pub must_reset_blend_func_between_dual_source_and_disable: bool,
    pub bind_texture0_when_changing_texture_fbo_multisample_count: bool,
    pub rebind_color_attachment_after_check_framebuffer_status: bool,
    pub bind_default_framebuffer_on_present: bool,
    pub flush_before_write_pixels: bool,
    pub disable_scaling_copy_as_draws: bool,
    pub pad_rg88_transfer_alignment: bool,

    // GrCaps base class fields modified by GrGLCaps::init
    pub max_vertex_attributes: i32,
    pub max_texture_size: i32,
    pub max_render_target_size: i32,
    pub max_preferred_render_target_size: i32,
    pub max_window_rectangles: i32,
    pub buffer_map_threshold: i32,
    pub blend_equation_support: u32,
    pub adv_blend_eq_disable_flags: u32,
    pub map_buffer_flags: u32,
    pub supported_gpu_stats: u32,

    pub write_pixels_row_bytes_support: bool,
    pub read_pixels_row_bytes_support: bool,
    pub transfer_pixels_to_row_bytes_support: bool,
    pub texture_barrier_support: bool,
    pub sample_locations_support: bool,
    pub use_primitive_restart: bool,
    pub prefer_fullscreen_clears: bool,
    pub discard_stencil_values_after_render_pass: bool,
    pub clears_are_faster_than_loads: bool,
    pub draw_instanced_support: bool,
    pub clamp_to_border_support: bool,
    pub supports_ahardware_buffer_images: bool,
    pub must_sync_gpu_during_abandon: bool,
    pub supports_protected_content: bool,
    pub conservative_raster_support: bool,
    pub wireframe_support: bool,
    pub prefer_client_side_dynamic_buffers: bool,
    pub msaa_resolves_automatically: bool,
    pub transfer_from_buffer_to_texture_support: bool,
    pub transfer_from_surface_to_buffer_support: bool,
    pub transfer_from_buffer_to_buffer_support: bool,
    pub npot_texture_tile_support: bool,
    pub mipmap_support: bool,
    pub aniso_support: bool,
    pub gpu_tracing_support: bool,
    pub reuse_scratch_textures: bool,
    pub set_prefer_vram_use_over_flushes: bool,
    pub prefer_vram_use_over_flushes: bool,
    pub must_clear_uploaded_buffer_data: bool,
    pub should_initialize_textures: bool,
    pub oversized_stencil_support: bool,
    pub native_draw_indirect_support: bool,
    pub use_client_side_indirect_buffers: bool,
    pub backend_semaphore_support: bool,
    pub semaphore_support: bool,
    pub finished_proc_async_callback_support: bool,
    pub cross_context_texture_support: bool,
    pub half_float_vertex_attribute_support: bool,
    pub dynamic_state_array_geometry_processor_texture_support: bool,
    pub should_collapse_src_over_to_src_when_able: bool,
    pub avoid_large_index_buffer_draws: bool,
    pub avoid_dithering: bool,
    pub enforce_image_footprint_fits_in_32_bits: bool,
    pub perform_color_clears_as_draws: bool,
    pub perform_stencil_clears_as_draws: bool,
    pub disable_perspective_sdf_text: bool,
    pub disable_tessellation_path_renderer: bool,
    pub native_draw_indexed_indirect_is_broken: bool,
    pub avoid_line_draws: bool,
    pub avoid_reordering_render_tasks: bool,
    pub avoid_stencil_buffers: bool,

    // Driver bug workaround flags mutated by GrGLCaps
    pub set_wb_flush_queries_before_deleting_or_unbinding_fbo: bool,
    pub set_wb_ensure_previous_framebuffer_not_deleted: bool,

    // GrShaderCaps fields
    pub sc_glsl_generation: u32,
    pub sc_adv_blend_eq_interaction: u32,
    pub sc_max_fragment_samplers: i32,
    pub sc_fb_fetch_color_name_id: u8,
    pub sc_fb_fetch_extension_str_id: u8,
    pub sc_noperspective_extension_str_id: u8,
    pub sc_sample_variables_extension_str_id: u8,
    pub sc_shader_derivative_extension_str_id: u8,
    pub sc_secondary_output_extension_str_id: u8,
    pub sc_external_texture_extension_str_id: u8,
    pub sc_second_external_texture_extension_str_id: u8,

    pub sc_fb_fetch_needs_custom_output: bool,
    pub sc_fb_fetch_support: bool,
    pub sc_dst_read_in_shader_support: bool,
    pub sc_uses_precision_modifiers: bool,
    pub sc_flat_interpolation_support: bool,
    pub sc_prefer_flat_interpolation: bool,
    pub sc_noperspective_interpolation_support: bool,
    pub sc_sample_mask_support: bool,
    pub sc_external_texture_support: bool,
    pub sc_vertex_id_support: bool,
    pub sc_infinity_support: bool,
    pub sc_nonconstant_array_index_support: bool,
    pub sc_bit_manipulation_support: bool,
    pub sc_float_is_32_bits: bool,
    pub sc_half_is_32_bits: bool,
    pub sc_has_low_fragment_precision: bool,
    pub sc_builtin_fma_support: bool,
    pub sc_builtin_determinant_support: bool,
    pub sc_dual_source_blending_support: bool,
    pub sc_shader_derivative_support: bool,
    pub sc_explicit_texture_lod_support: bool,
    pub sc_integer_support: bool,
    pub sc_nonsquare_matrix_support: bool,
    pub sc_inverse_hyperbolic_support: bool,
    pub sc_rewrite_switch_statements: bool,
    pub sc_can_use_void_in_sequence_expressions: bool,
    pub sc_can_use_min_and_abs_together: bool,
    pub sc_can_use_fract_for_negative_values: bool,
    pub sc_must_force_negated_atan_param_to_float: bool,
    pub sc_must_force_negated_ldexp_param_to_multiply: bool,
    pub sc_must_do_op_between_floor_and_abs: bool,
    pub sc_requires_local_output_color_for_fb_fetch: bool,
    pub sc_must_obfuscate_uniform_color: bool,
    pub sc_perlin_noise_rounding_fix: bool,
    pub sc_avoid_dfdx_for_gradients_when_possible: bool,
    pub sc_must_guard_division_even_after_explicit_zero_check: bool,
    pub sc_rewrite_matrix_comparisons: bool,
    pub sc_can_use_frag_coord: bool,
    pub sc_must_write_to_frag_color: bool,
    pub sc_remove_const_from_function_parameters: bool,
    pub sc_no_default_precision_for_external_samplers: bool,

    // Stencil formats (max 3 entries)
    pub stencil_format_count: u8,
    pub stencil_formats: [u32; 4],

    // Format table & ColorType->Format map
    pub format_table: [FormatInfoSpec; GR_GL_COLOR_FORMAT_COUNT],
    pub color_type_to_format: [u32; GR_COLOR_TYPE_COUNT],
}

impl Default for GlCapsResolved {
    fn default() -> Self {
        Self {
            standard: GrGLStandard::None as u32,
            max_fragment_uniform_vectors: 0,
            max_texture_max_anisotropy: 1.0,
            ms_fbo_type: MSFBO_NONE,
            invalidate_fb_type: INVALIDATE_FB_NONE,
            invalidate_buffer_type: INVALIDATE_BUFFER_NONE,
            map_buffer_type: MAP_BUFFER_NONE,
            transfer_buffer_type: TRANSFER_BUFFER_NONE,
            fence_type: FENCE_NONE,
            timer_query_type: TIMER_QUERY_NONE,
            multi_draw_type: MULTI_DRAW_NONE,
            regenerate_mipmap_type: REGEN_MIPMAP_BASE_LEVEL,
            blit_framebuffer_flags: BLIT_NO_SUPPORT,
            max_instances_per_draw_without_crashing: 0,

            pack_flip_y_support: false,
            texture_usage_support: false,
            imaging_support: false,
            vertex_array_object_support: false,
            debug_support: false,
            es2_compatibility_support: false,
            strict_protectedness: false,
            draw_range_elements_support: false,
            base_vertex_base_instance_support: false,
            is_core_profile: false,
            bind_frag_data_location_support: false,
            bind_uniform_location_support: false,
            rectangle_texture_support: false,
            mipmap_level_control_support: false,
            mipmap_lod_control_support: false,
            clear_texture_support: false,
            program_binary_support: false,
            program_parameter_support: false,
            sampler_object_support: false,
            use_sampler_objects: false,
            texture_swizzle_support: false,
            tiled_rendering_support: false,
            fence_sync_support: false,
            fb_fetch_requires_enable_per_sample: false,
            srgb_write_control: false,
            skip_error_checks: false,
            client_can_disable_multisample: false,

            do_manual_mipmapping: false,
            clear_to_boundary_values_is_broken: false,
            draw_arrays_base_vertex_is_broken: false,
            disallow_tex_sub_image_for_unorm_config_textures_ever_bound_to_fbo: false,
            use_draw_instead_of_all_render_target_writes: false,
            requires_cull_face_enable_disable_when_drawing_lines_after_non_lines: false,
            dont_set_base_or_max_level_for_external_textures: false,
            never_disable_color_writes: false,
            must_set_any_tex_parameter_to_enable_mipmapping: false,
            allow_bgra8_copy_tex_sub_image: false,
            allow_srgb_copy_tex_sub_image: false,
            disallow_dynamic_msaa: false,
            must_reset_blend_func_between_dual_source_and_disable: false,
            bind_texture0_when_changing_texture_fbo_multisample_count: false,
            rebind_color_attachment_after_check_framebuffer_status: false,
            bind_default_framebuffer_on_present: false,
            flush_before_write_pixels: false,
            disable_scaling_copy_as_draws: false,
            pad_rg88_transfer_alignment: false,

            max_vertex_attributes: 0,
            max_texture_size: 1,
            max_render_target_size: 1,
            max_preferred_render_target_size: 1,
            max_window_rectangles: 0,
            buffer_map_threshold: -1,
            blend_equation_support: GR_CAPS_BLEND_EQUATION_BASIC,
            adv_blend_eq_disable_flags: 0,
            map_buffer_flags: GR_CAPS_MAP_NONE,
            supported_gpu_stats: GPU_STATS_FLAG_NONE,

            write_pixels_row_bytes_support: false,
            read_pixels_row_bytes_support: false,
            transfer_pixels_to_row_bytes_support: false,
            texture_barrier_support: false,
            sample_locations_support: false,
            use_primitive_restart: false,
            prefer_fullscreen_clears: false,
            discard_stencil_values_after_render_pass: false,
            clears_are_faster_than_loads: false,
            draw_instanced_support: false,
            clamp_to_border_support: true, // GrCaps default
            supports_ahardware_buffer_images: false,
            must_sync_gpu_during_abandon: false,
            supports_protected_content: false,
            conservative_raster_support: false,
            wireframe_support: false,
            prefer_client_side_dynamic_buffers: false,
            msaa_resolves_automatically: false,
            transfer_from_buffer_to_texture_support: false,
            transfer_from_surface_to_buffer_support: false,
            transfer_from_buffer_to_buffer_support: false,
            npot_texture_tile_support: false,
            mipmap_support: false,
            aniso_support: false,
            gpu_tracing_support: false,
            reuse_scratch_textures: true,
            set_prefer_vram_use_over_flushes: false,
            prefer_vram_use_over_flushes: false,
            must_clear_uploaded_buffer_data: false,
            should_initialize_textures: false,
            oversized_stencil_support: false,
            native_draw_indirect_support: false,
            use_client_side_indirect_buffers: false,
            backend_semaphore_support: false,
            semaphore_support: false,
            finished_proc_async_callback_support: false,
            cross_context_texture_support: false,
            half_float_vertex_attribute_support: false,
            dynamic_state_array_geometry_processor_texture_support: false,
            should_collapse_src_over_to_src_when_able: false,
            avoid_large_index_buffer_draws: false,
            avoid_dithering: false,
            enforce_image_footprint_fits_in_32_bits: false,
            perform_color_clears_as_draws: false,
            perform_stencil_clears_as_draws: false,
            disable_perspective_sdf_text: false,
            disable_tessellation_path_renderer: false,
            native_draw_indexed_indirect_is_broken: false,
            avoid_line_draws: false,
            avoid_reordering_render_tasks: false,
            avoid_stencil_buffers: false,

            set_wb_flush_queries_before_deleting_or_unbinding_fbo: false,
            set_wb_ensure_previous_framebuffer_not_deleted: false,

            sc_glsl_generation: GlslGeneration::G110 as u32,
            sc_adv_blend_eq_interaction: GR_SHADER_CAPS_ADV_BLEND_NOT_SUPPORTED,
            sc_max_fragment_samplers: 0,
            sc_fb_fetch_color_name_id: STR_NONE,
            sc_fb_fetch_extension_str_id: STR_NONE,
            sc_noperspective_extension_str_id: STR_NONE,
            sc_sample_variables_extension_str_id: STR_NONE,
            sc_shader_derivative_extension_str_id: STR_NONE,
            sc_secondary_output_extension_str_id: STR_NONE,
            sc_external_texture_extension_str_id: STR_NONE,
            sc_second_external_texture_extension_str_id: STR_NONE,

            sc_fb_fetch_needs_custom_output: false,
            sc_fb_fetch_support: false,
            sc_dst_read_in_shader_support: false,
            sc_uses_precision_modifiers: false,
            sc_flat_interpolation_support: false,
            sc_prefer_flat_interpolation: false,
            sc_noperspective_interpolation_support: false,
            sc_sample_mask_support: false,
            sc_external_texture_support: false,
            sc_vertex_id_support: false,
            sc_infinity_support: false,
            sc_nonconstant_array_index_support: false,
            sc_bit_manipulation_support: false,
            sc_float_is_32_bits: false,
            sc_half_is_32_bits: false,
            sc_has_low_fragment_precision: false,
            sc_builtin_fma_support: false,
            sc_builtin_determinant_support: false,
            sc_dual_source_blending_support: false,
            sc_shader_derivative_support: false,
            sc_explicit_texture_lod_support: false,
            sc_integer_support: false,
            sc_nonsquare_matrix_support: false,
            sc_inverse_hyperbolic_support: false,
            sc_rewrite_switch_statements: false,
            sc_can_use_void_in_sequence_expressions: true, // ShaderCaps default
            sc_can_use_min_and_abs_together: true,         // ShaderCaps default
            sc_can_use_fract_for_negative_values: true,    // ShaderCaps default
            sc_must_force_negated_atan_param_to_float: false,
            sc_must_force_negated_ldexp_param_to_multiply: false,
            sc_must_do_op_between_floor_and_abs: false,
            sc_requires_local_output_color_for_fb_fetch: false,
            sc_must_obfuscate_uniform_color: false,
            sc_perlin_noise_rounding_fix: false,
            sc_avoid_dfdx_for_gradients_when_possible: false,
            sc_must_guard_division_even_after_explicit_zero_check: false,
            sc_rewrite_matrix_comparisons: false,
            sc_can_use_frag_coord: true, // ShaderCaps default
            sc_must_write_to_frag_color: false,
            sc_remove_const_from_function_parameters: false,
            sc_no_default_precision_for_external_samplers: false,

            stencil_format_count: 0,
            stencil_formats: [0; 4],

            format_table: [FormatInfoSpec::default(); GR_GL_COLOR_FORMAT_COUNT],
            color_type_to_format: [0; GR_COLOR_TYPE_COUNT],
        }
    }
}

#[inline]
const fn is_tiler_gpu(vendor: GrGLVendor) -> bool {
    matches!(
        vendor,
        GrGLVendor::Arm | GrGLVendor::Imagination | GrGLVendor::Qualcomm
    )
}

/// Complete safe Rust port of `GrGLCaps::init`, `initGLSL`, `initFSAASupport`,
/// `initStencilSupport`, `initBlendEqationSupport`, `applyDriverCorrectnessWorkarounds`,
/// and `initFormatTable`.
pub fn resolve_gl_caps<F: Fn(&str) -> bool>(input: &GlCapsInitInput, has_ext: F) -> GlCapsResolved {
    let mut out = GlCapsResolved::default();

    let standard = input.driver_info.standard;
    let version = input.driver_info.version;
    let glsl_gen = GlslGeneration::from_u32(input.glsl_generation);
    let vendor = input.effective_vendor();
    let renderer = input.effective_renderer();
    let driver = input.driver_info.driver;
    let driver_ver = input.driver_info.driver_version;
    let angle_backend = input.driver_info.angle_backend;
    let angle_vendor = input.driver_info.angle_vendor;
    let angle_driver = input.driver_info.angle_driver;
    let angle_driver_ver = input.driver_info.angle_driver_version;
    let webgl_vendor = input.driver_info.webgl_vendor;
    let webgl_renderer = input.driver_info.webgl_renderer;
    let over_cmd_buf = input.driver_info.is_over_command_buffer;
    let over_virgl = input.driver_info.is_running_over_virgl;

    let is_gl = standard.is_gl();
    let is_gles = standard.is_gles();
    let is_webgl = standard.is_webgl();

    out.standard = standard as u32;

    if is_gl {
        out.max_fragment_uniform_vectors = input.max_fragment_uniform_raw / 4;
        if version >= gl_ver(3, 2) {
            out.is_core_profile = (input.context_profile_mask & GR_GL_CONTEXT_CORE_PROFILE_BIT) != 0;
        }
    } else if is_gles || is_webgl {
        out.max_fragment_uniform_vectors = input.max_fragment_uniform_raw;
    }

    out.max_vertex_attributes = input.max_vertex_attributes;

    if is_gl {
        out.write_pixels_row_bytes_support = true;
        out.read_pixels_row_bytes_support = true;
        out.pack_flip_y_support = false;
    } else if is_gles {
        out.write_pixels_row_bytes_support =
            version >= gl_ver(3, 0) || has_ext("GL_EXT_unpack_subimage");
        out.read_pixels_row_bytes_support =
            version >= gl_ver(3, 0) || has_ext("GL_NV_pack_subimage");
        out.pack_flip_y_support = has_ext("GL_ANGLE_pack_reverse_row_order");
    } else if is_webgl {
        out.write_pixels_row_bytes_support = version >= gl_ver(2, 0);
        out.read_pixels_row_bytes_support = version >= gl_ver(2, 0);
    }
    out.transfer_pixels_to_row_bytes_support = out.write_pixels_row_bytes_support;

    if input.wb_pack_parameters_workaround_with_pack_buffer {
        out.read_pixels_row_bytes_support = false;
    }

    out.texture_usage_support = is_gles && has_ext("GL_ANGLE_texture_usage");

    if is_gl {
        out.texture_barrier_support = version >= gl_ver(4, 5)
            || has_ext("GL_ARB_texture_barrier")
            || has_ext("GL_NV_texture_barrier");
    } else if is_gles {
        out.texture_barrier_support = has_ext("GL_NV_texture_barrier");
    } else if is_webgl {
        out.texture_barrier_support = false;
    }

    if is_gl {
        out.sample_locations_support =
            version >= gl_ver(3, 2) || has_ext("GL_ARB_texture_multisample");
    } else if is_gles {
        out.sample_locations_support = version >= gl_ver(3, 1);
    } else if is_webgl {
        out.sample_locations_support = false;
    }

    out.imaging_support = is_gl && has_ext("GL_ARB_imaging");

    if (is_gl && version >= gl_ver(4, 3))
        || (is_gles && version >= gl_ver(3, 0))
        || has_ext("GL_ARB_invalidate_subdata")
    {
        out.invalidate_fb_type = INVALIDATE_FB_INVALIDATE;
    } else if has_ext("GL_EXT_discard_framebuffer") {
        out.invalidate_fb_type = INVALIDATE_FB_DISCARD;
    }

    if is_gles && vendor == GrGLVendor::Arm {
        out.use_primitive_restart = version >= gl_ver(3, 0);
    }

    if is_tiler_gpu(vendor) {
        out.prefer_fullscreen_clears = true;
        out.discard_stencil_values_after_render_pass = true;
        out.clears_are_faster_than_loads = true;
    }

    if is_gl {
        out.vertex_array_object_support = version >= gl_ver(3, 0)
            || has_ext("GL_ARB_vertex_array_object")
            || has_ext("GL_APPLE_vertex_array_object");
    } else if is_gles {
        out.vertex_array_object_support =
            version >= gl_ver(3, 0) || has_ext("GL_OES_vertex_array_object");
    } else if is_webgl {
        out.vertex_array_object_support = version >= gl_ver(2, 0)
            || has_ext("GL_OES_vertex_array_object")
            || has_ext("OES_vertex_array_object");
    }

    if is_gl && version >= gl_ver(4, 3) {
        out.debug_support = true;
    } else if is_gles {
        out.debug_support = has_ext("GL_KHR_debug");
    } else if is_webgl {
        out.debug_support = false;
    }

    if is_gl {
        out.es2_compatibility_support = has_ext("GL_ARB_ES2_compatibility");
    } else if is_gles || is_webgl {
        out.es2_compatibility_support = true;
    }

    if is_gl {
        out.client_can_disable_multisample = true;
    } else if is_gles {
        out.client_can_disable_multisample = has_ext("GL_EXT_multisample_compatibility");
    } else if is_webgl {
        out.client_can_disable_multisample = false;
    }

    if is_gl {
        out.draw_instanced_support = version >= gl_ver(3, 2)
            || (has_ext("GL_ARB_draw_instanced") && has_ext("GL_ARB_instanced_arrays"));
    } else if is_gles {
        out.draw_instanced_support = version >= gl_ver(3, 0)
            || (has_ext("GL_EXT_draw_instanced") && has_ext("GL_EXT_instanced_arrays"))
            || has_ext("GL_ANGLE_instanced_arrays");
    } else if is_webgl {
        out.draw_instanced_support = version >= gl_ver(2, 0);
    }

    if is_gl {
        if version >= gl_ver(3, 0) {
            out.bind_frag_data_location_support = true;
        }
    } else if is_gles {
        if version >= gl_ver(3, 0) && has_ext("GL_EXT_blend_func_extended") {
            out.bind_frag_data_location_support = true;
        }
    } else if is_webgl {
        out.bind_frag_data_location_support = false;
    }

    out.bind_uniform_location_support = has_ext("GL_CHROMIUM_bind_uniform_location");

    if is_gl {
        if version >= gl_ver(3, 1)
            || has_ext("GL_ARB_texture_rectangle")
            || has_ext("GL_ANGLE_texture_rectangle")
        {
            out.rectangle_texture_support = true;
        }
    } else if is_gles {
        out.rectangle_texture_support =
            has_ext("GL_ARB_texture_rectangle") || has_ext("GL_ANGLE_texture_rectangle");
    } else if is_webgl {
        out.rectangle_texture_support = false;
    }

    if is_gl {
        if version < gl_ver(1, 3) && !has_ext("GL_ARB_texture_border_clamp") {
            out.clamp_to_border_support = false;
        }
    } else if is_gles {
        if version < gl_ver(3, 2)
            && !has_ext("GL_EXT_texture_border_clamp")
            && !has_ext("GL_NV_texture_border_clamp")
            && !has_ext("GL_OES_texture_border_clamp")
        {
            out.clamp_to_border_support = false;
        }
    } else if is_webgl {
        out.clamp_to_border_support = false;
    }

    if is_gl {
        if version >= gl_ver(3, 3) || has_ext("GL_ARB_texture_swizzle") {
            out.texture_swizzle_support = true;
        }
    } else if is_gles {
        if version >= gl_ver(3, 0) {
            out.texture_swizzle_support = true;
        }
    } else if is_webgl {
        out.texture_swizzle_support = false;
    }

    if is_gl {
        out.mipmap_level_control_support = true;
        out.mipmap_lod_control_support = true;
    } else if is_gles {
        if version >= gl_ver(3, 0) {
            out.mipmap_level_control_support = true;
            out.mipmap_lod_control_support = true;
        }
    } else if is_webgl {
        out.mipmap_level_control_support = false;
        out.mipmap_lod_control_support = false;
    }

    if (is_gles || is_gl) && has_ext("GL_ARB_invalidate_subdata") {
        out.invalidate_buffer_type = INVALIDATE_BUFFER_INVALIDATE;
    } else if !is_webgl && !over_cmd_buf {
        out.invalidate_buffer_type = INVALIDATE_BUFFER_NULL_DATA;
    }

    if is_gl {
        out.clear_texture_support = version >= gl_ver(4, 4) || has_ext("GL_ARB_clear_texture");
    } else if is_gles {
        out.clear_texture_support = has_ext("GL_EXT_clear_texture");
    } else if is_webgl {
        out.clear_texture_support = false;
    }

    if input.is_android && input.android_api_at_least_26 {
        out.supports_ahardware_buffer_images = true;
    }

    if is_gl {
        out.srgb_write_control = version >= gl_ver(3, 0)
            || has_ext("GL_ARB_framebuffer_sRGB")
            || has_ext("GL_EXT_framebuffer_sRGB");
    } else if is_gles {
        out.srgb_write_control = has_ext("GL_EXT_sRGB_write_control");
    }

    out.skip_error_checks = over_cmd_buf;
    if is_webgl {
        out.skip_error_checks = true;
    }

    out.must_sync_gpu_during_abandon = false;

    out.supports_protected_content = has_ext("GL_EXT_protected_textures")
        && (input.context_flags & GR_GL_CONTEXT_FLAG_PROTECTED_CONTENT_BIT_EXT) != 0;

    out.strict_protectedness =
        out.supports_protected_content && angle_backend != GrGLAngleBackend::Unknown;

    // ------------------------------------------------------------------------
    // initGLSL
    // ------------------------------------------------------------------------
    out.sc_glsl_generation = glsl_gen as u32;
    if is_gles {
        if has_ext("GL_EXT_shader_framebuffer_fetch") {
            out.sc_fb_fetch_needs_custom_output = version >= gl_ver(3, 0);
            out.sc_fb_fetch_support = true;
            out.sc_fb_fetch_color_name_id = STR_LAST_FRAG_DATA_0;
            out.sc_fb_fetch_extension_str_id = STR_EXT_SHADER_FB_FETCH;
            out.fb_fetch_requires_enable_per_sample = false;
        } else if has_ext("GL_NV_shader_framebuffer_fetch") {
            out.sc_fb_fetch_needs_custom_output = false;
            out.sc_fb_fetch_support = true;
            out.sc_fb_fetch_color_name_id = STR_LAST_FRAG_DATA_0;
            out.sc_fb_fetch_extension_str_id = STR_NV_SHADER_FB_FETCH;
            out.fb_fetch_requires_enable_per_sample = false;
        } else if has_ext("GL_ARM_shader_framebuffer_fetch") {
            out.sc_fb_fetch_needs_custom_output = false;
            out.sc_fb_fetch_support = true;
            out.sc_fb_fetch_color_name_id = STR_LAST_FRAG_COLOR_ARM;
            out.sc_fb_fetch_extension_str_id = STR_ARM_SHADER_FB_FETCH;
            out.fb_fetch_requires_enable_per_sample = true;
        }
        out.sc_uses_precision_modifiers = true;
    } else if is_gl {
        if has_ext("GL_EXT_shader_framebuffer_fetch") {
            out.sc_fb_fetch_needs_custom_output = version >= gl_ver(3, 0);
            out.sc_fb_fetch_support = true;
            out.sc_fb_fetch_color_name_id = STR_LAST_FRAG_DATA_0;
            out.sc_fb_fetch_extension_str_id = STR_EXT_SHADER_FB_FETCH;
            out.fb_fetch_requires_enable_per_sample = false;
        }
    } else if is_webgl {
        out.sc_uses_precision_modifiers = true;
    }

    if is_gl {
        out.sc_flat_interpolation_support = glsl_gen >= GlslGeneration::G130;
    } else if is_gles || is_webgl {
        out.sc_flat_interpolation_support = glsl_gen >= GlslGeneration::G300ES;
    }

    out.sc_prefer_flat_interpolation = !is_webgl
        && out.sc_flat_interpolation_support
        && vendor != GrGLVendor::Qualcomm
        && !angle_backend.is_d3d()
        && !angle_backend.is_metal();

    if is_gl {
        out.sc_noperspective_interpolation_support = glsl_gen >= GlslGeneration::G130;
    } else if is_gles
        && has_ext("GL_NV_shader_noperspective_interpolation")
        && glsl_gen >= GlslGeneration::G300ES
    {
        out.sc_noperspective_interpolation_support = true;
        out.sc_noperspective_extension_str_id = STR_NV_NOPERSPECTIVE;
    }

    if is_gl {
        out.sc_sample_mask_support = glsl_gen >= GlslGeneration::G400;
    } else if is_gles {
        if glsl_gen >= GlslGeneration::G320Es {
            out.sc_sample_mask_support = true;
        } else if has_ext("GL_OES_sample_variables") {
            out.sc_sample_mask_support = true;
            out.sc_sample_variables_extension_str_id = STR_OES_SAMPLE_VARIABLES;
        }
    }

    if (is_gles || is_webgl) && glsl_gen == GlslGeneration::G100ES {
        out.sc_shader_derivative_extension_str_id = STR_OES_STANDARD_DERIVATIVES;
    }

    if is_gles {
        out.sc_secondary_output_extension_str_id = STR_EXT_BLEND_FUNC_EXTENDED;
    }

    if has_ext("GL_OES_EGL_image_external") {
        if glsl_gen == GlslGeneration::G100ES {
            out.sc_external_texture_support = true;
            out.sc_external_texture_extension_str_id = STR_OES_EGL_IMAGE_EXTERNAL;
        } else if has_ext("GL_OES_EGL_image_external_essl3")
            || has_ext("OES_EGL_image_external_essl3")
        {
            out.sc_external_texture_support = true;
            out.sc_external_texture_extension_str_id = STR_OES_EGL_IMAGE_EXTERNAL_ESSL3;
        }
    }

    if is_gl {
        out.sc_vertex_id_support = true;
    } else if is_gles || is_webgl {
        out.sc_vertex_id_support = glsl_gen >= GlslGeneration::G300ES;
    }

    out.sc_infinity_support = glsl_gen >= GlslGeneration::G330;
    if angle_backend == GrGLAngleBackend::Metal && angle_vendor == GrGLVendor::Intel {
        out.sc_infinity_support = false;
    }

    if is_gl {
        out.sc_nonconstant_array_index_support = true;
    } else if is_gles || is_webgl {
        out.sc_nonconstant_array_index_support = glsl_gen >= GlslGeneration::G300ES;
    }

    if is_gl {
        out.sc_bit_manipulation_support = glsl_gen >= GlslGeneration::G400;
    } else if is_gles || is_webgl {
        out.sc_bit_manipulation_support = glsl_gen >= GlslGeneration::G310Es;
    }

    out.sc_float_is_32_bits = input.high_float_is_fp32;
    out.sc_half_is_32_bits = input.medium_float_is_fp32;
    out.sc_has_low_fragment_precision = renderer == GrGLRenderer::Mali4xx;

    if is_gl {
        out.sc_builtin_fma_support = glsl_gen >= GlslGeneration::G400;
    } else if is_gles {
        out.sc_builtin_fma_support = glsl_gen >= GlslGeneration::G320Es;
    } else if is_webgl {
        out.sc_builtin_fma_support = false;
    }

    out.sc_builtin_determinant_support = glsl_gen >= GlslGeneration::G150;

    // Additional shader caps in GrGLCaps::init
    if is_gl {
        out.sc_dual_source_blending_support = (version >= gl_ver(3, 3)
            || has_ext("GL_ARB_blend_func_extended"))
            && glsl_gen >= GlslGeneration::G130;
        out.sc_shader_derivative_support = true;
        out.sc_explicit_texture_lod_support = glsl_gen >= GlslGeneration::G130;
        out.sc_integer_support = version >= gl_ver(3, 0) && glsl_gen >= GlslGeneration::G130;
        out.sc_nonsquare_matrix_support = glsl_gen >= GlslGeneration::G130;
        out.sc_inverse_hyperbolic_support = glsl_gen >= GlslGeneration::G130;
    } else if is_gles {
        out.sc_dual_source_blending_support = has_ext("GL_EXT_blend_func_extended");
        out.sc_shader_derivative_support =
            version >= gl_ver(3, 0) || has_ext("GL_OES_standard_derivatives");
        out.sc_explicit_texture_lod_support = glsl_gen >= GlslGeneration::G300ES;
        out.sc_integer_support = version >= gl_ver(3, 0) && glsl_gen >= GlslGeneration::G300ES;
        out.sc_nonsquare_matrix_support = glsl_gen >= GlslGeneration::G300ES;
        out.sc_inverse_hyperbolic_support = glsl_gen >= GlslGeneration::G300ES;
    } else if is_webgl {
        out.sc_shader_derivative_support = version >= gl_ver(2, 0)
            || has_ext("GL_OES_standard_derivatives")
            || has_ext("OES_standard_derivatives");
        out.sc_explicit_texture_lod_support =
            version >= gl_ver(2, 0) && glsl_gen >= GlslGeneration::G300ES;
        out.sc_integer_support = version >= gl_ver(2, 0);
        out.sc_nonsquare_matrix_support = glsl_gen >= GlslGeneration::G300ES;
        out.sc_inverse_hyperbolic_support = glsl_gen >= GlslGeneration::G300ES;
    }

    if has_ext("GL_NV_conservative_raster") {
        out.conservative_raster_support = true;
    }
    if is_gl {
        out.wireframe_support = true;
    }

    if is_gl {
        out.sc_rewrite_switch_statements = glsl_gen < GlslGeneration::G130;
    } else if is_gles {
        out.sc_rewrite_switch_statements = glsl_gen < GlslGeneration::G300ES;
    } else if is_webgl {
        out.sc_rewrite_switch_statements = version < gl_ver(2, 0);
        out.sc_can_use_void_in_sequence_expressions = false;
    }

    out.sc_max_fragment_samplers = input.max_texture_image_units.min(32);

    if is_gl || is_gles {
        let client_arrays_enabled = if has_ext("GL_ANGLE_client_arrays") {
            input.client_arrays_enabled != 0
        } else {
            true
        };
        if client_arrays_enabled
            && !over_cmd_buf
            && !out.is_core_profile
            && matches!(
                vendor,
                GrGLVendor::Arm | GrGLVendor::Imagination | GrGLVendor::Qualcomm
            )
        {
            out.prefer_client_side_dynamic_buffers = true;
        }
    }

    // ------------------------------------------------------------------------
    // initFSAASupport & initStencilSupport
    // ------------------------------------------------------------------------
    if !input.avoid_stencil_buffers && !out.supports_protected_content {
        // initFSAASupport
        if is_gl {
            if version >= gl_ver(3, 0)
                || has_ext("GL_ARB_framebuffer_object")
                || (has_ext("GL_EXT_framebuffer_multisample")
                    && has_ext("GL_EXT_framebuffer_blit"))
            {
                out.ms_fbo_type = MSFBO_STANDARD;
            }
        } else if is_gles {
            if has_ext("GL_EXT_multisampled_render_to_texture") {
                out.ms_fbo_type = MSFBO_ES_EXT_MS_TO_TEXTURE;
                out.msaa_resolves_automatically = true;
            } else if has_ext("GL_IMG_multisampled_render_to_texture") {
                out.ms_fbo_type = MSFBO_ES_IMG_MS_TO_TEXTURE;
                out.msaa_resolves_automatically = true;
            } else if version >= gl_ver(3, 0)
                || has_ext("GL_CHROMIUM_framebuffer_multisample")
                || has_ext("GL_ANGLE_framebuffer_multisample")
            {
                out.ms_fbo_type = MSFBO_STANDARD;
            } else if has_ext("GL_APPLE_framebuffer_multisample") {
                out.ms_fbo_type = MSFBO_ES_APPLE;
            }
        } else if is_webgl {
            out.ms_fbo_type = if version >= gl_ver(2, 0) {
                MSFBO_STANDARD
            } else {
                MSFBO_NONE
            };
        }

        // initStencilSupport
        let mut push_stencil = |fmt: GrGLFormat| {
            let idx = out.stencil_format_count as usize;
            out.stencil_formats[idx] = fmt as u32;
            out.stencil_format_count += 1;
        };
        if is_gl {
            let supports_packed_ds = version >= gl_ver(3, 0)
                || has_ext("GL_EXT_packed_depth_stencil")
                || has_ext("GL_ARB_framebuffer_object");
            push_stencil(GrGLFormat::StencilIndex8);
            push_stencil(GrGLFormat::StencilIndex16);
            if supports_packed_ds {
                push_stencil(GrGLFormat::Depth24Stencil8);
            }
        } else if is_gles {
            push_stencil(GrGLFormat::StencilIndex8);
            if version >= gl_ver(3, 0) || has_ext("GL_OES_packed_depth_stencil") {
                push_stencil(GrGLFormat::Depth24Stencil8);
            }
        } else if is_webgl {
            push_stencil(GrGLFormat::StencilIndex8);
            if version >= gl_ver(2, 0) {
                push_stencil(GrGLFormat::Depth24Stencil8);
            }
        }
    }

    // Blit framebuffer flags
    if is_gl {
        if version >= gl_ver(3, 0)
            || has_ext("GL_ARB_framebuffer_object")
            || has_ext("GL_EXT_framebuffer_blit")
        {
            out.blit_framebuffer_flags = 0;
        }
    } else if is_gles {
        if version >= gl_ver(3, 0) || has_ext("GL_NV_framebuffer_blit") {
            out.blit_framebuffer_flags = BLIT_NO_FORMAT_CONVERSION_FOR_MSAA_SRC
                | BLIT_NO_MSAA_DST
                | BLIT_RECTS_MUST_MATCH_FOR_MSAA_SRC;
        } else if has_ext("GL_CHROMIUM_framebuffer_multisample")
            || has_ext("GL_ANGLE_framebuffer_blit")
        {
            out.blit_framebuffer_flags = BLIT_NO_SCALING_OR_MIRRORING
                | BLIT_RESOLVE_MUST_BE_FULL
                | BLIT_NO_MSAA_DST
                | BLIT_NO_FORMAT_CONVERSION
                | BLIT_RECTS_MUST_MATCH_FOR_MSAA_SRC;
        }
    } else if is_webgl && version >= gl_ver(2, 0) {
        out.blit_framebuffer_flags = BLIT_NO_FORMAT_CONVERSION_FOR_MSAA_SRC
            | BLIT_NO_MSAA_DST
            | BLIT_RECTS_MUST_MATCH_FOR_MSAA_SRC;
    }

    // initBlendEqationSupport
    if !is_webgl {
        let layout_qualifier_support = (is_gl && glsl_gen >= GlslGeneration::G140)
            || (is_gles && glsl_gen >= GlslGeneration::G300ES);
        if has_ext("GL_NV_blend_equation_advanced_coherent") {
            out.blend_equation_support = GR_CAPS_BLEND_EQUATION_ADVANCED_COHERENT;
            out.sc_adv_blend_eq_interaction = GR_SHADER_CAPS_ADV_BLEND_AUTOMATIC;
        } else if has_ext("GL_KHR_blend_equation_advanced_coherent") && layout_qualifier_support {
            out.blend_equation_support = GR_CAPS_BLEND_EQUATION_ADVANCED_COHERENT;
            out.sc_adv_blend_eq_interaction = GR_SHADER_CAPS_ADV_BLEND_GENERAL_ENABLE;
        } else if has_ext("GL_NV_blend_equation_advanced") {
            out.blend_equation_support = GR_CAPS_BLEND_EQUATION_ADVANCED;
            out.sc_adv_blend_eq_interaction = GR_SHADER_CAPS_ADV_BLEND_AUTOMATIC;
        } else if has_ext("GL_KHR_blend_equation_advanced") && layout_qualifier_support {
            out.blend_equation_support = GR_CAPS_BLEND_EQUATION_ADVANCED;
            out.sc_adv_blend_eq_interaction = GR_SHADER_CAPS_ADV_BLEND_GENERAL_ENABLE;
        }
    }

    // Map buffer
    if is_gl {
        out.map_buffer_flags = GR_CAPS_MAP_CAN_MAP;
        if version >= gl_ver(3, 0) || has_ext("GL_ARB_map_buffer_range") {
            out.map_buffer_flags |= GR_CAPS_MAP_SUBSET;
            out.map_buffer_type = MAP_BUFFER_MAP_BUFFER_RANGE;
        } else {
            out.map_buffer_type = MAP_BUFFER_MAP_BUFFER;
        }
    } else if is_gles {
        out.map_buffer_flags = GR_CAPS_MAP_NONE;
        if has_ext("GL_CHROMIUM_map_sub") {
            out.map_buffer_flags = GR_CAPS_MAP_CAN_MAP | GR_CAPS_MAP_SUBSET;
            out.map_buffer_type = MAP_BUFFER_CHROMIUM;
        } else if version >= gl_ver(3, 0) || has_ext("GL_EXT_map_buffer_range") {
            out.map_buffer_flags = GR_CAPS_MAP_CAN_MAP | GR_CAPS_MAP_SUBSET;
            out.map_buffer_type = MAP_BUFFER_MAP_BUFFER_RANGE;
        } else if has_ext("GL_OES_mapbuffer") {
            out.map_buffer_flags = GR_CAPS_MAP_CAN_MAP;
            out.map_buffer_type = MAP_BUFFER_MAP_BUFFER;
        }
    } else if is_webgl {
        out.map_buffer_flags = GR_CAPS_MAP_NONE;
    }

    // Transfer buffers
    if is_gl {
        if version >= gl_ver(2, 1)
            || has_ext("GL_ARB_pixel_buffer_object")
            || has_ext("GL_EXT_pixel_buffer_object")
        {
            out.transfer_from_buffer_to_texture_support = true;
            out.transfer_from_surface_to_buffer_support = true;
            out.transfer_buffer_type = TRANSFER_BUFFER_ARB_PBO;
        }
    } else if is_gles
        && (version >= gl_ver(3, 0)
            || (has_ext("GL_NV_pixel_buffer_object") && has_ext("GL_EXT_unpack_subimage")))
    {
        out.transfer_from_buffer_to_texture_support = true;
        out.transfer_from_surface_to_buffer_support = true;
        out.transfer_buffer_type = if version < gl_ver(3, 0) {
            TRANSFER_BUFFER_NV_PBO
        } else {
            TRANSFER_BUFFER_ARB_PBO
        };
    }

    if (is_gl && (version >= gl_ver(3, 1) || has_ext("GL_ARB_copy_buffer")))
        || (is_gles && (version >= gl_ver(3, 0) || has_ext("GL_NV_copy_buffer")))
    {
        out.transfer_from_buffer_to_buffer_support = true;
    }

    out.buffer_map_threshold = if input.initial_buffer_map_threshold < 0 {
        i32::MAX
    } else {
        input.initial_buffer_map_threshold
    };

    if is_gl {
        out.npot_texture_tile_support = true;
        out.mipmap_support = true;
        out.aniso_support = version >= gl_ver(4, 6)
            || has_ext("GL_ARB_texture_filter_anisotropic")
            || has_ext("GL_EXT_texture_filter_anisotropic");
    } else if is_gles {
        out.npot_texture_tile_support = version >= gl_ver(3, 0) || has_ext("GL_OES_texture_npot");
        out.mipmap_support = out.npot_texture_tile_support || has_ext("GL_IMG_texture_npot");
        out.aniso_support = has_ext("GL_EXT_texture_filter_anisotropic");
    } else if is_webgl {
        out.npot_texture_tile_support = version >= gl_ver(2, 0);
        out.mipmap_support = out.npot_texture_tile_support;
        out.aniso_support = has_ext("GL_EXT_texture_filter_anisotropic")
            || has_ext("EXT_texture_filter_anisotropic");
    }
    if out.aniso_support {
        out.max_texture_max_anisotropy = input.max_texture_max_anisotropy;
    }

    out.max_texture_size = input.max_texture_size;
    out.max_render_target_size = input.max_renderbuffer_size;
    out.max_preferred_render_target_size = out.max_render_target_size;

    if vendor == GrGLVendor::Arm {
        out.max_preferred_render_target_size = out.max_preferred_render_target_size.min(4096);
        out.set_wb_flush_queries_before_deleting_or_unbinding_fbo = true;
    }

    out.gpu_tracing_support = has_ext("GL_EXT_debug_marker");
    out.reuse_scratch_textures = vendor != GrGLVendor::Arm;

    if has_ext("GL_EXT_window_rectangles") {
        out.max_window_rectangles = input.max_window_rectangles;
    }

    if input.is_win {
        let is_d3d_angle = angle_backend.is_d3d() || over_cmd_buf;
        out.set_prefer_vram_use_over_flushes = true;
        out.prefer_vram_use_over_flushes = !is_d3d_angle;
    }

    if over_cmd_buf {
        out.must_clear_uploaded_buffer_data = true;
    }
    if is_webgl {
        out.should_initialize_textures = true;
    }

    if is_gl {
        if version >= gl_ver(3, 0) || has_ext("GL_ARB_framebuffer_object") {
            out.oversized_stencil_support = true;
        }
    } else if is_gles {
        out.oversized_stencil_support = version >= gl_ver(3, 0);
    } else if is_webgl {
        out.oversized_stencil_support = version >= gl_ver(2, 0);
    }

    if is_gl {
        out.base_vertex_base_instance_support =
            version >= gl_ver(4, 2) || has_ext("GL_ARB_base_instance");
        if out.base_vertex_base_instance_support && !out.prefer_client_side_dynamic_buffers {
            out.native_draw_indirect_support =
                version >= gl_ver(4, 0) || has_ext("GL_ARB_draw_indirect");
            if version >= gl_ver(4, 3) || has_ext("GL_ARB_multi_draw_indirect") {
                out.multi_draw_type = MULTI_DRAW_INDIRECT;
            }
        }
        out.draw_range_elements_support = version >= gl_ver(2, 0);
    } else if is_gles {
        out.base_vertex_base_instance_support = has_ext("GL_EXT_base_instance");
        out.draw_range_elements_support = version >= gl_ver(3, 0);
    } else if is_webgl {
        out.base_vertex_base_instance_support =
            has_ext("WEBGL_draw_instanced_base_vertex_base_instance");
        if out.base_vertex_base_instance_support
            && has_ext("GL_WEBGL_multi_draw_instanced_base_vertex_base_instance")
        {
            out.native_draw_indirect_support = true;
            out.multi_draw_type = MULTI_DRAW_ANGLE_OR_WEBGL;
        }
        out.use_client_side_indirect_buffers = true;
        out.draw_range_elements_support = version >= gl_ver(2, 0);
    }

    if angle_backend == GrGLAngleBackend::D3D11 {
        out.base_vertex_base_instance_support = false;
        out.native_draw_indirect_support = false;
        out.multi_draw_type = MULTI_DRAW_NONE;
    }

    out.backend_semaphore_support = false;
    if is_webgl {
        let ok = version >= gl_ver(2, 0);
        out.semaphore_support = ok;
        out.fence_sync_support = ok;
        out.fence_type = FENCE_SYNC_OBJECT;
    } else if is_gl && (version >= gl_ver(3, 2) || has_ext("GL_ARB_sync")) {
        out.semaphore_support = true;
        out.fence_sync_support = true;
        out.fence_type = FENCE_SYNC_OBJECT;
    } else if is_gles && (version >= gl_ver(3, 0) || has_ext("GL_APPLE_sync")) {
        out.semaphore_support = true;
        out.fence_sync_support = true;
        out.fence_type = FENCE_SYNC_OBJECT;
    } else if has_ext("GL_NV_fence") {
        out.fence_sync_support = true;
        out.fence_type = FENCE_NV_FENCE;
    }
    out.finished_proc_async_callback_support = out.fence_sync_support;

    if is_webgl {
        if version >= gl_ver(2, 0) {
            if has_ext("EXT_disjoint_timer_query_webgl2")
                || has_ext("GL_EXT_disjoint_timer_query_webgl2")
            {
                out.timer_query_type = TIMER_QUERY_DISJOINT;
            }
        } else if has_ext("EXT_disjoint_timer_query") || has_ext("GL_EXT_disjoint_timer_query") {
            out.timer_query_type = TIMER_QUERY_DISJOINT;
        }
    } else if is_gles {
        if has_ext("GL_EXT_disjoint_timer_query") {
            out.timer_query_type = TIMER_QUERY_DISJOINT;
        }
    } else if is_gl
        && (version >= gl_ver(3, 3)
            || has_ext("GL_EXT_timer_query")
            || has_ext("GL_ARB_timer_query"))
    {
        out.timer_query_type = TIMER_QUERY_REGULAR;
    }
    if out.timer_query_type != TIMER_QUERY_NONE {
        out.supported_gpu_stats |= GPU_STATS_FLAG_ELAPSED_TIME;
    }

    out.cross_context_texture_support = out.semaphore_support;

    if is_gl || is_gles {
        out.half_float_vertex_attribute_support = version >= gl_ver(3, 0);
    } else if is_webgl {
        out.half_float_vertex_attribute_support = version >= gl_ver(2, 0);
    }

    out.dynamic_state_array_geometry_processor_texture_support = true;

    if is_gl {
        out.program_binary_support = version >= gl_ver(4, 1);
        out.program_parameter_support = version >= gl_ver(4, 1);
    } else if is_gles {
        out.program_binary_support =
            version >= gl_ver(3, 0) || has_ext("GL_OES_get_program_binary");
        out.program_parameter_support = version >= gl_ver(3, 0);
    }
    if out.program_binary_support && input.num_program_binary_formats <= 0 {
        out.program_binary_support = false;
    }

    if is_gl {
        out.sampler_object_support =
            version >= gl_ver(3, 3) || has_ext("GL_ARB_sampler_objects");
    } else if is_gles {
        out.sampler_object_support = version >= gl_ver(3, 0);
    } else if is_webgl {
        out.sampler_object_support = version >= gl_ver(2, 0);
    }
    out.use_sampler_objects = out.sampler_object_support;

    if is_gles {
        out.tiled_rendering_support = has_ext("GL_QCOM_tiled_rendering");
    }

    if vendor == GrGLVendor::Arm {
        out.should_collapse_src_over_to_src_when_able = true;
    }
    if vendor == GrGLVendor::Qualcomm {
        out.avoid_large_index_buffer_draws = true;
    }
    if input.is_android_framework && renderer == GrGLRenderer::PowerVRRogue {
        out.avoid_dithering = true;
    }

    // ------------------------------------------------------------------------
    // applyDriverCorrectnessWorkarounds
    // ------------------------------------------------------------------------
    let mut format_workarounds = FormatWorkarounds::default();

    if !input.disable_driver_correctness_workarounds {
        let effective_driver_ver = if angle_backend == GrGLAngleBackend::Unknown {
            driver_ver
        } else {
            angle_driver_ver
        };

        if renderer == GrGLRenderer::Adreno430
            || renderer == GrGLRenderer::Adreno4xxOther
            || input.wb_disable_discard_framebuffer
        {
            out.invalidate_fb_type = INVALIDATE_FB_NONE;
        }

        if renderer == GrGLRenderer::IntelCherryView {
            out.texture_barrier_support = false;
        }

        if is_gl && driver == GrGLDriver::Nvidia && driver_ver < gl_driver_ver(367, 57, 0) {
            out.clear_texture_support = false;
        }

        if vendor == GrGLVendor::Qualcomm
            || renderer == GrGLRenderer::Mali4xx
            || renderer == GrGLRenderer::TegraPreK1
        {
            out.allow_bgra8_copy_tex_sub_image = true;
        }
        if version >= gl_ver(3, 0)
            || renderer == GrGLRenderer::Mali4xx
            || renderer == GrGLRenderer::TegraPreK1
        {
            out.allow_srgb_copy_tex_sub_image = true;
        }

        if angle_backend == GrGLAngleBackend::D3D11 {
            if (vendor == GrGLVendor::Intel || angle_vendor == GrGLVendor::Intel)
                && renderer >= GrGLRenderer::IntelIceLake
            {
                out.ms_fbo_type = MSFBO_STANDARD;
                out.msaa_resolves_automatically = false;
            } else {
                out.disallow_dynamic_msaa = true;
            }
        }

        if is_webgl {
            out.disallow_dynamic_msaa = true;
        }

        if input.is_mac_tsan {
            out.map_buffer_type = MAP_BUFFER_NONE;
            out.map_buffer_flags = GR_CAPS_MAP_NONE;
            out.transfer_from_buffer_to_texture_support = false;
            out.transfer_from_surface_to_buffer_support = false;
            out.transfer_from_buffer_to_buffer_support = false;
            out.transfer_buffer_type = TRANSFER_BUFFER_NONE;
        }

        if renderer == GrGLRenderer::Adreno3xx && driver_ver > gl_driver_ver(127, 0, 0) {
            out.map_buffer_type = MAP_BUFFER_NONE;
            out.map_buffer_flags = GR_CAPS_MAP_NONE;
            out.transfer_from_buffer_to_texture_support = false;
            out.transfer_from_surface_to_buffer_support = false;
            out.transfer_from_buffer_to_buffer_support = false;
            out.transfer_buffer_type = TRANSFER_BUFFER_NONE;
        }

        if angle_backend.is_d3d() {
            out.transfer_pixels_to_row_bytes_support = false;
        }

        if vendor == GrGLVendor::Imagination
            || angle_vendor == GrGLVendor::Imagination
            || driver == GrGLDriver::Imagination
        {
            out.enforce_image_footprint_fits_in_32_bits = true;
        }

        if renderer == GrGLRenderer::PowerVR54x {
            out.mipmap_support = false;
            if input.is_android {
                format_workarounds.disallow_r8_for_powervr_sgx54x = true;
            }
        }

        if renderer == GrGLRenderer::IntelSandyBridge && driver == GrGLDriver::Intel {
            out.map_buffer_type = MAP_BUFFER_NONE;
            out.map_buffer_flags = GR_CAPS_MAP_NONE;
            out.sc_nonsquare_matrix_support = false;
        }

        if over_cmd_buf && version >= gl_ver(3, 0) {
            format_workarounds.disallow_texture_unorm16 = true;
            format_workarounds.disallow_etc2_compression = true;
            out.transfer_from_surface_to_buffer_support = false;
            out.map_buffer_flags = GR_CAPS_MAP_NONE;
            out.map_buffer_type = MAP_BUFFER_NONE;
        }

        if matches!(
            renderer,
            GrGLRenderer::Adreno615 | GrGLRenderer::Adreno620 | GrGLRenderer::Adreno621
        ) {
            out.ms_fbo_type = MSFBO_NONE;
            out.msaa_resolves_automatically = false;
        }

        if driver == GrGLDriver::Nvidia {
            if out.ms_fbo_type == MSFBO_ES_EXT_MS_TO_TEXTURE
                || out.ms_fbo_type == MSFBO_ES_IMG_MS_TO_TEXTURE
            {
                if version >= gl_ver(3, 0)
                    || has_ext("GL_CHROMIUM_framebuffer_multisample")
                    || has_ext("GL_ANGLE_framebuffer_multisample")
                {
                    out.ms_fbo_type = MSFBO_STANDARD;
                } else {
                    out.ms_fbo_type = MSFBO_NONE;
                }
            }
            out.msaa_resolves_automatically = false;
        }

        if !input.is_ios
            && (renderer == GrGLRenderer::PowerVR54x
                || renderer == GrGLRenderer::PowerVRRogue
                || (renderer == GrGLRenderer::Adreno3xx && !over_cmd_buf))
        {
            out.perform_color_clears_as_draws = true;
        }

        if renderer == GrGLRenderer::AmdRadeonHD7xxx || renderer == GrGLRenderer::AmdRadeonR9M4xx {
            out.perform_color_clears_as_draws = true;
        }

        if input.is_mac {
            if vendor == GrGLVendor::Intel
                && (driver_ver < gl_driver_ver(10, 30, 12)
                    || renderer == GrGLRenderer::IntelBroadwell)
            {
                out.perform_color_clears_as_draws = true;
            }
            if vendor == GrGLVendor::Nvidia {
                out.perform_color_clears_as_draws = true;
            }
        }

        if angle_backend == GrGLAngleBackend::D3D11 {
            out.perform_color_clears_as_draws = true;
        }

        if renderer == GrGLRenderer::Adreno430 || renderer == GrGLRenderer::Adreno4xxOther {
            if driver_ver <= gl_driver_ver(219, 0, 0) {
                out.perform_stencil_clears_as_draws = true;
            }
            if driver_ver < gl_driver_ver(145, 0, 0) {
                out.disallow_tex_sub_image_for_unorm_config_textures_ever_bound_to_fbo = true;
            }
        }

        if input.wb_gl_clear_broken {
            out.perform_color_clears_as_draws = true;
            out.perform_stencil_clears_as_draws = true;
        }

        if renderer == GrGLRenderer::Mali4xx
            || (renderer == GrGLRenderer::WebGl && webgl_renderer == GrGLRenderer::Mali4xx)
        {
            out.disable_perspective_sdf_text = true;
        }

        if renderer == GrGLRenderer::Adreno3xx && driver_ver > gl_driver_ver(53, 0, 0) {
            out.requires_cull_face_enable_disable_when_drawing_lines_after_non_lines = true;
        }

        if renderer == GrGLRenderer::PowerVRRogue
            && effective_driver_ver < gl_driver_ver(23, 2, 0)
        {
            out.max_instances_per_draw_without_crashing = 999;
        } else if input.wb_disallow_large_instanced_draw {
            out.max_instances_per_draw_without_crashing = 0x400_0000;
        }

        if !input.is_ios && renderer == GrGLRenderer::PowerVRRogue {
            out.must_set_any_tex_parameter_to_enable_mipmapping = true;
            out.write_pixels_row_bytes_support = false;
            out.transfer_pixels_to_row_bytes_support = false;
        }

        if renderer == GrGLRenderer::TegraPreK1 {
            out.disallow_tex_sub_image_for_unorm_config_textures_ever_bound_to_fbo = true;
            out.use_draw_instead_of_all_render_target_writes = true;
        }

        if input.is_android {
            out.dont_set_base_or_max_level_for_external_textures = true;
            if vendor == GrGLVendor::Imagination {
                out.mipmap_level_control_support = false;
            }
        }

        if out.mipmap_level_control_support
            && !over_cmd_buf
            && (input.do_manual_mipmapping_option
                || vendor == GrGLVendor::Intel
                || (driver == GrGLDriver::Nvidia && input.is_mac)
                || vendor == GrGLVendor::Ati)
        {
            out.do_manual_mipmapping = true;
        }

        if input.is_mac && renderer == GrGLRenderer::IntelBroadwell {
            out.clear_to_boundary_values_is_broken = true;
        }

        if vendor == GrGLVendor::Qualcomm {
            out.draw_arrays_base_vertex_is_broken = true;
        }

        if angle_backend == GrGLAngleBackend::D3D9 || angle_backend == GrGLAngleBackend::D3D11 {
            out.base_vertex_base_instance_support = false;
            out.native_draw_indirect_support = false;
            out.multi_draw_type = MULTI_DRAW_NONE;
        }

        if over_virgl {
            out.draw_instanced_support = false;
        }

        if out.base_vertex_base_instance_support && !out.draw_instanced_support {
            out.base_vertex_base_instance_support = false;
            out.native_draw_indirect_support = false;
            out.multi_draw_type = MULTI_DRAW_NONE;
        }

        if renderer == GrGLRenderer::Adreno530 || renderer == GrGLRenderer::Adreno5xxOther {
            out.sc_fb_fetch_support = false;
        }

        if renderer == GrGLRenderer::TegraPreK1 {
            out.sc_can_use_min_and_abs_together = false;
            out.sc_can_use_fract_for_negative_values = false;
        }

        if vendor == GrGLVendor::Intel {
            out.sc_must_force_negated_atan_param_to_float = true;
        }

        if input.is_mac && vendor == GrGLVendor::Ati {
            out.sc_must_force_negated_ldexp_param_to_multiply = true;
        }

        if vendor == GrGLVendor::Intel {
            out.sc_must_do_op_between_floor_and_abs = true;
        }

        if out.sc_fb_fetch_support && vendor == GrGLVendor::Qualcomm {
            out.sc_requires_local_output_color_for_fb_fetch = true;
        }

        if renderer == GrGLRenderer::MaliT {
            out.sc_must_obfuscate_uniform_color = true;
        }

        if input.is_android {
            out.sc_perlin_noise_rounding_fix = true;
        }

        if renderer == GrGLRenderer::Mali4xx {
            out.sc_avoid_dfdx_for_gradients_when_possible = true;
        }

        if input.is_win && (angle_backend.is_d3d() || over_cmd_buf) {
            out.sc_must_guard_division_even_after_explicit_zero_check = true;
        }

        if matches!(
            renderer,
            GrGLRenderer::Adreno530
                | GrGLRenderer::Adreno5xxOther
                | GrGLRenderer::Adreno615
                | GrGLRenderer::Adreno620
                | GrGLRenderer::Adreno621
                | GrGLRenderer::Adreno630
                | GrGLRenderer::Adreno640
                | GrGLRenderer::Adreno6xxOther
        ) {
            out.sc_rewrite_matrix_comparisons = true;
        }

        if renderer == GrGLRenderer::Adreno3xx || renderer == GrGLRenderer::TegraPreK1 {
            out.sc_can_use_frag_coord = false;
        }

        if renderer == GrGLRenderer::Adreno3xx || renderer == GrGLRenderer::Adreno4xxOther {
            out.sc_must_write_to_frag_color = true;
        }

        if matches!(
            renderer,
            GrGLRenderer::Adreno430
                | GrGLRenderer::Adreno4xxOther
                | GrGLRenderer::Adreno530
                | GrGLRenderer::Adreno5xxOther
        ) || driver == GrGLDriver::Intel
            || angle_vendor == GrGLVendor::Intel
            || over_cmd_buf
            || vendor == GrGLVendor::Arm
        {
            out.blend_equation_support = GR_CAPS_BLEND_EQUATION_BASIC;
            out.sc_adv_blend_eq_interaction = GR_SHADER_CAPS_ADV_BLEND_NOT_SUPPORTED;
        }

        if ((driver == GrGLDriver::Nvidia && driver_ver < gl_driver_ver(337, 0, 0))
            || (angle_backend == GrGLAngleBackend::OpenGL
                && angle_driver == GrGLDriver::Nvidia
                && angle_driver_ver < gl_driver_ver(337, 0, 0)))
            && out.blend_equation_support == GR_CAPS_BLEND_EQUATION_ADVANCED
        {
            out.blend_equation_support = GR_CAPS_BLEND_EQUATION_BASIC;
            out.sc_adv_blend_eq_interaction = GR_SHADER_CAPS_ADV_BLEND_NOT_SUPPORTED;
        }

        if input.wb_disable_blend_equation_advanced {
            out.blend_equation_support = GR_CAPS_BLEND_EQUATION_BASIC;
            out.sc_adv_blend_eq_interaction = GR_SHADER_CAPS_ADV_BLEND_NOT_SUPPORTED;
        }

        if out.blend_equation_support >= GR_CAPS_BLEND_EQUATION_ADVANCED {
            if (driver == GrGLDriver::Nvidia && driver_ver < gl_driver_ver(355, 0, 0))
                || (angle_backend == GrGLAngleBackend::OpenGL
                    && angle_driver == GrGLDriver::Nvidia
                    && angle_driver_ver < gl_driver_ver(355, 0, 0))
            {
                out.adv_blend_eq_disable_flags |=
                    BLEND_EQUATION_COLOR_DODGE_BIT | BLEND_EQUATION_COLOR_BURN_BIT;
            }
            if vendor == GrGLVendor::Arm {
                out.adv_blend_eq_disable_flags |= BLEND_EQUATION_COLOR_BURN_BIT;
            }
        }

        if matches!(
            renderer,
            GrGLRenderer::Adreno530
                | GrGLRenderer::Adreno5xxOther
                | GrGLRenderer::Adreno620
                | GrGLRenderer::Adreno640
        ) {
            out.must_reset_blend_func_between_dual_source_and_disable = true;
        }

        if has_ext("GL_OES_EGL_image_external")
            && glsl_gen >= GlslGeneration::G330
            && !out.sc_external_texture_support
        {
            out.sc_external_texture_support = true;
            out.sc_external_texture_extension_str_id = STR_OES_EGL_IMAGE_EXTERNAL;
            out.sc_second_external_texture_extension_str_id = STR_OES_EGL_IMAGE_EXTERNAL_ESSL3;
        }

        if input.is_ios {
            out.write_pixels_row_bytes_support = false;
            out.transfer_pixels_to_row_bytes_support = false;
        }

        if vendor == GrGLVendor::Intel
            || webgl_vendor == GrGLVendor::Intel
            || matches!(
                renderer,
                GrGLRenderer::MaliT
                    | GrGLRenderer::Adreno3xx
                    | GrGLRenderer::Adreno430
                    | GrGLRenderer::Adreno4xxOther
            )
            || angle_backend == GrGLAngleBackend::D3D9
        {
            out.disable_tessellation_path_renderer = true;
        }

        if renderer == GrGLRenderer::PowerVRRogue
            && effective_driver_ver < gl_driver_ver(1, 15, 0)
        {
            out.disable_tessellation_path_renderer = true;
        }

        if renderer == GrGLRenderer::PowerVRRogue {
            out.transfer_from_buffer_to_buffer_support = false;
        }

        if renderer == GrGLRenderer::PowerVRRogue
            && effective_driver_ver < gl_driver_ver(1, 15, 0)
        {
            out.sc_remove_const_from_function_parameters = true;
        }

        if input.is_win
            && (driver == GrGLDriver::Intel
                || (angle_vendor == GrGLVendor::Intel
                    && angle_backend == GrGLAngleBackend::OpenGL))
        {
            out.native_draw_indexed_indirect_is_broken = true;
            out.use_client_side_indirect_buffers = true;
        }

        if renderer == GrGLRenderer::PowerVRRogue {
            out.never_disable_color_writes = true;
            out.sc_must_write_to_frag_color = true;
        }

        if vendor == GrGLVendor::Qualcomm && glsl_gen != GlslGeneration::G320Es {
            out.sc_noperspective_interpolation_support = false;
        }

        if renderer == GrGLRenderer::Adreno430 || renderer == GrGLRenderer::Adreno4xxOther {
            out.srgb_write_control = false;
        }

        if input.is_mac && vendor == GrGLVendor::Ati {
            format_workarounds.disable_srgb_render_with_msaa_for_mac_amd = true;
        }

        format_workarounds.disable_rgba16f_tex_storage_for_cr_bug_1008003 =
            over_cmd_buf && version < gl_ver(3, 0);

        if input.is_win {
            format_workarounds.disable_bgra_texture_storage_for_intel_windows_es =
                driver == GrGLDriver::Intel && is_gles;
        }

        format_workarounds.disable_luminance16f =
            (renderer == GrGLRenderer::IntelBroadwell || vendor == GrGLVendor::Qualcomm)
                && angle_backend == GrGLAngleBackend::Unknown;

        if input.is_mac {
            format_workarounds.disallow_direct_rg8_read_pixels = matches!(
                renderer,
                GrGLRenderer::AmdRadeonR9M3xx
                    | GrGLRenderer::AmdRadeonPro5xxx
                    | GrGLRenderer::AmdRadeonProVegaxx
            );
        }

        if input.is_android
            && vendor == GrGLVendor::Arm
            && !input.always_use_tex_storage_when_available
            && !out.supports_protected_content
        {
            format_workarounds.disable_tex_storage = true;
        }

        if driver == GrGLDriver::AndroidEmulator {
            out.sc_no_default_precision_for_external_samplers = true;
        }

        if renderer == GrGLRenderer::Adreno3xx {
            out.tiled_rendering_support = false;
        }
        if out.tiled_rendering_support && !input.has_start_and_end_tiling_funcs {
            out.tiled_rendering_support = false;
        }

        if angle_backend == GrGLAngleBackend::D3D9 {
            format_workarounds.disallow_bgra8_read_pixels = true;
        }

        if vendor == GrGLVendor::Intel || angle_vendor == GrGLVendor::Intel {
            if renderer >= GrGLRenderer::IntelIceLake && input.allow_msaa_on_new_intel {
                if out.ms_fbo_type != MSFBO_NONE {
                    out.avoid_line_draws = true;
                }
            } else {
                out.ms_fbo_type = MSFBO_NONE;
                out.msaa_resolves_automatically = false;
            }
        }

        if angle_backend == GrGLAngleBackend::D3D9 && angle_vendor == GrGLVendor::Ati {
            out.program_binary_support = false;
        }

        if out.disallow_tex_sub_image_for_unorm_config_textures_ever_bound_to_fbo {
            out.reuse_scratch_textures = false;
        }

        if (renderer == GrGLRenderer::Adreno620 || renderer == GrGLRenderer::Adreno640)
            && driver_ver < gl_driver_ver(571, 0, 0)
        {
            out.avoid_reordering_render_tasks = true;
        }

        if renderer == GrGLRenderer::PowerVRRogue
            && driver == GrGLDriver::Imagination
            && effective_driver_ver < gl_driver_ver(1, 16, 0)
        {
            out.sc_shader_derivative_support = false;
        }

        if vendor == GrGLVendor::Imagination || driver == GrGLDriver::Imagination {
            out.set_wb_ensure_previous_framebuffer_not_deleted = true;
        }

        if driver == GrGLDriver::Freedreno {
            format_workarounds.disallow_unorm16_transfers = true;
        }

        if (renderer == GrGLRenderer::Adreno3xx && driver == GrGLDriver::Qualcomm)
            || renderer == GrGLRenderer::MaliG
        {
            out.bind_texture0_when_changing_texture_fbo_multisample_count = true;
        }

        if renderer == GrGLRenderer::MaliT
            && driver == GrGLDriver::Arm
            && driver_ver < gl_driver_ver(1, 26, 0)
        {
            out.rebind_color_attachment_after_check_framebuffer_status = true;
        }

        if input.is_mac
            && vendor == GrGLVendor::Apple
            && angle_backend == GrGLAngleBackend::Unknown
        {
            out.bind_default_framebuffer_on_present = true;
        }

        if renderer == GrGLRenderer::MaliG
            && driver == GrGLDriver::Arm
            && driver_ver < gl_driver_ver(1, 19, 0)
        {
            out.aniso_support = false;
        }

        if renderer == GrGLRenderer::WebGl
            && (webgl_renderer == GrGLRenderer::Adreno4xxOther
                || webgl_renderer == GrGLRenderer::Adreno630)
        {
            out.flush_before_write_pixels = true;
        }

        if renderer == GrGLRenderer::Mali4xx && driver_ver >= gl_driver_ver(2, 1, 19900) {
            out.disable_scaling_copy_as_draws = true;
        }

        if vendor == GrGLVendor::Intel && angle_backend == GrGLAngleBackend::Unknown {
            out.regenerate_mipmap_type = REGEN_MIPMAP_BASE_PLUS_MAX_LEVEL;
        } else if angle_vendor == GrGLVendor::Intel {
            out.regenerate_mipmap_type = REGEN_MIPMAP_BASE_PLUS_SYNC;
        }

        if input.is_mac && vendor == GrGLVendor::Apple {
            out.pad_rg88_transfer_alignment = true;
        }

        if renderer == GrGLRenderer::MaliG || renderer == GrGLRenderer::MaliT {
            out.sc_noperspective_interpolation_support = false;
        }
    }

    // ------------------------------------------------------------------------
    // initFormatTable
    // ------------------------------------------------------------------------
    build_format_table(
        standard,
        version,
        out.is_core_profile,
        out.ms_fbo_type,
        angle_backend,
        angle_driver,
        &format_workarounds,
        &has_ext,
        &mut out.format_table,
        &mut out.color_type_to_format,
    );

    out.avoid_stencil_buffers = input.avoid_stencil_buffers || out.supports_protected_content;
    out.sc_dst_read_in_shader_support = out.sc_fb_fetch_support;

    out
}

// ============================================================================
// Sample Count Setup & Queries (GrGLCaps::setupSampleCounts / get/max)
// ============================================================================

#[inline]
const fn prev_pow2(v: i32) -> i32 {
    if v <= 0 {
        return 0;
    }
    1 << (31 - (v as u32).leading_zeros())
}

/// Mirrors per-format sample count table construction in `GrGLCaps::setupSampleCounts`.
#[allow(clippy::too_many_arguments)]
pub fn compute_format_sample_counts(
    format_flags: u32,
    use_internalformat_query: bool,
    ms_fbo_type: u32,
    raw_max_sample_cnt: i32,
    is_ios_simulator: bool,
    queried_counts_desc: &[i32],
) -> Vec<i32> {
    let max_sample_cnt = raw_max_sample_cnt.max(1);
    if (format_flags & FORMAT_FLAG_FBO_COLOR_ATTACHMENT_WITH_MSAA) != 0 {
        if use_internalformat_query {
            let multisample_is_implicit = ms_fbo_type == MSFBO_ES_IMG_MS_TO_TEXTURE
                || ms_fbo_type == MSFBO_ES_EXT_MS_TO_TEXTURE;
            let mut count = queried_counts_desc.len();
            if count == 0 {
                return Vec::new();
            }
            if queried_counts_desc[count - 1] == 1 {
                count -= 1;
            }
            let mut result = Vec::with_capacity(count + 1);
            result.push(1);
            for j in 0..count {
                let raw = queried_counts_desc[count - j - 1];
                let sample_cnt = if is_ios_simulator {
                    prev_pow2(raw)
                } else {
                    raw
                };
                if multisample_is_implicit && sample_cnt > max_sample_cnt {
                    break;
                }
                result.push(sample_cnt);
            }
            result
        } else {
            const DEFAULT_SAMPLES: [i32; 4] = [1, 2, 4, 8];
            let mut count = DEFAULT_SAMPLES.len();
            while count > 0 {
                if DEFAULT_SAMPLES[count - 1] <= max_sample_cnt {
                    break;
                }
                count -= 1;
            }
            DEFAULT_SAMPLES[..count].to_vec()
        }
    } else if (format_flags & FORMAT_FLAG_FBO_COLOR_ATTACHMENT) != 0 {
        vec![1]
    } else {
        Vec::new()
    }
}

/// Mirrors `GrGLCaps::getRenderTargetSampleCount`.
pub fn get_render_target_sample_count(
    requested_count: i32,
    sample_counts: &[i32],
    max_msaa_sample_count_4: bool,
) -> i32 {
    if sample_counts.is_empty() {
        return 0;
    }
    let req = requested_count.max(1);
    if req == 1 {
        return if sample_counts[0] == 1 { 1 } else { 0 };
    }
    for &sc in sample_counts {
        if sc >= req {
            return if max_msaa_sample_count_4 {
                sc.min(4)
            } else {
                sc
            };
        }
    }
    0
}

/// Mirrors `GrGLCaps::maxRenderTargetSampleCount`.
pub fn max_render_target_sample_count(sample_counts: &[i32], max_msaa_sample_count_4: bool) -> i32 {
    let Some(&last) = sample_counts.last() else {
        return 0;
    };
    if max_msaa_sample_count_4 {
        last.min(4)
    } else {
        last
    }
}

// ============================================================================
// Options Overrides (GrGLCaps::onApplyOptionsOverrides)
// ============================================================================

/// Mirrors `GrGLCaps::onApplyOptionsOverrides`.
/// `shader_cache_strategy`: 0=kSkSL, 1=kBackendSource, 2=kBackendBinary.
/// `skip_gl_error_checks_opt`: 0=kNo, 1=kYes, 2=kDefault.
#[inline]
pub const fn apply_options_overrides(
    shader_cache_strategy: u32,
    skip_gl_error_checks_opt: u32,
    program_binary_support: bool,
    skip_error_checks: bool,
) -> (bool, bool) {
    let new_prog_bin = if shader_cache_strategy < 2 {
        false
    } else {
        program_binary_support
    };
    let new_skip_err = match skip_gl_error_checks_opt {
        0 => false,
        1 => true,
        _ => skip_error_checks,
    };
    (new_prog_bin, new_skip_err)
}

// ============================================================================
// Copy / Blit / Draw / DstCopy Restrictions
// ============================================================================

/// Mirrors `GrGLCaps::canCopyTexSubImage`.
#[allow(clippy::too_many_arguments)]
pub fn can_copy_tex_sub_image(
    standard: GrGLStandard,
    allow_bgra8_copy: bool,
    allow_srgb_copy: bool,
    dst_format: GrGLFormat,
    dst_default_ext_type: u32,
    dst_has_msaa_rb: bool,
    dst_tex_type: Option<GrTextureType>,
    src_format: GrGLFormat,
    src_default_ext_type: u32,
    src_has_msaa_rb: bool,
    src_tex_type: Option<GrTextureType>,
    src_can_be_fbo_attachment: bool,
) -> bool {
    if dst_default_ext_type != src_default_ext_type {
        return false;
    }
    if gl_format_is_srgb(dst_format) != gl_format_is_srgb(src_format) {
        return false;
    }
    if standard.is_gles() {
        if (dst_format == GrGLFormat::Bgra8 || src_format == GrGLFormat::Bgra8) && !allow_bgra8_copy
        {
            return false;
        }
        if (gl_format_is_srgb(dst_format) || gl_format_is_srgb(src_format)) && !allow_srgb_copy {
            return false;
        }
        let dst_channels = gl_format_channels(dst_format);
        let src_channels = gl_format_channels(src_format);
        if dst_channels == 0 || src_channels == 0 {
            return false;
        }
        if (dst_channels & src_channels) != src_channels {
            if dst_channels == GRAY_CHANNEL_FLAG || dst_channels == GRAY_ALPHA_CHANNEL_FLAGS {
                if src_channels == ALPHA_CHANNEL_FLAG {
                    return false;
                }
            } else {
                return false;
            }
        }
    }
    if dst_has_msaa_rb || src_has_msaa_rb {
        return false;
    }
    let Some(dst_tt) = dst_tex_type else {
        return false;
    };
    src_can_be_fbo_attachment
        && src_tex_type != Some(GrTextureType::External)
        && dst_tt != GrTextureType::External
}

/// Mirrors `GrGLCaps::canCopyAsBlit`.
#[allow(clippy::too_many_arguments)]
pub fn can_copy_as_blit(
    blit_flags: u32,
    use_draw_instead_of_all_rt_writes: bool,
    dst_format: GrGLFormat,
    dst_can_be_fbo: bool,
    dst_sample_cnt: i32,
    dst_tex_type: Option<GrTextureType>,
    src_format: GrGLFormat,
    src_can_be_fbo: bool,
    src_sample_cnt: i32,
    src_tex_type: Option<GrTextureType>,
    src_bounds: [f32; 4], // l, t, r, b
    src_bounds_exact: bool,
    src_rect: [i32; 4], // l, t, r, b
    dst_rect: [i32; 4], // l, t, r, b
) -> bool {
    if !dst_can_be_fbo || !src_can_be_fbo {
        return false;
    }
    if dst_tex_type == Some(GrTextureType::External) || src_tex_type == Some(GrTextureType::External)
    {
        return false;
    }
    if (blit_flags & BLIT_NO_SUPPORT) != 0 {
        return false;
    }
    if dst_sample_cnt > 1 && dst_sample_cnt != src_sample_cnt {
        return false;
    }
    let src_w = src_rect[2] - src_rect[0];
    let src_h = src_rect[3] - src_rect[1];
    let dst_w = dst_rect[2] - dst_rect[0];
    let dst_h = dst_rect[3] - dst_rect[1];
    if src_w != dst_w || src_h != dst_h {
        if (blit_flags & BLIT_NO_SCALING_OR_MIRRORING) != 0
            || use_draw_instead_of_all_rt_writes
            || src_sample_cnt > 1
        {
            return false;
        }
    }
    if (blit_flags & BLIT_RESOLVE_MUST_BE_FULL) != 0 && src_sample_cnt > 1 {
        if dst_sample_cnt == 1 {
            return false;
        }
        let sr = [
            src_rect[0] as f32,
            src_rect[1] as f32,
            src_rect[2] as f32,
            src_rect[3] as f32,
        ];
        if sr != src_bounds || !src_bounds_exact {
            return false;
        }
    }
    if (blit_flags & BLIT_NO_MSAA_DST) != 0 && dst_sample_cnt > 1 {
        return false;
    }
    if (blit_flags & BLIT_NO_FORMAT_CONVERSION) != 0 {
        if src_format != dst_format {
            return false;
        }
    } else if (blit_flags & BLIT_NO_FORMAT_CONVERSION_FOR_MSAA_SRC) != 0
        && src_sample_cnt > 1
        && src_format != dst_format
    {
        return false;
    }
    if (blit_flags & BLIT_RECTS_MUST_MATCH_FOR_MSAA_SRC) != 0
        && src_sample_cnt > 1
        && dst_rect != src_rect
    {
        return false;
    }
    true
}

/// Mirrors `GrGLCaps::canCopyAsDraw`.
#[inline]
pub const fn can_copy_as_draw(
    dst_is_renderable_1x: bool,
    src_is_texturable: bool,
    disable_scaling_copy_as_draws: bool,
    scaling_copy: bool,
) -> bool {
    dst_is_renderable_1x && src_is_texturable && !(disable_scaling_copy_as_draws && scaling_copy)
}

/// Mirrors `GrCaps::DstCopyRestrictions` fields returned by `GrGLCaps::getDstCopyRestrictions`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct DstCopyRestrictionsResult {
    pub rects_must_match: bool,
    pub must_copy_whole_src: bool,
}

/// Mirrors `GrGLCaps::getDstCopyRestrictions`.
#[allow(clippy::too_many_arguments)]
pub const fn get_dst_copy_restrictions(
    src_is_texture: bool,
    src_format_renderable_for_ct: bool,
    src_tex_type: GrTextureType,
    src_num_samples: i32,
    src_format: GrGLFormat,
    src_can_be_fbo: bool,
    uses_msaa_render_buffers: bool,
    blit_flags: u32,
) -> DstCopyRestrictionsResult {
    if src_is_texture && !src_format_renderable_for_ct {
        return DstCopyRestrictionsResult {
            rects_must_match: false,
            must_copy_whole_src: false,
        };
    }
    if src_is_texture && matches!(src_tex_type, GrTextureType::External) {
        return DstCopyRestrictionsResult {
            rects_must_match: false,
            must_copy_whole_src: false,
        };
    }

    let blit_restrictions = if src_num_samples > 1 && (blit_flags & BLIT_RESOLVE_MUST_BE_FULL) != 0
    {
        DstCopyRestrictionsResult {
            rects_must_match: true,
            must_copy_whole_src: true,
        }
    } else if src_num_samples > 1 && (blit_flags & BLIT_RECTS_MUST_MATCH_FOR_MSAA_SRC) != 0 {
        DstCopyRestrictionsResult {
            rects_must_match: true,
            must_copy_whole_src: false,
        }
    } else {
        DstCopyRestrictionsResult {
            rects_must_match: false,
            must_copy_whole_src: false,
        }
    };

    if matches!(src_format, GrGLFormat::Bgra8) {
        if src_can_be_fbo {
            return blit_restrictions;
        }
        return DstCopyRestrictionsResult {
            rects_must_match: false,
            must_copy_whole_src: false,
        };
    }

    let src_is_msaa_rb = src_num_samples > 1 && uses_msaa_render_buffers;
    if src_is_msaa_rb {
        if src_can_be_fbo {
            return blit_restrictions;
        }
        return DstCopyRestrictionsResult {
            rects_must_match: false,
            must_copy_whole_src: false,
        };
    }

    DstCopyRestrictionsResult {
        rects_must_match: false,
        must_copy_whole_src: false,
    }
}

// ============================================================================
// Surface Read/Write Support & Format Queries
// ============================================================================

/// Mirrors `GrGLCaps::onSurfaceSupportsWritePixels`.
#[inline]
pub const fn surface_supports_write_pixels(
    disallow_tex_sub_image_ever_bound_to_fbo: bool,
    use_draw_instead_of_all_rt_writes: bool,
    uses_msaa_render_buffers: bool,
    is_texture: bool,
    has_base_level_been_bound_to_fbo: bool,
    is_render_target: bool,
    rt_num_samples: i32,
) -> bool {
    if disallow_tex_sub_image_ever_bound_to_fbo && is_texture && has_base_level_been_bound_to_fbo {
        return false;
    }
    if is_render_target {
        if use_draw_instead_of_all_rt_writes {
            return false;
        }
        if rt_num_samples > 1 && uses_msaa_render_buffers {
            return false;
        }
        return is_texture;
    }
    true
}

/// Mirrors `GrGLCaps::surfaceSupportsReadPixels`.
#[inline]
pub const fn surface_supports_read_pixels(
    is_protected: bool,
    is_texture: bool,
    tex_target: u32,
    tex_format: GrGLFormat,
    is_render_target: bool,
    rt_num_samples: i32,
    rt_as_texture: bool,
) -> u32 {
    if is_protected {
        return SURFACE_READ_UNSUPPORTED;
    }
    if is_texture {
        if tex_target == crate::gl_constants::GR_GL_TEXTURE_EXTERNAL
            || gl_format_is_compressed(tex_format)
        {
            return SURFACE_READ_COPY_TO_TEXTURE_2D;
        }
    } else if is_render_target && rt_num_samples > 1 && !rt_as_texture {
        return SURFACE_READ_COPY_TO_TEXTURE_2D;
    }
    SURFACE_READ_SUPPORTED
}

/// Mirrors `GrGLCaps::onSupportedReadPixelsColorType` when format is compressed.
#[inline]
pub const fn compressed_read_pixels_color_type(compression: TextureCompressionType) -> GrColorType {
    if compression.is_opaque() {
        GrColorType::Rgb888x
    } else {
        GrColorType::Rgba8888
    }
}

/// Mirrors `GrGLCaps::onSupportedReadPixelsColorType` for uncompressed formats over a single
/// format's `ExternalIOFormats` entries matching `srcColorType`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct SupportedReadWriteResult {
    pub color_type: u32,
    pub offset_alignment_for_transfer_buffer: usize,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct ExternalIoEntry {
    pub color_type: u32,
    pub external_type: u32,
    pub external_tex_image_format: u32,
    pub external_read_format: u32,
    pub requires_implementation_read_query: bool,
}

/// Mirrors `GrGLCaps::onSupportedReadPixelsColorType` inner loop.
pub fn resolve_supported_read_pixels(
    format_flags: u32,
    have_queried_impl_read: bool,
    pad_rg88_transfer_alignment: bool,
    dst_color_type: u32,
    entries: &[ExternalIoEntry],
) -> SupportedReadWriteResult {
    let mut fallback = SupportedReadWriteResult {
        color_type: GrColorType::Unknown as u32,
        offset_alignment_for_transfer_buffer: 0,
    };
    for io in entries {
        if io.external_read_format != 0
            && (have_queried_impl_read || !io.requires_implementation_read_query)
        {
            let mut align = 0usize;
            if (format_flags & FORMAT_FLAG_TRANSFERS) != 0 {
                align = offset_alignment_for_transfer_buffer(io.external_type);
                if dst_color_type == GrColorType::Rg88 as u32 && pad_rg88_transfer_alignment {
                    align = 2;
                }
            }
            if io.color_type == dst_color_type {
                return SupportedReadWriteResult {
                    color_type: dst_color_type,
                    offset_alignment_for_transfer_buffer: align,
                };
            }
            if fallback.color_type == GrColorType::Unknown as u32 {
                fallback = SupportedReadWriteResult {
                    color_type: io.color_type,
                    offset_alignment_for_transfer_buffer: align,
                };
            }
        }
    }
    fallback
}

/// Mirrors `GrGLCaps::supportedWritePixelsColorType` inner loop.
pub fn resolve_supported_write_pixels(
    format_flags: u32,
    src_color_type: u32,
    entries: &[ExternalIoEntry],
) -> SupportedReadWriteResult {
    let align = if (format_flags & FORMAT_FLAG_TRANSFERS) != 0 {
        1
    } else {
        0
    };
    let mut fallback_ct = GrColorType::Unknown as u32;
    for io in entries {
        if io.external_tex_image_format != 0 {
            if io.color_type == src_color_type {
                return SupportedReadWriteResult {
                    color_type: src_color_type,
                    offset_alignment_for_transfer_buffer: align,
                };
            }
            if fallback_ct == GrColorType::Unknown as u32 {
                fallback_ct = io.color_type;
            }
        }
    }
    SupportedReadWriteResult {
        color_type: fallback_ct,
        offset_alignment_for_transfer_buffer: align,
    }
}

/// Mirrors `GrGLCaps::getBackendFormatFromCompressionType`. Returns GL enum (0 if none).
#[inline]
pub const fn gl_enum_from_compression_type(
    compression: TextureCompressionType,
    etc2_texturable: bool,
    etc1_texturable: bool,
    bc1_rgb_texturable: bool,
    bc1_rgba_texturable: bool,
) -> u32 {
    match compression {
        TextureCompressionType::None => 0,
        TextureCompressionType::Etc2Rgb8Unorm => {
            if etc2_texturable {
                GR_GL_COMPRESSED_RGB8_ETC2
            } else if etc1_texturable {
                GR_GL_COMPRESSED_ETC1_RGB8
            } else {
                0
            }
        }
        TextureCompressionType::Bc1Rgb8Unorm => {
            if bc1_rgb_texturable {
                GR_GL_COMPRESSED_RGB_S3TC_DXT1_EXT
            } else {
                0
            }
        }
        TextureCompressionType::Bc1Rgba8Unorm => {
            if bc1_rgba_texturable {
                GR_GL_COMPRESSED_RGBA_S3TC_DXT1_EXT
            } else {
                0
            }
        }
    }
}

/// Mirrors `GrGLCaps::onGetDstSampleFlagsForProxy`.
#[inline]
pub const fn dst_sample_flags_for_proxy(is_texture_proxy: bool) -> u32 {
    if is_texture_proxy {
        GR_DST_SAMPLE_FLAG_REQUIRES_TEXTURE_BARRIER
    } else {
        GR_DST_SAMPLE_FLAG_NONE
    }
}

/// Mirrors `GrGLCaps::maxStencilBytesPerBlock`.
pub fn max_stencil_bytes_per_block(stencil_formats: &[u32]) -> usize {
    let mut max_bytes = 0usize;
    for &raw in stencil_formats {
        let b = gl_format_bytes_per_block(GrGLFormat::from_u32(raw));
        if b > max_bytes {
            max_bytes = b;
        }
    }
    max_bytes
}

// ============================================================================
// Testing Combinations (GrGLCaps::getTestingCombinations)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct TestingCombination {
    pub color_type: u32,
    pub gl_format_enum: u32,
    pub gl_target_enum: u32,
}

/// Mirrors `GrGLCaps::getTestingCombinations`.
pub fn get_testing_combinations(
    standard: GrGLStandard,
    rectangle_texture_support: bool,
) -> Vec<TestingCombination> {
    const BASE: &[(GrColorType, u32)] = &[
        (GrColorType::Alpha8, GR_GL_ALPHA8),
        (GrColorType::Alpha8, GR_GL_R8),
        (GrColorType::Bgr565, GR_GL_RGB565),
        (GrColorType::Abgr4444, GR_GL_RGBA4),
        (GrColorType::Rgba8888, GR_GL_RGBA8),
        (GrColorType::Rgba8888Srgb, GR_GL_SRGB8_ALPHA8),
        (GrColorType::Rgb888x, GR_GL_RGBA8),
        (GrColorType::Rgb888x, GR_GL_BGRA8),
        (GrColorType::Rgb888x, GR_GL_RGB8),
        (GrColorType::Rgb888x, GR_GL_COMPRESSED_RGB8_ETC2),
        (GrColorType::Rgb888x, GR_GL_COMPRESSED_ETC1_RGB8),
        (GrColorType::Rgb888x, GR_GL_COMPRESSED_RGB_S3TC_DXT1_EXT),
        (GrColorType::Rgba8888, GR_GL_COMPRESSED_RGBA_S3TC_DXT1_EXT),
        (GrColorType::R8, GR_GL_R8),
        (GrColorType::Rg88, GR_GL_RG8),
        (GrColorType::Rgba1010102, GR_GL_RGB10_A2),
        (GrColorType::Rgb101010x, GR_GL_RGB10_A2),
        (GrColorType::Gray8, GR_GL_LUMINANCE8),
        (GrColorType::Gray8, GR_GL_R8),
        (GrColorType::GrayAlpha88, GR_GL_LUMINANCE8_ALPHA8),
        (GrColorType::AlphaF16, GR_GL_R16F),
        (GrColorType::AlphaF16, GR_GL_LUMINANCE16F),
        (GrColorType::RF16, GR_GL_R16F),
        (GrColorType::RF16, GR_GL_LUMINANCE16F),
        (GrColorType::RgbaF16, GR_GL_RGBA16F),
        (GrColorType::RgbaF16Clamped, GR_GL_RGBA16F),
        (GrColorType::RgbF16F16F16x, GR_GL_RGBA16F),
        (GrColorType::Alpha16, GR_GL_R16),
        (GrColorType::R16, GR_GL_R16),
        (GrColorType::Rg1616, GR_GL_RG16),
        (GrColorType::Rgba16161616, GR_GL_RGBA16),
        (GrColorType::RgF16, GR_GL_RG16F),
    ];

    let mut combos = Vec::with_capacity(if rectangle_texture_support { 72 } else { 36 });
    for &(ct, fmt) in BASE {
        combos.push(TestingCombination {
            color_type: ct as u32,
            gl_format_enum: fmt,
            gl_target_enum: GR_GL_TEXTURE_2D,
        });
    }

    if standard.is_gl() {
        combos.push(TestingCombination {
            color_type: GrColorType::Bgra8888 as u32,
            gl_format_enum: GR_GL_RGBA8,
            gl_target_enum: GR_GL_TEXTURE_2D,
        });
        combos.push(TestingCombination {
            color_type: GrColorType::Bgr888x as u32,
            gl_format_enum: GR_GL_RGBA8,
            gl_target_enum: GR_GL_TEXTURE_2D,
        });
        combos.push(TestingCombination {
            color_type: GrColorType::Bgra1010102 as u32,
            gl_format_enum: GR_GL_RGB10_A2,
            gl_target_enum: GR_GL_TEXTURE_2D,
        });
    } else {
        combos.push(TestingCombination {
            color_type: GrColorType::Bgra8888 as u32,
            gl_format_enum: GR_GL_BGRA8,
            gl_target_enum: GR_GL_TEXTURE_2D,
        });
        combos.push(TestingCombination {
            color_type: GrColorType::Bgr888x as u32,
            gl_format_enum: GR_GL_BGRA8,
            gl_target_enum: GR_GL_TEXTURE_2D,
        });
    }

    if rectangle_texture_support {
        let count_2d = combos.len();
        for i in 0..count_2d {
            let c = combos[i];
            combos.push(TestingCombination {
                color_type: c.color_type,
                gl_format_enum: c.gl_format_enum,
                gl_target_enum: GR_GL_TEXTURE_RECTANGLE,
            });
        }
    }

    combos
}

// ============================================================================
// JSON Dump Name Helpers (GrGLCaps::onDumpJSON)
// ============================================================================

#[inline]
pub const fn multi_draw_type_name_nul(t: u32) -> &'static [u8] {
    match t {
        MULTI_DRAW_NONE => b"kNone\0",
        // Exact match to GrGLCaps.cpp lines 1282-1283
        MULTI_DRAW_INDIRECT | MULTI_DRAW_ANGLE_OR_WEBGL => b"kMultiDrawIndirect\0",
        _ => b"kNone\0",
    }
}

#[inline]
pub const fn msfbo_type_name_nul(t: u32) -> &'static [u8] {
    match t {
        MSFBO_NONE => b"None\0",
        MSFBO_STANDARD => b"Standard\0",
        MSFBO_ES_APPLE => b"Apple\0",
        MSFBO_ES_IMG_MS_TO_TEXTURE => b"IMG MS To Texture\0",
        MSFBO_ES_EXT_MS_TO_TEXTURE => b"EXT MS To Texture\0",
        _ => b"None\0",
    }
}

#[inline]
pub const fn invalidate_fb_type_name_nul(t: u32) -> &'static [u8] {
    match t {
        INVALIDATE_FB_NONE => b"None\0",
        INVALIDATE_FB_DISCARD => b"Discard\0",
        INVALIDATE_FB_INVALIDATE => b"Invalidate\0",
        _ => b"None\0",
    }
}

#[inline]
pub const fn invalidate_buffer_type_name_nul(t: u32) -> &'static [u8] {
    match t {
        INVALIDATE_BUFFER_NONE => b"None\0",
        INVALIDATE_BUFFER_NULL_DATA => b"Null data hint\0",
        INVALIDATE_BUFFER_INVALIDATE => b"Invalidate\0",
        _ => b"None\0",
    }
}

#[inline]
pub const fn map_buffer_type_name_nul(t: u32) -> &'static [u8] {
    match t {
        MAP_BUFFER_NONE => b"None\0",
        MAP_BUFFER_MAP_BUFFER => b"MapBuffer\0",
        MAP_BUFFER_MAP_BUFFER_RANGE => b"MapBufferRange\0",
        MAP_BUFFER_CHROMIUM => b"Chromium\0",
        _ => b"None\0",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_glsl_version_decl_strings() {
        assert_eq!(
            get_glsl_version_decl_string(GrGLStandard::Gl, GlslGeneration::G420, true),
            "#version 420\n"
        );
        assert_eq!(
            get_glsl_version_decl_string(GrGLStandard::Gl, GlslGeneration::G420, false),
            "#version 420 compatibility\n"
        );
        assert_eq!(
            get_glsl_version_decl_string(GrGLStandard::Gles, GlslGeneration::G300ES, false),
            "#version 300 es\n"
        );
        assert_eq!(
            get_glsl_version_decl_string(GrGLStandard::WebGl, GlslGeneration::G100ES, false),
            "#version 100\n"
        );
    }

    #[test]
    fn test_resolve_desktop_gl46_nvidia_caps() {
        let mut inp = GlCapsInitInput::default();
        inp.driver_info.standard = GrGLStandard::Gl;
        inp.driver_info.version = gl_ver(4, 6);
        inp.driver_info.vendor = GrGLVendor::Nvidia;
        inp.driver_info.driver = GrGLDriver::Nvidia;
        inp.driver_info.driver_version = gl_driver_ver(535, 129, 0);
        inp.glsl_generation = GlslGeneration::G420 as u32;
        inp.max_fragment_uniform_raw = 4096;
        inp.context_profile_mask = GR_GL_CONTEXT_CORE_PROFILE_BIT;
        inp.max_texture_image_units = 64;
        inp.num_program_binary_formats = 1;

        let exts = [
            "GL_ARB_texture_storage",
            "GL_NV_blend_equation_advanced_coherent",
        ];
        let res = resolve_gl_caps(&inp, |e| exts.contains(&e));

        assert!(res.is_core_profile);
        assert_eq!(res.max_fragment_uniform_vectors, 1024);
        assert_eq!(res.sc_max_fragment_samplers, 32);
        assert!(res.vertex_array_object_support);
        assert!(res.texture_barrier_support);
        assert!(res.clear_texture_support);
        assert!(res.program_binary_support);
        assert_eq!(res.ms_fbo_type, MSFBO_STANDARD);
        assert_eq!(res.blend_equation_support, GR_CAPS_BLEND_EQUATION_ADVANCED_COHERENT);
        assert_eq!(res.stencil_format_count, 3);
        assert_eq!(
            res.color_type_to_format[GrColorType::Rgba8888 as usize],
            GrGLFormat::Rgba8 as u32
        );
        assert_eq!(
            res.color_type_to_format[GrColorType::Bgra8888 as usize],
            GrGLFormat::Rgba8 as u32
        );
        assert_eq!(
            res.color_type_to_format[GrColorType::Alpha8 as usize],
            GrGLFormat::R8 as u32
        );
    }

    #[test]
    fn test_resolve_gles32_mali_workarounds() {
        let mut inp = GlCapsInitInput::default();
        inp.driver_info.standard = GrGLStandard::Gles;
        inp.driver_info.version = gl_ver(3, 2);
        inp.driver_info.vendor = GrGLVendor::Arm;
        inp.driver_info.renderer = GrGLRenderer::MaliG;
        inp.driver_info.driver = GrGLDriver::Arm;
        inp.driver_info.driver_version = gl_driver_ver(1, 16, 0);
        inp.glsl_generation = GlslGeneration::G320Es as u32;
        inp.max_renderbuffer_size = 8192;

        let exts = [
            "GL_EXT_texture_filter_anisotropic",
            "GL_EXT_multisampled_render_to_texture",
            "GL_ARM_shader_framebuffer_fetch",
        ];
        let res = resolve_gl_caps(&inp, |e| exts.contains(&e));

        assert!(res.use_primitive_restart);
        assert!(res.prefer_fullscreen_clears);
        assert_eq!(res.max_preferred_render_target_size, 4096);
        assert!(!res.reuse_scratch_textures);
        assert!(!res.aniso_support); // disabled for Mali-G < 1.19
        assert!(res.bind_texture0_when_changing_texture_fbo_multisample_count);
        assert_eq!(res.ms_fbo_type, MSFBO_ES_EXT_MS_TO_TEXTURE);
        assert!(res.msaa_resolves_automatically);
        assert!(res.sc_fb_fetch_support);
        assert!(res.sc_dst_read_in_shader_support);
        assert!(res.fb_fetch_requires_enable_per_sample);
    }

    #[test]
    fn test_sample_counts_and_copy_rules() {
        let sc = compute_format_sample_counts(
            FORMAT_FLAG_FBO_COLOR_ATTACHMENT | FORMAT_FLAG_FBO_COLOR_ATTACHMENT_WITH_MSAA,
            true,
            MSFBO_STANDARD,
            8,
            false,
            &[8, 4, 2, 1],
        );
        assert_eq!(sc, vec![1, 2, 4, 8]);
        assert_eq!(get_render_target_sample_count(3, &sc, false), 4);
        assert_eq!(get_render_target_sample_count(8, &sc, true), 4);
        assert_eq!(max_render_target_sample_count(&sc, true), 4);
        assert_eq!(max_render_target_sample_count(&sc, false), 8);

        assert!(can_copy_as_blit(
            0,
            false,
            GrGLFormat::Rgba8,
            true,
            1,
            Some(GrTextureType::Texture2D),
            GrGLFormat::Rgba8,
            true,
            1,
            Some(GrTextureType::Texture2D),
            [0.0, 0.0, 100.0, 100.0],
            true,
            [0, 0, 50, 50],
            [0, 0, 50, 50],
        ));
        assert!(!can_copy_as_blit(
            BLIT_NO_SUPPORT,
            false,
            GrGLFormat::Rgba8,
            true,
            1,
            None,
            GrGLFormat::Rgba8,
            true,
            1,
            None,
            [0.0, 0.0, 10.0, 10.0],
            true,
            [0, 0, 10, 10],
            [0, 0, 10, 10],
        ));
    }

    #[test]
    fn test_testing_combinations_and_offset_alignment() {
        assert_eq!(offset_alignment_for_transfer_buffer(GR_GL_UNSIGNED_BYTE), 1);
        assert_eq!(offset_alignment_for_transfer_buffer(GR_GL_HALF_FLOAT), 2);
        assert_eq!(offset_alignment_for_transfer_buffer(GR_GL_FLOAT), 4);
        assert_eq!(offset_alignment_for_transfer_buffer(0), 0);

        let gl_combos = get_testing_combinations(GrGLStandard::Gl, false);
        assert_eq!(gl_combos.len(), 35);
        let gl_rect_combos = get_testing_combinations(GrGLStandard::Gl, true);
        assert_eq!(gl_rect_combos.len(), 70);
        let es_combos = get_testing_combinations(GrGLStandard::Gles, false);
        assert_eq!(es_combos.len(), 34);
    }
}
