//! Geometric, blur, shadow, glow, wipe, gradient, tile, sharpen, and transform effect math.
//!
//! Covers:
//! - `CornerPinEffect.cpp`
//! - `DirectionalBlur.cpp`
//! - `DropShadowEffect.cpp`
//! - `GaussianBlurEffect.cpp`
//! - `GlowStyles.cpp`
//! - `GradientEffect.cpp`
//! - `LinearWipeEffect.cpp`
//! - `MotionTileEffect.cpp`
//! - `RadialWipeEffect.cpp`
//! - `ShadowStyles.cpp`
//! - `SharpenEffect.cpp`
//! - `TransformEffect.cpp`
//! - `VenetianBlindsEffect.cpp`

use crate::math::{
    color_matrix_concat, sk_color_set_a, sk_degrees_to_radians, sk_scalar_nearly_zero,
    sk_scalar_round_to_int, sk_tpin, sk_tpin_i32, sk_tpin_usize, K_BLUR_SIZE_TO_SIGMA,
};

const ALPHA_INV_CM: [f32; 20] = [
    1.0, 0.0, 0.0, 0.0, 0.0,
    0.0, 1.0, 0.0, 0.0, 0.0,
    0.0, 0.0, 1.0, 0.0, 0.0,
    0.0, 0.0, 0.0, -1.0, 1.0,
];

// ============================================================================
// 1. CornerPinEffect.cpp
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CornerPinQuads {
    pub src: [f32; 8],
    pub dst: [f32; 8],
}

/// Builds the 4-point src/dst quad ordering for `SkMatrix::PolyToPoly`.
/// Note: order is UL, UR, LR, LL (clockwise).
pub fn compute_corner_pin_quads(
    layer_w: f32,
    layer_h: f32,
    ul: [f32; 2],
    ur: [f32; 2],
    ll: [f32; 2],
    lr: [f32; 2],
) -> CornerPinQuads {
    CornerPinQuads {
        src: [0.0, 0.0, layer_w, 0.0, layer_w, layer_h, 0.0, layer_h],
        dst: [ul[0], ul[1], ur[0], ur[1], lr[0], lr[1], ll[0], ll[1]],
    }
}

// ============================================================================
// 2. DirectionalBlur.cpp
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DirectionalBlurParams {
    pub rot_deg: f32,
    pub neg_rot_deg: f32,
    pub sigma_x: f32,
}

#[inline]
pub fn compute_directional_blur(direction: f32, blur_length: f32) -> DirectionalBlurParams {
    let rot_deg = direction - 90.0;
    DirectionalBlurParams {
        rot_deg,
        neg_rot_deg: -rot_deg,
        sigma_x: blur_length * K_BLUR_SIZE_TO_SIGMA,
    }
}

// ============================================================================
// 3. DropShadowEffect.cpp
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DropShadowParams {
    pub color_argb: u32,
    pub offset_x: f32,
    pub offset_y: f32,
    pub sigma: f32,
    pub shadow_only: bool,
}

pub fn compute_drop_shadow(
    color_argb: u32,
    opacity: f32,
    direction: f32,
    distance: f32,
    softness: f32,
    shadow_only: f32,
) -> DropShadowParams {
    let alpha = sk_tpin_i32(sk_scalar_round_to_int(opacity), 0, 255) as u32;
    let color = sk_color_set_a(color_argb, alpha);
    let rad = sk_degrees_to_radians(90.0 - direction);
    let offset_x = distance * rad.cos();
    let offset_y = -distance * rad.sin();
    let sigma = softness * K_BLUR_SIZE_TO_SIGMA;

    DropShadowParams {
        color_argb: color,
        offset_x,
        offset_y,
        sigma,
        shadow_only: shadow_only != 0.0,
    }
}

// ============================================================================
// 4. GaussianBlurEffect.cpp
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GaussianBlurParams {
    pub sigma_x: f32,
    pub sigma_y: f32,
    pub repeat_edge: bool,
}

