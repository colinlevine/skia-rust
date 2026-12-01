//! Safe Rust port of analytic geometry & noise fragment processors:
//! - `src/gpu/ganesh/effects/GrOvalEffect.cpp`
//! - `src/gpu/ganesh/effects/GrConvexPolyEffect.cpp`
//! - `src/gpu/ganesh/effects/GrRRectEffect.cpp`
//! - `src/gpu/ganesh/effects/GrPerlinNoise2Effect.cpp`

use std::fmt::Write;

pub const SCALAR_NEARLY_ZERO: f32 = 1.0 / 4096.0;

#[inline]
fn nearly_zero(x: f32, tolerance: f32) -> bool {
    x.abs() <= tolerance
}

#[inline]
fn nearly_equal(x: f32, y: f32, tolerance: f32) -> bool {
    (x - y).abs() <= tolerance
}

/// Matches `GrClipEdgeType`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum ClipEdgeType {
    FillBW = 0,
    FillAA = 1,
    InverseFillBW = 2,
    InverseFillAA = 3,
}

impl ClipEdgeType {
    #[inline]
    pub const fn from_u32(v: u32) -> Self {
        match v {
            0 => Self::FillBW,
            1 => Self::FillAA,
            2 => Self::InverseFillBW,
            _ => Self::InverseFillAA,
        }
    }

    #[inline]
    pub const fn is_aa(self) -> bool {
        matches!(self, Self::FillAA | Self::InverseFillAA)
    }

    #[inline]
    pub const fn is_inverse_fill(self) -> bool {
        matches!(self, Self::InverseFillBW | Self::InverseFillAA)
    }

    #[inline]
    pub const fn invert(self) -> Self {
        match self {
            Self::FillBW => Self::InverseFillBW,
            Self::FillAA => Self::InverseFillAA,
            Self::InverseFillBW => Self::FillBW,
            Self::InverseFillAA => Self::FillAA,
        }
    }
}

// ============================================================================
// 1. GrOvalEffect (`GrOvalEffect.cpp`)
// ============================================================================

#[derive(Copy, Clone, Debug, PartialEq)]
pub enum OvalClassification {
    Circle { center_x: f32, center_y: f32, radius: f32 },
    Ellipse { center_x: f32, center_y: f32, rx: f32, ry: f32 },
}

/// Exact port of `GrOvalEffect::Make` geometry classification.
pub fn classify_oval(rect: [f32; 4]) -> OvalClassification {
    let mut w = rect[2] - rect[0];
    let mut h = rect[3] - rect[1];
    if nearly_equal(w, h, SCALAR_NEARLY_ZERO) {
        w /= 2.0;
        OvalClassification::Circle {
            center_x: rect[0] + w,
            center_y: rect[1] + w,
            radius: w,
        }
    } else {
        w /= 2.0;
        h /= 2.0;
        OvalClassification::Ellipse {
            center_x: rect[0] + w,
            center_y: rect[1] + h,
            rx: w,
            ry: h,
        }
    }
}

// ============================================================================
// 2. GrConvexPolyEffect (`GrConvexPolyEffect.cpp`)
// ============================================================================

pub const CONVEX_POLY_MAX_EDGES: usize = 8;

/// Computes normalized edge equations from line segments matching `GrConvexPolyEffect::Make(path)`.
/// `is_ccw`: `true` if `SkPathFirstDirection::kCCW`, `false` if `kCW`.
/// Returns `Some(edge_count)` on success, or `None` if more than `CONVEX_POLY_MAX_EDGES` edges.
pub fn convex_poly_edges_from_segments(
    segments: &[([f32; 2], [f32; 2])],
    is_ccw: bool,
    out_edges: &mut [f32; 3 * CONVEX_POLY_MAX_EDGES],
) -> Option<usize> {
    let mut n = 0usize;
    for &(p0, p1) in segments {
        if n >= CONVEX_POLY_MAX_EDGES {
            return None;
        }
        if p0[0] != p1[0] || p0[1] != p1[1] {
            let xx = (p1[0] - p0[0]) as f64;
            let yy = (p1[1] - p0[1]) as f64;
            // Matches SkVector::normalize() (`SkPoint::setPointLength`) bit-for-bit:
            // compute `dscale = 1.0 / sqrt(xx*xx + yy*yy)` in f64 and multiply in f64 before cast to f32.
            let dmag = (xx * xx + yy * yy).sqrt();
            let dscale = 1.0 / dmag;
            let nx = (xx * dscale) as f32;
            let ny = (yy * dscale) as f32;
            let (vx, vy) = if !nx.is_finite() || !ny.is_finite() || (nx == 0.0 && ny == 0.0) {
                (0.0_f32, 0.0_f32)
            } else {
                (nx, ny)
            };
            if is_ccw {
                out_edges[3 * n] = vy;
                out_edges[3 * n + 1] = -vx;
            } else {
                out_edges[3 * n] = -vy;
                out_edges[3 * n + 1] = vx;
            }
            out_edges[3 * n + 2] = -(out_edges[3 * n] * p1[0] + out_edges[3 * n + 1] * p1[1]);
            n += 1;
        }
    }
    Some(n)
}

