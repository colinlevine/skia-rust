//! Safe Rust port of `src/gpu/ganesh/GrCaps.cpp`.

use crate::driver_bug_workarounds::GrDriverBugWorkarounds;
use crate::shader_caps::JsonFieldValue;
use crate::types::{
    GrColorType, GrTextureType, TextureCompressionType, ALPHA_CHANNEL_FLAG, GRAY_CHANNEL_FLAG,
    RGBA_CHANNEL_FLAGS, RGB_CHANNEL_FLAGS,
};
use skia_rs_gpu_shared::swizzle::Swizzle;

/// Matches `GrWindowRectangles::kMaxWindows`.
pub const MAX_WINDOW_RECTANGLES: i32 = 8;

/// Matches `GrCaps::BlendEquationSupport`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum BlendEquationSupport {
    Basic = 0,
    Advanced = 1,
    AdvancedCoherent = 2,
}

impl BlendEquationSupport {
    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::Basic),
            1 => Some(Self::Advanced),
            2 => Some(Self::AdvancedCoherent),
            _ => None,
        }
    }

    pub const fn to_str(self) -> &'static str {
        match self {
            Self::Basic => "Basic",
            Self::Advanced => "Advanced",
            Self::AdvancedCoherent => "Advanced Coherent",
        }
    }

    pub const fn has_advanced(self) -> bool {
        !matches!(self, Self::Basic)
    }
}

/// Matches `GrCaps::MapFlags`.
pub const MAP_FLAG_NONE: u32 = 0x0;
pub const MAP_FLAG_CAN_MAP: u32 = 0x1;
pub const MAP_FLAG_SUBSET: u32 = 0x2;
pub const MAP_FLAG_ASYNC_READ: u32 = 0x4;

/// Matches `GrContextOptions::Enable`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ContextEnable {
    No = 0,
    Yes = 1,
    Default = 2,
}

impl ContextEnable {
    pub const fn from_u32(v: u32) -> Self {
        match v {
            0 => Self::No,
            1 => Self::Yes,
            _ => Self::Default,
        }
    }
}

/// Exact port of `map_flags_to_string` in `GrCaps.cpp`.
pub fn map_flags_to_string(flags: u32) -> String {
    if flags == MAP_FLAG_NONE {
        return "none".to_string();
    }
    let mut s = String::from("can_map");
    if (flags & MAP_FLAG_SUBSET) != 0 {
        s.push_str(" partial");
    } else {
        s.push_str(" full");
    }
    if (flags & MAP_FLAG_ASYNC_READ) != 0 {
        s.push_str(" async_read");
    } else {
        s.push_str(" sync_read");
    }
    s
}

/// Checked power-of-two ceiling matching `SkSafeMath::ceilPow2`.
#[inline]
fn checked_ceil_pow2(x: usize) -> Option<usize> {
    if x == 0 {
        return Some(1);
    }
    x.checked_next_power_of_two()
}

/// Exact port of `GrCaps::imageFootprintFitsInto32Bits`.
///
/// Accounts for both the color attachment and any multisampled stencil attachment,
/// rounding dimensions and texel stride up to powers of two and verifying the result
/// fits into `u32`.
pub fn image_footprint_fits_into_32_bits(
    width: i32,
    height: i32,
    format_bytes_per_block: usize,
    stencil_bpp: usize,
    actual_sample_cnt: i32,
) -> bool {
    let bytes_per_block = format_bytes_per_block.max(stencil_bpp);
    if width < 1 || height < 1 || bytes_per_block == 0 || actual_sample_cnt < 0 {
        return false;
    }

    let aligned_bpp = match checked_ceil_pow2(bytes_per_block) {
        Some(v) => v,
        None => return false,
    };
    let pot_w = match checked_ceil_pow2(width as usize) {
        Some(v) => v,
        None => return false,
    };
    let pot_h = match checked_ceil_pow2(height as usize) {
        Some(v) => v,
        None => return false,
    };
    let pot_pixels = match pot_w.checked_mul(pot_h) {
        Some(v) => v,
        None => return false,
    };
    let bytes_per_pixel_all_samples = match (actual_sample_cnt as usize).checked_mul(aligned_bpp) {
        Some(v) => v,
        None => return false,
    };
    let total_bytes = match bytes_per_pixel_all_samples.checked_mul(pot_pixels) {
        Some(v) => v,
        None => return false,
    };
    u32::try_from(total_bytes).is_ok()
}

