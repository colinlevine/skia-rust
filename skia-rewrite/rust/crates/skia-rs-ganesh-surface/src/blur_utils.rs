#![forbid(unsafe_code)]

//! Algorithmic logic ported from `GrBlurUtils.cpp`.

use crate::{
    blur_is_effectively_identity, blur_kernel_width, blur_sigma_radius, float_ceil2int,
    float_floor2int, float_round2int, irect_contains, irect_make_outset, rect_make_outset,
    scalar_fraction, scalar_to_fixed, fixed_to_scalar, MAX_BLUR_SAMPLES, MAX_LINEAR_BLUR_SIGMA,
};
use skia_rs_geometry::{IRect, ISize, Matrix, Rect, SK_SCALAR_NEARLY_ZERO};

/// Matches `SkTileMode`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TileMode {
    Clamp = 0,
    Repeat = 1,
    Mirror = 2,
    Decal = 3,
}

/// Matches `SkBlurStyle`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum BlurStyle {
    Normal = 0,
    Solid = 1,
    Outer = 2,
    Inner = 3,
}

/// Matches `GrBlurUtils::kBlurRRectMaxDivisions`.
pub const BLUR_RRECT_MAX_DIVISIONS: usize = 4;

/// Matches `GrBlurUtils.cpp` `clip_bounds_quick_reject`.
#[inline]
pub fn clip_bounds_quick_reject(clip_bounds: IRect, rect: IRect) -> bool {
    clip_bounds.is_empty() || rect.is_empty() || !IRect::intersects(clip_bounds, rect)
}

/// Matches `GrBlurUtils.cpp` `DrawRectData`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct DrawRectData {
    pub offset_x: i32,
    pub offset_y: i32,
    pub width: i32,
    pub height: i32,
}

#[inline]
pub fn encode_draw_rect_data(draw_rect: IRect, orig_dev_bounds: IRect) -> DrawRectData {
    DrawRectData {
        offset_x: draw_rect.left - orig_dev_bounds.left,
        offset_y: draw_rect.top - orig_dev_bounds.top,
        width: draw_rect.width(),
        height: draw_rect.height(),
    }
}

#[inline]
pub fn decode_draw_rect_data(data: DrawRectData, orig_dev_bounds: IRect) -> IRect {
    let left = orig_dev_bounds.left + data.offset_x;
    let top = orig_dev_bounds.top + data.offset_y;
    IRect::make_ltrb(left, top, left + data.width, top + data.height)
}

/// Matches `GrBlurUtils.cpp` `get_unclipped_shape_dev_bounds`.
pub fn get_unclipped_shape_dev_bounds(
    inverse_filled: bool,
    styled_bounds: Rect,
    matrix: &Matrix,
) -> Option<IRect> {
    let mut shape_dev_bounds = if inverse_filled {
        Rect {
            left: f32::NEG_INFINITY,
            top: f32::NEG_INFINITY,
            right: f32::INFINITY,
            bottom: f32::INFINITY,
        }
    } else {
        if styled_bounds.is_empty() {
            return None;
        }
        let mapped = matrix.map_rect_non_perspective(styled_bounds);
        match mapped {
            Some((r, _)) => r,
            None => {
                // Perspective path: transform 4 corners.
                let corners = styled_bounds.to_quad();
                let mut dst = [skia_rs_geometry::Point { x: 0.0, y: 0.0 }; 4];
                matrix.map_points(&mut dst, &corners);
                Rect::bounds(&dst)?
            }
        }
    };

    const K_MAX_INT: i32 = 2_147_483_520;
    let clamp_rect = Rect {
        left: i32::MIN as f32,
        top: i32::MIN as f32,
        right: K_MAX_INT as f32,
        bottom: K_MAX_INT as f32,
    };
    if !shape_dev_bounds.intersect(clamp_rect) {
        return None;
    }
    if float_round2int(shape_dev_bounds.width()) > K_MAX_INT
        || float_round2int(shape_dev_bounds.height()) > K_MAX_INT
    {
        return None;
    }
    Some(shape_dev_bounds.round_out())
}

/// Matches `GrBlurUtils.cpp` `can_filter_mask` for blur mask filters.
pub fn can_filter_mask_blur(
    xformed_sigma: f32,
    dev_space_shape_bounds: IRect,
    clip_bounds: IRect,
) -> (bool, IRect) {
    if blur_is_effectively_identity(xformed_sigma) {
        let mut mask_rect = IRect::make_empty();
        let ok = mask_rect.intersect_pair(dev_space_shape_bounds, clip_bounds);
        return (ok, if ok { mask_rect } else { dev_space_shape_bounds });
    }

    // Matches C++ `float sigma3 = 3 * xformedSigma; makeOutset(sigma3, sigma3)` (truncating cast).
    let sigma3_i = (3.0 * xformed_sigma) as i32;
    let clip_rect = irect_make_outset(clip_bounds, sigma3_i, sigma3_i);
    let src_rect = irect_make_outset(dev_space_shape_bounds, sigma3_i, sigma3_i);
    let mut mask_rect = IRect::make_empty();
    if !mask_rect.intersect_pair(src_rect, clip_rect) {
        mask_rect = IRect::make_empty();
    }

    const K_MIN_GPU_BLUR_SIZE: i32 = 64;
    const K_MIN_GPU_BLUR_SIGMA: f32 = 32.0;
    if dev_space_shape_bounds.width() <= K_MIN_GPU_BLUR_SIZE
        && dev_space_shape_bounds.height() <= K_MIN_GPU_BLUR_SIZE
        && xformed_sigma <= K_MIN_GPU_BLUR_SIGMA
    {
        return (false, mask_rect);
    }

    (true, mask_rect)
}

