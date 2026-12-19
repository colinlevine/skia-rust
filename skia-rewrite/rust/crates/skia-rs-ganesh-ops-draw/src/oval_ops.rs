//! Safe Rust port of `src/gpu/ganesh/ops/GrOvalOpFactory.cpp`.
//!
//! Covers:
//! - `CircleGeometryProcessor`, `ButtCapDashedCircleGeometryProcessor`,
//!   `EllipseGeometryProcessor`, `DIEllipseGeometryProcessor` (GLSL codegen & keys)
//! - `CircleOp`, `ButtCapDashedCircleOp`, `EllipseOp`, `DIEllipseOp`,
//!   `CircularRRectOp`, `EllipticalRRectOp` (geometry setup, validation, vertex & index packing)
//! - `GrOvalOpFactory` parameter validation & factory dispatch helpers.

use crate::{
    ieee_float_divide, matrix_map_point, matrix_map_radius, matrix_map_rect, matrix_map_vector,
    matrix_scale_x, matrix_scale_y, matrix_skew_x, matrix_skew_y, point_length, point_normalize,
    rect_outset, scalar_mod, scalar_nearly_equal, scalar_nearly_zero, tri_strip_corners,
    IndexSink, PMColor4f, VertexSink, SCALAR_NEARLY_ZERO, SCALAR_PI, SCALAR_SQRT2,
};
use skia_rs_geometry::{Matrix, Point, Rect};

/// Matches `DIEllipseStyle` in `GrOvalOpFactory.cpp`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum DIEllipseStyle {
    Stroke = 0,
    Hairline = 1,
    Fill = 2,
}

impl DIEllipseStyle {
    pub fn from_u32(v: u32) -> Self {
        match v {
            0 => Self::Stroke,
            1 => Self::Hairline,
            _ => Self::Fill,
        }
    }
}

/// Matches `SkStrokeRec::Style`.
pub const STROKE_STYLE_HAIRLINE: i32 = 0;
pub const STROKE_STYLE_FILL: i32 = 1;
pub const STROKE_STYLE_STROKE: i32 = 2;
pub const STROKE_STYLE_STROKE_AND_FILL: i32 = 3;

/// Matches `SkPaint::Cap`.
pub const CAP_BUTT: i32 = 0;
pub const CAP_ROUND: i32 = 1;
pub const CAP_SQUARE: i32 = 2;

/// Matches `RRectType` in `GrOvalOpFactory.cpp`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum OvalRRectType {
    Fill = 0,
    Stroke = 1,
    Overstroke = 2,
}

impl OvalRRectType {
    pub fn from_i32(v: i32) -> Self {
        match v {
            0 => Self::Fill,
            1 => Self::Stroke,
            _ => Self::Overstroke,
        }
    }
}

// ============================================================================
// Static Octagon & RRect Tables
// ============================================================================

pub const OVAL_FILL_CIRCLE_INDICES: [u16; 24] = [
    0, 1, 8, 1, 2, 8, 2, 3, 8, 3, 4, 8, 4, 5, 8, 5, 6, 8, 6, 7, 8, 7, 0, 8,
];

pub const OVAL_STROKE_CIRCLE_INDICES: [u16; 48] = [
    0, 1, 9, 0, 9, 8, 1, 2, 10, 1, 10, 9, 2, 3, 11, 2, 11, 10, 3, 4, 12, 3, 12, 11,
    4, 5, 13, 4, 13, 12, 5, 6, 14, 5, 14, 13, 6, 7, 15, 6, 15, 14, 7, 0, 8, 7, 8, 15,
];

const OCT_OFFSET: f32 = 0.41421356237_f32;
pub const OCTAGON_OUTER: [Point; 8] = [
    Point::new(-OCT_OFFSET, -1.0),
    Point::new(OCT_OFFSET, -1.0),
    Point::new(1.0, -OCT_OFFSET),
    Point::new(1.0, OCT_OFFSET),
    Point::new(OCT_OFFSET, 1.0),
    Point::new(-OCT_OFFSET, 1.0),
    Point::new(-1.0, OCT_OFFSET),
    Point::new(-1.0, -OCT_OFFSET),
];

const COS_PI8: f32 = 0.923579533_f32;
const SIN_PI8: f32 = 0.382683432_f32;
pub const OCTAGON_INNER: [Point; 8] = [
    Point::new(-SIN_PI8, -COS_PI8),
    Point::new(SIN_PI8, -COS_PI8),
    Point::new(COS_PI8, -SIN_PI8),
    Point::new(COS_PI8, SIN_PI8),
    Point::new(SIN_PI8, COS_PI8),
    Point::new(-SIN_PI8, COS_PI8),
    Point::new(-COS_PI8, SIN_PI8),
    Point::new(-COS_PI8, -SIN_PI8),
];

/// Matches `gOverstrokeRRectIndices` in `GrOvalOpFactory.cpp` (78 entries total).
pub const OVERSTROKE_RRECT_INDICES: [u16; 78] = [
    // Overstroke quads (24)
    16, 17, 19, 16, 19, 18, 19, 17, 23, 19, 23, 21, 21, 23, 22, 21, 22, 20, 22, 16, 18, 22, 18, 20,
    // Corners (24)
    0, 1, 5, 0, 5, 4, 2, 3, 7, 2, 7, 6, 8, 9, 13, 8, 13, 12, 10, 11, 15, 10, 15, 14,
    // Edges (24)
    1, 2, 6, 1, 6, 5, 4, 5, 9, 4, 9, 8, 6, 7, 11, 6, 11, 10, 9, 10, 14, 9, 14, 13,
    // Center (6)
    5, 6, 10, 5, 10, 9,
];

pub const OVAL_INDICES_PER_OVERSTROKE_RRECT: usize = 78 - 6; // 72
pub const OVAL_INDICES_PER_FILL_RRECT: usize = 72 - 24 + 6; // 54
pub const OVAL_INDICES_PER_STROKE_RRECT: usize = 54 - 6; // 48
pub const OVAL_VERTS_PER_STANDARD_RRECT: i32 = 16;
pub const OVAL_VERTS_PER_OVERSTROKE_RRECT: i32 = 24;
pub const OVAL_NUM_RRECTS_IN_INDEX_BUFFER: i32 = 256;

#[inline]
pub fn oval_rrect_vert_count(t: OvalRRectType) -> i32 {
    match t {
        OvalRRectType::Fill | OvalRRectType::Stroke => OVAL_VERTS_PER_STANDARD_RRECT,
        OvalRRectType::Overstroke => OVAL_VERTS_PER_OVERSTROKE_RRECT,
    }
}

#[inline]
pub fn oval_rrect_index_count(t: OvalRRectType) -> usize {
    match t {
        OvalRRectType::Fill => OVAL_INDICES_PER_FILL_RRECT,
        OvalRRectType::Stroke => OVAL_INDICES_PER_STROKE_RRECT,
        OvalRRectType::Overstroke => OVAL_INDICES_PER_OVERSTROKE_RRECT,
    }
}

#[inline]
pub fn oval_rrect_indices(t: OvalRRectType) -> &'static [u16] {
    match t {
        OvalRRectType::Fill => &OVERSTROKE_RRECT_INDICES[24..24 + OVAL_INDICES_PER_FILL_RRECT],
        OvalRRectType::Stroke => &OVERSTROKE_RRECT_INDICES[24..24 + OVAL_INDICES_PER_STROKE_RRECT],
        OvalRRectType::Overstroke => &OVERSTROKE_RRECT_INDICES[0..OVAL_INDICES_PER_OVERSTROKE_RRECT],
    }
}

// ============================================================================
// GeometryProcessor GLSL Codegen
// ============================================================================

