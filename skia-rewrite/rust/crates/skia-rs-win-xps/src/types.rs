//! Core XPS value types, enum mappings, affine matrix helpers, and stroke/path predicates.

use std::f32::consts::SQRT_2;

/// Skia's `SK_ScalarNearlyZero` (`1 / 4096`).
pub const SCALAR_NEARLY_ZERO: f32 = 1.0 / 4096.0;

/// Matches `SkPaint::Style`.
pub const SK_PAINT_STYLE_FILL: u32 = 0;
pub const SK_PAINT_STYLE_STROKE: u32 = 1;
pub const SK_PAINT_STYLE_STROKE_AND_FILL: u32 = 2;

/// Matches `SkPaint::Cap`.
pub const SK_PAINT_CAP_BUTT: u32 = 0;
pub const SK_PAINT_CAP_ROUND: u32 = 1;
pub const SK_PAINT_CAP_SQUARE: u32 = 2;

/// Matches `SkPaint::Join`.
pub const SK_PAINT_JOIN_MITER: u32 = 0;
pub const SK_PAINT_JOIN_ROUND: u32 = 1;
pub const SK_PAINT_JOIN_BEVEL: u32 = 2;

/// Matches `SkTileMode` (`kClamp = 0`, `kRepeat = 1`, `kMirror = 2`, `kDecal = 3`).
pub const SK_TILE_MODE_CLAMP: u32 = 0;
pub const SK_TILE_MODE_REPEAT: u32 = 1;
pub const SK_TILE_MODE_MIRROR: u32 = 2;
pub const SK_TILE_MODE_DECAL: u32 = 3;

/// Matches `SkPathFillType`.
pub const SK_PATH_FILL_WINDING: u32 = 0;
pub const SK_PATH_FILL_EVEN_ODD: u32 = 1;
pub const SK_PATH_FILL_INVERSE_WINDING: u32 = 2;
pub const SK_PATH_FILL_INVERSE_EVEN_ODD: u32 = 3;

/// 2D point matching Win32 `XPS_POINT`.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct XpsPoint {
    pub x: f32,
    pub y: f32,
}

impl XpsPoint {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

/// 2D size matching Win32 `XPS_SIZE`.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct XpsSize {
    pub width: f32,
    pub height: f32,
}

impl XpsSize {
    pub const fn new(width: f32, height: f32) -> Self {
        Self { width, height }
    }
}

/// Axis-aligned rectangle matching Win32 `XPS_RECT`.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct XpsRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl XpsRect {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn from_ltrb(left: f32, top: f32, right: f32, bottom: f32) -> Self {
        Self {
            x: left,
            y: top,
            width: right - left,
            height: bottom - top,
        }
    }

    pub const fn left(self) -> f32 {
        self.x
    }

    pub const fn top(self) -> f32 {
        self.y
    }

    pub fn right(self) -> f32 {
        self.x + self.width
    }

    pub fn bottom(self) -> f32 {
        self.y + self.height
    }
}

/// Left/Top/Right/Bottom rectangle (matching `SkRect`).
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct SkLtrbRect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl SkLtrbRect {
    pub const fn new(left: f32, top: f32, right: f32, bottom: f32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    pub fn width(self) -> f32 {
        self.right - self.left
    }

    pub fn height(self) -> f32 {
        self.bottom - self.top
    }

    pub fn is_empty(self) -> bool {
        !(self.left < self.right && self.top < self.bottom)
    }

    pub fn contains_rect(self, r: Self) -> bool {
        !r.is_empty()
            && !self.is_empty()
            && self.left <= r.left
            && self.top <= r.top
            && self.right >= r.right
            && self.bottom >= r.bottom
    }

    pub fn intersect(self, other: Self) -> Option<Self> {
        let left = self.left.max(other.left);
        let top = self.top.max(other.top);
        let right = self.right.min(other.right);
        let bottom = self.bottom.min(other.bottom);
        let res = Self {
            left,
            top,
            right,
            bottom,
        };
        if res.is_empty() {
            None
        } else {
            Some(res)
        }
    }

    pub fn to_xps_rect(self) -> XpsRect {
        XpsRect::from_ltrb(self.left, self.top, self.right, self.bottom)
    }
}

/// Integer rectangle (matching `SkIRect`).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct SkIRectVal {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// Non-premultiplied scRGB color matching `XPS_COLOR` (`XPS_COLOR_TYPE_SCRGB`, XPS Spec 11.4).
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct XpsColor {
    pub alpha: f32,
    pub red: f32,
    pub green: f32,
    pub blue: f32,
}

impl XpsColor {
    pub const fn from_rgba(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self {
            alpha: a,
            red: r,
            green: g,
            blue: b,
        }
    }
}

/// 2D affine matrix matching Win32 `XPS_MATRIX`.
///
/// Layout: `[m11, m12, m21, m22, m31, m32]` = `[scaleX, skewY, skewX, scaleY, transX, transY]`.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct XpsMatrix {
    pub m11: f32,
    pub m12: f32,
    pub m21: f32,
    pub m22: f32,
    pub m31: f32,
    pub m32: f32,
}

