#![forbid(unsafe_code)]

//! Algorithmic logic ported from `SurfaceContext.cpp` and `SurfaceFillContext.cpp`.

use crate::compute_mipmap_level_count;
use skia_rs_geometry::{IRect, ISize};

/// Matches `SkAlphaType::kUnknown_SkAlphaType`.
pub const ALPHA_TYPE_UNKNOWN: i32 = 0;

/// Matches `GrSurfaceOrigin`: `kTopLeft_GrSurfaceOrigin = 0`, `kBottomLeft_GrSurfaceOrigin = 1`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SurfaceOrigin {
    TopLeft = 0,
    BottomLeft = 1,
}

/// Matches `SkSurface::RescaleMode`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum RescaleMode {
    Nearest = 0,
    Linear = 1,
    RepeatedLinear = 2,
    RepeatedCubic = 3,
}

/// Matches `GrBicubicEffect::Direction`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum BicubicDirection {
    XY = 0,
    X = 1,
    Y = 2,
}

/// Matches `SurfaceContext.cpp` `alpha_types_compatible`.
#[inline]
pub const fn alpha_types_compatible(src_alpha_type: i32, dst_alpha_type: i32) -> bool {
    (src_alpha_type == ALPHA_TYPE_UNKNOWN) == (dst_alpha_type == ALPHA_TYPE_UNKNOWN)
}

/// Read-pixels planning inputs.
#[derive(Copy, Clone, Debug)]
pub struct ReadPixelsPlanInput {
    pub unpremul: bool,
    pub premul: bool,
    pub need_color_conversion: bool,
    pub src_is_rgba_or_bgra8888: bool,
    pub dst_is_rgba_or_bgra8888: bool,
    pub has_texture_proxy: bool,
    pub default_rgba_renderable_valid: bool,
    pub src_is_compressed: bool,
    pub src_ct_renderable_valid: bool,
    pub origin: SurfaceOrigin,
    pub read_pixels_row_bytes_support: bool,
    pub dst_row_bytes: usize,
    pub dst_min_row_bytes: usize,
    pub dst_matches_supported_ct: bool,
    pub tmp_min_row_bytes: usize,
    pub dst_height: i32,
    pub src_height: i32,
    pub pt_y: i32,
}

/// Read-pixels planning outputs.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ReadPixelsPlan {
    pub eligible_canvas2d_fast_path: bool,
    pub use_rgba8888_for_temp: bool,
    pub flip: bool,
    pub make_tight: bool,
    pub convert: bool,
    pub tmp_alloc_size: usize,
    pub tmp_size_ok: bool,
    pub read_pt_y: i32,
}

/// Computes all readPixels planning decisions matching `SurfaceContext::readPixels`.
pub fn plan_read_pixels(input: &ReadPixelsPlanInput) -> ReadPixelsPlan {
    let eligible_canvas2d_fast_path = input.unpremul
        && !input.need_color_conversion
        && input.dst_is_rgba_or_bgra8888
        && input.has_texture_proxy
        && input.src_is_rgba_or_bgra8888
        && input.default_rgba_renderable_valid;

    let use_rgba8888_for_temp = eligible_canvas2d_fast_path
        || input.src_is_compressed
        || !input.src_ct_renderable_valid;

    let flip = input.origin == SurfaceOrigin::BottomLeft;
    let make_tight =
        !input.read_pixels_row_bytes_support && input.dst_row_bytes != input.dst_min_row_bytes;
    let convert = input.unpremul
        || input.premul
        || input.need_color_conversion
        || flip
        || make_tight
        || !input.dst_matches_supported_ct;

    let (tmp_alloc_size, tmp_size_ok) = if convert {
        if input.dst_height < 0 {
            (0, false)
        } else {
            match input.tmp_min_row_bytes.checked_mul(input.dst_height as usize) {
                Some(sz) => (sz, true),
                None => (0, false),
            }
        }
    } else {
        (0, true)
    };

    let read_pt_y = if convert && flip {
        input.src_height - input.pt_y - input.dst_height
    } else {
        input.pt_y
    };

    ReadPixelsPlan {
        eligible_canvas2d_fast_path,
        use_rgba8888_for_temp,
        flip,
        make_tight,
        convert,
        tmp_alloc_size,
        tmp_size_ok,
        read_pt_y,
    }
}