/// Result of circle blur profile planning (`GrBlurUtils.cpp` `create_profile_effect` / `MakeCircleBlur`).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct CircleProfilePlan {
    pub valid: bool,
    pub use_half_plane_approx: bool,
    pub key_fixed: i32,
    pub solid_radius: f32,
    pub texture_radius: f32,
    pub effective_sigma: f32,
    pub circle_r: f32,
    pub circle_data: [f32; 4],
}

pub fn plan_circle_profile(circle: Rect, mut sigma: f32) -> CircleProfilePlan {
    let invalid = CircleProfilePlan {
        valid: false,
        use_half_plane_approx: false,
        key_fixed: 0,
        solid_radius: 0.0,
        texture_radius: 0.0,
        effective_sigma: 0.0,
        circle_r: 0.0,
        circle_data: [0.0; 4],
    };

    if blur_is_effectively_identity(sigma) {
        return invalid;
    }

    let circle_r = circle.width() / 2.0;
    if !circle_r.is_finite() || circle_r < SK_SCALAR_NEARLY_ZERO {
        return invalid;
    }

    let mut ratio = (sigma / circle_r).min(8.0);
    const K_HALF_PLANE_THRESHOLD: f32 = 0.1;
    let use_half_plane_approx;
    let key_fixed;
    let solid_radius;
    let texture_radius;

    if ratio <= K_HALF_PLANE_THRESHOLD {
        use_half_plane_approx = true;
        key_fixed = 0;
        solid_radius = circle_r - 3.0 * sigma;
        texture_radius = 6.0 * sigma;
    } else {
        use_half_plane_approx = false;
        let f = scalar_to_fixed(ratio) & !0xff;
        key_fixed = f;
        ratio = fixed_to_scalar(f);
        sigma = circle_r * ratio;
        solid_radius = 0.0;
        texture_radius = circle_r + 3.0 * sigma;
    }

    let circle_data = [
        circle.center_x(),
        circle.center_y(),
        solid_radius,
        1.0 / texture_radius,
    ];

    CircleProfilePlan {
        valid: true,
        use_half_plane_approx,
        key_fixed,
        solid_radius,
        texture_radius,
        effective_sigma: sigma,
        circle_r,
        circle_data,
    }
}

/// Result of `MakeRectBlur` geometric preparation.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct RectBlurPlan {
    pub valid: bool,
    pub six_sigma: f32,
    pub inset_rect: Rect,
    pub is_fast: bool,
}

/// Matches `GrBlurUtils::MakeRectBlur` float16 coordinate limit & inset/isFast calculation.
pub fn plan_rect_blur(
    rect: Rect,
    float_is_32_bits: bool,
    transformed_sigma: f32,
) -> RectBlurPlan {
    let invalid = RectBlurPlan {
        valid: false,
        six_sigma: 0.0,
        inset_rect: Rect::default(),
        is_fast: false,
    };
    if blur_is_effectively_identity(transformed_sigma) {
        return invalid;
    }
    if !float_is_32_bits
        && (rect.left.abs() > 16000.0
            || rect.top.abs() > 16000.0
            || rect.right.abs() > 16000.0
            || rect.bottom.abs() > 16000.0)
    {
        return invalid;
    }
    let six_sigma = 6.0 * transformed_sigma;
    let three_sigma = six_sigma / 2.0;
    let inset_rect = Rect {
        left: rect.left + three_sigma,
        top: rect.top + three_sigma,
        right: rect.right - three_sigma,
        bottom: rect.bottom - three_sigma,
    };
    let is_fast = inset_rect.is_sorted();
    RectBlurPlan {
        valid: true,
        six_sigma,
        inset_rect,
        is_fast,
    }
}

/// Matches `GrBlurUtils.cpp` `make_blurred_rrect_key` 9-word key data.
pub fn make_blurred_rrect_key_words(xformed_sigma: f32, corner_radii_xy: [f32; 8]) -> [u32; 9] {
    let mut words = [0u32; 9];
    words[0] = float_ceil2int(xformed_sigma - 1.0 / 6.0) as u32;
    for i in 0..8 {
        words[1 + i] = float_ceil2int(corner_radii_xy[i]) as u32;
    }
    words
}