/// Emits `CircleGeometryProcessor::Impl::onEmitCode` fragment shader body.
pub fn circle_gp_emit_fs(
    stroke: bool,
    has_clip_plane: bool,
    has_isect_plane: bool,
    has_union_plane: bool,
    has_round_caps: bool,
    cap_radius_fs_in: &str,
    output_coverage: &str,
) -> String {
    let mut f = String::with_capacity(768);
    f.push_str(
        "float d = length(circleEdge.xy);\
         half distanceToOuterEdge = half(circleEdge.z * (1.0 - d));\
         half edgeAlpha = saturate(distanceToOuterEdge);",
    );
    if stroke {
        f.push_str(
            "half distanceToInnerEdge = half(circleEdge.z * (d - circleEdge.w));\
             half innerAlpha = saturate(distanceToInnerEdge);\
             edgeAlpha *= innerAlpha;",
        );
    }
    if has_clip_plane {
        f.push_str(
            "half clip = half(saturate(circleEdge.z * dot(circleEdge.xy, clipPlane.xy) + clipPlane.z));",
        );
        if has_isect_plane {
            f.push_str(
                "clip *= half(saturate(circleEdge.z * dot(circleEdge.xy, isectPlane.xy) + isectPlane.z));",
            );
        }
        if has_union_plane {
            f.push_str(
                "clip = saturate(clip + half(saturate(circleEdge.z * dot(circleEdge.xy, unionPlane.xy) + unionPlane.z)));",
            );
        }
        f.push_str("edgeAlpha *= clip;");
        if has_round_caps {
            f.push_str(&format!(
                "half dcap1 = half(circleEdge.z * ({cap_radius_fs_in} - length(circleEdge.xy - roundCapCenters.xy)));\
                 half dcap2 = half(circleEdge.z * ({cap_radius_fs_in} - length(circleEdge.xy - roundCapCenters.zw)));\
                 half capAlpha = (1 - clip) * (max(dcap1, 0) + max(dcap2, 0));\
                 edgeAlpha = min(edgeAlpha + capAlpha, 1.0);"
            ));
        }
    }
    f.push_str(&format!("half4 {output_coverage} = half4(edgeAlpha);"));
    f
}

/// Emits `ButtCapDashedCircleGeometryProcessor::Impl::onEmitCode` vertex shader body.
pub fn dashed_circle_gp_emit_vs(
    in_dash_params_name: &str,
    wrap_dashes_vs_out: &str,
    last_interval_vs_out: &str,
) -> String {
    format!(
        "float4 dashParams = {in_dash_params_name};\
         float4 wrapDashes;\
         half lastIntervalLength = mod(6.28318530718, half(dashParams.y));\
         if (0 == lastIntervalLength) {{\
         lastIntervalLength = half(dashParams.y);\
         }}\
         half offset = 0;\
         if (-dashParams.w >= lastIntervalLength) {{\
         offset = half(-dashParams.y);\
         }} else if (dashParams.w > dashParams.y - lastIntervalLength) {{\
         offset = half(dashParams.y);\
         }}\
         wrapDashes.x = -lastIntervalLength + offset - dashParams.w;\
         wrapDashes.y = min(wrapDashes.x + dashParams.x, 0);\
         offset = 0;\
         if (dashParams.w >= dashParams.x) {{\
         offset = half(dashParams.y);\
         }} else if (-dashParams.w > dashParams.y - dashParams.x) {{\
         offset = half(-dashParams.y);\
         }}\
         wrapDashes.z = lastIntervalLength + offset - dashParams.w;\
         wrapDashes.w = wrapDashes.z + dashParams.x;\
         wrapDashes.z = max(wrapDashes.z, lastIntervalLength);\
         {wrap_dashes_vs_out} = half4(wrapDashes);\
         {last_interval_vs_out} = lastIntervalLength;"
    )
}

/// Emits the helper function body for `coverage_from_dash_edge`.
pub const DASHED_CIRCLE_HELPER_FN_BODY: &str = "float linearDist;\
     angleToEdge = clamp(angleToEdge, -3.1415, 3.1415);\
     linearDist = diameter * sin(angleToEdge / 2);\
     return saturate(linearDist + 0.5);";

/// Emits `ButtCapDashedCircleGeometryProcessor::Impl::onEmitCode` fragment shader body.
pub fn dashed_circle_gp_emit_fs(
    wrap_dashes_fs_in: &str,
    last_interval_fs_in: &str,
    fn_name: &str,
    output_coverage: &str,
) -> String {
    format!(
        "half4 wrapDashes = {wrap_dashes_fs_in};\
         half lastIntervalLength = {last_interval_fs_in};\
         float d = length(circleEdge.xy) * circleEdge.z;\
         half distanceToOuterEdge = half(circleEdge.z - d);\
         half edgeAlpha = saturate(distanceToOuterEdge);\
         half distanceToInnerEdge = half(d - circleEdge.z * circleEdge.w);\
         half innerAlpha = saturate(distanceToInnerEdge);\
         edgeAlpha *= innerAlpha;\
         half angleFromStart = half(atan(circleEdge.y, circleEdge.x) - dashParams.z);\
         angleFromStart = mod(angleFromStart, 6.28318530718);\
         float x = mod(angleFromStart, dashParams.y);\
         d *= 2;\
         half2 currDash = half2(half(-dashParams.w), half(dashParams.x) -half(dashParams.w));\
         half2 nextDash = half2(half(dashParams.y) - half(dashParams.w),half(dashParams.y) + half(dashParams.x) -half(dashParams.w));\
         half2 prevDash = half2(half(-dashParams.y) - half(dashParams.w),half(-dashParams.y) + half(dashParams.x) -half(dashParams.w));\
         const half kDashBoundsEpsilon = 0.01;\
         half dashAlpha = 0;\
         if (angleFromStart - x + dashParams.y >= 6.28318530718 + kDashBoundsEpsilon) {{\
         dashAlpha += half({fn_name}(x - wrapDashes.z, d) * {fn_name}(wrapDashes.w - x, d));\
         currDash.y = min(currDash.y, lastIntervalLength);\
         if (nextDash.x >= lastIntervalLength) {{\
         nextDash.xy = half2(1000);\
         }} else {{\
         nextDash.y = min(nextDash.y, lastIntervalLength);\
         }}\
         }}\
         if (angleFromStart - x - dashParams.y < -kDashBoundsEpsilon) {{\
         dashAlpha += half({fn_name}(x - wrapDashes.x, d) * {fn_name}(wrapDashes.y - x, d));\
         currDash.x = max(currDash.x, 0);\
         if (prevDash.y <= 0) {{\
         prevDash.xy = half2(1000);\
         }} else {{\
         prevDash.x = max(prevDash.x, 0);\
         }}\
         }}\
         dashAlpha += half({fn_name}(x - currDash.x, d) * {fn_name}(currDash.y - x, d));\
         dashAlpha += half({fn_name}(x - nextDash.x, d) * {fn_name}(nextDash.y - x, d));\
         dashAlpha += half({fn_name}(x - prevDash.x, d) * {fn_name}(prevDash.y - x, d));\
         dashAlpha = min(dashAlpha, 1);\
         edgeAlpha *= dashAlpha;\
         half4 {output_coverage} = half4(edgeAlpha);"
    )
}