/// Validates mipmap level count, dimensions, and row-bytes alignment for multi-level `writePixels`.
pub fn validate_write_pixels_mip_levels(
    base_dims: ISize,
    level_dims: &[ISize],
    level_bpps: &[usize],
    level_row_bytes: &[usize],
) -> bool {
    let num_levels = level_dims.len();
    if num_levels == 0
        || level_bpps.len() != num_levels
        || level_row_bytes.len() != num_levels
    {
        return false;
    }
    let expected = compute_mipmap_level_count(base_dims.width, base_dims.height) + 1;
    if num_levels as i32 != expected {
        return false;
    }
    let mut dims = base_dims;
    for i in 0..num_levels {
        if dims != level_dims[i] {
            return false;
        }
        let bpp = level_bpps[i];
        if bpp == 0 || level_row_bytes[i] % bpp != 0 {
            return false;
        }
        dims = ISize {
            width: (dims.width / 2).max(1),
            height: (dims.height / 2).max(1),
        };
    }
    true
}

/// Write-pixels planning inputs.
#[derive(Copy, Clone, Debug)]
pub struct WritePixelsPlanInput {
    pub avoid_write_pixels_fast_path: bool,
    pub premul: bool,
    pub unpremul: bool,
    pub need_color_conversion: bool,
    pub src_is_rgba_or_bgra8888: bool,
    pub dst_is_rgba_or_bgra8888: bool,
    pub is_fill_context: bool,
    pub rgba_default_valid: bool,
    pub origin: SurfaceOrigin,
    pub src_matches_allowed_ct: bool,
    pub write_pixels_row_bytes_support: bool,
    pub dst_height: i32,
    pub src0_height: i32,
    pub pt_y: i32,
}

/// Write-pixels planning outputs.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct WritePixelsPlan {
    pub eligible_canvas2d_fast_path: bool,
    pub temp_origin: SurfaceOrigin,
    pub flip: bool,
    pub convert_all: bool,
    pub must_be_tight: bool,
    pub write_pt_y: i32,
}

/// Computes writePixels planning decisions matching `SurfaceContext::internalWritePixels`.
pub fn plan_write_pixels(input: &WritePixelsPlanInput) -> WritePixelsPlan {
    let eligible_canvas2d_fast_path = !input.avoid_write_pixels_fast_path
        && input.premul
        && !input.need_color_conversion
        && input.src_is_rgba_or_bgra8888
        && input.is_fill_context
        && input.dst_is_rgba_or_bgra8888
        && input.rgba_default_valid;

    let temp_origin = if input.is_fill_context {
        SurfaceOrigin::TopLeft
    } else {
        input.origin
    };

    let flip = input.origin == SurfaceOrigin::BottomLeft;
    let convert_all = input.premul
        || input.unpremul
        || input.need_color_conversion
        || flip
        || !input.src_matches_allowed_ct;
    let must_be_tight = !input.write_pixels_row_bytes_support;
    let write_pt_y = if flip {
        input.dst_height - input.pt_y - input.src0_height
    } else {
        input.pt_y
    };

    WritePixelsPlan {
        eligible_canvas2d_fast_path,
        temp_origin,
        flip,
        convert_all,
        must_be_tight,
        write_pt_y,
    }
}

/// Computes total temporary buffer byte size across all mip levels for `internalWritePixels`.
/// Returns `None` on arithmetic overflow.
pub fn compute_write_pixels_tmp_size(
    convert_all: bool,
    must_be_tight: bool,
    level_row_bytes: &[usize],
    level_min_row_bytes: &[usize],
    level_allowed_min_row_bytes: &[usize],
    level_heights: &[i32],
) -> Option<usize> {
    if !must_be_tight && !convert_all {
        return Some(0);
    }
    let n = level_row_bytes.len();
    if level_min_row_bytes.len() != n
        || level_allowed_min_row_bytes.len() != n
        || level_heights.len() != n
    {
        return None;
    }
    let mut tmp_size: usize = 0;
    for i in 0..n {
        if convert_all || (must_be_tight && level_row_bytes[i] != level_min_row_bytes[i]) {
            if level_heights[i] < 0 {
                return None;
            }
            let level_size = level_allowed_min_row_bytes[i].checked_mul(level_heights[i] as usize)?;
            tmp_size = tmp_size.checked_add(level_size)?;
        }
    }
    Some(tmp_size)
}