impl XpsMatrix {
    pub const fn identity() -> Self {
        Self {
            m11: 1.0,
            m12: 0.0,
            m21: 0.0,
            m22: 1.0,
            m31: 0.0,
            m32: 0.0,
        }
    }

    pub const fn scale(sx: f32, sy: f32) -> Self {
        Self {
            m11: sx,
            m12: 0.0,
            m21: 0.0,
            m22: sy,
            m31: 0.0,
            m32: 0.0,
        }
    }
}

/// Stroke dash segment matching Win32 `XPS_DASH`.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct XpsDash {
    pub length: f32,
    pub gap: f32,
}

/// Gradient spread method (maps cleanly to `XPS_SPREAD_METHOD_*` in C++).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum XpsSpreadMethod {
    Pad = 0,
    Reflect = 1,
    Repeat = 2,
}

/// Tile mode for image/visual brushes (maps cleanly to `XPS_TILE_MODE_*` in C++).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum XpsTileMode {
    None = 0,
    Tile = 1,
    FlipX = 2,
    FlipY = 3,
    FlipXY = 4,
}

/// Fill rule for XPS geometry (maps cleanly to `XPS_FILL_RULE_*` in C++).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum XpsFillRule {
    EvenOdd = 0,
    NonZero = 1,
}

/// Line cap style (maps to `XPS_LINE_CAP_*`).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum XpsLineCap {
    Flat = 0,
    Round = 1,
    Square = 2,
    Triangle = 3,
}

/// Line join style (maps to `XPS_LINE_JOIN_*`).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum XpsLineJoin {
    Miter = 0,
    Bevel = 1,
    Round = 2,
}

/// Dash cap style (maps to `XPS_DASH_CAP_*`).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum XpsDashCap {
    Flat = 0,
    Round = 1,
    Square = 2,
    Triangle = 3,
}

/// Segment verb type (maps to `XPS_SEGMENT_TYPE_*`).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum XpsSegmentType {
    Line = 0,
    QuadraticBezier = 1,
    Bezier = 2,
}

/// Font style simulation (maps to `XPS_STYLE_SIMULATION_*`).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum XpsStyleSimulation {
    None = 0,
    Bold = 1,
    Italic = 2,
    BoldItalic = 3,
}

/// Stroke/fill shading plan computed for `SkXPSDevice::shadePath`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct XpsShadePathPlan {
    pub has_fill: bool,
    pub has_stroke: bool,
    pub stroke_thickness: f32,
    pub is_hairline: bool,
    pub hairline_dash: XpsDash,
    pub hairline_dash_offset: f32,
    pub line_cap: XpsLineCap,
    pub line_join: XpsLineJoin,
    pub dash_cap: XpsDashCap,
    pub miter_limit: f32,
}

/// Fill-rule execution plan for `SkXPSDevice::drawPath`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct XpsFillRulePlan {
    pub fill_rule: XpsFillRule,
    pub needs_simplify: bool,
    pub needs_universe_flip: bool,
    pub xps_transforms_path: bool,
    pub valid: bool,
}

/// Converts a Skia 8-bit alpha (`0..=255`) to an XPS `[0.0, 1.0]` opacity.
#[inline]
pub fn alpha_to_opacity(alpha: u8) -> f32 {
    alpha as f32 / 255.0
}

/// Maps `SkTileMode` to `XpsSpreadMethod` (exact match to `xps_spread_method`).
pub fn sk_tile_mode_to_spread_method(tile_mode: u32) -> XpsSpreadMethod {
    match tile_mode {
        SK_TILE_MODE_CLAMP => XpsSpreadMethod::Pad,
        SK_TILE_MODE_REPEAT => XpsSpreadMethod::Repeat,
        SK_TILE_MODE_MIRROR => XpsSpreadMethod::Reflect,
        SK_TILE_MODE_DECAL => XpsSpreadMethod::Pad,
        _ => XpsSpreadMethod::Pad,
    }
}