pub fn compute_gaussian_blur(
    blurriness: f32,
    dimensions: f32,
    repeat_edge: f32,
) -> GaussianBlurParams {
    const DIMENSIONS_MAP: [[f32; 2]; 3] = [
        [1.0, 1.0], // 1 -> horizontal and vertical
        [1.0, 0.0], // 2 -> horizontal
        [0.0, 1.0], // 3 -> vertical
    ];

    let dim_index = sk_tpin_usize(dimensions as usize, 1, DIMENSIONS_MAP.len()) - 1;
    let sigma = blurriness * K_BLUR_SIZE_TO_SIGMA;

    GaussianBlurParams {
        sigma_x: sigma * DIMENSIONS_MAP[dim_index][0],
        sigma_y: sigma * DIMENSIONS_MAP[dim_index][1],
        repeat_edge: repeat_edge != 0.0,
    }
}

// ============================================================================
// 5. GlowStyles.cpp
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlowStyleParams {
    pub mask_cm: [f32; 20],
    pub choke_cm: [f32; 20],
    pub color_cm: [f32; 20],
    pub sigma: f32,
    pub requires_alpha_choke: bool,
    pub is_inner: bool,
}

pub fn compute_glow_style(
    is_inner: bool,
    color: [f32; 4],
    opacity_pct: f32,
    size: f32,
    inner_source: f32,
    choke_pct: f32,
) -> GlowStyleParams {
    const K_EDGE: i32 = 1;
    const K_MAX_ALPHA_SCALE: f32 = 1e6;
    const K_CHOKE_GAMMA: f32 = 0.2;

    let sigma = size * K_BLUR_SIZE_TO_SIGMA;
    let opacity = sk_tpin(opacity_pct / 100.0, 0.0, 1.0);
    let choke = sk_tpin(choke_pct / 100.0, 0.0, 1.0);

    let mut mask_cm: [f32; 20] = [
        0.0, 0.0, 0.0, 0.0, 0.0,
        0.0, 0.0, 0.0, 0.0, 0.0,
        0.0, 0.0, 0.0, 0.0, 0.0,
        0.0, 0.0, 0.0, 1.0, 0.0,
    ];

    if is_inner && sk_scalar_round_to_int(inner_source) == K_EDGE {
        mask_cm = color_matrix_concat(&mask_cm, &ALPHA_INV_CM);
    }

    let color_cm: [f32; 20] = [
        0.0, 0.0, 0.0, 0.0, color[0],
        0.0, 0.0, 0.0, 0.0, color[1],
        0.0, 0.0, 0.0, 0.0, color[2],
        0.0, 0.0, 0.0, opacity * color[3], 0.0,
    ];

    let requires_alpha_choke = sigma > 0.0 && choke > 0.0;
    if !requires_alpha_choke {
        mask_cm = color_matrix_concat(&color_cm, &mask_cm);
    }

    let choke_cm = if requires_alpha_choke {
        let alpha_scale = (1.0f32 / (1.0f32 - choke.powf(K_CHOKE_GAMMA))).min(K_MAX_ALPHA_SCALE);
        [
            1.0, 0.0, 0.0, 0.0, 0.0,
            0.0, 1.0, 0.0, 0.0, 0.0,
            0.0, 0.0, 1.0, 0.0, 0.0,
            0.0, 0.0, 0.0, alpha_scale, 0.0,
        ]
    } else {
        [0.0; 20]
    };

    GlowStyleParams {
        mask_cm,
        choke_cm,
        color_cm,
        sigma,
        requires_alpha_choke,
        is_inner,
    }
}

// ============================================================================
// 6. GradientEffect.cpp
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GradientRampParams {
    pub is_linear: bool,
    pub end_radius: f32,
}