/// Checks if reading `src_channels` via `legal_read_channels` into `dst_channels` would lose channels.
/// Returns `true` if legal (no required channel is missing), `false` if channels are missing.
#[inline]
pub const fn read_channels_compatible(
    src_channels: u32,
    dst_channels: u32,
    legal_read_channels: u32,
) -> bool {
    ((!legal_read_channels & dst_channels) & src_channels) == 0
}

/// Computes whether `asyncRescaleAndReadPixels` needs an intermediate rescale pass.
#[inline]
pub const fn async_read_needs_rescale(
    src_size: ISize,
    dst_size: ISize,
    origin: SurfaceOrigin,
    src_alpha_type: i32,
    dst_alpha_type: i32,
    color_spaces_equal: bool,
) -> bool {
    src_size.width != dst_size.width
        || src_size.height != dst_size.height
        || origin as u8 == SurfaceOrigin::BottomLeft as u8
        || src_alpha_type != dst_alpha_type
        || !color_spaces_equal
}

/// Extracts the three 4x5 color matrices (Y, U, V placed into alpha row `[15..20]`) from `base_m`
/// (produced by `SkColorMatrix_RGB2YUV`).
pub fn extract_yuv420_plane_matrices(base_m: &[f32; 20]) -> ([f32; 20], [f32; 20], [f32; 20]) {
    let mut y_m = [0.0f32; 20];
    let mut u_m = [0.0f32; 20];
    let mut v_m = [0.0f32; 20];
    y_m[15..20].copy_from_slice(&base_m[0..5]);
    u_m[15..20].copy_from_slice(&base_m[5..10]);
    v_m[15..20].copy_from_slice(&base_m[10..15]);
    (y_m, u_m, v_m)
}

/// Checks whether a linear-filtered `copyScaled` on a non-functionally-exact proxy is safe.
/// Matches `SurfaceContext::copyScaled` approx-edge upscaling check.
#[inline]
pub const fn can_copy_scaled_linear_approx(
    src_rect: IRect,
    dst_rect: IRect,
    src_dims: ISize,
    backing_dims: ISize,
    use_safe_inset: bool,
) -> bool {
    let dst_w = dst_rect.right.wrapping_sub(dst_rect.left);
    let src_w = src_rect.right.wrapping_sub(src_rect.left);
    let dst_h = dst_rect.bottom.wrapping_sub(dst_rect.top);
    let src_h = src_rect.bottom.wrapping_sub(src_rect.top);

    let x_scale_cond = if use_safe_inset {
        dst_w >= src_w
    } else {
        dst_w > src_w
    };
    let y_scale_cond = if use_safe_inset {
        dst_h >= src_h
    } else {
        dst_h > src_h
    };

    let upscaling_x_at_approx_edge =
        x_scale_cond && src_rect.right == src_dims.width && src_rect.right < backing_dims.width;
    let upscaling_y_at_approx_edge =
        y_scale_cond && src_rect.bottom == src_dims.height && src_rect.bottom < backing_dims.height;

    !(upscaling_x_at_approx_edge || upscaling_y_at_approx_edge)
}

/// Output of one step of `SurfaceContext::rescaleInto`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct RescaleStepPlan {
    pub next_dims: ISize,
    pub is_final_step: bool,
    pub bicubic_dir: BicubicDirection,
}