/// Exact lookup table matching `gSkToXpsTileMode` in `SkXPSDevice.cpp`.
const SK_TO_XPS_TILE_MODE: [[XpsTileMode; 4]; 4] = [
    //                Clamp                 Repeat               Mirror                Decal/None
    /* Clamp  */ [
        XpsTileMode::None,
        XpsTileMode::Tile,
        XpsTileMode::FlipY,
        XpsTileMode::None,
    ],
    /* Repeat */ [
        XpsTileMode::Tile,
        XpsTileMode::Tile,
        XpsTileMode::FlipY,
        XpsTileMode::None,
    ],
    /* Mirror */ [
        XpsTileMode::FlipX,
        XpsTileMode::FlipX,
        XpsTileMode::FlipXY,
        XpsTileMode::FlipX,
    ],
    /* Decal  */ [
        XpsTileMode::None,
        XpsTileMode::None,
        XpsTileMode::FlipY,
        XpsTileMode::None,
    ],
];

/// Maps `(tmx, tmy)` Skia tile modes to `XpsTileMode` (matching `SkToXpsTileMode`).
pub fn sk_to_xps_tile_mode(tmx: u32, tmy: u32) -> XpsTileMode {
    if (tmx as usize) < 4 && (tmy as usize) < 4 {
        SK_TO_XPS_TILE_MODE[tmx as usize][tmy as usize]
    } else {
        XpsTileMode::None
    }
}

/// Maps `SkPaint::Cap` to `XpsLineCap`.
pub fn sk_cap_to_xps_line_cap(cap: u32) -> XpsLineCap {
    match cap {
        SK_PAINT_CAP_ROUND => XpsLineCap::Round,
        SK_PAINT_CAP_SQUARE => XpsLineCap::Square,
        _ => XpsLineCap::Flat,
    }
}

/// Maps `SkPaint::Cap` to `XpsDashCap`.
pub fn sk_cap_to_xps_dash_cap(cap: u32) -> XpsDashCap {
    match cap {
        SK_PAINT_CAP_ROUND => XpsDashCap::Round,
        SK_PAINT_CAP_SQUARE => XpsDashCap::Square,
        _ => XpsDashCap::Flat,
    }
}

/// Maps `SkPaint::Join` to `XpsLineJoin`.
pub fn sk_join_to_xps_line_join(join: u32) -> XpsLineJoin {
    match join {
        SK_PAINT_JOIN_ROUND => XpsLineJoin::Round,
        SK_PAINT_JOIN_BEVEL => XpsLineJoin::Bevel,
        _ => XpsLineJoin::Miter,
    }
}

/// Computes the XPS stroke/fill shading plan for `SkXPSDevice::shadePath`.
///
/// Mirrors `SkXPSDevice::shadePath` including the XPS Spec 11.6.12 hairline hack
/// (`dash = {1.0, 0.0}`, `dashOffset = -2.0`).
pub fn plan_shade_path(
    style: u32,
    stroke_width: f32,
    stroke_cap: u32,
    stroke_join: u32,
    stroke_miter: f32,
) -> XpsShadePathPlan {
    let has_fill = style == SK_PAINT_STYLE_FILL || style == SK_PAINT_STYLE_STROKE_AND_FILL;
    let has_stroke = style == SK_PAINT_STYLE_STROKE || style == SK_PAINT_STYLE_STROKE_AND_FILL;
    let is_hairline = has_stroke && stroke_width == 0.0;
    XpsShadePathPlan {
        has_fill,
        has_stroke,
        stroke_thickness: stroke_width,
        is_hairline,
        hairline_dash: XpsDash {
            length: 1.0,
            gap: 0.0,
        },
        hairline_dash_offset: -2.0,
        line_cap: sk_cap_to_xps_line_cap(stroke_cap),
        line_join: sk_join_to_xps_line_join(stroke_join),
        dash_cap: sk_cap_to_xps_dash_cap(stroke_cap),
        miter_limit: stroke_miter.max(1.0),
    }
}

