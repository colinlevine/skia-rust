//! Geometry resolution for SVG shape nodes: `<rect>`, `<circle>`, `<ellipse>`, `<line>`,
//! `<clipPath>`, `<use>`, and `<image>`.

use crate::length::{LengthContext, ObbTransform};
use crate::types::{Length, LengthType, Matrix3, Point, Rect};

/// Resolves optional `rx`/`ry` radii per SVG2 rules, matching `ResolveOptionalRadii` in
/// `SkSVGRect.cpp` / `SkSVGEllipse.cpp`.
pub fn resolve_optional_radii(
    opt_rx: Option<Length>,
    opt_ry: Option<Length>,
    lctx: LengthContext,
) -> (f32, f32) {
    let rx = opt_rx
        .map(|l| lctx.resolve(l, LengthType::Horizontal))
        .unwrap_or(0.0);
    let ry = opt_ry
        .map(|l| lctx.resolve(l, LengthType::Vertical))
        .unwrap_or(0.0);
    (
        if opt_rx.is_some() { rx } else { ry },
        if opt_ry.is_some() { ry } else { rx },
    )
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResolvedRect {
    pub rect: Rect,
    pub rx: f32,
    pub ry: f32,
}

/// Resolves `<rect>` bounds and clamped corner radii matching `SkSVGRect::resolve`.
pub fn resolve_rect(
    x: Length,
    y: Length,
    width: Length,
    height: Length,
    opt_rx: Option<Length>,
    opt_ry: Option<Length>,
    lctx: LengthContext,
) -> ResolvedRect {
    let rect = lctx.resolve_rect(x, y, width, height);
    let (rx, ry) = resolve_optional_radii(opt_rx, opt_ry, lctx);
    ResolvedRect {
        rect,
        rx: rx.min(rect.width() / 2.0),
        ry: ry.min(rect.height() / 2.0),
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResolvedCircle {
    pub cx: f32,
    pub cy: f32,
    pub r: f32,
}

impl ResolvedCircle {
    #[inline]
    pub fn should_draw(&self) -> bool {
        self.r > 0.0
    }

    #[inline]
    pub fn bounds(&self) -> Rect {
        Rect::from_xywh(self.cx - self.r, self.cy - self.r, 2.0 * self.r, 2.0 * self.r)
    }
}

/// Resolves `<circle>` center and radius matching `SkSVGCircle::resolve`.
pub fn resolve_circle(
    cx: Length,
    cy: Length,
    r: Length,
    lctx: LengthContext,
) -> ResolvedCircle {
    ResolvedCircle {
        cx: lctx.resolve(cx, LengthType::Horizontal),
        cy: lctx.resolve(cy, LengthType::Vertical),
        r: lctx.resolve(r, LengthType::Other),
    }
}

/// Resolves `<ellipse>` bounding oval rect (or empty rect when rx <= 0 || ry <= 0),
/// matching `SkSVGEllipse::resolve`.
pub fn resolve_ellipse(
    cx: Length,
    cy: Length,
    opt_rx: Option<Length>,
    opt_ry: Option<Length>,
    lctx: LengthContext,
) -> Rect {
    let cx_val = lctx.resolve(cx, LengthType::Horizontal);
    let cy_val = lctx.resolve(cy, LengthType::Vertical);
    let (rx, ry) = resolve_optional_radii(opt_rx, opt_ry, lctx);
    if rx > 0.0 && ry > 0.0 {
        Rect::from_xywh(cx_val - rx, cy_val - ry, rx * 2.0, ry * 2.0)
    } else {
        Rect::empty()
    }
}

/// Resolves `<line>` endpoints matching `SkSVGLine::resolve`.
pub fn resolve_line(
    x1: Length,
    y1: Length,
    x2: Length,
    y2: Length,
    lctx: LengthContext,
) -> (Point, Point) {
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

/// Computes the clip path OBB matrix matching `SkSVGClipPath::resolveClip`.
#[inline]
pub fn resolve_clip_matrix(obbt: ObbTransform) -> Matrix3 {
    obbt.to_matrix()
}

/// Checks whether `<image>` should proceed to render, matching `SkSVGImage::onPrepareToRender`.
#[inline]
pub fn image_should_prepare(href_non_empty: bool, width_val: f32, height_val: f32) -> bool {
    href_non_empty && width_val > 0.0 && height_val > 0.0
}

/// Checks whether `<use>` needs a canvas translation and returns `(dx, dy)`,
/// matching `SkSVGUse::onPrepareToRender` (note C++ uses raw `fX.value()`, `fY.value()`).
#[inline]
pub fn use_prepare_translation(x_val: f32, y_val: f32) -> Option<(f32, f32)> {
    if x_val != 0.0 || y_val != 0.0 {
        Some((x_val, y_val))
    } else {
        None
    }
}

/// Resolves `<use>` OBB offset matching `SkSVGUse::onTransformableObjectBoundingBox`.
#[inline]
pub fn resolve_use_obb(ref_bounds: Rect, x: Length, y: Length, lctx: LengthContext) -> Rect {
    let dx = lctx.resolve(x, LengthType::Horizontal);
    let dy = lctx.resolve(y, LengthType::Vertical);
    ref_bounds.make_offset(dx, dy)
}