/// Computes the next target dimensions and bicubic direction for one pass of `rescaleInto`.
pub fn compute_rescale_step(
    src_size: ISize,
    final_size: ISize,
    rescale_mode: RescaleMode,
) -> RescaleStepPlan {
    let mut next_dims = final_size;
    if rescale_mode != RescaleMode::Nearest && rescale_mode != RescaleMode::Linear {
        if src_size.width > final_size.width {
            next_dims.width = ((src_size.width + 1) / 2).max(final_size.width);
        } else if src_size.width < final_size.width {
            next_dims.width = (src_size.width * 2).min(final_size.width);
        }
        if src_size.height > final_size.height {
            next_dims.height = ((src_size.height + 1) / 2).max(final_size.height);
        } else if src_size.height < final_size.height {
            next_dims.height = (src_size.height * 2).min(final_size.height);
        }
    }

    let bicubic_dir = if next_dims.width == src_size.width {
        BicubicDirection::Y
    } else if next_dims.height == src_size.height {
        BicubicDirection::X
    } else {
        BicubicDirection::XY
    };

    RescaleStepPlan {
        next_dims,
        is_final_step: next_dims == final_size,
        bicubic_dir,
    }
}

/// Computes GCD of two `usize` values.
#[inline]
fn gcd_usize(mut a: usize, mut b: usize) -> usize {
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a
}

/// Overflow-safe LCM matching `SkSafeMath::lcm`.
#[inline]
fn checked_lcm_usize(a: usize, b: usize) -> Option<usize> {
    if a == 0 || b == 0 {
        return Some(0);
    }
    let g = gcd_usize(a, b);
    (a / g).checked_mul(b)
}

/// Overflow-safe non-pow2 align-up matching `SkSafeMath::alignUpNonPow2`.
#[inline]
fn checked_align_up_non_pow2(x: usize, alignment: usize) -> Option<usize> {
    if alignment == 0 {
        return None;
    }
    let rem = x % alignment;
    if rem == 0 {
        Some(x)
    } else {
        x.checked_add(alignment - rem)
    }
}

/// Transfer-pixels planning result matching `SurfaceContext::transferPixels`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct TransferPixelsPlan {
    pub valid: bool,
    pub row_bytes: usize,
    pub buffer_size: usize,
    pub src_rect: IRect,
    pub needs_converter: bool,
}

/// Plans buffer sizing, alignment, Y-flip, and pixel-converter requirement for `transferPixels`.
pub fn plan_transfer_pixels(
    rect: IRect,
    surface_height: i32,
    origin: SurfaceOrigin,
    bytes_per_pixel: usize,
    max_trans_alignment: usize,
    supported_ct_matches_dst: bool,
) -> TransferPixelsPlan {
    let invalid = TransferPixelsPlan {
        valid: false,
        row_bytes: 0,
        buffer_size: 0,
        src_rect: IRect::make_empty(),
        needs_converter: false,
    };

    let w = rect.width();
    let h = rect.height();
    if bytes_per_pixel == 0 || w < 0 || h < 0 {
        return invalid;
    }

    let raw_rb = match bytes_per_pixel.checked_mul(w as usize) {
        Some(v) => v,
        None => return invalid,
    };
    let alignment = match checked_lcm_usize(bytes_per_pixel, max_trans_alignment) {
        Some(v) if v > 0 => v,
        _ => return invalid,
    };
    let row_bytes = match checked_align_up_non_pow2(raw_rb, alignment) {
        Some(v) => v,
        None => return invalid,
    };
    let buffer_size = match row_bytes.checked_mul(h as usize) {
        Some(v) => v,
        None => return invalid,
    };

    let flip = origin == SurfaceOrigin::BottomLeft;
    let src_rect = if flip {
        IRect::make_ltrb(
            rect.left,
            surface_height - rect.bottom,
            rect.right,
            surface_height - rect.top,
        )
    } else {
        rect
    };

    TransferPixelsPlan {
        valid: true,
        row_bytes,
        buffer_size,
        src_rect,
        needs_converter: !supported_ct_matches_dst || flip,
    }
}

/// State machine for `SurfaceContext::AsyncReadPixelContext`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum AsyncSubmitStatus {
    Unsubmitted = 0,
    Success = 1,
    Failure = 2,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct AsyncReadState {
    pub submitted: AsyncSubmitStatus,
    pub finished: bool,
}