/// Computes the XPS fill-rule and inverse-fill plan for `SkXPSDevice::drawPath`.
pub fn plan_fill_rule(sk_fill_type: u32) -> XpsFillRulePlan {
    match sk_fill_type {
        SK_PATH_FILL_WINDING => XpsFillRulePlan {
            fill_rule: XpsFillRule::NonZero,
            needs_simplify: false,
            needs_universe_flip: false,
            xps_transforms_path: true,
            valid: true,
        },
        SK_PATH_FILL_EVEN_ODD => XpsFillRulePlan {
            fill_rule: XpsFillRule::EvenOdd,
            needs_simplify: false,
            needs_universe_flip: false,
            xps_transforms_path: true,
            valid: true,
        },
        SK_PATH_FILL_INVERSE_WINDING => XpsFillRulePlan {
            fill_rule: XpsFillRule::EvenOdd,
            needs_simplify: true,
            needs_universe_flip: true,
            xps_transforms_path: false,
            valid: true,
        },
        SK_PATH_FILL_INVERSE_EVEN_ODD => XpsFillRulePlan {
            fill_rule: XpsFillRule::EvenOdd,
            needs_simplify: false,
            needs_universe_flip: true,
            xps_transforms_path: false,
            valid: true,
        },
        _ => XpsFillRulePlan {
            fill_rule: XpsFillRule::NonZero,
            needs_simplify: false,
            needs_universe_flip: false,
            xps_transforms_path: true,
            valid: false,
        },
    }
}

/// Returns `true` if a draw call should be skipped early (`isClipEmpty || (alpha == 0 && isSrcOver)`).
#[inline]
pub fn should_skip_draw(clip_empty: bool, alpha: u8, is_src_over: bool) -> bool {
    clip_empty || (alpha == 0 && is_src_over)
}

/// Mirrors `rect_must_be_pathed` in `SkXPSDevice.cpp`.
pub fn rect_must_be_pathed(
    has_path_effect: bool,
    has_mask_filter: bool,
    style: u32,
    stroke_width: f32,
    stroke_join: u32,
    stroke_miter: f32,
    has_perspective: bool,
) -> bool {
    let zero_width = stroke_width == 0.0;
    let stroke = style != SK_PAINT_STYLE_FILL;
    has_path_effect
        || has_mask_filter
        || (stroke
            && ((has_perspective && !zero_width)
                || stroke_join != SK_PAINT_JOIN_MITER
                || (stroke_join == SK_PAINT_JOIN_MITER && stroke_miter < SQRT_2)))
}

/// Mirrors `text_must_be_pathed` in `SkXPSDevice.cpp`.
pub fn text_must_be_pathed(style: u32, has_mask_filter: bool, has_perspective: bool) -> bool {
    has_perspective
        || style == SK_PAINT_STYLE_STROKE
        || style == SK_PAINT_STYLE_STROKE_AND_FILL
        || has_mask_filter
}

// ============================================================================
// 3x3 Matrix Helpers (SkMatrix::get9 row-major order)
// ============================================================================

/// Returns `true` if the 3x3 matrix has a non-affine perspective row (`m6 != 0 || m7 != 0 || m8 != 1`).
#[inline]
pub fn matrix_has_perspective(m: &[f32; 9]) -> bool {
    m[6] != 0.0 || m[7] != 0.0 || m[8] != 1.0
}

/// Returns `true` if the 3x3 matrix is pure translation (or identity).
#[inline]
pub fn matrix_is_translate_only(m: &[f32; 9]) -> bool {
    !matrix_has_perspective(m) && m[0] == 1.0 && m[1] == 0.0 && m[3] == 0.0 && m[4] == 1.0
}

/// Extracts an `XpsMatrix` if `m` is affine, or `None` if `m` has perspective.
///
/// Exact equivalent of `SkXPSDevice::createXpsTransform` (`SkMatrix::asAffine`).
pub fn matrix_as_xps_affine(m: &[f32; 9]) -> Option<XpsMatrix> {
    if matrix_has_perspective(m) {
        return None;
    }
    Some(XpsMatrix {
        m11: m[0], // kAScaleX
        m12: m[3], // kASkewY
        m21: m[1], // kASkewX
        m22: m[4], // kAScaleY
        m31: m[2], // kATransX
        m32: m[5], // kATransY
    })
}