/// Outsets edges by 0.5 as done in `GrConvexPolyEffect::GrConvexPolyEffect`.
pub fn convex_poly_outset_edges(edges: &mut [f32], edge_count: usize) {
    for i in 0..edge_count {
        edges[3 * i + 2] += 0.5;
    }
}

/// Exact port of `GrConvexPolyEffect::onAddToKey`.
#[inline]
pub const fn convex_poly_key(edge_count: u32, edge_type: ClipEdgeType) -> u32 {
    (edge_count << 3) | (edge_type as u32)
}

/// Exact port of `GrConvexPolyEffect::Impl::emitCode`.
pub fn emit_convex_poly_code(
    edge_count: usize,
    edge_type: ClipEdgeType,
    edge_array_name: &str,
    input_sample: &str,
) -> String {
    let mut code = String::with_capacity(256);
    code.push_str("float alpha = 1.0;\nfloat edge;\n");
    for i in 0..edge_count {
        let _ = write!(
            code,
            "edge = dot(float3({edge_array_name}[{i}]), sk_FragCoord.xy1);\n"
        );
        if edge_type.is_aa() {
            code.push_str("alpha *= saturate(edge);\n");
        } else {
            code.push_str("alpha *= step(0.5, edge);\n");
        }
    }
    if edge_type.is_inverse_fill() {
        code.push_str("alpha = 1.0 - alpha;\n");
    }
    let _ = write!(code, "return {input_sample} * half(alpha);\n");
    code
}

// ============================================================================
// 3. GrRRectEffect (`GrRRectEffect.cpp`)
// ============================================================================

pub const RRECT_RADIUS_MIN: f32 = 0.5;

/// Corner flag constants matching `CircularRRectEffect::CornerFlags`.
pub const CORNER_NONE: u32 = 0;
pub const CORNER_TOP_LEFT: u32 = 1 << 0;
pub const CORNER_TOP_RIGHT: u32 = 1 << 1;
pub const CORNER_BOTTOM_RIGHT: u32 = 1 << 2;
pub const CORNER_BOTTOM_LEFT: u32 = 1 << 3;
pub const CORNER_LEFT: u32 = CORNER_TOP_LEFT | CORNER_BOTTOM_LEFT;
pub const CORNER_TOP: u32 = CORNER_TOP_LEFT | CORNER_TOP_RIGHT;
pub const CORNER_RIGHT: u32 = CORNER_TOP_RIGHT | CORNER_BOTTOM_RIGHT;
pub const CORNER_BOTTOM: u32 = CORNER_BOTTOM_LEFT | CORNER_BOTTOM_RIGHT;
pub const CORNER_ALL: u32 =
    CORNER_TOP_LEFT | CORNER_TOP_RIGHT | CORNER_BOTTOM_LEFT | CORNER_BOTTOM_RIGHT;

/// Matches `SkRRect::Type`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum RRectType {
    Empty = 0,
    Rect = 1,
    Oval = 2,
    Simple = 3,
    NinePatch = 4,
    Complex = 5,
}