impl Default for AsyncReadState {
    fn default() -> Self {
        Self::new()
    }
}

impl AsyncReadState {
    pub const fn new() -> Self {
        Self {
            submitted: AsyncSubmitStatus::Unsubmitted,
            finished: false,
        }
    }

    /// Marks submission result; returns `true` if both submitted and finished have now fired.
    pub fn set_submitted(&mut self, all_transfers_succeeded: bool) -> bool {
        self.submitted = if all_transfers_succeeded {
            AsyncSubmitStatus::Success
        } else {
            AsyncSubmitStatus::Failure
        };
        self.ready()
    }

    /// Marks GPU finish; returns `true` if both submitted and finished have now fired.
    pub fn set_finished(&mut self) -> bool {
        self.finished = true;
        self.ready()
    }

    #[inline]
    pub const fn ready(&self) -> bool {
        self.finished && (self.submitted as u8 != AsyncSubmitStatus::Unsubmitted as u8)
    }

    #[inline]
    pub const fn succeeded(&self) -> bool {
        self.submitted as u8 == AsyncSubmitStatus::Success as u8
    }
}

/// Strategy produced for `SurfaceFillContext::internalClear`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SurfaceClearStrategy {
    /// Scissor was completely offscreen — do nothing.
    Skip = 0,
    /// Fullscreen clear can use the OpsTask load op directly.
    LoadOpClear = 1,
    /// Clear via a `FillRectOp` draw (and discard load op if fullscreen).
    DrawOp = 2,
    /// Clear via a native `ClearOp` (and discard load op if fullscreen).
    NativeClearOp = 3,
}

/// Inputs for `plan_surface_clear`.
#[derive(Copy, Clone, Debug)]
pub struct SurfaceClearInput {
    pub backing_dims: ISize,
    pub logical_dims: ISize,
    pub has_scissor: bool,
    pub scissor: IRect,
    pub upgrade_partial_to_full: bool,
    pub perform_color_clears_as_draws: bool,
    pub perform_partial_clears_as_draws: bool,
    pub prefer_fullscreen_clears: bool,
    pub should_initialize_textures: bool,
}

/// Result of `plan_surface_clear`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct SurfaceClearPlan {
    pub scissor_enabled: bool,
    pub scissor_rect: IRect,
    /// True if fullscreen clear (scissor disabled) — caller checks `resetForFullscreenClear`.
    pub is_fullscreen: bool,
    /// Strategy if fullscreen `resetForFullscreenClear` succeeds (`LoadOpClear` vs `DrawOp`).
    pub strategy_if_reset_ok: SurfaceClearStrategy,
    /// Strategy if partial or `resetForFullscreenClear` fails (`DrawOp` vs `NativeClearOp`).
    pub strategy_if_not_load_op: SurfaceClearStrategy,
}