/// Maps a point by a 3x3 Skia matrix (supporting both affine and perspective projection).
pub fn matrix_map_point(m: &[f32; 9], p: XpsPoint) -> XpsPoint {
    let x = m[0] * p.x + m[1] * p.y + m[2];
    let y = m[3] * p.x + m[4] * p.y + m[5];
    if matrix_has_perspective(m) {
        let mut w = m[6] * p.x + m[7] * p.y + m[8];
        if w != 0.0 {
            w = 1.0 / w;
        }
        XpsPoint::new(x * w, y * w)
    } else {
        XpsPoint::new(x, y)
    }
}

/// Maps a 2D vector (ignoring translation/perspective, matching `SkMatrix::mapVectors`).
#[inline]
pub fn matrix_map_vector(m: &[f32; 9], dx: f32, dy: f32) -> (f32, f32) {
    (m[0] * dx + m[1] * dy, m[3] * dx + m[4] * dy)
}

/// Multiplies two 3x3 matrices: `a * b`.
pub fn matrix_concat(a: &[f32; 9], b: &[f32; 9]) -> [f32; 9] {
    let mut out = [0.0f32; 9];
    for row in 0..3 {
        for col in 0..3 {
            out[row * 3 + col] = a[row * 3] * b[col]
                + a[row * 3 + 1] * b[3 + col]
                + a[row * 3 + 2] * b[6 + col];
        }
    }
    out
}

/// Post-scales a 3x3 matrix: `Scale(sx, sy) * m` (matching `SkMatrix::postScale`).
pub fn matrix_post_scale(m: &[f32; 9], sx: f32, sy: f32) -> [f32; 9] {
    [
        m[0] * sx,
        m[1] * sx,
        m[2] * sx,
        m[3] * sy,
        m[4] * sy,
        m[5] * sy,
        m[6],
        m[7],
        m[8],
    ]
}

/// Maps an axis-aligned rectangle through a 3x3 matrix and computes the bounding `SkLtrbRect`.
pub fn matrix_map_rect(m: &[f32; 9], r: SkLtrbRect) -> SkLtrbRect {
    let corners = [
        matrix_map_point(m, XpsPoint::new(r.left, r.top)),
        matrix_map_point(m, XpsPoint::new(r.right, r.top)),
        matrix_map_point(m, XpsPoint::new(r.right, r.bottom)),
        matrix_map_point(m, XpsPoint::new(r.left, r.bottom)),
    ];
    let mut min_x = corners[0].x;
    let mut max_x = corners[0].x;
    let mut min_y = corners[0].y;
    let mut max_y = corners[0].y;
    for p in &corners[1..] {
        if p.x < min_x {
            min_x = p.x;
        }
        if p.x > max_x {
            max_x = p.x;
        }
        if p.y < min_y {
            min_y = p.y;
        }
        if p.y > max_y {
            max_y = p.y;
        }
    }
    SkLtrbRect::new(min_x, min_y, max_x, max_y)
}