/// Exact port of `GrCaps::getRenderTargetSampleCount(requested, format, dims)` after
/// the virtual `getRenderTargetSampleCount(requested, format)` returns `count`.
pub fn adjust_render_target_sample_count_for_dims(
    count: i32,
    enforce_32bit_footprint: bool,
    width: i32,
    height: i32,
    format_bytes_per_block: usize,
    stencil_bpp: usize,
) -> i32 {
    if count > 1
        && enforce_32bit_footprint
        && !image_footprint_fits_into_32_bits(
            width,
            height,
            format_bytes_per_block,
            stencil_bpp,
            count,
        )
    {
        return 0;
    }
    count
}

/// Exact port of `GrCaps::validateSurfaceParams` (taking the pre-queried virtual results).
#[allow(clippy::too_many_arguments)]
pub fn validate_surface_params(
    width: i32,
    height: i32,
    texture_type: GrTextureType,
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
    if texture_type != GrTextureType::None && !is_format_texturable {
        return false;
    }
    if mipped && !mipmap_support {
        return false;
    }
    if width < 1 || height < 1 {
        return false;
    }
    if renderable {
        if !is_format_renderable {
            return false;
        }
        if width > max_render_target_size || height > max_render_target_size {
            return false;
        }
        if rt_sample_count_for_dims == 0 {
            return false;
        }
    } else {
        if render_target_sample_cnt != 1 {
            return false;
        }
        if width > max_texture_size || height > max_texture_size {
            return false;
        }
    }
    true
}

/// Exact port of `GrCaps::supportedReadPixelsColorType` post-processing on `SupportedRead`.
pub fn adjust_supported_read_alignment(color_type: GrColorType, mut alignment: usize) -> usize {
    if color_type == GrColorType::Rgb888x {
        alignment = 0;
    }
    let channel_flags = color_type.channel_flags();
    if (channel_flags == RGBA_CHANNEL_FLAGS
        || channel_flags == RGB_CHANNEL_FLAGS
        || channel_flags == ALPHA_CHANNEL_FLAG
        || channel_flags == GRAY_CHANNEL_FLAG)
        && color_type.bytes_per_pixel() == 4
    {
        match alignment & 0b11 {
            0 => {}
            2 => alignment = alignment.wrapping_mul(2),
            _ => alignment = alignment.wrapping_mul(4),
        }
    }
    alignment
}

/// Exact port of the compressed-format check in `GrCaps::areColorTypeAndFormatCompatible`.
/// Returns `Some(result)` if the format is compressed, or `None` if caller must delegate to
/// `onAreColorTypeAndFormatCompatible`.
pub fn are_color_type_and_format_compatible_precheck(
    gr_ct: GrColorType,
    compression: TextureCompressionType,
) -> Option<bool> {
    if gr_ct == GrColorType::Unknown {
        return Some(false);
    }
    if compression != TextureCompressionType::None {
        let expected = if compression.is_opaque() {
            GrColorType::Rgb888x
        } else {
            GrColorType::Rgba8888
        };
        return Some(gr_ct == expected);
    }
    None
}

/// Exact port of the compressed-format check in `GrCaps::getReadSwizzle`.
/// Returns `Some(swizzle)` if the format is compressed (with `None` meaning delegate to virtual).
pub fn get_read_swizzle_precheck(
    color_type: GrColorType,
    compression: TextureCompressionType,
) -> Option<(bool, Swizzle)> {
    if compression != TextureCompressionType::None {
        if color_type == GrColorType::Rgb888x || color_type == GrColorType::Rgba8888 {
            return Some((true, Swizzle::RGBA()));
        }
        return Some((false, Swizzle::RGBA()));
    }
    None
}