/// Plans scissor state, relaxation, and clear strategy matching `SurfaceFillContext::internalClear`.
pub fn plan_surface_clear(input: &SurfaceClearInput) -> SurfaceClearPlan {
    let backing_rect = IRect::from_wh(input.backing_dims.width, input.backing_dims.height);
    let mut scissor_enabled = false;
    let mut scissor_rect = backing_rect;

    if input.has_scissor {
        let mut clipped = IRect::make_empty();
        if !clipped.intersect_pair(input.scissor, backing_rect) {
            return SurfaceClearPlan {
                scissor_enabled: false,
                scissor_rect: IRect::make_empty(),
                is_fullscreen: false,
                strategy_if_reset_ok: SurfaceClearStrategy::Skip,
                strategy_if_not_load_op: SurfaceClearStrategy::Skip,
            };
        }
        if clipped != backing_rect {
            scissor_enabled = true;
            scissor_rect = clipped;
        }
    }

    if scissor_enabled && !input.perform_color_clears_as_draws {
        if input.upgrade_partial_to_full
            && (input.prefer_fullscreen_clears || input.should_initialize_textures)
        {
            scissor_enabled = false;
            scissor_rect = backing_rect;
        } else {
            // GrScissorState::relaxTest(logical_dims):
            // if scissor contains logical rect [0, 0, logical_w, logical_h], disable scissor.
            let logical_rect = IRect::from_wh(input.logical_dims.width, input.logical_dims.height);
            if crate::irect_contains(scissor_rect, logical_rect) {
                scissor_enabled = false;
                scissor_rect = backing_rect;
            }
        }
    }

    let clear_as_draw = input.perform_color_clears_as_draws
        || (scissor_enabled && input.perform_partial_clears_as_draws);
    let strategy_if_not_load_op = if clear_as_draw {
        SurfaceClearStrategy::DrawOp
    } else {
        SurfaceClearStrategy::NativeClearOp
    };

    let strategy_if_reset_ok = if !scissor_enabled && !input.perform_color_clears_as_draws {
        SurfaceClearStrategy::LoadOpClear
    } else {
        strategy_if_not_load_op
    };

    SurfaceClearPlan {
        scissor_enabled,
        scissor_rect,
        is_fullscreen: !scissor_enabled,
        strategy_if_reset_ok,
        strategy_if_not_load_op,
    }
}

