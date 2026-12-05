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