/// Output of `GrBlurUtils::ComputeBlurredRRectParams`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct BlurredRRectParams {
    pub width_height: ISize,
    pub rrect_rect: Rect,
    pub rrect_radii: [f32; 8],
    pub rect_xs: [f32; BLUR_RRECT_MAX_DIVISIONS],
    pub rect_ys: [f32; BLUR_RRECT_MAX_DIVISIONS],
    pub tex_xs: [f32; BLUR_RRECT_MAX_DIVISIONS],
    pub tex_ys: [f32; BLUR_RRECT_MAX_DIVISIONS],
}

/// Exact safe-Rust port of `GrBlurUtils::ComputeBlurredRRectParams`.
/// `src_radii` and `dev_radii` are `[ul_x, ul_y, ur_x, ur_y, lr_x, lr_y, ll_x, ll_y]`.
pub fn compute_blurred_rrect_params(
    src_bounds: Rect,
    src_radii: [f32; 8],
    dev_bounds: Rect,
    dev_radii: [f32; 8],
    sigma: f32,
    xformed_sigma: f32,
) -> Option<BlurredRRectParams> {
    let dev_blur_radius_i = 3i32.checked_mul(float_ceil2int(xformed_sigma - 1.0 / 6.0))?;
    if dev_blur_radius_i < 0 {
        return None;
    }
    let dev_blur_radius = dev_blur_radius_i as u32;
    let src_blur_radius = 3.0 * sigma;

    let dev_left = float_ceil2int(dev_radii[0].max(dev_radii[6]));
    let dev_top = float_ceil2int(dev_radii[1].max(dev_radii[3]));
    let dev_right = float_ceil2int(dev_radii[2].max(dev_radii[4]));
    let dev_bot = float_ceil2int(dev_radii[7].max(dev_radii[5]));

    let dbr_f = dev_blur_radius as f32;
    if dev_bounds.left + (dev_left as f32) + dbr_f >= dev_bounds.right - (dev_right as f32) - dbr_f
        || dev_bounds.top + (dev_top as f32) + dbr_f >= dev_bounds.bottom - (dev_bot as f32) - dbr_f
    {
        return None;
    }

    let src_left = src_radii[0].max(src_radii[6]);
    let src_top = src_radii[1].max(src_radii[3]);
    let src_right = src_radii[2].max(src_radii[4]);
    let src_bot = src_radii[7].max(src_radii[5]);

    let two_dbr = (2i32).checked_mul(dev_blur_radius_i)?;
    let new_rr_width = dev_left
        .checked_add(dev_right)?
        .checked_add(two_dbr)?
        .checked_add(1)?;
    let new_rr_height = dev_top
        .checked_add(dev_bot)?
        .checked_add(two_dbr)?
        .checked_add(1)?;
    let width = new_rr_width.checked_add(two_dbr)?;
    let height = new_rr_height.checked_add(two_dbr)?;

    let src_proxy_rect = rect_make_outset(src_bounds, src_blur_radius, src_blur_radius);

    let rect_xs = [
        src_proxy_rect.left,
        src_proxy_rect.left + 2.0 * src_blur_radius + src_left,
        src_proxy_rect.right - 2.0 * src_blur_radius - src_right,
        src_proxy_rect.right,
    ];
    let rect_ys = [
        src_proxy_rect.top,
        src_proxy_rect.top + 2.0 * src_blur_radius + src_top,
        src_proxy_rect.bottom - 2.0 * src_blur_radius - src_bot,
        src_proxy_rect.bottom,
    ];
    let tex_xs = [
        0.0,
        2.0 * dbr_f + (dev_left as f32),
        2.0 * dbr_f + (dev_left as f32) + 1.0,
        width as f32,
    ];
    let tex_ys = [
        0.0,
        2.0 * dbr_f + (dev_top as f32),
        2.0 * dbr_f + (dev_top as f32) + 1.0,
        height as f32,
    ];

    let rrect_rect = Rect {
        left: dbr_f,
        top: dbr_f,
        right: dbr_f + (new_rr_width as f32),
        bottom: dbr_f + (new_rr_height as f32),
    };
    let mut rrect_radii = [0.0f32; 8];
    for i in 0..8 {
        rrect_radii[i] = dev_radii[i].ceil();
    }

    Some(BlurredRRectParams {
        width_height: ISize { width, height },
        rrect_rect,
        rrect_radii,
        rect_xs,
        rect_ys,
        tex_xs,
        tex_ys,
    })
}

/// Computes `GrBlurUtils::MakeRRectBlur` shader uniform parameters (`blurRadius`, `proxyRect`).
pub fn compute_rrect_blur_uniforms(dev_rrect_bounds: Rect, xformed_sigma: f32) -> (f32, Rect) {
    let blur_radius = 3.0 * (xformed_sigma - 1.0 / 6.0).ceil();
    let proxy_rect = rect_make_outset(dev_rrect_bounds, blur_radius, blur_radius);
    (blur_radius, proxy_rect)
}

/// Result of `GrBlurUtils.cpp` `compute_key_and_clip_bounds`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct MaskCacheKeyPlan {
    pub clipped_out: bool,
    pub use_cache: bool,
    pub bounds_for_clip: IRect,
    pub key_prefix: [u32; 7],
}

