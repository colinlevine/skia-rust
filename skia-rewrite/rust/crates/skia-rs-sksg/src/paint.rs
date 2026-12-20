//! Safe Rust implementation of `sksg::PaintNode`, `Color`, `ShaderPaint`,
//! `Gradient`, `LinearGradient`, and `RadialGradient` logic.

use crate::math::{pin_f32, scale_paint_alpha, Color4f, Point};

/// Gradient color stop matching `sksg::Gradient::ColorStop`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColorStop {
    pub position: f32,
    pub color: Color4f,
}

/// Computes the final paint alpha for `PaintNode::makePaint()`.
#[inline]
pub fn compute_paint_alpha(base_alpha: u8, opacity: f32) -> u8 {
    scale_paint_alpha(base_alpha, opacity)
}

/// Normalized gradient stops produced by `Gradient::onRevalidateShader()`.
#[derive(Debug, Clone, PartialEq)]
pub struct NormalizedGradientStops {
    pub colors: Vec<Color4f>,
    pub positions: Vec<f32>,
}

/// Normalizes gradient stops with monotonic clamping to `[prev_pos, 1.0]`.
///
/// Matches `SkSGGradient.cpp` lines 19–38 bit-for-bit:
/// - Empty stops -> `None`.
/// - Starts with `position = 0.0`; each stop pins `stop.position` into `[position, 1.0]`
///   using `SkTPin` semantics.
pub fn normalize_gradient_stops(stops: &[ColorStop]) -> Option<NormalizedGradientStops> {
    if stops.is_empty() {
        return None;
    }

    let mut colors = Vec::with_capacity(stops.len());
    let mut positions = Vec::with_capacity(stops.len());

    let mut position = 0.0_f32;
    for stop in stops {
        colors.push(stop.color);
        position = pin_f32(stop.position, position, 1.0_f32);
        positions.push(position);
    }

    Some(NormalizedGradientStops { colors, positions })
}

/// Zero-allocation version of [`normalize_gradient_stops`] writing directly into
/// caller-provided output buffers.
///
/// `stops_flat` holds `count` stops, each 5 floats: `[position, r, g, b, a]`.
/// `out_colors_f32x4` (when `Some`) must have length `>= count * 4`.
/// `out_positions` (when `Some`) must have length `>= count`.
/// Returns the number of stops written (`0` if `count == 0`).
pub fn normalize_gradient_stops_into(
    stops_flat: &[[f32; 5]],
    mut out_colors_f32x4: Option<&mut [f32]>,
    mut out_positions: Option<&mut [f32]>,
) -> usize {
    let n = stops_flat.len();
    if n == 0 {
        return 0;
    }
    let mut position = 0.0_f32;
    for (i, stop) in stops_flat.iter().enumerate() {
        position = pin_f32(stop[0], position, 1.0_f32);
        if let Some(dst) = out_colors_f32x4.as_deref_mut() {
            let base = i * 4;
            dst[base] = stop[1];
            dst[base + 1] = stop[2];
            dst[base + 2] = stop[3];
            dst[base + 3] = stop[4];
        }
        if let Some(pos_dst) = out_positions.as_deref_mut() {
            pos_dst[i] = position;
        }
    }
    n
}

/// Determines whether `RadialGradient::onMakeShader` uses a simple radial gradient
/// (`SkShaders::RadialGradient`) vs a two-point conical gradient
/// (`SkShaders::TwoPointConicalGradient`).
///
/// Matches `SkSGGradient.cpp` line 53:
/// `fStartRadius <= 0 && fStartCenter == fEndCenter`.
#[inline]
pub fn radial_gradient_use_simple_radial(
    start_center: Point,
    end_center: Point,
    start_radius: f32,
) -> bool {
    start_radius <= 0.0 && start_center == end_center
}