/// Returns `true` if `SurfaceFillContext::clearToGrPaint` should use `SkBlendMode::kSrcOver`
/// (opaque clear on non-float format), `false` if it must use `SkBlendMode::kSrc`.
#[inline]
pub fn clear_to_paint_use_src_over(alpha: f32, is_float_encoding: bool) -> bool {
    alpha == 1.0 && !is_float_encoding
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_alpha_types_compatible() {
        assert!(alpha_types_compatible(0, 0));
        assert!(!alpha_types_compatible(0, 1));
        assert!(!alpha_types_compatible(2, 0));
        assert!(alpha_types_compatible(1, 2));
        assert!(alpha_types_compatible(2, 3));
    }

    #[test]
    fn test_read_pixels_plan() {
        let mut inp = ReadPixelsPlanInput {
            unpremul: true,
            premul: false,
            need_color_conversion: false,
            src_is_rgba_or_bgra8888: true,
            dst_is_rgba_or_bgra8888: true,
            has_texture_proxy: true,
            default_rgba_renderable_valid: true,
            src_is_compressed: false,
            src_ct_renderable_valid: true,
            origin: SurfaceOrigin::BottomLeft,
            read_pixels_row_bytes_support: true,
            dst_row_bytes: 400,
            dst_min_row_bytes: 400,
            dst_matches_supported_ct: true,
            tmp_min_row_bytes: 400,
            dst_height: 50,
            src_height: 100,
            pt_y: 10,
        };
        let plan = plan_read_pixels(&inp);
        assert!(plan.eligible_canvas2d_fast_path);
        assert!(plan.use_rgba8888_for_temp);
        assert!(plan.flip);
        assert!(plan.convert);
        assert!(plan.tmp_size_ok);
        assert_eq!(plan.tmp_alloc_size, 20000);
        assert_eq!(plan.read_pt_y, 40);

        // Overflow check
        inp.tmp_min_row_bytes = usize::MAX;
        inp.dst_height = 2;
        let plan2 = plan_read_pixels(&inp);
        assert!(!plan2.tmp_size_ok);
    }

    #[test]
    fn test_validate_mip_levels() {
        let base = ISize { width: 8, height: 4 };
        let dims = [
            ISize { width: 8, height: 4 },
            ISize { width: 4, height: 2 },
            ISize { width: 2, height: 1 },
            ISize { width: 1, height: 1 },
        ];
        let bpps = [4, 4, 4, 4];
        let rbs = [32, 16, 8, 4];
        assert!(validate_write_pixels_mip_levels(base, &dims, &bpps, &rbs));
        // Misaligned rowBytes
        assert!(!validate_write_pixels_mip_levels(
            base,
            &dims,
            &bpps,
            &[34, 16, 8, 4]
        ));
        // Wrong count
        assert!(!validate_write_pixels_mip_levels(
            base,
            &dims[..3],
            &bpps[..3],
            &rbs[..3]
        ));
    }

    #[test]
    fn test_copy_scaled_linear_approx() {
        let src = IRect::make_ltrb(0, 0, 100, 100);
        let dst_same = IRect::make_ltrb(0, 0, 100, 100);
        let dst_up = IRect::make_ltrb(0, 0, 200, 100);
        let dims = ISize { width: 100, height: 100 };
        let backing = ISize { width: 128, height: 128 };
        // Without safe inset, 1:1 is allowed, upscaling is rejected
        assert!(can_copy_scaled_linear_approx(src, dst_same, dims, backing, false));
        assert!(!can_copy_scaled_linear_approx(src, dst_up, dims, backing, false));
        // With safe inset, even 1:1 at approx edge is rejected
        assert!(!can_copy_scaled_linear_approx(src, dst_same, dims, backing, true));
    }

    #[test]
    fn test_rescale_steps() {
        let step1 = compute_rescale_step(
            ISize { width: 100, height: 100 },
            ISize { width: 20, height: 20 },
            RescaleMode::RepeatedCubic,
        );
        assert_eq!(step1.next_dims, ISize { width: 50, height: 50 });
        assert!(!step1.is_final_step);
        assert_eq!(step1.bicubic_dir, BicubicDirection::XY);

        let step_y = compute_rescale_step(
            ISize { width: 20, height: 50 },
            ISize { width: 20, height: 20 },
            RescaleMode::RepeatedCubic,
        );
        assert_eq!(step_y.next_dims, ISize { width: 20, height: 25 });
        assert_eq!(step_y.bicubic_dir, BicubicDirection::Y);
    }

    #[test]
    fn test_transfer_pixels_plan() {
        let plan = plan_transfer_pixels(
            IRect::make_ltrb(10, 20, 40, 50),
            100,
            SurfaceOrigin::BottomLeft,
            4,
            16,
            true,
        );
        assert!(plan.valid);
        assert_eq!(plan.row_bytes, 128); // 30 * 4 = 120, aligned up to 16 -> 128
        assert_eq!(plan.buffer_size, 128 * 30);
        assert_eq!(plan.src_rect, IRect::make_ltrb(10, 50, 40, 80));
        assert!(plan.needs_converter);
    }

    #[test]
    fn test_async_read_state_machine() {
        let mut s = AsyncReadState::new();
        assert!(!s.ready());
        assert!(!s.set_finished());
        assert!(s.set_submitted(true));
        assert!(s.succeeded());

        let mut s2 = AsyncReadState::new();
        assert!(!s2.set_submitted(false));
        assert!(s2.set_finished());
        assert!(!s2.succeeded());
    }

    #[test]
    fn test_surface_clear_plan() {
        let plan = plan_surface_clear(&SurfaceClearInput {
            backing_dims: ISize { width: 128, height: 128 },
            logical_dims: ISize { width: 100, height: 100 },
            has_scissor: true,
            scissor: IRect::make_ltrb(0, 0, 100, 100),
            upgrade_partial_to_full: false,
            perform_color_clears_as_draws: false,
            perform_partial_clears_as_draws: true,
            prefer_fullscreen_clears: false,
            should_initialize_textures: false,
        });
        // Relaxed against logical dims!
        assert!(plan.is_fullscreen);
        assert!(!plan.scissor_enabled);
        assert_eq!(plan.strategy_if_reset_ok, SurfaceClearStrategy::LoadOpClear);

        // Offscreen scissor -> Skip
        let skip = plan_surface_clear(&SurfaceClearInput {
            backing_dims: ISize { width: 128, height: 128 },
            logical_dims: ISize { width: 100, height: 100 },
            has_scissor: true,
            scissor: IRect::make_ltrb(200, 200, 300, 300),
            upgrade_partial_to_full: false,
            perform_color_clears_as_draws: false,
            perform_partial_clears_as_draws: false,
            prefer_fullscreen_clears: false,
            should_initialize_textures: false,
        });
        assert_eq!(skip.strategy_if_reset_ok, SurfaceClearStrategy::Skip);
    }
}