/// Exact port of `GrCaps::canCopySurface` non-virtual checks.
#[allow(clippy::too_many_arguments)]
pub fn can_copy_surface_precheck(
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
    if dst_read_only || !formats_equal {
        return false;
    }
    // Mirrors SkIRect::MakeSize(w, h).contains(rect):
    // contains(r) is !r.isEmpty() && !self.isEmpty() && self.l <= r.l && self.t <= r.t && self.r >= r.r && self.b >= r.b
    let contains = |w: i32, h: i32, l: i32, t: i32, r: i32, b: i32| -> bool {
        w > 0 && h > 0 && l < r && t < b && 0 <= l && 0 <= t && w >= r && h >= b
    };
    contains(dst_w, dst_h, dst_l, dst_t, dst_r, dst_b)
        && contains(src_w, src_h, src_l, src_t, src_r, src_b)
}

/// Exact port of `color_type_fallback` in `GrCaps.cpp`.
pub const fn color_type_fallback(ct: GrColorType) -> GrColorType {
    match ct {
        GrColorType::Alpha8
        | GrColorType::Bgr565
        | GrColorType::Rgb565
        | GrColorType::Abgr4444
        | GrColorType::Bgra8888
        | GrColorType::Rgba1010102
        | GrColorType::Bgra1010102
        | GrColorType::RgbaF16
        | GrColorType::RgbaF16Clamped => GrColorType::Rgba8888,
        GrColorType::AlphaF16 => GrColorType::RgbaF16,
        GrColorType::Gray8
        | GrColorType::RgbF16F16F16x
        | GrColorType::Rgb101010x
        | GrColorType::Bgr888x => GrColorType::Rgb888x,
        _ => GrColorType::Unknown,
    }
}

/// Exact port of `GrCaps::getDstSampleFlagsForProxy` gate condition.
pub const fn can_query_dst_sample_flags(
    texture_barrier_support: bool,
    draw_uses_msaa: bool,
    msaa_resolves_automatically: bool,
) -> bool {
    texture_barrier_support && (!draw_uses_msaa || msaa_resolves_automatically)
}

/// Exact port of `GrCaps::supportsDynamicMSAA` non-virtual checks.
#[allow(clippy::too_many_arguments)]
pub fn supports_dynamic_msaa_precheck(
    proxy_num_samples: i32,
    internal_samples: i32,
    enforce_32bit_footprint: bool,
    backing_w: i32,
    backing_h: i32,
    format_bytes_per_block: usize,
    stencil_bpp: usize,
) -> bool {
    proxy_num_samples == 1
        && internal_samples > 1
        && (!enforce_32bit_footprint
            || image_footprint_fits_into_32_bits(
                backing_w,
                backing_h,
                format_bytes_per_block,
                stencil_bpp,
                internal_samples,
            ))
}

/// Options subset passed into `GrCaps::applyOptionsOverrides` / `GrCaps::finishInitialization`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct CapsApplyOptions {
    pub disable_driver_correctness_workarounds: bool,
    pub use_draw_instead_of_clear: ContextEnable,
    pub max_texture_size_override: i32,
    pub suppress_advanced_blend_equations: bool,
    pub clear_all_textures: bool,
    pub disallow_write_and_transfer_pixel_row_bytes: bool,
    pub suppress_mipmap_support: bool,
    pub internal_multisample_count: i32,
    pub avoid_stencil_buffers: bool,
    pub disable_tessellation_path_renderer: bool,
    pub driver_bug_workarounds: GrDriverBugWorkarounds,
}

/// Mutable state of `GrCaps` updated by `applyOptionsOverrides` and `finishInitialization`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct CapsOverrideState {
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
    pub blend_equation_support: BlendEquationSupport,
    pub should_initialize_textures: bool,
    pub write_pixels_row_bytes_support: bool,
    pub transfer_pixels_to_row_bytes_support: bool,
    pub mipmap_support: bool,
    pub max_window_rectangles: i32,
    pub internal_multisample_count: i32,
    pub driver_bug_workarounds: GrDriverBugWorkarounds,
}

