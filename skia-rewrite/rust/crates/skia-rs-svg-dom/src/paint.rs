//! Presentation attribute defaults, visibility/display checks, opacity optimization,
//! stroke dashing, gradient stop/shader parameters, mask & pattern resolution.

use crate::length::{LengthContext, ObbTransform};
use crate::types::{
    Colorspace, Display, Length, LengthType, Matrix3, ObjectBoundingBoxUnits, Point, Rect, Size,
    Visibility,
};

/// Returns whether a node should continue rendering given inherited visibility and local display,
/// matching `SkSVGNode::onPrepareToRender`.
#[inline]
pub fn should_render_node(visibility: Visibility, has_display: bool, display: Display) -> bool {
    visibility != Visibility::Hidden && (!has_display || display != Display::None)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum OpacityAction {
    /// Opacity >= 1.0: nothing to do.
    None,
    /// Leaf node with XOR(fill, stroke) and no filter: multiply `fDeferredPaintOpacity`.
    Defer(f32),
    /// Layer-based fallback: `saveLayer` with clamped alpha in `[0.0, 1.0]`.
    SaveLayer(f32),
}

/// Decides how to apply `opacity` matching `SkSVGRenderContext::applyOpacity`.
pub fn decide_opacity_action(
    opacity: f32,
    is_leaf: bool,
    has_fill: bool,
    has_stroke: bool,
    has_filter: bool,
) -> OpacityAction {
    if opacity >= 1.0 {
        return OpacityAction::None;
    }
    if is_leaf && (has_fill ^ has_stroke) && !has_filter {
        OpacityAction::Defer(opacity)
    } else {
        OpacityAction::SaveLayer(opacity.clamp(0.0, 1.0))
    }
}

/// Computes the final paint alpha matching `SkSVGRenderContext::commonPaint`.
#[inline]
pub fn resolve_paint_alpha(
    initial_alpha: f32,
    paint_opacity: f32,
    deferred_paint_opacity: f32,
) -> f32 {
    (initial_alpha * paint_opacity * deferred_paint_opacity).clamp(0.0, 1.0)
}

/// Resolves stroke dasharray intervals (duplicating odd-length arrays) and dash phase,
/// matching `dash_effect` in `SkSVGRenderContext.cpp`.
pub fn resolve_dash_effect(
    dashes: &[Length],
    dash_offset: Length,
    lctx: LengthContext,
) -> (Vec<f32>, f32) {
    let count = dashes.len();
    let cap = if (count & 1) != 0 { count * 2 } else { count };
    let mut intervals = Vec::with_capacity(cap);
    for &d in dashes {
        intervals.push(lctx.resolve(d, LengthType::Other));
    }
    if (count & 1) != 0 {
        for i in 0..count {
            intervals.push(intervals[i]);
        }
    }
    let phase = lctx.resolve(dash_offset, LengthType::Other);
    (intervals, phase)
}

/// Resolves a gradient `<stop>` offset into `[0.0, 1.0]` using a `(1, 1)` length context,
/// matching `SkSVGGradient::collectColorStops`.
#[inline]
pub fn resolve_stop_offset(offset: Length) -> f32 {
    let lctx = LengthContext::with_default_dpi(Size::new(1.0, 1.0));
    lctx.resolve(offset, LengthType::Other).clamp(0.0, 1.0)
}

/// Converts a resolved `SkColor` (0xAARRGGBB) and `stop_opacity` into `[r, g, b, a]` float4,
/// matching `SkSVGGradient::resolveStopColor` (`SkColor4f::FromColor` + `*stopOpacity * color.fA`).
#[inline]
pub fn resolve_stop_color4f(argb: u32, stop_opacity: f32) -> [f32; 4] {
    let inv255 = 1.0_f32 / 255.0_f32;
    let a = ((argb >> 24) & 0xFF) as f32 * inv255;
    let r = ((argb >> 16) & 0xFF) as f32 * inv255;
    let g = ((argb >> 8) & 0xFF) as f32 * inv255;
    let b = (argb & 0xFF) as f32 * inv255;
    [r, g, b, stop_opacity * a]
}

/// Computes the gradient local matrix `Translate(obbt.offset) * Scale(obbt.scale) * gradTransform`,
/// matching `SkSVGGradient::onAsPaint`.
#[inline]
pub fn resolve_gradient_local_matrix(obbt: ObbTransform, grad_transform: Matrix3) -> Matrix3 {
    obbt.to_matrix().concat(&grad_transform)
}

/// Resolves `<linearGradient>` endpoints matching `SkSVGLinearGradient::onMakeShader`.
pub fn resolve_linear_gradient_points(
    x1: Length,
    y1: Length,
    x2: Length,
    y2: Length,
    units: ObjectBoundingBoxUnits,
    ctx_lctx: LengthContext,
) -> (Point, Point) {
    let lctx = match units {
        ObjectBoundingBoxUnits::ObjectBoundingBox => {
            LengthContext::with_default_dpi(Size::new(1.0, 1.0))
        }
        ObjectBoundingBoxUnits::UserSpaceOnUse => ctx_lctx,
    };
    (
        Point::new(
            lctx.resolve(x1, LengthType::Horizontal),
            lctx.resolve(y1, LengthType::Vertical),
        ),
        Point::new(
            lctx.resolve(x2, LengthType::Horizontal),
            lctx.resolve(y2, LengthType::Vertical),
        ),
    )
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResolvedRadialGradient {
    pub center: Point,
    pub focal: Point,
    pub radius: f32,
    pub use_solid_last_color: bool,
    pub use_conical: bool,
}

/// Resolves `<radialGradient>` center, focal point, radius, and shader kind,
/// matching `SkSVGRadialGradient::onMakeShader`.
pub fn resolve_radial_gradient(
    cx: Length,
    cy: Length,
    r: Length,
    fx: Option<Length>,
    fy: Option<Length>,
    units: ObjectBoundingBoxUnits,
    ctx_lctx: LengthContext,
) -> ResolvedRadialGradient {
    let lctx = match units {
        ObjectBoundingBoxUnits::ObjectBoundingBox => {
            LengthContext::with_default_dpi(Size::new(1.0, 1.0))
        }
        ObjectBoundingBoxUnits::UserSpaceOnUse => ctx_lctx,
    };
    let radius = lctx.resolve(r, LengthType::Other);
    let center = Point::new(
        lctx.resolve(cx, LengthType::Horizontal),
        lctx.resolve(cy, LengthType::Vertical),
    );
    let focal = Point::new(
        fx.map(|v| lctx.resolve(v, LengthType::Horizontal))
            .unwrap_or(center.x),
        fy.map(|v| lctx.resolve(v, LengthType::Vertical))
            .unwrap_or(center.y),
    );
    ResolvedRadialGradient {
        center,
        focal,
        radius,
        use_solid_last_color: radius == 0.0,
        use_conical: center != focal,
    }
}

/// Returns whether a `<mask>` needs `SRGBToLinearGamma` composed under `SkLumaColorFilter`,
/// matching `SkSVGMask::renderMask`.
#[inline]
pub fn mask_needs_srgb_to_linear(color_interpolation: Colorspace) -> bool {
    color_interpolation == Colorspace::LinearRgb
}

/// Resolves `<pattern>` tile rect matching `SkSVGPattern::onAsPaint`.
pub fn resolve_pattern_tile(
    x: Option<Length>,
    y: Option<Length>,
    width: Option<Length>,
    height: Option<Length>,
    lctx: LengthContext,
) -> Rect {
    lctx.resolve_rect(
        x.unwrap_or(Length::number(0.0)),
        y.unwrap_or(Length::number(0.0)),
        width.unwrap_or(Length::number(0.0)),
        height.unwrap_or(Length::number(0.0)),
    )
}