impl RRectType {
    #[inline]
    pub const fn from_i32(v: i32) -> Self {
        match v {
            0 => Self::Empty,
            1 => Self::Rect,
            2 => Self::Oval,
            3 => Self::Simple,
            4 => Self::NinePatch,
            _ => Self::Complex,
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub enum RRectDecision {
    Fail,
    Rect,
    Oval,
    Circular {
        corner_flags: u32,
        squashed_radii: bool,
        radii: [[f32; 2]; 4],
    },
    Elliptical,
}

/// Exact port of `GrRRectEffect::Make` classification logic.
pub fn classify_rrect(
    rrect_type: RRectType,
    is_simple_circular: bool,
    radii: [[f32; 2]; 4],
) -> RRectDecision {
    match rrect_type {
        RRectType::Rect => RRectDecision::Rect,
        RRectType::Oval => RRectDecision::Oval,
        RRectType::Simple => {
            if radii[0][0] < RRECT_RADIUS_MIN || radii[0][1] < RRECT_RADIUS_MIN {
                RRectDecision::Rect
            } else if is_simple_circular {
                RRectDecision::Circular {
                    corner_flags: CORNER_ALL,
                    squashed_radii: false,
                    radii,
                }
            } else {
                RRectDecision::Elliptical
            }
        }
        RRectType::NinePatch | RRectType::Complex => {
            let mut circular_radius = 0.0f32;
            let mut corner_flags = 0u32;
            let mut out_radii = radii;
            let mut squashed_radii = false;

            for c in 0..4usize {
                let rx = out_radii[c][0];
                let ry = out_radii[c][1];
                if (rx == 0.0) != (ry == 0.0) {
                    return RRectDecision::Fail;
                }
                if rx == 0.0 {
                    continue;
                }
                if rx < RRECT_RADIUS_MIN || ry < RRECT_RADIUS_MIN {
                    out_radii[c] = [0.0, 0.0];
                    squashed_radii = true;
                    continue;
                }
                if rx != ry {
                    corner_flags = !0u32;
                    break;
                }
                if corner_flags == 0 {
                    circular_radius = rx;
                    corner_flags = 1u32 << c;
                } else {
                    if rx != circular_radius {
                        corner_flags = !0u32;
                        break;
                    }
                    corner_flags |= 1u32 << c;
                }
            }

            match corner_flags {
                CORNER_ALL
                | CORNER_TOP_LEFT
                | CORNER_TOP_RIGHT
                | CORNER_BOTTOM_RIGHT
                | CORNER_BOTTOM_LEFT
                | CORNER_LEFT
                | CORNER_TOP
                | CORNER_RIGHT
                | CORNER_BOTTOM => RRectDecision::Circular {
                    corner_flags,
                    squashed_radii,
                    radii: out_radii,
                },
                CORNER_NONE => RRectDecision::Rect,
                _ => {
                    let ul = radii[0];
                    let lr = radii[2];
                    if rrect_type == RRectType::NinePatch
                        && ul[0] >= RRECT_RADIUS_MIN
                        && ul[1] >= RRECT_RADIUS_MIN
                        && lr[0] >= RRECT_RADIUS_MIN
                        && lr[1] >= RRECT_RADIUS_MIN
                    {
                        RRectDecision::Elliptical
                    } else {
                        RRectDecision::Fail
                    }
                }
            }
        }
        RRectType::Empty => RRectDecision::Fail,
    }
}

/// Exact port of `CircularRRectEffect::onAddToKey`.
#[inline]
pub const fn circular_rrect_key(corner_flags: u32, edge_type: ClipEdgeType) -> u32 {
    (corner_flags << 3) | (edge_type as u32)
}

/// Exact port of `CircularRRectEffect::Impl::onSetData`.
/// Returns `(inner_rect [l,t,r,b], radius_plus_half [r+0.5, 1/(r+0.5)])`.
pub fn circular_rrect_uniforms(
    bounds: [f32; 4],
    radii: [[f32; 2]; 4],
    corner_flags: u32,
) -> ([f32; 4], [f32; 2]) {
    let mut rect = bounds;
    let radius = match corner_flags {
        CORNER_ALL => {
            let r = radii[0][0];
            rect[0] += r;
            rect[1] += r;
            rect[2] -= r;
            rect[3] -= r;
            r
        }
        CORNER_TOP_LEFT => {
            let r = radii[0][0];
            rect[0] += r;
            rect[1] += r;
            rect[2] += 0.5;
            rect[3] += 0.5;
            r
        }
        CORNER_TOP_RIGHT => {
            let r = radii[1][0];
            rect[0] -= 0.5;
            rect[1] += r;
            rect[2] -= r;
            rect[3] += 0.5;
            r
        }
        CORNER_BOTTOM_RIGHT => {
            let r = radii[2][0];
            rect[0] -= 0.5;
            rect[1] -= 0.5;
            rect[2] -= r;
            rect[3] -= r;
            r
        }
        CORNER_BOTTOM_LEFT => {
            let r = radii[3][0];
            rect[0] += r;
            rect[1] -= 0.5;
            rect[2] += 0.5;
            rect[3] -= r;
            r
        }
        CORNER_LEFT => {
            let r = radii[0][0];
            rect[0] += r;
            rect[1] += r;
            rect[2] += 0.5;
            rect[3] -= r;
            r
        }
        CORNER_TOP => {
            let r = radii[0][0];
            rect[0] += r;
            rect[1] += r;
            rect[2] -= r;
            rect[3] += 0.5;
            r
        }
        CORNER_RIGHT => {
            let r = radii[1][0];
            rect[0] -= 0.5;
            rect[1] += r;
            rect[2] -= r;
            rect[3] -= r;
            r
        }
        CORNER_BOTTOM => {
            let r = radii[3][0];
            rect[0] += r;
            rect[1] -= 0.5;
            rect[2] -= r;
            rect[3] -= r;
            r
        }
        _ => 0.0,
    };
    let r_plus_half = radius + 0.5;
    (rect, [r_plus_half, 1.0 / r_plus_half])
}

/// Exact port of `CircularRRectEffect::Impl::emitCode`.
pub fn emit_circular_rrect_code(
    corner_flags: u32,
    edge_type: ClipEdgeType,
    float_is_32_bits: bool,
    rect_name: &str,
    radius_plus_half_name: &str,
    input_sample: &str,
) -> String {
    let clamped_circle_distance = if !float_is_32_bits {
        format!(
            "saturate({radius_plus_half_name}.x * (1.0 - length(dxy * {radius_plus_half_name}.y)))"
        )
    } else {
        format!("saturate({radius_plus_half_name}.x - length(dxy))")
    };

    let mut code = String::with_capacity(512);
    match corner_flags {
        CORNER_ALL => {
            let _ = write!(code, "float2 dxy0 = {rect_name}.LT - sk_FragCoord.xy;");
            let _ = write!(code, "float2 dxy1 = sk_FragCoord.xy - {rect_name}.RB;");
            code.push_str("float2 dxy = max(max(dxy0, dxy1), 0.0);");
            let _ = write!(code, "half alpha = half({clamped_circle_distance});");
        }
        CORNER_TOP_LEFT => {
            let _ = write!(code, "float2 dxy = max({rect_name}.LT - sk_FragCoord.xy, 0.0);");
            let _ = write!(code, "half rightAlpha = half(saturate({rect_name}.R - sk_FragCoord.x));");
            let _ = write!(code, "half bottomAlpha = half(saturate({rect_name}.B - sk_FragCoord.y));");
            let _ = write!(
                code,
                "half alpha = bottomAlpha * rightAlpha * half({clamped_circle_distance});"
            );
        }
        CORNER_TOP_RIGHT => {
            let _ = write!(
                code,
                "float2 dxy = max(float2(sk_FragCoord.x - {rect_name}.R, {rect_name}.T - sk_FragCoord.y), 0.0);"
            );
            let _ = write!(code, "half leftAlpha = half(saturate(sk_FragCoord.x - {rect_name}.L));");
            let _ = write!(code, "half bottomAlpha = half(saturate({rect_name}.B - sk_FragCoord.y));");
            let _ = write!(
                code,
                "half alpha = bottomAlpha * leftAlpha * half({clamped_circle_distance});"
            );
        }
        CORNER_BOTTOM_RIGHT => {
            let _ = write!(code, "float2 dxy = max(sk_FragCoord.xy - {rect_name}.RB, 0.0);");
            let _ = write!(code, "half leftAlpha = half(saturate(sk_FragCoord.x - {rect_name}.L));");
            let _ = write!(code, "half topAlpha = half(saturate(sk_FragCoord.y - {rect_name}.T));");
            let _ = write!(
                code,
                "half alpha = topAlpha * leftAlpha * half({clamped_circle_distance});"
            );
        }
        CORNER_BOTTOM_LEFT => {
            let _ = write!(
                code,
                "float2 dxy = max(float2({rect_name}.L - sk_FragCoord.x, sk_FragCoord.y - {rect_name}.B), 0.0);"
            );
            let _ = write!(code, "half rightAlpha = half(saturate({rect_name}.R - sk_FragCoord.x));");
            let _ = write!(code, "half topAlpha = half(saturate(sk_FragCoord.y - {rect_name}.T));");
            let _ = write!(
                code,
                "half alpha = topAlpha * rightAlpha * half({clamped_circle_distance});"
            );
        }
        CORNER_LEFT => {
            let _ = write!(code, "float2 dxy0 = {rect_name}.LT - sk_FragCoord.xy;");
            let _ = write!(code, "float dy1 = sk_FragCoord.y - {rect_name}.B;");
            code.push_str("float2 dxy = max(float2(dxy0.x, max(dxy0.y, dy1)), 0.0);");
            let _ = write!(code, "half rightAlpha = half(saturate({rect_name}.R - sk_FragCoord.x));");
            let _ = write!(
                code,
                "half alpha = rightAlpha * half({clamped_circle_distance});"
            );
        }
        CORNER_TOP => {
            let _ = write!(code, "float2 dxy0 = {rect_name}.LT - sk_FragCoord.xy;");
            let _ = write!(code, "float dx1 = sk_FragCoord.x - {rect_name}.R;");
            code.push_str("float2 dxy = max(float2(max(dxy0.x, dx1), dxy0.y), 0.0);");
            let _ = write!(code, "half bottomAlpha = half(saturate({rect_name}.B - sk_FragCoord.y));");
            let _ = write!(
                code,
                "half alpha = bottomAlpha * half({clamped_circle_distance});"
            );
        }
        CORNER_RIGHT => {
            let _ = write!(code, "float dy0 = {rect_name}.T - sk_FragCoord.y;");
            let _ = write!(code, "float2 dxy1 = sk_FragCoord.xy - {rect_name}.RB;");
            code.push_str("float2 dxy = max(float2(dxy1.x, max(dy0, dxy1.y)), 0.0);");
            let _ = write!(code, "half leftAlpha = half(saturate(sk_FragCoord.x - {rect_name}.L));");
            let _ = write!(
                code,
                "half alpha = leftAlpha * half({clamped_circle_distance});"
            );
        }
        CORNER_BOTTOM => {
            let _ = write!(code, "float dx0 = {rect_name}.L - sk_FragCoord.x;");
            let _ = write!(code, "float2 dxy1 = sk_FragCoord.xy - {rect_name}.RB;");
            code.push_str("float2 dxy = max(float2(max(dx0, dxy1.x), dxy1.y), 0.0);");
            let _ = write!(code, "half topAlpha = half(saturate(sk_FragCoord.y - {rect_name}.T));");
            let _ = write!(
                code,
                "half alpha = topAlpha * half({clamped_circle_distance});"
            );
        }
        _ => {}
    }

    if edge_type == ClipEdgeType::InverseFillAA {
        code.push_str("alpha = 1.0 - alpha;");
    }
    let _ = write!(code, "return {input_sample} * alpha;");
    code
}

/// Exact port of `elliptical_effect_uses_scale`.
pub fn elliptical_rrect_uses_scale(
    reduced_shader_mode: bool,
    float_is_32_bits: bool,
    ul: [f32; 2],
    lr: [f32; 2],
) -> bool {
    if reduced_shader_mode || !float_is_32_bits {
        return true;
    }
    let max_radius = ul[0].max(ul[1]).max(lr[0].max(lr[1]));
    nearly_zero(1.0 / (max_radius * max_radius), SCALAR_NEARLY_ZERO)
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct EllipticalRRectUniforms {
    pub inner_rect: [f32; 4],
    pub inv_radii_sqd: [f32; 4], // 2 floats used for Simple, 4 for NinePatch
    pub inv_radii_count: usize,
    pub has_scale: bool,
    pub scale: [f32; 2],
}

/// Exact port of `EllipticalRRectEffect::Impl::onSetData`.
pub fn elliptical_rrect_uniforms(
    rrect_type: RRectType,
    bounds: [f32; 4],
    ul: [f32; 2],
    lr: [f32; 2],
    use_scale: bool,
) -> EllipticalRRectUniforms {
    let mut rect = bounds;
    match rrect_type {
        RRectType::Simple => {
            rect[0] += ul[0];
            rect[1] += ul[1];
            rect[2] -= ul[0];
            rect[3] -= ul[1];
            if use_scale {
                if ul[0] > ul[1] {
                    EllipticalRRectUniforms {
                        inner_rect: rect,
                        inv_radii_sqd: [1.0, (ul[0] * ul[0]) / (ul[1] * ul[1]), 0.0, 0.0],
                        inv_radii_count: 2,
                        has_scale: true,
                        scale: [ul[0], 1.0 / ul[0]],
                    }
                } else {
                    EllipticalRRectUniforms {
                        inner_rect: rect,
                        inv_radii_sqd: [(ul[1] * ul[1]) / (ul[0] * ul[0]), 1.0, 0.0, 0.0],
                        inv_radii_count: 2,
                        has_scale: true,
                        scale: [ul[1], 1.0 / ul[1]],
                    }
                }
            } else {
                EllipticalRRectUniforms {
                    inner_rect: rect,
                    inv_radii_sqd: [1.0 / (ul[0] * ul[0]), 1.0 / (ul[1] * ul[1]), 0.0, 0.0],
                    inv_radii_count: 2,
                    has_scale: false,
                    scale: [0.0, 0.0],
                }
            }
        }
        RRectType::NinePatch => {
            rect[0] += ul[0];
            rect[1] += ul[1];
            rect[2] -= lr[0];
            rect[3] -= lr[1];
            if use_scale {
                let scale = ul[0].max(ul[1]).max(lr[0].max(lr[1]));
                let scale_sqd = scale * scale;
                EllipticalRRectUniforms {
                    inner_rect: rect,
                    inv_radii_sqd: [
                        scale_sqd / (ul[0] * ul[0]),
                        scale_sqd / (ul[1] * ul[1]),
                        scale_sqd / (lr[0] * lr[0]),
                        scale_sqd / (lr[1] * lr[1]),
                    ],
                    inv_radii_count: 4,
                    has_scale: true,
                    scale: [scale, 1.0 / scale],
                }
            } else {
                EllipticalRRectUniforms {
                    inner_rect: rect,
                    inv_radii_sqd: [
                        1.0 / (ul[0] * ul[0]),
                        1.0 / (ul[1] * ul[1]),
                        1.0 / (lr[0] * lr[0]),
                        1.0 / (lr[1] * lr[1]),
                    ],
                    inv_radii_count: 4,
                    has_scale: false,
                    scale: [0.0, 0.0],
                }
            }
        }
        _ => EllipticalRRectUniforms {
            inner_rect: rect,
            inv_radii_sqd: [0.0; 4],
            inv_radii_count: 0,
            has_scale: false,
            scale: [0.0; 2],
        },
    }
}

/// Exact port of `EllipticalRRectEffect::Impl::emitCode`.
pub fn emit_elliptical_rrect_code(
    rrect_type: RRectType,
    edge_type: ClipEdgeType,
    rect_name: &str,
    inv_radii_name: &str,
    scale_name: Option<&str>,
    input_sample: &str,
) -> String {
    let mut code = String::with_capacity(512);
    let _ = write!(code, "float2 dxy0 = {rect_name}.LT - sk_FragCoord.xy;");
    let _ = write!(code, "float2 dxy1 = sk_FragCoord.xy - {rect_name}.RB;");

    match rrect_type {
        RRectType::Simple => {
            code.push_str("float2 dxy = max(max(dxy0, dxy1), 0.0);");
            if let Some(sn) = scale_name {
                let _ = write!(code, "dxy *= {sn}.y;");
            }
            let _ = write!(code, "float2 Z = dxy * {inv_radii_name}.xy;");
        }
        RRectType::NinePatch => {
            if let Some(sn) = scale_name {
                let _ = write!(code, "dxy0 *= {sn}.y;");
                let _ = write!(code, "dxy1 *= {sn}.y;");
            }
            code.push_str("float2 dxy = max(max(dxy0, dxy1), 0.0);");
            let _ = write!(
                code,
                "float2 Z = max(max(dxy0 * {inv_radii_name}.xy, dxy1 * {inv_radii_name}.zw), 0.0);"
            );
        }
        _ => {}
    }

    code.push_str("half implicit = half(dot(Z, dxy) - 1.0);");
    code.push_str("half grad_dot = half(4.0 * dot(Z, Z));");
    code.push_str("grad_dot = max(grad_dot, 1.0e-4);");
    code.push_str("half approx_dist = implicit * half(inversesqrt(grad_dot));");
    if let Some(sn) = scale_name {
        let _ = write!(code, "approx_dist *= {sn}.x;");
    }
    if edge_type == ClipEdgeType::FillAA {
        code.push_str("half alpha = clamp(0.5 - approx_dist, 0.0, 1.0);");
    } else {
        code.push_str("half alpha = clamp(0.5 + approx_dist, 0.0, 1.0);");
    }
    let _ = write!(code, "return {input_sample} * alpha;");
    code
}

// ============================================================================
// 4. GrPerlinNoise2Effect (`GrPerlinNoise2Effect.cpp`)
// ============================================================================

/// Matches `SkPerlinNoiseShaderType`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PerlinNoiseType {
    FractalNoise = 0,
    Turbulence = 1,
}

impl PerlinNoiseType {
    #[inline]
    pub const fn from_i32(v: i32) -> Self {
        match v {
            0 => Self::FractalNoise,
            _ => Self::Turbulence,
        }
    }
}

/// Exact port of `GrPerlinNoise2Effect::onAddToKey`.
#[inline]
pub const fn perlin_noise_key(
    num_octaves: i32,
    noise_type: PerlinNoiseType,
    stitch_tiles: bool,
) -> u32 {
    let mut key = (num_octaves as u32) << 3;
    key |= match noise_type {
        PerlinNoiseType::FractalNoise => 0x1,
        PerlinNoiseType::Turbulence => 0x2,
    };
    if stitch_tiles {
        key |= 0x4;
    }
    key
}

/// Exact port of `GrPerlinNoise2Effect::Impl::emitHelper` body string.
pub fn emit_perlin_noise_helper_body(
    stitch_tiles: bool,
    perlin_rounding_fix: bool,
    sample_x: &str,
    sample_y: &str,
    sample_a: &str,
    sample_b: &str,
    sample_c: &str,
    sample_d: &str,
) -> String {
    let mut code = String::with_capacity(1024);
    code.push_str(
        "half4 floorVal;\
         floorVal.xy = floor(noiseVec);\
         floorVal.zw = floorVal.xy + half2(1);\
         half2 fractVal = fract(noiseVec);\
         half2 noiseSmooth = smoothstep(0, 1, fractVal);",
    );
    if stitch_tiles {
        code.push_str("floorVal -= step(stitchData.xyxy, floorVal) * stitchData.xyxy;");
    }
    let _ = write!(code, "half2 latticeIdx = half2({sample_x}.a, {sample_y}.a);");
    if perlin_rounding_fix {
        code.push_str(
            "latticeIdx = floor(latticeIdx * half2(255.0) + half2(0.5)) * half2(0.003921569);",
        );
    }
    code.push_str("half4 bcoords = 256*latticeIdx.xyxy + floorVal.yyww;");

    const DOT_LATTICE: &str = "dot((lattice.ga + lattice.rb*0.00390625)*2 - half2(1), fractVal)";

    let _ = write!(code, "half4 lattice = {sample_a};");
    let _ = write!(code, "half u = {DOT_LATTICE};");
    code.push_str("fractVal.x -= 1.0;");
    let _ = write!(code, "lattice = {sample_b};");
    let _ = write!(code, "half v = {DOT_LATTICE};");
    code.push_str("half a = mix(u, v, noiseSmooth.x);");
    code.push_str("fractVal.y -= 1.0;");
    let _ = write!(code, "lattice = {sample_c};");
    let _ = write!(code, "v = {DOT_LATTICE};");
    code.push_str("fractVal.x += 1.0;");
    let _ = write!(code, "lattice = {sample_d};");
    let _ = write!(code, "u = {DOT_LATTICE};");
    code.push_str("half b = mix(u, v, noiseSmooth.x);");
    code.push_str("return mix(a, b, noiseSmooth.y);");
    code
}

/// Exact port of `GrPerlinNoise2Effect::Impl::emitCode` main body string.
pub fn emit_perlin_noise_main_code(
    noise_type: PerlinNoiseType,
    num_octaves: i32,
    stitch_tiles: bool,
    noise_func_name: &str,
    sample_coord: &str,
    base_freq_uni: &str,
    stitch_data_uni: Option<&str>,
) -> String {
    let mut code = String::with_capacity(512);
    let _ = write!(
        code,
        "half2 noiseVec = half2(({sample_coord} + 0.5) * {base_freq_uni});"
    );
    code.push_str("half4 color = half4(0);");
    if stitch_tiles {
        let su = stitch_data_uni.unwrap_or("");
        let _ = write!(code, "half2 stitchData = {su};");
    }
    code.push_str("half ratio = 1.0;");
    let _ = write!(code, "for (int octave = 0; octave < {num_octaves}; ++octave) {{");
    code.push_str("color += ");
    if noise_type != PerlinNoiseType::FractalNoise {
        code.push_str("abs(");
    }
    if stitch_tiles {
        let _ = write!(
            code,
            "half4({noise_func_name}(0.5, noiseVec, stitchData), {noise_func_name}(1.5, noiseVec, stitchData),{noise_func_name}(2.5, noiseVec, stitchData), {noise_func_name}(3.5, noiseVec, stitchData))"
        );
    } else {
        let _ = write!(
            code,
            "half4({noise_func_name}(0.5, noiseVec), {noise_func_name}(1.5, noiseVec),{noise_func_name}(2.5, noiseVec), {noise_func_name}(3.5, noiseVec))"
        );
    }
    if noise_type != PerlinNoiseType::FractalNoise {
        code.push(')');
    }
    code.push_str(" * ratio;");
    code.push_str("noiseVec *= half2(2.0);ratio *= 0.5;");
    if stitch_tiles {
        code.push_str("stitchData *= half2(2.0);");
    }
    code.push('}');
    if noise_type == PerlinNoiseType::FractalNoise {
        code.push_str("color = color * half4(0.5) + half4(0.5);");
    }
    code.push_str("color = saturate(color);");
    code.push_str("return half4(color.rgb * color.aaa, color.a);");
    code
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oval_classification() {
        assert_eq!(
            classify_oval([10.0, 20.0, 30.0, 40.0]),
            OvalClassification::Circle {
                center_x: 20.0,
                center_y: 30.0,
                radius: 10.0
            }
        );
        assert_eq!(
            classify_oval([0.0, 0.0, 20.0, 10.0]),
            OvalClassification::Ellipse {
                center_x: 10.0,
                center_y: 5.0,
                rx: 10.0,
                ry: 5.0
            }
        );
    }

    #[test]
    fn convex_poly_edge_math() {
        let segs = [
            ([0.0, 0.0], [10.0, 0.0]),
            ([10.0, 0.0], [10.0, 10.0]),
            ([10.0, 10.0], [0.0, 10.0]),
            ([0.0, 10.0], [0.0, 0.0]),
        ];
        let mut edges = [0.0f32; 3 * CONVEX_POLY_MAX_EDGES];
        let n = convex_poly_edges_from_segments(&segs, false, &mut edges).unwrap();
        assert_eq!(n, 4);
        convex_poly_outset_edges(&mut edges, n);
        // Edge 0: (0,0)->(10,0), CW => normal (0, 1), d = 0 + 0.5
        assert!((edges[0] - 0.0).abs() < 1e-6);
        assert!((edges[1] - 1.0).abs() < 1e-6);
        assert!((edges[2] - 0.5).abs() < 1e-6);
    }

    #[test]
    fn rrect_classification_and_uniforms() {
        // Tab case: top-left & top-right circular, bottom square
        let radii = [[5.0, 5.0], [5.0, 5.0], [0.0, 0.0], [0.0, 0.0]];
        let dec = classify_rrect(RRectType::Complex, false, radii);
        assert_eq!(
            dec,
            RRectDecision::Circular {
                corner_flags: CORNER_TOP,
                squashed_radii: false,
                radii
            }
        );

        let (rect, rph) = circular_rrect_uniforms([0.0, 0.0, 100.0, 50.0], radii, CORNER_TOP);
        assert_eq!(rect, [5.0, 5.0, 95.0, 50.5]);
        assert!((rph[0] - 5.5).abs() < 1e-6);

        let ell = elliptical_rrect_uniforms(
            RRectType::Simple,
            [0.0, 0.0, 100.0, 50.0],
            [10.0, 5.0],
            [10.0, 5.0],
            true,
        );
        assert_eq!(ell.inner_rect, [10.0, 5.0, 90.0, 45.0]);
        assert!((ell.inv_radii_sqd[0] - 1.0).abs() < 1e-6);
        assert!((ell.inv_radii_sqd[1] - 4.0).abs() < 1e-6);
        assert_eq!(ell.scale, [10.0, 0.1]);
    }

    #[test]
    fn perlin_noise_key_and_codegen() {
        assert_eq!(perlin_noise_key(4, PerlinNoiseType::FractalNoise, true), (4 << 3) | 0x5);
        assert_eq!(perlin_noise_key(3, PerlinNoiseType::Turbulence, false), (3 << 3) | 0x2);
        let helper = emit_perlin_noise_helper_body(true, true, "sx", "sy", "sa", "sb", "sc", "sd");
        assert!(helper.contains("0.003921569"));
        assert!(helper.contains("stitchData.xyxy"));
        let main = emit_perlin_noise_main_code(
            PerlinNoiseType::Turbulence,
            4,
            false,
            "nf",
            "p",
            "uFreq",
            None,
        );
        assert!(main.contains("abs("));
        assert!(main.contains("octave < 4"));
    }
}