/// Result of applying options overrides.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct CapsOverrideResult {
    /// True if all debug workaround assertions passed.
    pub workarounds_assert_ok: bool,
    /// True if `max_window_rectangles` exceeded `MAX_WINDOW_RECTANGLES` and was clamped.
    pub capped_window_rectangles: bool,
    /// Original hardware-advertised window rectangle count before capping.
    pub original_window_rectangles: i32,
}

impl CapsOverrideState {
    /// Step 1 of `finishInitialization`: polyfill indirect buffers if native indirect is missing.
    pub fn prepare_indirect_buffers(&mut self) {
        if !self.native_draw_indirect_support {
            self.use_client_side_indirect_buffers = true;
        }
    }

    /// Core body of `GrCaps::applyOptionsOverrides` (called after `fShaderCaps->applyOptionsOverrides`
    /// and `this->onApplyOptionsOverrides`).
    pub fn apply_options_overrides(
        &mut self,
        opts: &CapsApplyOptions,
        gpu_test_utils: bool,
    ) -> CapsOverrideResult {
        let workarounds_assert_ok = !opts.disable_driver_correctness_workarounds
            || (!self.disable_tessellation_path_renderer
                && !self.avoid_stencil_buffers
                && !self.avoid_write_pixels_fast_path
                && !self.native_draw_indexed_indirect_is_broken
                && self.adv_blend_eq_disable_flags == 0
                && !self.perform_color_clears_as_draws
                && !self.perform_stencil_clears_as_draws);

        match opts.use_draw_instead_of_clear {
            ContextEnable::No => {
                self.perform_color_clears_as_draws = false;
                self.perform_stencil_clears_as_draws = false;
            }
            ContextEnable::Yes => {
                self.perform_color_clears_as_draws = true;
                self.perform_stencil_clears_as_draws = true;
            }
            ContextEnable::Default => {}
        }

        self.max_texture_size = self.max_texture_size.min(opts.max_texture_size_override);

        if gpu_test_utils {
            if opts.suppress_advanced_blend_equations {
                self.blend_equation_support = BlendEquationSupport::Basic;
            }
            if opts.clear_all_textures {
                self.should_initialize_textures = true;
            }
            if opts.disallow_write_and_transfer_pixel_row_bytes {
                self.write_pixels_row_bytes_support = false;
                self.transfer_pixels_to_row_bytes_support = false;
            }
        }

        if opts.suppress_mipmap_support {
            self.mipmap_support = false;
        }

        let original_window_rectangles = self.max_window_rectangles;
        let capped_window_rectangles = self.max_window_rectangles > MAX_WINDOW_RECTANGLES;
        if capped_window_rectangles {
            self.max_window_rectangles = MAX_WINDOW_RECTANGLES;
        }

        self.internal_multisample_count = opts.internal_multisample_count;
        self.avoid_stencil_buffers = opts.avoid_stencil_buffers;
        self.driver_bug_workarounds.apply_overrides(&opts.driver_bug_workarounds);

        if opts.disable_tessellation_path_renderer {
            self.disable_tessellation_path_renderer = true;
        }

        CapsOverrideResult {
            workarounds_assert_ok,
            capped_window_rectangles,
            original_window_rectangles,
        }
    }

    /// Final size clamping in `GrCaps::finishInitialization`.
    pub fn clamp_render_target_sizes(&mut self) {
        self.max_render_target_size = self.max_render_target_size.min(self.max_texture_size);
        self.max_preferred_render_target_size =
            self.max_preferred_render_target_size.min(self.max_render_target_size);
    }
}

/// Snapshot of all fields dumped by `GrCaps::dumpJSON`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CapsDumpState {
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