/// Matches `GrBlurUtils.cpp` `compute_key_and_clip_bounds`.
pub fn plan_mask_cache_and_key(
    can_attempt_cache: bool,
    xformed_sigma: f32,
    blur_style: u32,
    blur_sigma: f32,
    is_simple_hairline: bool,
    stroke_cap: u32,
    view_matrix: &Matrix,
    unclipped_dev_shape_bounds: IRect,
    dev_clip_bounds: IRect,
    max_texture_size: i32,
) -> MaskCacheKeyPlan {
    let mut bounds_for_clip = dev_clip_bounds;
    let mut use_cache = can_attempt_cache;

    if use_cache {
        let (_, clipped_mask_rect) =
            can_filter_mask_blur(xformed_sigma, unclipped_dev_shape_bounds, dev_clip_bounds);
        if clipped_mask_rect.is_empty() {
            return MaskCacheKeyPlan {
                clipped_out: true,
                use_cache: false,
                bounds_for_clip,
                key_prefix: [0; 7],
            };
        }
        let (_, unclipped_mask_rect) = can_filter_mask_blur(
            xformed_sigma,
            unclipped_dev_shape_bounds,
            unclipped_dev_shape_bounds,
        );
        let unclipped_w = unclipped_mask_rect.width();
        let unclipped_h = unclipped_mask_rect.height();
        let unclipped_area = (unclipped_w as i64) * (unclipped_h as i64);
        let clipped_area = (clipped_mask_rect.width() as i64) * (clipped_mask_rect.height() as i64);
        if unclipped_area > 2 * clipped_area
            || unclipped_w > max_texture_size
            || unclipped_h > max_texture_size
        {
            use_cache = false;
        } else {
            bounds_for_clip = unclipped_dev_shape_bounds;
        }
    }

    let mut key_prefix = [0u32; 7];
    if use_cache {
        let sx = view_matrix.mat[0];
        let kx = view_matrix.mat[1];
        let tx = view_matrix.mat[2];
        let ky = view_matrix.mat[3];
        let sy = view_matrix.mat[4];
        let ty = view_matrix.mat[5];

        let frac_x = (scalar_to_fixed(scalar_fraction(tx)) as u32) & 0x0000_FF00;
        let frac_y = (scalar_to_fixed(scalar_fraction(ty)) as u32) & 0x0000_FF00;
        let style_bits = if is_simple_hairline {
            (stroke_cap << 1) | 1
        } else {
            0
        };

        key_prefix[0] = sx.to_bits();
        key_prefix[1] = sy.to_bits();
        key_prefix[2] = kx.to_bits();
        key_prefix[3] = ky.to_bits();
        key_prefix[4] = frac_x | (frac_y >> 8) | (style_bits << 16);
        key_prefix[5] = blur_style;
        key_prefix[6] = blur_sigma.to_bits();
    }

    MaskCacheKeyPlan {
        clipped_out: false,
        use_cache,
        bounds_for_clip,
        key_prefix,
    }
}

/// Maps `SkBlurStyle` to the `SkRegion::Op` used in `filter_mask` compositing.
#[inline]
pub const fn blur_style_to_region_op(style: BlurStyle) -> crate::clip_stack::RegionOp {
    use crate::clip_stack::RegionOp;
    match style {
        BlurStyle::Inner => RegionOp::Intersect,
        BlurStyle::Solid => RegionOp::Union,
        BlurStyle::Outer => RegionOp::Difference,
        BlurStyle::Normal => RegionOp::Replace,
    }
}

/// Matches `GrBlurUtils.cpp` `make_texture_effect` non-reduced-shader-mode domain.
#[inline]
pub fn compute_blur_texture_domain(
    src_relative_dst_rect: IRect,
    radius_x: i32,
    radius_y: i32,
) -> Rect {
    let mut domain = Rect {
        left: src_relative_dst_rect.left as f32,
        top: src_relative_dst_rect.top as f32,
        right: src_relative_dst_rect.right as f32,
        bottom: src_relative_dst_rect.bottom as f32,
    };
    domain = domain.make_inset(0.5, 0.5);
    rect_make_outset(domain, radius_x as f32, radius_y as f32)
}

/// Planned 1D Gaussian blur split matching `GrBlurUtils.cpp` `convolve_gaussian`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Gaussian1DSplitPlan {
    pub single_draw: bool,
    pub top: IRect,
    pub bottom: IRect,
    pub left: IRect,
    pub mid: IRect,
    pub right: IRect,
}