/// Emits `EllipseGeometryProcessor::Impl::onEmitCode` fragment shader body.
pub fn ellipse_gp_emit_fs(
    stroke: bool,
    use_scale: bool,
    float_is_32_bits: bool,
    offsets_fs_in: &str,
    radii_fs_in: &str,
    output_coverage: &str,
) -> String {
    let mut f = String::with_capacity(768);
    f.push_str(&format!("float2 offset = {offsets_fs_in}.xy;"));
    if stroke {
        f.push_str(&format!("offset *= {radii_fs_in}.xy;"));
    }
    f.push_str("float test = dot(offset, offset) - 1.0;");
    if use_scale {
        f.push_str(&format!("float2 grad = 2.0*offset*({offsets_fs_in}.z*{radii_fs_in}.xy);"));
    } else {
        f.push_str(&format!("float2 grad = 2.0*offset*{radii_fs_in}.xy;"));
    }
    f.push_str("float grad_dot = dot(grad, grad);");
    if float_is_32_bits {
        f.push_str("grad_dot = max(grad_dot, 1.1755e-38);");
    } else {
        f.push_str("grad_dot = max(grad_dot, 6.1036e-5);");
    }
    if use_scale {
        f.push_str(&format!("float invlen = {offsets_fs_in}.z*inversesqrt(grad_dot);"));
    } else {
        f.push_str("float invlen = inversesqrt(grad_dot);");
    }
    f.push_str("float edgeAlpha = saturate(0.5-test*invlen);");

    if stroke {
        f.push_str(&format!("offset = {offsets_fs_in}.xy*{radii_fs_in}.zw;"));
        f.push_str("test = dot(offset, offset) - 1.0;");
        if use_scale {
            f.push_str(&format!("grad = 2.0*offset*({offsets_fs_in}.z*{radii_fs_in}.zw);"));
        } else {
            f.push_str(&format!("grad = 2.0*offset*{radii_fs_in}.zw;"));
        }
        f.push_str("grad_dot = dot(grad, grad);");
        if !float_is_32_bits {
            f.push_str("grad_dot = max(grad_dot, 6.1036e-5);");
        }
        if use_scale {
            f.push_str(&format!("invlen = {offsets_fs_in}.z*inversesqrt(grad_dot);"));
        } else {
            f.push_str("invlen = inversesqrt(grad_dot);");
        }
        f.push_str("edgeAlpha *= saturate(0.5+test*invlen);");
    }
    f.push_str(&format!("half4 {output_coverage} = half4(half(edgeAlpha));"));
    f
}

/// Emits `DIEllipseGeometryProcessor::Impl::onEmitCode` fragment shader body.
pub fn di_ellipse_gp_emit_fs(
    style: DIEllipseStyle,
    use_scale: bool,
    float_is_32_bits: bool,
    offsets0_fs_in: &str,
    offsets1_fs_in: &str,
    output_coverage: &str,
) -> String {
    let mut f = String::with_capacity(1024);
    f.push_str(&format!(
        "float2 scaledOffset = {offsets0_fs_in}.xy;\
         float test = dot(scaledOffset, scaledOffset) - 1.0;\
         float2 duvdx = dFdx({offsets0_fs_in}.xy);\
         float2 duvdy = dFdy({offsets0_fs_in}.xy);\
         float2 grad = float2({offsets0_fs_in}.x*duvdx.x + {offsets0_fs_in}.y*duvdx.y,\
                              {offsets0_fs_in}.x*duvdy.x + {offsets0_fs_in}.y*duvdy.y);"
    ));
    if use_scale {
        f.push_str(&format!("grad *= {offsets0_fs_in}.z;"));
    }
    f.push_str("float grad_dot = 4.0*dot(grad, grad);");
    if float_is_32_bits {
        f.push_str("grad_dot = max(grad_dot, 1.1755e-38);");
    } else {
        f.push_str("grad_dot = max(grad_dot, 6.1036e-5);");
    }
    f.push_str("float invlen = inversesqrt(grad_dot);");
    if use_scale {
        f.push_str(&format!("invlen *= {offsets0_fs_in}.z;"));
    }
    if style == DIEllipseStyle::Hairline {
        f.push_str("float edgeAlpha = saturate(1.0-test*invlen);");
        f.push_str("edgeAlpha *= saturate(1.0+test*invlen);");
    } else {
        f.push_str("float edgeAlpha = saturate(0.5-test*invlen);");
    }

    if style == DIEllipseStyle::Stroke {
        f.push_str(&format!(
            "scaledOffset = {offsets1_fs_in}.xy;\
             test = dot(scaledOffset, scaledOffset) - 1.0;\
             duvdx = float2(dFdx({offsets1_fs_in}));\
             duvdy = float2(dFdy({offsets1_fs_in}));\
             grad = float2({offsets1_fs_in}.x*duvdx.x + {offsets1_fs_in}.y*duvdx.y,\
                           {offsets1_fs_in}.x*duvdy.x + {offsets1_fs_in}.y*duvdy.y);"
        ));
        if use_scale {
            f.push_str(&format!("grad *= {offsets0_fs_in}.z;"));
        }
        f.push_str("grad_dot = 4.0*dot(grad, grad);");
        if !float_is_32_bits {
            f.push_str("grad_dot = max(grad_dot, 6.1036e-5);");
        }
        f.push_str("invlen = inversesqrt(grad_dot);");
        if use_scale {
            f.push_str(&format!("invlen *= {offsets0_fs_in}.z;"));
        }
        f.push_str("edgeAlpha *= saturate(0.5+test*invlen);");
    }

    f.push_str(&format!("half4 {output_coverage} = half4(half(edgeAlpha));"));
    f
}

// ============================================================================
// CircleOp Setup & Vertex Emission
// ============================================================================