impl CapsDumpState {
    pub fn dump_json_fields(&self) -> Vec<(&'static str, JsonFieldValue)> {
        use JsonFieldValue::*;
        let blend_eq =
            BlendEquationSupport::from_u32(self.blend_equation_support).unwrap_or(BlendEquationSupport::Basic);
        let mut out = vec![
            ("NPOT Texture Tile Support", Bool(self.npot_texture_tile_support)),
            ("MIP Map Support", Bool(self.mipmap_support)),
            ("Aniso Support", Bool(self.aniso_support)),
            ("Reuse Scratch Textures", Bool(self.reuse_scratch_textures)),
            ("Reuse Scratch Buffers", Bool(self.reuse_scratch_buffers)),
            ("Gpu Tracing Support", Bool(self.gpu_tracing_support)),
            ("Oversized Stencil Support", Bool(self.oversized_stencil_support)),
            ("Texture Barrier Support", Bool(self.texture_barrier_support)),
            ("Sample Locations Support", Bool(self.sample_locations_support)),
            ("Draw Instanced Support", Bool(self.draw_instanced_support)),
            ("Native Draw Indirect Support", Bool(self.native_draw_indirect_support)),
            ("Use client side indirect buffers", Bool(self.use_client_side_indirect_buffers)),
            ("Conservative Raster Support", Bool(self.conservative_raster_support)),
            ("Wireframe Support", Bool(self.wireframe_support)),
            ("MSAA Resolves Automatically", Bool(self.msaa_resolves_automatically)),
            ("Use primitive restart", Bool(self.use_primitive_restart)),
            ("Prefer client-side dynamic buffers", Bool(self.prefer_client_side_dynamic_buffers)),
            ("Prefer fullscreen clears", Bool(self.prefer_fullscreen_clears)),
            (
                "Discard stencil values after renderpass",
                Bool(self.discard_stencil_values_after_render_pass),
            ),
            ("Clears are faster than loads", Bool(self.clears_are_faster_than_loads)),
            (
                "Two-sided Stencil Refs And Masks Must Match",
                Bool(self.two_sided_stencil_refs_and_masks_must_match),
            ),
            ("Must clear buffer memory", Bool(self.must_clear_uploaded_buffer_data)),
            ("Should initialize textures", Bool(self.should_initialize_textures)),
            ("Buffers are initially zero", Bool(self.buffers_are_initially_zero)),
            ("Supports importing AHardwareBuffers", Bool(self.supports_ahardware_buffer_images)),
            ("Semaphore support", Bool(self.semaphore_support)),
            ("Backend Semaphore support", Bool(self.backend_semaphore_support)),
            (
                "FinishedProc async callback support",
                Bool(self.finished_proc_async_callback_support),
            ),
            ("Cross context texture support", Bool(self.cross_context_texture_support)),
            ("Half float vertex attribute support", Bool(self.half_float_vertex_attribute_support)),
            (
                "Specify GeometryProcessor textures as a dynamic state array",
                Bool(self.dynamic_state_array_geometry_processor_texture_support),
            ),
            ("Supports Protected content", Bool(self.supports_protected_content)),
            ("Use draws for partial clears", Bool(self.perform_partial_clears_as_draws)),
            ("Use draws for color clears", Bool(self.perform_color_clears_as_draws)),
            ("Avoid Large IndexBuffer Draws", Bool(self.avoid_large_index_buffer_draws)),
            ("Use draws for stencil clip clears", Bool(self.perform_stencil_clears_as_draws)),
            (
                "Supports transfers from buffers to textures",
                Bool(self.transfer_from_buffer_to_texture_support),
            ),
            (
                "Supports transfers from textures to buffers",
                Bool(self.transfer_from_surface_to_buffer_support),
            ),
            ("Write pixels row bytes support", Bool(self.write_pixels_row_bytes_support)),
            (
                "Transfer pixels to row bytes support",
                Bool(self.transfer_pixels_to_row_bytes_support),
            ),
            ("Read pixels row bytes support", Bool(self.read_pixels_row_bytes_support)),
            (
                "Disable TessellationPathRenderer current driver [workaround]",
                Bool(self.disable_tessellation_path_renderer),
            ),
            ("Clamp-to-border", Bool(self.clamp_to_border_support)),
            ("Prefer VRAM Use over flushes [workaround]", Bool(self.prefer_vram_use_over_flushes)),
            ("Avoid stencil buffers [workaround]", Bool(self.avoid_stencil_buffers)),
            ("Avoid writePixels fast path [workaround]", Bool(self.avoid_write_pixels_fast_path)),
            (
                "Native draw indexed indirect is broken [workaround]",
                Bool(self.native_draw_indexed_indirect_is_broken),
            ),
            ("Avoid DAG reordering [workaround]", Bool(self.avoid_reordering_render_tasks)),
            ("Avoid Dithering [workaround]", Bool(self.avoid_dithering)),
            ("Disable perspective SDF Text [workaround]", Bool(self.disable_perspective_sdf_text)),
        ];
        if blend_eq.has_advanced() {
            out.push(("Advanced Blend Equation Disable Flags", HexU32(self.adv_blend_eq_disable_flags)));
        }
        out.push(("Max Vertex Attributes", S32(self.max_vertex_attributes)));
        out.push(("Max Texture Size", S32(self.max_texture_size)));
        out.push(("Max Render Target Size", S32(self.max_render_target_size)));
        out.push(("Max Preferred Render Target Size", S32(self.max_preferred_render_target_size)));
        out.push(("Max Window Rectangles", S32(self.max_window_rectangles)));
        out.push(("Sample Count for Internal MSAA", S32(self.internal_multisample_count)));
        out.push(("Blend Equation Support", Str(blend_eq.to_str())));
        out.push(("Map Buffer Support", OwnedString(map_flags_to_string(self.map_buffer_flags))));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn footprint_32bit_math() {
        assert!(image_footprint_fits_into_32_bits(1024, 1024, 4, 0, 4));
        // 16384 * 16384 * 4 * 4 = 4 GiB -> overflows uint32_t!
        assert!(!image_footprint_fits_into_32_bits(16384, 16384, 4, 0, 4));
        // Stencil 4 B/px on R8 (1 B/px) raises bpp to 4:
        assert!(!image_footprint_fits_into_32_bits(16384, 16384, 1, 4, 4));
        assert!(!image_footprint_fits_into_32_bits(0, 10, 4, 0, 1));
    }

    #[test]
    fn supported_read_alignment_rules() {
        assert_eq!(adjust_supported_read_alignment(GrColorType::Rgb888x, 4), 0);
        assert_eq!(adjust_supported_read_alignment(GrColorType::Rgba8888, 1), 4);
        assert_eq!(adjust_supported_read_alignment(GrColorType::Rgba8888, 2), 4);
        assert_eq!(adjust_supported_read_alignment(GrColorType::Rgba8888, 4), 4);
        assert_eq!(adjust_supported_read_alignment(GrColorType::Rgba8888, 6), 12);
        assert_eq!(adjust_supported_read_alignment(GrColorType::Alpha8, 1), 1);
    }

    #[test]
    fn map_flags_formatting() {
        assert_eq!(map_flags_to_string(0), "none");
        assert_eq!(map_flags_to_string(MAP_FLAG_CAN_MAP), "can_map full sync_read");
        assert_eq!(
            map_flags_to_string(MAP_FLAG_CAN_MAP | MAP_FLAG_SUBSET | MAP_FLAG_ASYNC_READ),
            "can_map partial async_read"
        );
    }

    #[test]
    fn fallback_chain() {
        assert_eq!(color_type_fallback(GrColorType::AlphaF16), GrColorType::RgbaF16);
        assert_eq!(color_type_fallback(GrColorType::RgbaF16), GrColorType::Rgba8888);
        assert_eq!(color_type_fallback(GrColorType::Rgba8888), GrColorType::Unknown);
        assert_eq!(color_type_fallback(GrColorType::Gray8), GrColorType::Rgb888x);
        assert_eq!(color_type_fallback(GrColorType::Rgb888x), GrColorType::Unknown);
    }
}
