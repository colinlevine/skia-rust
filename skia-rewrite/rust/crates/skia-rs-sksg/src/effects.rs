//! Safe Rust implementation of SkSG effect nodes:
//! - `ClipEffect`
//! - `MaskEffect`
//! - `OpacityEffect`
//! - `ColorFilter` / `ExternalColorFilter` / `ModeColorFilter` / `GradientColorFilter`
//! - `ImageFilterEffect` / `DropShadowImageFilter` / `BlurImageFilter`
//! - `ShaderEffect` / `MaskShaderEffect` / `BlenderEffect` / `LayerEffect`

use crate::math::{
    color_b, color_g, color_r, Color4f, Rect, SK_LUM_COEFF_B, SK_LUM_COEFF_G, SK_LUM_COEFF_R,
};

// ============================================================================
// ClipEffect
// ============================================================================

/// Result of `ClipEffect::onRevalidate`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClipRevalidateResult {
    pub bounds: Rect,
    pub noop: bool,
}

/// Computes `ClipEffect::onRevalidate` noop elision & clipped bounds.
///
/// Matches `SkSGClipEffect.cpp` lines 56–58:
/// - `noop = !force_clip && clip_conservatively_contains_child`
/// - `bounds = child_bounds.intersect(clip_bounds) ? intersection : Rect::EMPTY`
pub fn revalidate_clip(
    clip_bounds: Rect,
    mut child_bounds: Rect,
    force_clip: bool,
    clip_conservatively_contains_child: bool,
) -> ClipRevalidateResult {
    let noop = !force_clip && clip_conservatively_contains_child;
    let bounds = if child_bounds.intersect(clip_bounds) {
        child_bounds
    } else {
        Rect::EMPTY
    };
    ClipRevalidateResult { bounds, noop }
}

// ============================================================================
// MaskEffect
// ============================================================================

/// Matches `sksg::MaskEffect::Mode` (`uint32_t` enum values).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum MaskMode {
    AlphaNormal = 0,
    AlphaInvert = 1,
    LumaNormal = 2,
    LumaInvert = 3,
}

impl MaskMode {
    #[inline]
    pub const fn from_u32(v: u32) -> Self {
        match v {
            0 => Self::AlphaNormal,
            1 => Self::AlphaInvert,
            2 => Self::LumaNormal,
            _ => Self::LumaInvert,
        }
    }

    /// Bit 0 controls inversion (`is_inverted`).
    #[inline]
    pub const fn is_inverted(self) -> bool {
        ((self as u32) & 1) != 0
    }

    /// Bit 1 controls luma vs alpha (`is_luma`).
    #[inline]
    pub const fn is_luma(self) -> bool {
        ((self as u32) & 2) != 0
    }
}

/// Computes `MaskEffect::onNodeAt`: returns `true` if hit-test should proceed to child.
#[inline]
pub const fn mask_hit_test_passes(mode: MaskMode, mask_node_hit: bool) -> bool {
    mask_node_hit == !mode.is_inverted()
}

/// Computes `MaskEffect::onRevalidate` bounds.
///
/// Matches `SkSGMaskEffect.cpp` lines 101–103:
/// `(is_inverted(mode) || childBounds.intersect(maskBounds)) ? childBounds : SkRect::MakeEmpty()`
pub fn revalidate_mask_bounds(mode: MaskMode, mask_bounds: Rect, mut child_bounds: Rect) -> Rect {
    if mode.is_inverted() || child_bounds.intersect(mask_bounds) {
        child_bounds
    } else {
        Rect::EMPTY
    }
}

// ============================================================================
// OpacityEffect
// ============================================================================

/// Action for `OpacityEffect::onRender`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpacityRenderAction {
    /// `opacity <= 0`: skip rendering completely.
    Skip,
    /// `opacity >= 1`: render child directly with unmodified context.
    Passthrough,
    /// `0 < opacity < 1`: modulate context opacity and render child.
    Modulate,
}

/// Determines `OpacityEffect::onRender` behavior (`SkSGOpacityEffect.cpp` lines 22–36).
#[inline]
pub fn opacity_render_action(opacity: f32) -> OpacityRenderAction {
    if opacity <= 0.0 {
        OpacityRenderAction::Skip
    } else if opacity >= 1.0 {
        OpacityRenderAction::Passthrough
    } else {
        OpacityRenderAction::Modulate
    }
}

/// Returns `true` if `OpacityEffect` should hit-test or revalidate its child (`opacity > 0`).
#[inline]
pub fn opacity_is_active(opacity: f32) -> bool {
    opacity > 0.0
}

// ============================================================================
// ColorFilter / GradientColorFilter
// ============================================================================

/// Matches `ExternalColorFilter::Coverage`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum ColorFilterCoverage {
    Normal = 0,
    BoundingBox = 1,
}