pub fn compute_gradient_ramp(
    shape: f32,
    start_pt: [f32; 2],
    end_pt: [f32; 2],
) -> GradientRampParams {
    const K_LINEAR_SHAPE_VALUE: i32 = 1;
    let is_linear = sk_scalar_round_to_int(shape) == K_LINEAR_SHAPE_VALUE;
    // Matches SkPoint::Distance -> SkPoint::Length (f32 sqrt with f64 overflow fallback)
    let dx = start_pt[0] - end_pt[0];
    let dy = start_pt[1] - end_pt[1];
    let mag2 = dx * dx + dy * dy;
    let end_radius = if mag2.is_finite() {
        mag2.sqrt()
    } else {
        let ddx = dx as f64;
        let ddy = dy as f64;
        (ddx * ddx + ddy * ddy).sqrt() as f32
    };

    GradientRampParams {
        is_linear,
        end_radius,
    }
}

// ============================================================================
// 7. LinearWipeEffect.cpp
// ============================================================================

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WipeMaskKind {
    Hidden = 0,
    FullVisible = 1,
    MaskShader = 2,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LinearWipeParams {
    pub kind: WipeMaskKind,
    pub pts: [f32; 4],
    pub pos: [f32; 2],
}

pub fn compute_linear_wipe(
    completion: f32,
    angle_deg: f32,
    feather: f32,
    layer_w: f32,
    layer_h: f32,
) -> LinearWipeParams {
    if completion >= 100.0 {
        return LinearWipeParams {
            kind: WipeMaskKind::Hidden,
            pts: [0.0; 4],
            pos: [0.0; 2],
        };
    }
    if completion <= 0.0 {
        return LinearWipeParams {
            kind: WipeMaskKind::FullVisible,
            pts: [0.0; 4],
            pos: [0.0; 2],
        };
    }

    let t = sk_tpin(completion * 0.01, 0.0, 1.0);
    let feather = feather.max(0.0);
    let angle = sk_degrees_to_radians(90.0 - angle_deg);
    let cos_ = angle.cos();
    let sin_ = angle.sin();

    let diag_x = layer_w.copysign(cos_);
    let diag_y = layer_h.copysign(sin_);

    let len = diag_x * cos_ + diag_y * sin_;
    let grad_len = len + feather * 2.0;

    let grad_x = cos_ * grad_len;
    let grad_y = -(sin_ * grad_len);
    let center_x = 0.5 * layer_w;
    let center_y = 0.5 * layer_h;

    let pts = [
        center_x - grad_x * 0.5,
        center_y - grad_y * 0.5,
        center_x + grad_x * 0.5,
        center_y + grad_y * 0.5,
    ];

    let adjusted_t = t * (len + feather) / grad_len;
    let pos = [adjusted_t, adjusted_t + feather / grad_len];

    LinearWipeParams {
        kind: WipeMaskKind::MaskShader,
        pts,
        pos,
    }
}

// ============================================================================
// 8. MotionTileEffect.cpp
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MotionTileParams {
    /// `[x, y, w, h]`
    pub tile_rect: [f32; 4],
    /// `[x, y, w, h]`
    pub output_rect: [f32; 4],
    pub has_phase: bool,
    pub phase_shift: [f32; 2],
    pub mask_pts: [f32; 4],
}

#[allow(clippy::too_many_arguments)]
pub fn compute_motion_tile(
    layer_w: f32,
    layer_h: f32,
    tile_center: [f32; 2],
    tile_w: f32,
    tile_h: f32,
    output_w: f32,
    output_h: f32,
    phase: f32,
    horizontal_phase: bool,
) -> MotionTileParams {
    let tile_w_px = sk_tpin(tile_w, 0.0, 100.0) * 0.01 * layer_w;
    let tile_h_px = sk_tpin(tile_h, 0.0, 100.0) * 0.01 * layer_h;
    let tw = tile_w_px.max(1.0);
    let th = tile_h_px.max(1.0);
    let tx = tile_center[0] - 0.5 * tw;
    let ty = tile_center[1] - 0.5 * th;

    let tile_is_finite =
        tx.is_finite() && ty.is_finite() && (tx + tw).is_finite() && (ty + th).is_finite();
    let has_phase = phase != 0.0 && tile_is_finite;

    // Match SkRect::MakeXYWH(tx, ty, tw, th).width()/height() = (tx + tw) - tx, (ty + th) - ty.
    let rect_w = (tx + tw) - tx;
    let rect_h = (ty + th) - ty;

    let (phase_shift, mask_pts) = if has_phase {
        let phase_vec = if horizontal_phase {
            [rect_w, 0.0]
        } else {
            [0.0, rect_h]
        };
        // Match C++ `std::fmod(fPhase * (1/360.0f), 1)` which promotes (float, int) to double.
        let frac = (((phase * (1.0f32 / 360.0f32)) as f64) % 1.0_f64) as f32;
        let shift = [phase_vec[0] * frac, phase_vec[1] * frac];
        let pts = [
            tx,
            ty,
            tx + 2.0 * (rect_w - phase_vec[0]),
            ty + 2.0 * (rect_h - phase_vec[1]),
        ];
        (shift, pts)
    } else {
        ([0.0; 2], [0.0; 4])
    };

    let output_w_px = output_w * 0.01 * layer_w;
    let output_h_px = output_h * 0.01 * layer_h;
    let output_rect = [
        (layer_w - output_w_px) * 0.5,
        (layer_h - output_h_px) * 0.5,
        output_w_px,
        output_h_px,
    ];

    MotionTileParams {
        tile_rect: [tx, ty, tw, th],
        output_rect,
        has_phase,
        phase_shift,
        mask_pts,
    }
}

// ============================================================================
// 9. RadialWipeEffect.cpp
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RadialWipeParams {
    pub kind: WipeMaskKind,
    pub start_angle: f32,
    pub end_angle: f32,
    pub swap_colors: bool,
    pub mask_sigma: f32,
}

pub fn compute_radial_wipe(
    completion: f32,
    start_angle: f32,
    wipe: f32,
    feather: f32,
) -> RadialWipeParams {
    if completion >= 100.0 {
        return RadialWipeParams {
            kind: WipeMaskKind::Hidden,
            start_angle: 0.0,
            end_angle: 0.0,
            swap_colors: false,
            mask_sigma: 0.0,
        };
    }
    if completion <= 0.0 {
        return RadialWipeParams {
            kind: WipeMaskKind::FullVisible,
            start_angle: 0.0,
            end_angle: 0.0,
            swap_colors: false,
            mask_sigma: 0.0,
        };
    }

    let mask_sigma = feather.max(0.0) * K_BLUR_SIZE_TO_SIGMA;
    let t = completion * 0.01;

    let alignment = match sk_scalar_round_to_int(wipe) {
        1 => 0.0,     // Clockwise
        2 => -360.0,  // Counterclockwise
        3 => -180.0,  // Both/center
        _ => 0.0,
    };

    let sanitize_angle = |a: f32| -> f32 {
        let mut r = a % 360.0;
        if r < 0.0 {
            r += 360.0;
        }
        r
    };

    let mut a0 = sanitize_angle(start_angle - 90.0 + t * alignment);
    let mut a1 = sanitize_angle(a0 + t * 360.0);
    let mut swap_colors = false;
    if a0 > a1 {
        core::mem::swap(&mut a0, &mut a1);
        swap_colors = true;
    }

    RadialWipeParams {
        kind: WipeMaskKind::MaskShader,
        start_angle: a0,
        end_angle: a1,
        swap_colors,
        mask_sigma,
    }
}

// ============================================================================
// 10. ShadowStyles.cpp
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadowStyleParams {
    pub cm: [f32; 20],
    pub sigma: f32,
    pub has_offset: bool,
    pub offset_x: f32,
    pub offset_y: f32,
    pub is_inner: bool,
}

pub fn compute_shadow_style(
    is_inner: bool,
    color: [f32; 4],
    opacity_pct: f32,
    angle_deg: f32,
    size: f32,
    distance: f32,
) -> ShadowStyleParams {
    let rad = sk_degrees_to_radians(180.0 + angle_deg);
    let sigma = size * K_BLUR_SIZE_TO_SIGMA;
    let opacity = sk_tpin(opacity_pct / 100.0, 0.0, 1.0);
    let offset_x = distance * rad.cos();
    let offset_y = -distance * rad.sin();

    let mut cm: [f32; 20] = [
        0.0, 0.0, 0.0, 0.0, color[0],
        0.0, 0.0, 0.0, 0.0, color[1],
        0.0, 0.0, 0.0, 0.0, color[2],
        0.0, 0.0, 0.0, opacity * color[3], 0.0,
    ];

    if is_inner {
        cm = color_matrix_concat(&cm, &ALPHA_INV_CM);
    }

    let has_offset = !sk_scalar_nearly_zero(offset_x) || !sk_scalar_nearly_zero(offset_y);

    ShadowStyleParams {
        cm,
        sigma,
        has_offset,
        offset_x,
        offset_y,
        is_inner,
    }
}

// ============================================================================
// 11. SharpenEffect.cpp
// ============================================================================

pub fn compute_sharpen_kernel(amount: f32) -> [f32; 9] {
    let intensity = 1.0 + (amount * 0.01);
    let discount = (1.0 - intensity) / 8.0;
    [
        discount, discount, discount,
        discount, intensity, discount,
        discount, discount, discount,
    ]
}

// ============================================================================
// 12. TransformEffect.cpp
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TransformEffectParams {
    pub opacity: f32,
    pub scale_x: f32,
    pub scale_y: f32,
}

#[inline]
pub fn compute_transform_effect(
    opacity_pct: f32,
    uniform_scale: f32,
    scale_width: f32,
    scale_height: f32,
) -> TransformEffectParams {
    let scale_x = if sk_scalar_round_to_int(uniform_scale) != 0 {
        scale_height
    } else {
        scale_width
    };
    TransformEffectParams {
        opacity: opacity_pct * 0.01,
        scale_x,
        scale_y: scale_height,
    }
}

// ============================================================================
// 13. VenetianBlindsEffect.cpp
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VenetianBlindsParams {
    pub kind: WipeMaskKind,
    pub g01: f32,
    pub g23: f32,
    pub pos: [f32; 4],
    pub pts: [f32; 4],
}

pub fn compute_venetian_blinds(
    completion: f32,
    direction: f32,
    width: f32,
    feather: f32,
    layer_w: f32,
    layer_h: f32,
) -> VenetianBlindsParams {
    if completion >= 100.0 {
        return VenetianBlindsParams {
            kind: WipeMaskKind::Hidden,
            g01: 0.0,
            g23: 0.0,
            pos: [0.0; 4],
            pts: [0.0; 4],
        };
    }
    if completion <= 0.0 {
        return VenetianBlindsParams {
            kind: WipeMaskKind::FullVisible,
            g01: 0.0,
            g23: 0.0,
            pos: [0.0; 4],
            pts: [0.0; 4],
        };
    }

    const K_FEATHER_SIGMA_FACTOR: f32 = 3.0;
    const K_MIN_FEATHER: f32 = 0.5;

    let t = completion * 0.01;
    let size = width.max(1.0);
    let angle = sk_degrees_to_radians(-direction);
    let feather = (feather * K_FEATHER_SIGMA_FACTOR).max(K_MIN_FEATHER);
    let df = feather / size;
    let df0 = 0.5 * df.min(t);
    let df1 = 0.5 * df.min(1.0 - t);

    let g01 = (0.5 * (1.0 + (0.0 - t) / df)).max(0.0);
    let g23 = (0.5 * (1.0 + (1.0 - t) / df)).min(1.0);

    let pos = [
        t - df0 - df0,
        t + df1 - df0,
        1.0 - df1 - df0,
        1.0,
    ];

    let cx = 0.5 * layer_w;
    let cy = 0.5 * layer_h;
    let gx = size * angle.cos();
    let gy = -size * angle.sin();

    let pts = [
        cx + gx * (df0 + 0.0),
        cy + gy * (df0 + 0.0),
        cx + gx * (df0 + 1.0),
        cy + gy * (df0 + 1.0),
    ];

    VenetianBlindsParams {
        kind: WipeMaskKind::MaskShader,
        g01,
        g23,
        pos,
        pts,
    }
}