/// Computes the scale-and-translate matrix mapping `src` to `dst` (matching `SkMatrix::RectToRectOrIdentity`).
pub fn matrix_rect_to_rect_or_identity(src: SkLtrbRect, dst: SkLtrbRect) -> [f32; 9] {
    if src.is_empty() {
        return [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
    }
    let sx = dst.width() / src.width();
    let sy = dst.height() / src.height();
    let tx = dst.left - src.left * sx;
    let ty = dst.top - src.top * sy;
    if !sx.is_finite() || !sy.is_finite() || !tx.is_finite() || !ty.is_finite() {
        return [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
    }
    [sx, 0.0, tx, 0.0, sy, ty, 0.0, 0.0, 1.0]
}

/// Checks if a scalar is nearly zero (`|x| <= SCALAR_NEARLY_ZERO`).
#[inline]
pub fn scalar_nearly_zero(x: f32) -> bool {
    x.abs() <= SCALAR_NEARLY_ZERO
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tile_mode_table_matches_upstream() {
        assert_eq!(
            sk_to_xps_tile_mode(SK_TILE_MODE_CLAMP, SK_TILE_MODE_CLAMP),
            XpsTileMode::None
        );
        assert_eq!(
            sk_to_xps_tile_mode(SK_TILE_MODE_CLAMP, SK_TILE_MODE_REPEAT),
            XpsTileMode::Tile
        );
        assert_eq!(
            sk_to_xps_tile_mode(SK_TILE_MODE_CLAMP, SK_TILE_MODE_MIRROR),
            XpsTileMode::FlipY
        );
        assert_eq!(
            sk_to_xps_tile_mode(SK_TILE_MODE_REPEAT, SK_TILE_MODE_REPEAT),
            XpsTileMode::Tile
        );
        assert_eq!(
            sk_to_xps_tile_mode(SK_TILE_MODE_MIRROR, SK_TILE_MODE_MIRROR),
            XpsTileMode::FlipXY
        );
        assert_eq!(
            sk_to_xps_tile_mode(SK_TILE_MODE_MIRROR, SK_TILE_MODE_CLAMP),
            XpsTileMode::FlipX
        );
        assert_eq!(
            sk_to_xps_tile_mode(SK_TILE_MODE_DECAL, SK_TILE_MODE_DECAL),
            XpsTileMode::None
        );
        assert_eq!(sk_to_xps_tile_mode(99, 99), XpsTileMode::None);
    }

    #[test]
    fn spread_method_mapping() {
        assert_eq!(
            sk_tile_mode_to_spread_method(SK_TILE_MODE_CLAMP),
            XpsSpreadMethod::Pad
        );
        assert_eq!(
            sk_tile_mode_to_spread_method(SK_TILE_MODE_REPEAT),
            XpsSpreadMethod::Repeat
        );
        assert_eq!(
            sk_tile_mode_to_spread_method(SK_TILE_MODE_MIRROR),
            XpsSpreadMethod::Reflect
        );
        assert_eq!(
            sk_tile_mode_to_spread_method(SK_TILE_MODE_DECAL),
            XpsSpreadMethod::Pad
        );
    }

    #[test]
    fn shade_path_hairline_and_styles() {
        let fill = plan_shade_path(SK_PAINT_STYLE_FILL, 0.0, 0, 0, 4.0);
        assert!(fill.has_fill);
        assert!(!fill.has_stroke);
        assert!(!fill.is_hairline);

        let hairline = plan_shade_path(SK_PAINT_STYLE_STROKE, 0.0, 1, 2, 4.0);
        assert!(!hairline.has_fill);
        assert!(hairline.has_stroke);
        assert!(hairline.is_hairline);
        assert_eq!(hairline.hairline_dash, XpsDash { length: 1.0, gap: 0.0 });
        assert_eq!(hairline.hairline_dash_offset, -2.0);
        assert_eq!(hairline.line_cap, XpsLineCap::Round);
        assert_eq!(hairline.line_join, XpsLineJoin::Bevel);

        let both = plan_shade_path(SK_PAINT_STYLE_STROKE_AND_FILL, 2.5, 2, 1, 0.5);
        assert!(both.has_fill);
        assert!(both.has_stroke);
        assert!(!both.is_hairline);
        assert_eq!(both.stroke_thickness, 2.5);
        assert_eq!(both.miter_limit, 1.0);
        assert_eq!(both.line_cap, XpsLineCap::Square);
        assert_eq!(both.line_join, XpsLineJoin::Round);
    }

    #[test]
    fn fill_rule_planning() {
        let w = plan_fill_rule(SK_PATH_FILL_WINDING);
        assert_eq!(w.fill_rule, XpsFillRule::NonZero);
        assert!(!w.needs_simplify && !w.needs_universe_flip && w.xps_transforms_path && w.valid);

        let eo = plan_fill_rule(SK_PATH_FILL_EVEN_ODD);
        assert_eq!(eo.fill_rule, XpsFillRule::EvenOdd);
        assert!(!eo.needs_simplify && !eo.needs_universe_flip && eo.xps_transforms_path);

        let iw = plan_fill_rule(SK_PATH_FILL_INVERSE_WINDING);
        assert_eq!(iw.fill_rule, XpsFillRule::EvenOdd);
        assert!(iw.needs_simplify && iw.needs_universe_flip && !iw.xps_transforms_path);

        let ieo = plan_fill_rule(SK_PATH_FILL_INVERSE_EVEN_ODD);
        assert_eq!(ieo.fill_rule, XpsFillRule::EvenOdd);
        assert!(!ieo.needs_simplify && ieo.needs_universe_flip && !ieo.xps_transforms_path);

        assert!(!plan_fill_rule(99).valid);
    }

    #[test]
    fn rect_and_text_must_be_pathed_predicates() {
        // Simple filled rect -> no pathing required
        assert!(!rect_must_be_pathed(
            false,
            false,
            SK_PAINT_STYLE_FILL,
            0.0,
            SK_PAINT_JOIN_MITER,
            4.0,
            false
        ));
        // Miter < sqrt(2) on stroke -> must path
        assert!(rect_must_be_pathed(
            false,
            false,
            SK_PAINT_STYLE_STROKE,
            2.0,
            SK_PAINT_JOIN_MITER,
            1.2,
            false
        ));
        // Perspective + non-zero stroke -> must path; hairline + perspective -> ok
        assert!(rect_must_be_pathed(
            false,
            false,
            SK_PAINT_STYLE_STROKE,
            2.0,
            SK_PAINT_JOIN_MITER,
            4.0,
            true
        ));
        assert!(!rect_must_be_pathed(
            false,
            false,
            SK_PAINT_STYLE_STROKE,
            0.0,
            SK_PAINT_JOIN_MITER,
            4.0,
            true
        ));
        // Round join on stroke -> must path
        assert!(rect_must_be_pathed(
            false,
            false,
            SK_PAINT_STYLE_STROKE,
            2.0,
            SK_PAINT_JOIN_ROUND,
            4.0,
            false
        ));
        // Text predicates
        assert!(!text_must_be_pathed(SK_PAINT_STYLE_FILL, false, false));
        assert!(text_must_be_pathed(SK_PAINT_STYLE_STROKE, false, false));
        assert!(text_must_be_pathed(
            SK_PAINT_STYLE_STROKE_AND_FILL,
            false,
            false
        ));
        assert!(text_must_be_pathed(SK_PAINT_STYLE_FILL, true, false));
        assert!(text_must_be_pathed(SK_PAINT_STYLE_FILL, false, true));
    }

    #[test]
    fn matrix_affine_and_perspective_projection() {
        let affine = [2.0, 0.5, 10.0, -0.25, 3.0, 20.0, 0.0, 0.0, 1.0];
        let xps = matrix_as_xps_affine(&affine).expect("affine");
        assert_eq!(
            xps,
            XpsMatrix {
                m11: 2.0,
                m12: -0.25,
                m21: 0.5,
                m22: 3.0,
                m31: 10.0,
                m32: 20.0
            }
        );
        assert!(!matrix_is_translate_only(&affine));

        let trans = [1.0, 0.0, 5.0, 0.0, 1.0, -7.0, 0.0, 0.0, 1.0];
        assert!(matrix_is_translate_only(&trans));

        let persp = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.5, 1.0];
        assert!(matrix_as_xps_affine(&persp).is_none());
        let p = matrix_map_point(&persp, XpsPoint::new(4.0, 2.0));
        // w = 0.5*2 + 1 = 2.0 -> (4/2, 2/2) = (2, 1)
        assert!((p.x - 2.0).abs() < 1e-6);
        assert!((p.y - 1.0).abs() < 1e-6);
    }

    #[test]
    fn rect_to_rect_mapping() {
        let src = SkLtrbRect::new(10.0, 20.0, 30.0, 60.0);
        let dst = SkLtrbRect::new(100.0, 200.0, 140.0, 280.0);
        let m = matrix_rect_to_rect_or_identity(src, dst);
        let mapped = matrix_map_rect(&m, src);
        assert!((mapped.left - dst.left).abs() < 1e-5);
        assert!((mapped.top - dst.top).abs() < 1e-5);
        assert!((mapped.right - dst.right).abs() < 1e-5);
        assert!((mapped.bottom - dst.bottom).abs() < 1e-5);

        // Empty src yields identity
        let empty = SkLtrbRect::new(5.0, 5.0, 5.0, 10.0);
        let id = matrix_rect_to_rect_or_identity(empty, dst);
        assert_eq!(id, [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]);
    }

    #[test]
    fn skip_draw_alpha_and_matrix_concat() {
        assert!(should_skip_draw(true, 255, true));
        assert!(should_skip_draw(false, 0, true));
        assert!(!should_skip_draw(false, 0, false));
        assert!(!should_skip_draw(false, 1, true));
        assert!((alpha_to_opacity(0) - 0.0).abs() < 1e-6);
        assert!((alpha_to_opacity(255) - 1.0).abs() < 1e-6);

        let t = [1.0, 0.0, 10.0, 0.0, 1.0, 20.0, 0.0, 0.0, 1.0];
        let s = [2.0, 0.0, 0.0, 0.0, 3.0, 0.0, 0.0, 0.0, 1.0];
        let ts = matrix_concat(&t, &s);
        let p = matrix_map_point(&ts, XpsPoint::new(1.0, 1.0));
        assert_eq!(p, XpsPoint::new(12.0, 23.0));
    }
}