impl ColorFilterCoverage {
    #[inline]
    pub const fn from_u32(v: u32) -> Self {
        match v {
            1 => Self::BoundingBox,
            _ => Self::Normal,
        }
    }
}

/// Luminance 4x5 color matrix used by `MakeNColorGradient` (`SkSGColorFilter.cpp` lines 211–216).
pub const LUMINANCE_MATRIX: [f32; 20] = [
    SK_LUM_COEFF_R, SK_LUM_COEFF_G, SK_LUM_COEFF_B, 0.0, 0.0,
    SK_LUM_COEFF_R, SK_LUM_COEFF_G, SK_LUM_COEFF_B, 0.0, 0.0,
    SK_LUM_COEFF_R, SK_LUM_COEFF_G, SK_LUM_COEFF_B, 0.0, 0.0,
    0.0,            0.0,            0.0,            1.0, 0.0,
];

/// Computes the 2-color tint 4x5 color matrix matching `Make2ColorGradient`
/// (`SkSGColorFilter.cpp` lines 124–168).
pub fn make_2_color_gradient_matrix(color0: u32, color1: u32) -> [f32; 20] {
    let c0 = Color4f::from_argb(color0);
    let c1 = Color4f::from_argb(color1);

    let dr = c1.r - c0.r;
    let dg = c1.g - c0.g;
    let db = c1.b - c0.b;

    [
        dr * SK_LUM_COEFF_R, dr * SK_LUM_COEFF_G, dr * SK_LUM_COEFF_B, 0.0, c0.r,
        dg * SK_LUM_COEFF_R, dg * SK_LUM_COEFF_G, dg * SK_LUM_COEFF_B, 0.0, c0.g,
        db * SK_LUM_COEFF_R, db * SK_LUM_COEFF_G, db * SK_LUM_COEFF_B, 0.0, c0.b,
        0.0,                 0.0,                 0.0,                 1.0, 0.0,
    ]
}

/// 256-entry RGB lookup tables for `MakeNColorGradient`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GradientColorTables {
    pub r: [u8; 256],
    pub g: [u8; 256],
    pub b: [u8; 256],
}

/// Computes the 256-entry R, G, B tables matching `MakeNColorGradient`
/// (`SkSGColorFilter.cpp` lines 170–210) bit-for-bit.
///
/// Requires `colors.len() > 2`.
pub fn make_n_color_gradient_tables(colors: &[u32]) -> GradientColorTables {
    debug_assert!(colors.len() > 2);
    let mut r_table = [0_u8; 256];
    let mut g_table = [0_u8; 256];
    let mut b_table = [0_u8; 256];

    if colors.len() <= 2 {
        return GradientColorTables {
            r: r_table,
            g: g_table,
            b: b_table,
        };
    }

    let span_count = colors.len() - 1;
    let mut span_start: usize = 0;
    for i in 0..span_count {
        let span_stop = (((i + 1) as f32) * 255.0_f32 / (span_count as f32)).round() as usize;
        if span_start > span_stop {
            continue;
        }
        let span_stop = span_stop.min(255);
        let span_size = (span_stop - span_start) as f32;

        let c0 = colors[i];
        let c1 = colors[i + 1];
        let mut r = color_r(c0) as f32;
        let mut g = color_g(c0) as f32;
        let mut b = color_b(c0) as f32;
        let dr = (color_r(c1) as f32 - r) / span_size;
        let dg = (color_g(c1) as f32 - g) / span_size;
        let db = (color_b(c1) as f32 - b) / span_size;

        for j in span_start..=span_stop {
            r_table[j] = r.round() as u8;
            g_table[j] = g.round() as u8;
            b_table[j] = b.round() as u8;
            r += dr;
            g += dg;
            b += db;
        }

        span_start = span_stop + 1;
    }

    GradientColorTables {
        r: r_table,
        g: g_table,
        b: b_table,
    }
}

/// Kind of gradient color filter to construct in `GradientColorFilter::onRevalidateFilter`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GradientColorFilterKind {
    /// `weight <= 0` or fewer than 2 colors: returns `nullptr`.
    None,
    /// Exactly 2 colors: 4x5 tint matrix + lerp.
    TwoColorMatrix,
    /// More than 2 colors: 256-entry RGB table composed with luminance matrix + lerp.
    NColorTable,
}

/// Selects the `GradientColorFilter` strategy (`SkSGColorFilter.cpp` lines 229–238).
#[inline]
pub fn gradient_color_filter_kind(color_count: usize, weight: f32) -> GradientColorFilterKind {
    if weight <= 0.0 || color_count < 2 {
        GradientColorFilterKind::None
    } else if color_count > 2 {
        GradientColorFilterKind::NColorTable
    } else {
        GradientColorFilterKind::TwoColorMatrix
    }
}