#[derive(Clone, Copy, Debug)]
pub struct CircleArcParams {
    pub start_angle_radians: f32,
    pub sweep_angle_radians: f32,
    pub use_center: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct CircleSetup {
    pub inner_radius: f32,
    pub outer_radius: f32,
    pub clip_plane: [f32; 3],
    pub isect_plane: [f32; 3],
    pub union_plane: [f32; 3],
    pub round_cap_centers: [Point; 2],
    pub dev_bounds: Rect,
    pub op_bounds: Rect,
    pub stroked: bool,
    pub has_clip_plane: bool,
    pub has_isect_plane: bool,
    pub has_union_plane: bool,
    pub has_round_caps: bool,
    pub vert_count: i32,
    pub index_count: i32,
}

/// Validates whether `CircleOp::Make` accepts the given style and optional arc params.
pub fn circle_op_can_make(
    has_path_effect: bool,
    rec_style: i32,
    cap: i32,
    arc_params: Option<CircleArcParams>,
) -> bool {
    if has_path_effect {
        return false;
    }
    if let Some(arc) = arc_params {
        match rec_style {
            STROKE_STYLE_STROKE_AND_FILL => return false,
            STROKE_STYLE_FILL => {}
            STROKE_STYLE_STROKE => {
                if arc.use_center || cap == CAP_SQUARE {
                    return false;
                }
            }
            STROKE_STYLE_HAIRLINE => {
                if arc.use_center || cap != CAP_BUTT {
                    return false;
                }
            }
            _ => return false,
        }
    }
    true
}

/// Computes complete `CircleOp` geometry matching `CircleOp::CircleOp`.
pub fn circle_op_setup(
    view_matrix: &Matrix,
    center: Point,
    radius: f32,
    rec_style: i32,
    stroke_width: f32,
    stroke_cap: i32,
    arc_params: Option<CircleArcParams>,
) -> CircleSetup {
    let center = matrix_map_point(view_matrix, center);
    let mut radius = matrix_map_radius(view_matrix, radius);
    let dev_stroke_width = matrix_map_radius(view_matrix, stroke_width);

    let is_stroke_only = rec_style == STROKE_STYLE_STROKE || rec_style == STROKE_STYLE_HAIRLINE;
    let has_stroke = is_stroke_only || rec_style == STROKE_STYLE_STROKE_AND_FILL;

    let mut inner_radius = -0.5_f32;
    let mut outer_radius = radius;
    let mut half_width = 0.0_f32;
    if has_stroke {
        half_width = if scalar_nearly_zero(dev_stroke_width) {
            0.5
        } else {
            dev_stroke_width / 2.0
        };
        outer_radius += half_width;
        if is_stroke_only {
            inner_radius = radius - half_width;
        }
    }

    outer_radius += 0.5;
    inner_radius -= 0.5;
    let stroked = is_stroke_only && inner_radius > 0.0;

    let unused_isect = [0.0_f32, 0.0, 1.0];
    let unused_union = [0.0_f32, 0.0, 0.0];
    let unused_caps = [Point::new(1e10, 1e10), Point::new(1e10, 1e10)];

    let dev_bounds = Rect::from_ltrb(
        center.x - outer_radius,
        center.y - outer_radius,
        center.x + outer_radius,
        center.y + outer_radius,
    );

    let (clip_plane, isect_plane, union_plane, round_cap_centers, has_clip, has_isect, has_union, has_round_caps) =
        if let Some(arc) = arc_params {
            let mut start_pt =
                Point::new(arc.start_angle_radians.cos(), arc.start_angle_radians.sin());
            let end_angle = arc.start_angle_radians + arc.sweep_angle_radians;
            let mut stop_pt = Point::new(end_angle.cos(), end_angle.sin());

            start_pt = matrix_map_vector(view_matrix, start_pt);
            stop_pt = matrix_map_vector(view_matrix, stop_pt);
            point_normalize(&mut start_pt);
            point_normalize(&mut stop_pt);

            let det = matrix_scale_x(view_matrix) * matrix_scale_y(view_matrix)
                - matrix_skew_x(view_matrix) * matrix_skew_y(view_matrix);
            if det < 0.0 {
                core::mem::swap(&mut start_pt, &mut stop_pt);
            }

            let round_caps_flag = has_stroke && stroke_width > 0.0 && stroke_cap == CAP_ROUND;
            let round_caps = if round_caps_flag {
                let mid_radius = (inner_radius + outer_radius) / (2.0 * outer_radius);
                [
                    Point::new(start_pt.x * mid_radius, start_pt.y * mid_radius),
                    Point::new(stop_pt.x * mid_radius, stop_pt.y * mid_radius),
                ]
            } else {
                unused_caps
            };

            let abs_sweep = arc.sweep_angle_radians.abs();
            let use_center =
                (arc.use_center || is_stroke_only) && !scalar_nearly_equal(abs_sweep, SCALAR_PI);
            if use_center {
                let mut norm0 = Point::new(start_pt.y, -start_pt.x);
                let mut norm1 = Point::new(stop_pt.y, -stop_pt.x);
                if arc.sweep_angle_radians < 0.0 {
                    core::mem::swap(&mut norm0, &mut norm1);
                }
                norm0 = Point::new(-norm0.x, -norm0.y);
                if abs_sweep > SCALAR_PI {
                    (
                        [norm0.x, norm0.y, 0.5],
                        unused_isect,
                        [norm1.x, norm1.y, 0.5],
                        round_caps,
                        true,
                        false,
                        true,
                        round_caps_flag,
                    )
                } else {
                    (
                        [norm0.x, norm0.y, 0.5],
                        [norm1.x, norm1.y, 0.5],
                        unused_union,
                        round_caps,
                        true,
                        true,
                        false,
                        round_caps_flag,
                    )
                }
            } else {
                start_pt = Point::new(start_pt.x * radius, start_pt.y * radius);
                stop_pt = Point::new(stop_pt.x * radius, stop_pt.y * radius);
                let mut norm = Point::new(start_pt.y - stop_pt.y, stop_pt.x - start_pt.x);
                point_normalize(&mut norm);
                if arc.sweep_angle_radians > 0.0 {
                    norm = Point::new(-norm.x, -norm.y);
                }
                let d = -(norm.x * start_pt.x + norm.y * start_pt.y) + 0.5;
                (
                    [norm.x, norm.y, d],
                    unused_isect,
                    unused_union,
                    round_caps,
                    true,
                    false,
                    false,
                    round_caps_flag,
                )
            }
        } else {
            (unused_isect, unused_isect, unused_union, unused_caps, false, false, false, false)
        };

    radius += half_width;
    let op_bounds = Rect::from_ltrb(
        center.x - radius,
        center.y - radius,
        center.x + radius,
        center.y + radius,
    );

    CircleSetup {
        inner_radius,
        outer_radius,
        clip_plane,
        isect_plane,
        union_plane,
        round_cap_centers,
        dev_bounds,
        op_bounds,
        stroked,
        has_clip_plane: has_clip,
        has_isect_plane: has_isect,
        has_union_plane: has_union,
        has_round_caps,
        vert_count: if stroked { 16 } else { 9 },
        index_count: if stroked { 48 } else { 24 },
    }
}

/// Emits one circle's vertices and indices for `CircleOp::onPrepareDraws`.
pub fn circle_op_emit_circle<W: VertexSink, I: IndexSink>(
    color: PMColor4f,
    wide_color: bool,
    inner_radius: f32,
    outer_radius: f32,
    clip_plane: [f32; 3],
    isect_plane: [f32; 3],
    union_plane: [f32; 3],
    round_cap_centers: [Point; 2],
    dev_bounds: Rect,
    stroked: bool,
    op_clip_plane: bool,
    op_isect_plane: bool,
    op_union_plane: bool,
    op_round_caps: bool,
    start_vertex: u16,
    verts: &mut W,
    indices: &mut I,
) -> i32 {
    let norm_inner = inner_radius / outer_radius;
    let radii = Point::new(outer_radius, norm_inner);
    let center = Point::new(dev_bounds.center_x(), dev_bounds.center_y());
    let half_width = 0.5 * dev_bounds.width();

    let mut geo_clip_plane = Point::ZERO;
    let mut offset_clip_dist = 1.0_f32;
    if !stroked
        && op_clip_plane
        && op_isect_plane
        && (clip_plane[0] * isect_plane[0] + clip_plane[1] * isect_plane[1]) < 0.0
    {
        geo_clip_plane = Point::new(clip_plane[1] - isect_plane[1], isect_plane[0] - clip_plane[0]);
        point_normalize(&mut geo_clip_plane);
        offset_clip_dist = 0.5 / half_width;
    }

    let write_opt_attrs = |w: &mut W| {
        if op_clip_plane {
            w.write_f32x3(clip_plane);
        }
        if op_isect_plane {
            w.write_f32x3(isect_plane);
        }
        if op_union_plane {
            w.write_f32x3(union_plane);
        }
        if op_round_caps {
            w.write_point(round_cap_centers[0]);
            w.write_point(round_cap_centers[1]);
        }
    };

    for &oct in &OCTAGON_OUTER {
        let dot = oct.x * geo_clip_plane.x + oct.y * geo_clip_plane.y;
        let dist = (dot + offset_clip_dist).min(0.0);
        let offset = Point::new(oct.x - geo_clip_plane.x * dist, oct.y - geo_clip_plane.y * dist);
        verts.write_point(Point::new(
            center.x + offset.x * half_width,
            center.y + offset.y * half_width,
        ));
        verts.write_color(color, wide_color);
        verts.write_point(offset);
        verts.write_point(radii);
        write_opt_attrs(verts);
    }

    if stroked {
        for &oct in &OCTAGON_INNER {
            verts.write_point(Point::new(
                center.x + oct.x * inner_radius,
                center.y + oct.y * inner_radius,
            ));
            verts.write_color(color, wide_color);
            verts.write_point(Point::new(oct.x * norm_inner, oct.y * norm_inner));
            verts.write_point(radii);
            write_opt_attrs(verts);
        }
        indices.extend_offset(&OVAL_STROKE_CIRCLE_INDICES, start_vertex);
        16
    } else {
        verts.write_point(center);
        verts.write_color(color, wide_color);
        verts.write_point(Point::ZERO);
        verts.write_point(radii);
        write_opt_attrs(verts);
        indices.extend_offset(&OVAL_FILL_CIRCLE_INDICES, start_vertex);
        9
    }
}

// ============================================================================
// ButtCapDashedCircleOp Setup & Vertex Emission
// ============================================================================

#[derive(Clone, Copy, Debug)]
pub struct DashedCircleSetup {
    pub outer_radius: f32,
    pub inner_radius: f32,
    pub on_angle: f32,
    pub total_angle: f32,
    pub start_angle: f32,
    pub phase_angle: f32,
    pub dev_bounds: Rect,
    pub op_bounds: Rect,
}

/// Matches `ButtCapDashedCircleOp::ButtCapDashedCircleOp`.
pub fn dashed_circle_op_setup(
    view_matrix: &Matrix,
    center: Point,
    radius: f32,
    stroke_width: f32,
    start_angle: f32,
    on_angle: f32,
    off_angle: f32,
    phase_angle: f32,
) -> DashedCircleSetup {
    let center = matrix_map_point(view_matrix, center);
    let mut radius = matrix_map_radius(view_matrix, radius);
    let dev_stroke_width = matrix_map_radius(view_matrix, stroke_width);

    let start = if start_angle == 0.0 {
        Point::new(1.0, 0.0)
    } else {
        Point::new(start_angle.cos(), start_angle.sin())
    };
    let start = matrix_map_vector(view_matrix, start);
    let dev_start_angle = start.y.atan2(start.x);
    let reflection = (matrix_scale_x(view_matrix) * matrix_scale_y(view_matrix)
        - matrix_skew_x(view_matrix) * matrix_skew_y(view_matrix))
        < 0.0;

    let mut total_angle = on_angle + off_angle;
    let dev_phase = scalar_mod(phase_angle + total_angle / 2.0, total_angle) - total_angle / 2.0;

    let half_width = if scalar_nearly_zero(dev_stroke_width) {
        0.5
    } else {
        dev_stroke_width / 2.0
    };

    let outer_radius = radius + half_width + 0.5;
    let inner_radius = radius - half_width - 0.5;

    let dev_bounds = Rect::from_ltrb(
        center.x - outer_radius,
        center.y - outer_radius,
        center.x + outer_radius,
        center.y + outer_radius,
    );

    if reflection {
        total_angle = -total_angle;
    }

    radius += half_width;
    let op_bounds = Rect::from_ltrb(
        center.x - radius,
        center.y - radius,
        center.x + radius,
        center.y + radius,
    );

    DashedCircleSetup {
        outer_radius,
        inner_radius,
        on_angle,
        total_angle,
        start_angle: dev_start_angle,
        phase_angle: dev_phase,
        dev_bounds,
        op_bounds,
    }
}

/// Emits 16 vertices + 48 indices for one dashed circle.
pub fn dashed_circle_op_emit<W: VertexSink, I: IndexSink>(
    color: PMColor4f,
    wide_color: bool,
    outer_radius: f32,
    inner_radius: f32,
    on_angle: f32,
    mut total_angle: f32,
    mut start_angle: f32,
    phase_angle: f32,
    dev_bounds: Rect,
    start_vertex: u16,
    verts: &mut W,
    indices: &mut I,
) -> i32 {
    let norm_inner = inner_radius / outer_radius;
    let mut reflect = false;
    if total_angle < 0.0 {
        reflect = true;
        total_angle = -total_angle;
        start_angle = -start_angle;
    }
    let dash_params = [on_angle, total_angle, start_angle, phase_angle];
    let center = Point::new(dev_bounds.center_x(), dev_bounds.center_y());
    let half_width = 0.5 * dev_bounds.width();

    let reflect_y = |p: Point| Point::new(p.x, if reflect { -p.y } else { p.y });

    for &oct in &OCTAGON_OUTER {
        verts.write_point(Point::new(center.x + oct.x * half_width, center.y + oct.y * half_width));
        verts.write_color(color, wide_color);
        verts.write_point(reflect_y(oct));
        verts.write_f32(outer_radius);
        verts.write_f32(norm_inner);
        verts.write_f32x4(dash_params);
    }
    for &oct in &OCTAGON_INNER {
        verts.write_point(Point::new(
            center.x + oct.x * inner_radius,
            center.y + oct.y * inner_radius,
        ));
        verts.write_color(color, wide_color);
        let r = reflect_y(oct);
        verts.write_point(Point::new(r.x * norm_inner, r.y * norm_inner));
        verts.write_f32(outer_radius);
        verts.write_f32(norm_inner);
        verts.write_f32x4(dash_params);
    }
    indices.extend_offset(&OVAL_STROKE_CIRCLE_INDICES, start_vertex);
    16
}

// ============================================================================
// EllipseOp Setup & Vertex Emission
// ============================================================================

#[derive(Clone, Copy, Debug)]
pub struct EllipseDeviceParams {
    pub center: Point,
    pub x_radius: f32,
    pub y_radius: f32,
    pub inner_x_radius: f32,
    pub inner_y_radius: f32,
    pub dev_bounds: Rect,
    pub stroked: bool,
}

/// Matches `EllipseOp::Make` validation & device-space parameter calculation.
pub fn ellipse_op_setup(
    view_matrix: &Matrix,
    ellipse: Rect,
    rec_style: i32,
    stroke_width: f32,
    float_is_32_bits: bool,
) -> Option<EllipseDeviceParams> {
    let center = matrix_map_point(view_matrix, Point::new(ellipse.center_x(), ellipse.center_y()));
    let ex = ellipse.width() / 2.0;
    let ey = ellipse.height() / 2.0;
    let mut x_radius = (matrix_scale_x(view_matrix) * ex + matrix_skew_x(view_matrix) * ey).abs();
    let mut y_radius = (matrix_skew_y(view_matrix) * ex + matrix_scale_y(view_matrix) * ey).abs();

    let mut scaled_stroke = Point::new(
        (stroke_width * (matrix_scale_x(view_matrix) + matrix_skew_x(view_matrix))).abs(),
        (stroke_width * (matrix_skew_y(view_matrix) + matrix_scale_y(view_matrix))).abs(),
    );

    let is_stroke_only = rec_style == STROKE_STYLE_STROKE || rec_style == STROKE_STYLE_HAIRLINE;
    let has_stroke = is_stroke_only || rec_style == STROKE_STYLE_STROKE_AND_FILL;

    let mut inner_x_radius = 0.0_f32;
    let mut inner_y_radius = 0.0_f32;
    if has_stroke {
        if scalar_nearly_zero(point_length(scaled_stroke)) {
            scaled_stroke = Point::new(0.5, 0.5);
        } else {
            scaled_stroke = Point::new(scaled_stroke.x * 0.5, scaled_stroke.y * 0.5);
        }

        if point_length(scaled_stroke) > 0.5
            && (0.5 * x_radius > y_radius || 0.5 * y_radius > x_radius)
        {
            return None;
        }

        if scaled_stroke.x * (y_radius * y_radius) < (scaled_stroke.y * scaled_stroke.y) * x_radius
            || scaled_stroke.y * (x_radius * x_radius)
                < (scaled_stroke.x * scaled_stroke.x) * y_radius
        {
            return None;
        }

        if is_stroke_only {
            inner_x_radius = x_radius - scaled_stroke.x;
            inner_y_radius = y_radius - scaled_stroke.y;
        }
        x_radius += scaled_stroke.x;
        y_radius += scaled_stroke.y;
    }

    const MAX_OVAL_RADIUS: f32 = 16384.0;
    if !float_is_32_bits && (x_radius >= MAX_OVAL_RADIUS || y_radius >= MAX_OVAL_RADIUS) {
        return None;
    }

    let dev_bounds = Rect::from_ltrb(
        center.x - x_radius,
        center.y - y_radius,
        center.x + x_radius,
        center.y + y_radius,
    );
    let stroked = is_stroke_only && inner_x_radius > 0.0 && inner_y_radius > 0.0;
    Some(EllipseDeviceParams {
        center,
        x_radius,
        y_radius,
        inner_x_radius,
        inner_y_radius,
        dev_bounds,
        stroked,
    })
}

/// Emits 4 vertices for one ellipse in `EllipseOp::onPrepareDraws`.
pub fn ellipse_op_emit_quad<W: VertexSink>(
    color: PMColor4f,
    wide_color: bool,
    x_radius: f32,
    y_radius: f32,
    inner_x_radius: f32,
    inner_y_radius: f32,
    dev_bounds: Rect,
    stroked: bool,
    use_scale: bool,
    uses_msaa_surface: bool,
    verts: &mut W,
) {
    let aa_bloat = if uses_msaa_surface { SCALAR_SQRT2 } else { 0.5 };
    let inv_radii = [
        1.0 / x_radius,
        1.0 / y_radius,
        ieee_float_divide(1.0, inner_x_radius),
        ieee_float_divide(1.0, inner_y_radius),
    ];
    let mut x_max_offset = x_radius + aa_bloat;
    let mut y_max_offset = y_radius + aa_bloat;
    if !stroked {
        x_max_offset /= x_radius;
        y_max_offset /= y_radius;
    }
    let pos_corners = tri_strip_corners(rect_outset(dev_bounds, aa_bloat, aa_bloat));
    let off_corners = tri_strip_corners(Rect::from_ltrb(
        -x_max_offset,
        -y_max_offset,
        x_max_offset,
        y_max_offset,
    ));
    let scale = x_radius.max(y_radius);
    for i in 0..4 {
        verts.write_point(pos_corners[i]);
        verts.write_color(color, wide_color);
        verts.write_point(off_corners[i]);
        if use_scale {
            verts.write_f32(scale);
        }
        verts.write_f32x4(inv_radii);
    }
}

// ============================================================================
// DIEllipseOp Setup & Vertex Emission
// ============================================================================

#[derive(Clone, Copy, Debug)]
pub struct DIEllipseSetup {
    pub x_radius: f32,
    pub y_radius: f32,
    pub inner_x_radius: f32,
    pub inner_y_radius: f32,
    pub geo_dx: f32,
    pub geo_dy: f32,
    pub style: DIEllipseStyle,
    pub bounds: Rect,
}

/// Matches `DIEllipseOp::Make` + `DIEllipseOp::DIEllipseOp`.
pub fn di_ellipse_op_setup(
    view_matrix: &Matrix,
    ellipse: Rect,
    rec_style: i32,
    stroke_width_in: f32,
    float_is_32_bits: bool,
) -> Option<DIEllipseSetup> {
    let center = Point::new(ellipse.center_x(), ellipse.center_y());
    let mut x_radius = ellipse.width() / 2.0;
    let mut y_radius = ellipse.height() / 2.0;

    let mut style = if rec_style == STROKE_STYLE_STROKE {
        DIEllipseStyle::Stroke
    } else if rec_style == STROKE_STYLE_HAIRLINE {
        DIEllipseStyle::Hairline
    } else {
        DIEllipseStyle::Fill
    };

    let mut inner_x_radius = 0.0_f32;
    let mut inner_y_radius = 0.0_f32;
    if rec_style != STROKE_STYLE_FILL && rec_style != STROKE_STYLE_HAIRLINE {
        let stroke_width = if scalar_nearly_zero(stroke_width_in) {
            0.5
        } else {
            stroke_width_in * 0.5
        };

        if stroke_width > 0.5 && (0.5 * x_radius > y_radius || 0.5 * y_radius > x_radius) {
            return None;
        }
        if stroke_width * (y_radius * y_radius) < (stroke_width * stroke_width) * x_radius {
            return None;
        }
        if stroke_width * (x_radius * x_radius) < (stroke_width * stroke_width) * y_radius {
            return None;
        }
        if rec_style == STROKE_STYLE_STROKE {
            inner_x_radius = x_radius - stroke_width;
            inner_y_radius = y_radius - stroke_width;
        }
        x_radius += stroke_width;
        y_radius += stroke_width;
    }

    const MAX_OVAL_RADIUS: f32 = 16384.0;
    if !float_is_32_bits && (x_radius >= MAX_OVAL_RADIUS || y_radius >= MAX_OVAL_RADIUS) {
        return None;
    }

    if style == DIEllipseStyle::Stroke && (inner_x_radius <= 0.0 || inner_y_radius <= 0.0) {
        style = DIEllipseStyle::Fill;
    }

    let a = matrix_scale_x(view_matrix);
    let b = matrix_skew_x(view_matrix);
    let c = matrix_skew_y(view_matrix);
    let d = matrix_scale_y(view_matrix);
    let geo_dx = 1.0 / (a * a + c * c).sqrt();
    let geo_dy = 1.0 / (b * b + d * d).sqrt();

    let bounds = Rect::from_ltrb(
        center.x - x_radius,
        center.y - y_radius,
        center.x + x_radius,
        center.y + y_radius,
    );

    Some(DIEllipseSetup {
        x_radius,
        y_radius,
        inner_x_radius,
        inner_y_radius,
        geo_dx,
        geo_dy,
        style,
        bounds,
    })
}

/// Emits 4 vertices for one device-independent ellipse in `DIEllipseOp::onPrepareDraws`.
pub fn di_ellipse_op_emit_quad<W: VertexSink>(
    color: PMColor4f,
    wide_color: bool,
    x_radius: f32,
    y_radius: f32,
    inner_x_radius: f32,
    inner_y_radius: f32,
    geo_dx: f32,
    geo_dy: f32,
    bounds: Rect,
    style: DIEllipseStyle,
    use_scale: bool,
    uses_msaa_surface: bool,
    verts: &mut W,
) {
    let aa_bloat = if uses_msaa_surface { SCALAR_SQRT2 } else { 0.5 };
    let draw_bounds = rect_outset(bounds, geo_dx * aa_bloat, geo_dy * aa_bloat);
    let outer_x = draw_bounds.width() / (x_radius * 2.0);
    let outer_y = draw_bounds.height() / (y_radius * 2.0);
    let (inner_x, inner_y) = if style == DIEllipseStyle::Stroke {
        (draw_bounds.width() / (inner_x_radius * 2.0), draw_bounds.height() / (inner_y_radius * 2.0))
    } else {
        (0.0, 0.0)
    };

    let pos_corners = tri_strip_corners(draw_bounds);
    let out_corners = tri_strip_corners(Rect::from_ltrb(-outer_x, -outer_y, outer_x, outer_y));
    let in_corners = tri_strip_corners(Rect::from_ltrb(-inner_x, -inner_y, inner_x, inner_y));
    let scale = x_radius.max(y_radius);

    for i in 0..4 {
        verts.write_point(pos_corners[i]);
        verts.write_color(color, wide_color);
        verts.write_point(out_corners[i]);
        if use_scale {
            verts.write_f32(scale);
        }
        verts.write_point(in_corners[i]);
    }
}

// ============================================================================
// CircularRRectOp & EllipticalRRectOp
// ============================================================================

#[derive(Clone, Copy, Debug)]
pub struct CircularRRectSetup {
    pub inner_radius: f32,
    pub outer_radius: f32,
    pub op_bounds: Rect,
    pub dev_bounds: Rect,
    pub rrect_type: OvalRRectType,
    pub vert_count: i32,
    pub index_count: i32,
}

/// Matches `CircularRRectOp::CircularRRectOp`.
pub fn circular_rrect_op_setup(
    dev_rect: Rect,
    dev_radius: f32,
    mut dev_stroke_width: f32,
    stroke_only: bool,
) -> CircularRRectSetup {
    let mut bounds = dev_rect;
    let mut inner_radius = 0.0_f32;
    let mut outer_radius = dev_radius;
    let mut rrect_type = OvalRRectType::Fill;

    if dev_stroke_width > 0.0 {
        let half_width = if scalar_nearly_zero(dev_stroke_width) {
            0.5
        } else {
            dev_stroke_width / 2.0
        };
        if stroke_only {
            dev_stroke_width += 0.25;
            if dev_stroke_width <= dev_rect.width() && dev_stroke_width <= dev_rect.height() {
                inner_radius = dev_radius - half_width;
                rrect_type = if inner_radius >= 0.0 {
                    OvalRRectType::Stroke
                } else {
                    OvalRRectType::Overstroke
                };
            }
        }
        outer_radius += half_width;
        bounds = rect_outset(bounds, half_width, half_width);
    }

    outer_radius += 0.5;
    inner_radius -= 0.5;
    let op_bounds = bounds;
    let dev_bounds = rect_outset(bounds, 0.5, 0.5);

    CircularRRectSetup {
        inner_radius,
        outer_radius,
        op_bounds,
        dev_bounds,
        rrect_type,
        vert_count: oval_rrect_vert_count(rrect_type),
        index_count: oval_rrect_index_count(rrect_type) as i32,
    }
}

/// Emits 16 or 24 vertices + indices for one `CircularRRectOp` entry.
pub fn circular_rrect_op_emit<W: VertexSink, I: IndexSink>(
    color: PMColor4f,
    wide_color: bool,
    inner_radius_in: f32,
    outer_radius: f32,
    bounds: Rect,
    rrect_type: OvalRRectType,
    start_vertex: u16,
    verts: &mut W,
    indices: &mut I,
) -> i32 {
    let y_coords = [
        bounds.top,
        bounds.top + outer_radius,
        bounds.bottom - outer_radius,
        bounds.bottom,
    ];
    let y_outer_radii = [-1.0_f32, 0.0, 0.0, 1.0];
    let inner_radius = if rrect_type != OvalRRectType::Fill {
        inner_radius_in / outer_radius
    } else {
        -1.0 / outer_radius
    };

    for i in 0..4 {
        let xs = [
            (bounds.left, -1.0_f32),
            (bounds.left + outer_radius, 0.0),
            (bounds.right - outer_radius, 0.0),
            (bounds.right, 1.0),
        ];
        for (x, x_off) in xs {
            verts.write_f32(x);
            verts.write_f32(y_coords[i]);
            verts.write_color(color, wide_color);
            verts.write_f32(x_off);
            verts.write_f32(y_outer_radii[i]);
            verts.write_f32(outer_radius);
            verts.write_f32(inner_radius);
        }
    }

    if rrect_type == OvalRRectType::Overstroke {
        let overstroke_outer = outer_radius - inner_radius_in;
        let max_offset = -inner_radius_in / overstroke_outer;
        let sm = outer_radius;
        let big = overstroke_outer;
        let pts = [
            (bounds.left + sm, bounds.top + sm, max_offset),
            (bounds.right - sm, bounds.top + sm, max_offset),
            (bounds.left + big, bounds.top + big, 0.0),
            (bounds.right - big, bounds.top + big, 0.0),
            (bounds.left + big, bounds.bottom - big, 0.0),
            (bounds.right - big, bounds.bottom - big, 0.0),
            (bounds.left + sm, bounds.bottom - sm, max_offset),
            (bounds.right - sm, bounds.bottom - sm, max_offset),
        ];
        for (px, py, x_off) in pts {
            verts.write_f32(px);
            verts.write_f32(py);
            verts.write_color(color, wide_color);
            verts.write_f32(x_off);
            verts.write_f32(0.0);
            verts.write_f32(overstroke_outer);
            verts.write_f32(0.0);
        }
    }

    indices.extend_offset(oval_rrect_indices(rrect_type), start_vertex);

    oval_rrect_vert_count(rrect_type)
}

#[derive(Clone, Copy, Debug)]
pub struct EllipticalRRectSetup {
    pub x_radius: f32,
    pub y_radius: f32,
    pub inner_x_radius: f32,
    pub inner_y_radius: f32,
    pub dev_bounds: Rect,
    pub stroked: bool,
}

/// Matches `EllipticalRRectOp::Make` + `EllipticalRRectOp::EllipticalRRectOp`.
pub fn elliptical_rrect_op_setup(
    dev_rect: Rect,
    mut dev_x_radius: f32,
    mut dev_y_radius: f32,
    mut dev_stroke_widths: Point,
    stroke_only: bool,
) -> Option<EllipticalRRectSetup> {
    if dev_stroke_widths.x > 0.0 {
        if scalar_nearly_zero(point_length(dev_stroke_widths)) {
            dev_stroke_widths = Point::new(0.5, 0.5);
        } else {
            dev_stroke_widths = Point::new(dev_stroke_widths.x * 0.5, dev_stroke_widths.y * 0.5);
        }

        if point_length(dev_stroke_widths) > 0.5
            && (0.5 * dev_x_radius > dev_y_radius || 0.5 * dev_y_radius > dev_x_radius)
        {
            return None;
        }
        if dev_stroke_widths.x * (dev_y_radius * dev_y_radius)
            < (dev_stroke_widths.y * dev_stroke_widths.y) * dev_x_radius
        {
            return None;
        }
        if dev_stroke_widths.y * (dev_x_radius * dev_x_radius)
            < (dev_stroke_widths.x * dev_stroke_widths.x) * dev_y_radius
        {
            return None;
        }
    }

    let mut inner_x_radius = 0.0_f32;
    let mut inner_y_radius = 0.0_f32;
    let mut bounds = dev_rect;
    let mut stroked = false;
    if dev_stroke_widths.x > 0.0 {
        if stroke_only {
            inner_x_radius = dev_x_radius - dev_stroke_widths.x;
            inner_y_radius = dev_y_radius - dev_stroke_widths.y;
            stroked = inner_x_radius >= 0.0 && inner_y_radius >= 0.0;
        }
        dev_x_radius += dev_stroke_widths.x;
        dev_y_radius += dev_stroke_widths.y;
        bounds = rect_outset(bounds, dev_stroke_widths.x, dev_stroke_widths.y);
    }

    Some(EllipticalRRectSetup {
        x_radius: dev_x_radius,
        y_radius: dev_y_radius,
        inner_x_radius,
        inner_y_radius,
        dev_bounds: bounds,
        stroked,
    })
}

/// Emits 16 vertices for one `EllipticalRRectOp` entry.
pub fn elliptical_rrect_op_emit<W: VertexSink>(
    color: PMColor4f,
    wide_color: bool,
    x_radius: f32,
    y_radius: f32,
    inner_x_radius: f32,
    inner_y_radius: f32,
    dev_bounds: Rect,
    stroked: bool,
    use_scale: bool,
    uses_msaa_surface: bool,
    verts: &mut W,
) {
    let mut reciprocal_radii = [
        1.0 / x_radius,
        1.0 / y_radius,
        ieee_float_divide(1.0, inner_x_radius),
        ieee_float_divide(1.0, inner_y_radius),
    ];
    reciprocal_radii[2] = reciprocal_radii[2].min(1e6);
    reciprocal_radii[3] = reciprocal_radii[3].min(1e6);

    let aa_bloat = if uses_msaa_surface { SCALAR_SQRT2 } else { 0.5 };
    let x_outer_radius = x_radius + aa_bloat;
    let y_outer_radius = y_radius + aa_bloat;

    let mut x_max_offset = x_outer_radius;
    let mut y_max_offset = y_outer_radius;
    if !stroked {
        x_max_offset /= x_radius;
        y_max_offset /= y_radius;
    }

    let bounds = rect_outset(dev_bounds, aa_bloat, aa_bloat);
    let y_coords = [
        bounds.top,
        bounds.top + y_outer_radius,
        bounds.bottom - y_outer_radius,
        bounds.bottom,
    ];
    let y_outer_offsets = [y_max_offset, SCALAR_NEARLY_ZERO, SCALAR_NEARLY_ZERO, y_max_offset];
    let scale = x_radius.max(y_radius);

    for i in 0..4 {
        let cols = [
            (bounds.left, x_max_offset),
            (bounds.left + x_outer_radius, SCALAR_NEARLY_ZERO),
            (bounds.right - x_outer_radius, SCALAR_NEARLY_ZERO),
            (bounds.right, x_max_offset),
        ];
        for (px, x_off) in cols {
            verts.write_f32(px);
            verts.write_f32(y_coords[i]);
            verts.write_color(color, wide_color);
            verts.write_f32(x_off);
            verts.write_f32(y_outer_offsets[i]);
            if use_scale {
                verts.write_f32(scale);
            }
            verts.write_f32x4(reciprocal_radii);
        }
    }
}

/// Computes `(dev_bounds, scaled_radius, scaled_stroke, is_stroke_only)` for
/// `GrOvalOpFactory::MakeCircularRRectOp`.
pub fn factory_circular_rrect_params(
    view_matrix: &Matrix,
    rrect_bounds: Rect,
    simple_radius: f32,
    rec_style: i32,
    stroke_width: f32,
) -> Option<(Rect, f32, f32, bool)> {
    let bounds = matrix_map_rect(view_matrix, rrect_bounds);
    let mut scaled_radius =
        (simple_radius * (matrix_scale_x(view_matrix) + matrix_skew_y(view_matrix))).abs();
    let half_w = bounds.right * 0.5 - bounds.left * 0.5;
    let half_h = bounds.bottom * 0.5 - bounds.top * 0.5;
    scaled_radius = scaled_radius.min(half_w).min(half_h);

    let is_stroke_only = rec_style == STROKE_STYLE_STROKE || rec_style == STROKE_STYLE_HAIRLINE;
    let has_stroke = is_stroke_only || rec_style == STROKE_STYLE_STROKE_AND_FILL;

    let mut scaled_stroke = -1.0_f32;
    if has_stroke {
        scaled_stroke = if rec_style == STROKE_STYLE_HAIRLINE {
            1.0
        } else {
            (stroke_width * (matrix_scale_x(view_matrix) + matrix_skew_y(view_matrix))).abs()
        };
    }

    if !is_stroke_only && 0.5 > scaled_radius {
        return None;
    }

    Some((bounds, scaled_radius, scaled_stroke, is_stroke_only))
}

/// Computes `(dev_bounds, x_radius, y_radius, scaled_stroke, is_stroke_only)` for `make_rrect_op`.
pub fn factory_elliptical_rrect_params(
    view_matrix: &Matrix,
    rrect_bounds: Rect,
    radii: Point,
    rec_style: i32,
    stroke_width: f32,
) -> Option<(Rect, f32, f32, Point, bool)> {
    let bounds = matrix_map_rect(view_matrix, rrect_bounds);
    let mut x_radius =
        (matrix_scale_x(view_matrix) * radii.x + matrix_skew_x(view_matrix) * radii.y).abs();
    let mut y_radius =
        (matrix_skew_y(view_matrix) * radii.x + matrix_scale_y(view_matrix) * radii.y).abs();

    let half_w = bounds.right * 0.5 - bounds.left * 0.5;
    let half_h = bounds.bottom * 0.5 - bounds.top * 0.5;
    x_radius = x_radius.min(half_w);
    y_radius = y_radius.min(half_h);

    let is_stroke_only = rec_style == STROKE_STYLE_STROKE || rec_style == STROKE_STYLE_HAIRLINE;
    let has_stroke = is_stroke_only || rec_style == STROKE_STYLE_STROKE_AND_FILL;

    let mut scaled_stroke = Point::new(-1.0, -1.0);
    if has_stroke {
        if rec_style == STROKE_STYLE_HAIRLINE {
            scaled_stroke = Point::new(1.0, 1.0);
        } else {
            scaled_stroke = Point::new(
                (stroke_width * (matrix_scale_x(view_matrix) + matrix_skew_x(view_matrix))).abs(),
                (stroke_width * (matrix_skew_y(view_matrix) + matrix_scale_y(view_matrix))).abs(),
            );
        }
        if 0.5 * scaled_stroke.x > x_radius || 0.5 * scaled_stroke.y > y_radius {
            return None;
        }
    }

    if !is_stroke_only && (0.5 > x_radius || 0.5 > y_radius) {
        return None;
    }

    Some((bounds, x_radius, y_radius, scaled_stroke, is_stroke_only))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{SliceIndexWriter, SliceVertexWriter, VertexBufWriter};

    #[test]
    fn test_circle_setup_and_emission() {
        let setup = circle_op_setup(
            &Matrix::identity(),
            Point::new(50.0, 50.0),
            20.0,
            STROKE_STYLE_STROKE,
            4.0,
            CAP_ROUND,
            Some(CircleArcParams {
                start_angle_radians: 0.0,
                sweep_angle_radians: SCALAR_PI * 0.5,
                use_center: false,
            }),
        );
        assert!(setup.stroked);
        assert!(setup.has_clip_plane);
        assert!(setup.has_isect_plane);
        assert!(setup.has_round_caps);
        assert_eq!(setup.vert_count, 16);
        assert_eq!(setup.index_count, 48);

        let mut vb = VertexBufWriter::new();
        let mut ib = Vec::new();
        let n = circle_op_emit_circle(
            PMColor4f::WHITE,
            false,
            setup.inner_radius,
            setup.outer_radius,
            setup.clip_plane,
            setup.isect_plane,
            setup.union_plane,
            setup.round_cap_centers,
            setup.dev_bounds,
            setup.stroked,
            setup.has_clip_plane,
            setup.has_isect_plane,
            setup.has_union_plane,
            setup.has_round_caps,
            0,
            &mut vb,
            &mut ib,
        );
        assert_eq!(n, 16);
        assert_eq!(ib.len(), 48);
        // pos(8) + color(4) + edge(16) + clip(12) + isect(12) + roundCaps(16) = 68 bytes/vert
        assert_eq!(vb.len(), 16 * 68);
    }

    #[test]
    fn test_ellipse_and_di_ellipse() {
        let ep = ellipse_op_setup(
            &Matrix::identity(),
            Rect::from_ltrb(0.0, 0.0, 40.0, 60.0),
            STROKE_STYLE_FILL,
            0.0,
            true,
        )
        .unwrap();
        assert!(!ep.stroked);
        let mut vb = VertexBufWriter::new();
        ellipse_op_emit_quad(
            PMColor4f::WHITE,
            false,
            ep.x_radius,
            ep.y_radius,
            ep.inner_x_radius,
            ep.inner_y_radius,
            ep.dev_bounds,
            ep.stroked,
            false,
            false,
            &mut vb,
        );
        // 4 verts * (8 pos + 4 color + 8 off + 16 radii) = 4 * 36 = 144
        assert_eq!(vb.len(), 144);

        let diep = di_ellipse_op_setup(
            &Matrix::identity(),
            Rect::from_ltrb(0.0, 0.0, 40.0, 60.0),
            STROKE_STYLE_STROKE,
            4.0,
            true,
        )
        .unwrap();
        assert_eq!(diep.style, DIEllipseStyle::Stroke);
    }

    #[test]
    fn test_circular_and_elliptical_rrect_ops() {
        let cr = circular_rrect_op_setup(
            Rect::from_ltrb(0.0, 0.0, 100.0, 100.0),
            5.0,
            20.0,
            true,
        );
        assert_eq!(cr.rrect_type, OvalRRectType::Overstroke);
        let mut vb = VertexBufWriter::new();
        let mut ib = Vec::new();
        let n = circular_rrect_op_emit(
            PMColor4f::WHITE,
            false,
            cr.inner_radius,
            cr.outer_radius,
            cr.dev_bounds,
            cr.rrect_type,
            0,
            &mut vb,
            &mut ib,
        );
        assert_eq!(n, 24);
        assert_eq!(ib.len(), 72);

        // Verify zero-alloc direct-slice writers produce identical bytes & indices
        let mut raw_v = [0u8; 24 * 28];
        let mut raw_i = [0u16; 72];
        let mut sv = SliceVertexWriter::new(&mut raw_v);
        let mut si = SliceIndexWriter::new(&mut raw_i);
        assert_eq!(
            circular_rrect_op_emit(
                PMColor4f::WHITE,
                false,
                cr.inner_radius,
                cr.outer_radius,
                cr.dev_bounds,
                cr.rrect_type,
                0,
                &mut sv,
                &mut si,
            ),
            24
        );
        assert_eq!(sv.as_slice(), vb.as_slice());
        assert_eq!(si.as_slice(), ib.as_slice());

        let er = elliptical_rrect_op_setup(
            Rect::from_ltrb(0.0, 0.0, 100.0, 80.0),
            12.0,
            10.0,
            Point::new(2.0, 2.0),
            true,
        )
        .unwrap();
        assert!(er.stroked);
        let mut vb2 = VertexBufWriter::new();
        elliptical_rrect_op_emit(
            PMColor4f::WHITE,
            false,
            er.x_radius,
            er.y_radius,
            er.inner_x_radius,
            er.inner_y_radius,
            er.dev_bounds,
            er.stroked,
            false,
            false,
            &mut vb2,
        );
        assert_eq!(vb2.len(), 16 * 36);
    }

    #[test]
    fn test_gp_shader_strings() {
        let c = circle_gp_emit_fs(true, true, true, false, true, "vCap", "outCov");
        assert!(c.contains("distanceToInnerEdge"));
        assert!(c.contains("roundCapCenters"));
        let dc = dashed_circle_gp_emit_fs("vWrap", "vLast", "cov_fn", "outCov");
        assert!(dc.contains("cov_fn(x - currDash.x, d)"));
        let e = ellipse_gp_emit_fs(true, true, false, "vOff", "vRad", "outCov");
        assert!(e.contains("6.1036e-5"));
        let di = di_ellipse_gp_emit_fs(DIEllipseStyle::Hairline, false, true, "v0", "v1", "outCov");
        assert!(di.contains("saturate(1.0+test*invlen)"));
    }
}