pub fn plan_gaussian_1d_split(
    dir_x: bool,
    src_bounds: IRect,
    src_backing_bounds: IRect,
    dst_bounds: IRect,
    radius: i32,
    mode: TileMode,
    reduced_shader_mode: bool,
    clamp_to_border_support: bool,
) -> Gaussian1DSplitPlan {
    let can_split = mode == TileMode::Decal || mode == TileMode::Clamp;
    let can_hw_tile = irect_contains(src_bounds, src_backing_bounds)
        && !reduced_shader_mode
        && !(mode == TileMode::Decal && !clamp_to_border_support);

    if !can_split || can_hw_tile {
        return Gaussian1DSplitPlan {
            single_draw: true,
            top: IRect::make_empty(),
            bottom: IRect::make_empty(),
            left: IRect::make_empty(),
            mid: IRect::make_empty(),
            right: IRect::make_empty(),
        };
    }

    let (mut top, mut bottom, mut mid, mut left, mut right) = if dir_x {
        let top = IRect::make_ltrb(dst_bounds.left, dst_bounds.top, dst_bounds.right, src_bounds.top);
        let bottom = IRect::make_ltrb(
            dst_bounds.left,
            src_bounds.bottom,
            dst_bounds.right,
            dst_bounds.bottom,
        );
        let mid_a = src_bounds.top.max(dst_bounds.top);
        let mid_b = src_bounds.bottom.min(dst_bounds.bottom);
        let mid = IRect::make_ltrb(src_bounds.left + radius, mid_a, src_bounds.right - radius, mid_b);
        let (left, right) = if mid.is_empty() {
            (
                IRect::make_ltrb(dst_bounds.left, mid.top, dst_bounds.right, mid.bottom),
                IRect::make_empty(),
            )
        } else {
            (
                IRect::make_ltrb(dst_bounds.left, mid.top, mid.left, mid.bottom),
                IRect::make_ltrb(mid.right, mid.top, dst_bounds.right, mid.bottom),
            )
        };
        (top, bottom, mid, left, right)
    } else {
        let top = IRect::make_ltrb(dst_bounds.left, dst_bounds.top, src_bounds.left, dst_bounds.bottom);
        let bottom = IRect::make_ltrb(
            src_bounds.right,
            dst_bounds.top,
            dst_bounds.right,
            dst_bounds.bottom,
        );
        let mid_a = src_bounds.left.max(dst_bounds.left);
        let mid_b = src_bounds.right.min(dst_bounds.right);
        let mid = IRect::make_ltrb(mid_a, src_bounds.top + radius, mid_b, src_bounds.bottom - radius);
        let (left, right) = if mid.is_empty() {
            (
                IRect::make_ltrb(mid.left, dst_bounds.top, mid.right, dst_bounds.bottom),
                IRect::make_empty(),
            )
        } else {
            (
                IRect::make_ltrb(mid.left, dst_bounds.top, mid.right, mid.top),
                IRect::make_ltrb(mid.left, mid.bottom, mid.right, dst_bounds.bottom),
            )
        };
        (top, bottom, mid, left, right)
    };

    if !mid.is_empty() && mid.width() * mid.height() < 256 * 256 {
        left.join(mid);
        left.join(right);
        mid = IRect::make_empty();
        right = IRect::make_empty();
        if mode == TileMode::Clamp {
            left.join(top);
            left.join(bottom);
            top = IRect::make_empty();
            bottom = IRect::make_empty();
        }
    }

    Gaussian1DSplitPlan {
        single_draw: false,
        top,
        bottom,
        left,
        mid,
        right,
    }
}

/// Planned X-pass and re-based Y-pass bounds for `GrBlurUtils.cpp` `two_pass_gaussian`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct TwoPassXBoundsPlan {
    pub valid: bool,
    pub x_pass_dst_bounds: IRect,
    pub y_pass_dst_bounds: IRect,
    pub y_pass_src_bounds: IRect,
}

pub fn plan_two_pass_x_bounds(
    src_bounds: IRect,
    dst_bounds: IRect,
    radius_x: i32,
    radius_y: i32,
    mode: TileMode,
) -> TwoPassXBoundsPlan {
    let invalid = TwoPassXBoundsPlan {
        valid: false,
        x_pass_dst_bounds: IRect::make_empty(),
        y_pass_dst_bounds: IRect::make_empty(),
        y_pass_src_bounds: IRect::make_empty(),
    };

    let mut x_pass = dst_bounds;
    if radius_y > 0 {
        x_pass = irect_make_outset(x_pass, 0, radius_y);
        if mode == TileMode::Repeat || mode == TileMode::Mirror {
            let mut src_h = src_bounds.height();
            let mut src_top = src_bounds.top;
            if mode == TileMode::Mirror {
                src_top -= src_h;
                src_h *= 2;
            }
            let float_h = src_h as f32;
            let n_top = (((x_pass.top - src_top) as f32) / float_h).floor() as i32;
            let top_clip = src_top + n_top * src_h;

            let n_bot = (((x_pass.bottom - src_bounds.bottom) as f32) / float_h).ceil() as i32;
            let bottom_clip = src_bounds.bottom + n_bot * src_h;

            x_pass.top = x_pass.top.max(top_clip);
            x_pass.bottom = x_pass.bottom.min(bottom_clip);
        } else {
            if x_pass.bottom <= src_bounds.top {
                if mode == TileMode::Decal {
                    return invalid;
                }
                x_pass.top = src_bounds.top;
                x_pass.bottom = x_pass.top + 1;
            } else if x_pass.top >= src_bounds.bottom {
                if mode == TileMode::Decal {
                    return invalid;
                }
                x_pass.bottom = src_bounds.bottom;
                x_pass.top = x_pass.bottom - 1;
            } else {
                x_pass.top = x_pass.top.max(src_bounds.top);
                x_pass.bottom = x_pass.bottom.min(src_bounds.bottom);
            }

            let mut left_src_edge = src_bounds.left - radius_x;
            let mut right_src_edge = src_bounds.right + radius_x;
            if mode == TileMode::Clamp {
                left_src_edge += 1;
                right_src_edge -= 1;
            }
            if x_pass.right <= left_src_edge {
                if mode == TileMode::Decal {
                    return invalid;
                }
                x_pass.left = x_pass.right - 1;
            } else {
                x_pass.left = x_pass.left.max(left_src_edge);
            }
            if x_pass.left >= right_src_edge {
                if mode == TileMode::Decal {
                    return invalid;
                }
                x_pass.right = x_pass.left + 1;
            } else {
                x_pass.right = x_pass.right.min(right_src_edge);
            }
        }
    }

    let offset_x = dst_bounds.left - x_pass.left;
    let offset_y = dst_bounds.top - x_pass.top;
    let y_pass_dst_bounds =
        IRect::from_wh(dst_bounds.width(), dst_bounds.height()).make_offset(offset_x, offset_y);
    let y_pass_src_bounds = IRect::from_wh(x_pass.width(), x_pass.height());

    TwoPassXBoundsPlan {
        valid: true,
        x_pass_dst_bounds: x_pass,
        y_pass_dst_bounds,
        y_pass_src_bounds,
    }
}

/// Top-level strategy for `GrBlurUtils::GaussianBlur`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum GaussianBlurStrategy {
    Fail = 0,
    NoBlurCopy = 1,
    Convolve2D = 2,
    TwoPass1D = 3,
    DownscaleAndRecurse = 4,
}

/// Complete plan for `GrBlurUtils::GaussianBlur`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct GaussianBlurPlan {
    pub strategy: GaussianBlurStrategy,
    pub src_bounds: IRect,
    pub sigma_x: f32,
    pub sigma_y: f32,
    pub radius_x: i32,
    pub radius_y: i32,
    // Downscale parameters (populated when strategy == DownscaleAndRecurse):
    pub rescaled_size: ISize,
    pub pad_x: i32,
    pub pad_y: i32,
    pub scaled_dst_bounds_f: Rect,
    pub scaled_dst_bounds_i: IRect,
}

pub fn plan_gaussian_blur(
    dst_bounds: IRect,
    mut src_bounds: IRect,
    mut sigma_x: f32,
    mut sigma_y: f32,
    mode: TileMode,
    max_render_target_size: i32,
    reduced_shader_mode: bool,
    use_padded_blur_upscale: bool,
) -> GaussianBlurPlan {
    let fail = GaussianBlurPlan {
        strategy: GaussianBlurStrategy::Fail,
        src_bounds,
        sigma_x,
        sigma_y,
        radius_x: 0,
        radius_y: 0,
        rescaled_size: ISize { width: 0, height: 0 },
        pad_x: 0,
        pad_y: 0,
        scaled_dst_bounds_f: Rect::default(),
        scaled_dst_bounds_i: IRect::make_empty(),
    };

    if dst_bounds.width() > max_render_target_size || dst_bounds.height() > max_render_target_size {
        return fail;
    }

    let mut radius_x = blur_sigma_radius(sigma_x);
    let mut radius_y = blur_sigma_radius(sigma_y);

    if mode == TileMode::Clamp || mode == TileMode::Decal {
        let reach = irect_make_outset(dst_bounds, radius_x, radius_y);
        let mut intersection = IRect::make_empty();
        if !intersection.intersect_pair(reach, src_bounds) {
            if mode == TileMode::Decal {
                return fail;
            } else {
                if reach.left >= src_bounds.right {
                    src_bounds.left = src_bounds.right - 1;
                } else if reach.right <= src_bounds.left {
                    src_bounds.right = src_bounds.left + 1;
                }
                if reach.top >= src_bounds.bottom {
                    src_bounds.top = src_bounds.bottom - 1;
                } else if reach.bottom <= src_bounds.top {
                    src_bounds.bottom = src_bounds.top + 1;
                }
            }
        } else {
            src_bounds = intersection;
        }
    }

    if mode != TileMode::Decal {
        if src_bounds.width() == 1 {
            sigma_x = 0.0;
            radius_x = 0;
        }
        if src_bounds.height() == 1 {
            sigma_y = 0.0;
            radius_y = 0;
        }
    }

    if radius_x == 0 && radius_y == 0 {
        return GaussianBlurPlan {
            strategy: GaussianBlurStrategy::NoBlurCopy,
            src_bounds,
            sigma_x,
            sigma_y,
            radius_x,
            radius_y,
            ..fail
        };
    }

    if sigma_x <= MAX_LINEAR_BLUR_SIGMA && sigma_y <= MAX_LINEAR_BLUR_SIGMA {
        let kernel_size = blur_kernel_width(radius_x) * blur_kernel_width(radius_y);
        let strategy =
            if radius_x > 0 && radius_y > 0 && kernel_size <= MAX_BLUR_SAMPLES && !reduced_shader_mode
            {
                GaussianBlurStrategy::Convolve2D
            } else {
                GaussianBlurStrategy::TwoPass1D
            };
        return GaussianBlurPlan {
            strategy,
            src_bounds,
            sigma_x,
            sigma_y,
            radius_x,
            radius_y,
            ..fail
        };
    }

    // Downscale and recurse
    let (pad_x_pre, pad_y_pre) = (
        if mode == TileMode::Clamp || (mode == TileMode::Decal && sigma_x > MAX_LINEAR_BLUR_SIGMA) {
            1
        } else {
            0
        },
        if mode == TileMode::Clamp || (mode == TileMode::Decal && sigma_y > MAX_LINEAR_BLUR_SIGMA) {
            1
        } else {
            0
        },
    );

    let mut scale_x = if sigma_x > MAX_LINEAR_BLUR_SIGMA {
        MAX_LINEAR_BLUR_SIGMA / sigma_x
    } else {
        1.0
    };
    let mut scale_y = if sigma_y > MAX_LINEAR_BLUR_SIGMA {
        MAX_LINEAR_BLUR_SIGMA / sigma_y
    } else {
        1.0
    };

    let rescaled_size = ISize {
        width: float_floor2int((src_bounds.width() as f32) * scale_x).max(1),
        height: float_floor2int((src_bounds.height() as f32) * scale_y).max(1),
    };
    scale_x = (rescaled_size.width as f32) / (src_bounds.width() as f32);
    scale_y = (rescaled_size.height as f32) / (src_bounds.height() as f32);
    sigma_x *= scale_x;
    sigma_y *= scale_y;

    let (pad_x, pad_y, dst_padding) = if use_padded_blur_upscale {
        (pad_x_pre, pad_y_pre, 1)
    } else {
        let px = if mode == TileMode::Clamp
            || (mode == TileMode::Decal && sigma_x > MAX_LINEAR_BLUR_SIGMA)
        {
            1
        } else {
            0
        };
        let py = if mode == TileMode::Clamp
            || (mode == TileMode::Decal && sigma_y > MAX_LINEAR_BLUR_SIGMA)
        {
            1
        } else {
            0
        };
        (px, py, 0)
    };

    let offset_dst = dst_bounds.make_offset(-src_bounds.left, -src_bounds.top);
    let scaled_dst_bounds_f = Rect {
        left: (offset_dst.left as f32) * scale_x + (pad_x as f32),
        top: (offset_dst.top as f32) * scale_y + (pad_y as f32),
        right: (offset_dst.right as f32) * scale_x + (pad_x as f32),
        bottom: (offset_dst.bottom as f32) * scale_y + (pad_y as f32),
    };
    let scaled_dst_bounds_i =
        irect_make_outset(scaled_dst_bounds_f.round_out(), dst_padding, dst_padding);

    GaussianBlurPlan {
        strategy: GaussianBlurStrategy::DownscaleAndRecurse,
        src_bounds,
        sigma_x,
        sigma_y,
        radius_x,
        radius_y,
        rescaled_size,
        pad_x,
        pad_y,
        scaled_dst_bounds_f,
        scaled_dst_bounds_i,
    }
}

/// Computes the 8 `(dst_rect, src_rect)` pairs for clamp border downscaling in `GaussianBlur`.
pub fn compute_clamp_border_copies(src_bounds: IRect, rescaled_size: ISize) -> [(IRect, IRect); 8] {
    let dw = rescaled_size.width;
    let dh = rescaled_size.height;
    let s_l_col = src_bounds.left;
    let s_t_row = src_bounds.top;
    let s_r_col = src_bounds.right - 1;
    let s_b_row = src_bounds.bottom - 1;
    let sx = src_bounds.left;
    let sy = src_bounds.top;
    let sw = src_bounds.width();
    let sh = src_bounds.height();

    [
        // 4 edges
        (
            IRect::make_ltrb(0, 1, 1, 1 + dh),
            IRect::make_ltrb(s_l_col, sy, s_l_col + 1, sy + sh),
        ),
        (
            IRect::make_ltrb(1, 0, 1 + dw, 1),
            IRect::make_ltrb(sx, s_t_row, sx + sw, s_t_row + 1),
        ),
        (
            IRect::make_ltrb(dw + 1, 1, dw + 2, 1 + dh),
            IRect::make_ltrb(s_r_col, sy, s_r_col + 1, sy + sh),
        ),
        (
            IRect::make_ltrb(1, dh + 1, 1 + dw, dh + 2),
            IRect::make_ltrb(sx, s_b_row, sx + sw, s_b_row + 1),
        ),
        // 4 corners
        (
            IRect::make_ltrb(0, 0, 1, 1),
            IRect::make_ltrb(s_l_col, s_t_row, s_l_col + 1, s_t_row + 1),
        ),
        (
            IRect::make_ltrb(dw + 1, 0, dw + 2, 1),
            IRect::make_ltrb(s_r_col, s_t_row, s_r_col + 1, s_t_row + 1),
        ),
        (
            IRect::make_ltrb(dw + 1, dh + 1, dw + 2, dh + 2),
            IRect::make_ltrb(s_r_col, s_b_row, s_r_col + 1, s_b_row + 1),
        ),
        (
            IRect::make_ltrb(0, dh + 1, 1, dh + 2),
            IRect::make_ltrb(s_l_col, s_b_row, s_l_col + 1, s_b_row + 1),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_circle_profile_plan() {
        let circle = Rect {
            left: 0.0,
            top: 0.0,
            right: 200.0,
            bottom: 200.0,
        };
        let hp = plan_circle_profile(circle, 5.0);
        assert!(hp.valid);
        assert!(hp.use_half_plane_approx);
        assert_eq!(hp.key_fixed, 0);
        assert_eq!(hp.solid_radius, 85.0);
        assert_eq!(hp.texture_radius, 30.0);

        let full = plan_circle_profile(circle, 20.0);
        assert!(full.valid);
        assert!(!full.use_half_plane_approx);
        assert_eq!(full.solid_radius, 0.0);
        assert!(full.texture_radius > 100.0);
    }

    #[test]
    fn test_compute_blurred_rrect_params() {
        let r = Rect {
            left: 0.0,
            top: 0.0,
            right: 200.0,
            bottom: 100.0,
        };
        let radii = [10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0];
        let p = compute_blurred_rrect_params(r, radii, r, radii, 3.0, 3.0).unwrap();
        // devBlurRadius = 3 * ceil(3 - 1/6) = 9
        // newRRWidth = 10 + 10 + 18 + 1 = 39; width = 39 + 18 = 57
        assert_eq!(p.width_height, ISize { width: 57, height: 57 });
        assert_eq!(p.rrect_rect, Rect { left: 9.0, top: 9.0, right: 48.0, bottom: 48.0 });
        assert_eq!(p.tex_xs, [0.0, 28.0, 29.0, 57.0]);

        // Too small to nine-patch
        let tiny = Rect {
            left: 0.0,
            top: 0.0,
            right: 20.0,
            bottom: 20.0,
        };
        assert!(compute_blurred_rrect_params(tiny, radii, tiny, radii, 3.0, 3.0).is_none());
    }

    #[test]
    fn test_gaussian_blur_plan_strategies() {
        let b = IRect::make_ltrb(0, 0, 100, 100);
        // Tiny sigma -> NoBlurCopy
        let p0 = plan_gaussian_blur(b, b, 0.01, 0.01, TileMode::Clamp, 4096, false, false);
        assert_eq!(p0.strategy, GaussianBlurStrategy::NoBlurCopy);

        // Small 2D sigma (sigma=0.5 -> radius=2 -> kernel 5x5=25 <= 28) -> Convolve2D
        let p2d = plan_gaussian_blur(b, b, 0.5, 0.5, TileMode::Clamp, 4096, false, false);
        assert_eq!(p2d.strategy, GaussianBlurStrategy::Convolve2D);

        // Medium sigma (sigma=2.0 -> radius=6 -> 13x13=169 > 28) -> TwoPass1D
        let p1d = plan_gaussian_blur(b, b, 2.0, 2.0, TileMode::Clamp, 4096, false, false);
        assert_eq!(p1d.strategy, GaussianBlurStrategy::TwoPass1D);

        // Large sigma (sigma=10.0 > 4.0) -> DownscaleAndRecurse
        let pd = plan_gaussian_blur(b, b, 10.0, 10.0, TileMode::Clamp, 4096, false, false);
        assert_eq!(pd.strategy, GaussianBlurStrategy::DownscaleAndRecurse);
        assert_eq!(pd.rescaled_size, ISize { width: 40, height: 40 });
        assert_eq!(pd.pad_x, 1);
        assert_eq!(pd.pad_y, 1);
    }

    #[test]
    fn test_gaussian_1d_split() {
        let src = IRect::make_ltrb(0, 0, 500, 500);
        let backing = IRect::make_ltrb(0, 0, 512, 512);
        let dst = IRect::make_ltrb(-10, -10, 510, 510);
        let plan = plan_gaussian_1d_split(true, src, backing, dst, 6, TileMode::Decal, false, true);
        assert!(!plan.single_draw);
        assert_eq!(plan.top, IRect::make_ltrb(-10, -10, 510, 0));
        assert_eq!(plan.bottom, IRect::make_ltrb(-10, 500, 510, 510));
        assert_eq!(plan.mid, IRect::make_ltrb(6, 0, 494, 500));
    }

    #[test]
    fn test_two_pass_x_bounds() {
        let src = IRect::make_ltrb(0, 0, 100, 100);
        let dst = IRect::make_ltrb(10, 10, 90, 90);
        let plan = plan_two_pass_x_bounds(src, dst, 5, 5, TileMode::Clamp);
        assert!(plan.valid);
        assert_eq!(plan.x_pass_dst_bounds, IRect::make_ltrb(10, 5, 90, 95));
        assert_eq!(plan.y_pass_dst_bounds, IRect::make_ltrb(0, 5, 80, 85));
        assert_eq!(plan.y_pass_src_bounds, IRect::make_ltrb(0, 0, 80, 90));
    }
}
