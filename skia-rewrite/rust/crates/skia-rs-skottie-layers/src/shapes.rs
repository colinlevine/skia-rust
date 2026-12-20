//! Safe Rust implementations of all 12 Skottie ShapeLayer modules
//! (`modules/skottie/src/layers/shapelayer/`):
//! - `Ellipse.cpp`
//! - `FillStroke.cpp`
//! - `Gradient.cpp`
//! - `MergePaths.cpp`
//! - `OffsetPaths.cpp`
//! - `Polystar.cpp`
//! - `PuckerBloat.cpp`
//! - `Rectangle.cpp`
//! - `Repeater.cpp`
//! - `RoundCorners.cpp`
//! - `ShapeLayer.cpp`
//! - `TrimPaths.cpp`

use crate::{
    degrees_to_radians, ieee_float_divide, lerp_f32, mat3_map_point_affine, mat3_mul,
    mat3_rotate_deg, mat3_rotate_deg_pivot, pin_f32, pin_i32, scalar_nearly_zero,
    sk_float_round2int, SK_FLOAT_PI, SK_SCALAR_NEARLY_ZERO,
};

#[inline]
fn std_max_f32(a: f32, b: f32) -> f32 {
    if a < b { b } else { a }
}

#[inline]
fn std_min_f32(a: f32, b: f32) -> f32 {
    if b < a { b } else { a }
}

// ============================================================================
// Ellipse.cpp & Rectangle.cpp
// ============================================================================

/// Resolves Lottie shape path direction (`d == 3` -> CCW (`1`), otherwise CW (`0`)).
#[inline]
pub fn resolve_shape_direction(d: i32) -> u8 {
    if d == 3 { 1 } else { 0 }
}

/// Computes centered XYWH bounds `[left, top, right, bottom]` for Ellipse / Rectangle.
#[inline]
pub fn centered_rect_bounds(pos: [f32; 2], size: [f32; 2]) -> [f32; 4] {
    let left = pos[0] - size[0] / 2.0;
    let top = pos[1] - size[1] / 2.0;
    [left, top, left + size[0], top + size[1]]
}

// ============================================================================
// FillStroke.cpp & ShapeLayer.cpp fill rule
// ============================================================================

/// Maps Lottie stroke join `lj` (1-based) to `SkPaint::Join` (`0=Miter, 1=Round, 2=Bevel`).
#[inline]
pub fn resolve_stroke_join(lj: usize) -> u8 {
    lj.wrapping_sub(1).min(2) as u8
}

/// Maps Lottie stroke cap `lc` (1-based) to `SkPaint::Cap` (`0=Butt, 1=Round, 2=Square`).
#[inline]
pub fn resolve_stroke_cap(lc: usize) -> u8 {
    lc.wrapping_sub(1).min(2) as u8
}

/// Converts percentage opacity `[0..100]` to `[0..1]` (`fOpacity * 0.01f`).
#[inline]
pub fn opacity_percent_to_unit(opacity: f32) -> f32 {
    opacity * 0.01_f32
}

/// Maps Lottie fill rule `r` (1-based) to `SkPathFillType` (`0=Winding, 1=EvenOdd`).
#[inline]
pub fn resolve_fill_type(r: usize) -> u8 {
    r.wrapping_sub(1).min(1) as u8
}

// ============================================================================
// Gradient.cpp
// ============================================================================

/// Output geometry for a Lottie radial gradient (`GradientAdapter::onSync`).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RadialGradientGeom {
    pub focal_x: f32,
    pub focal_y: f32,
    pub end_center_x: f32,
    pub end_center_y: f32,
    pub end_radius: f32,
}

/// Computes radial gradient focal point and radius matching `GradientAdapter::onSync`.
pub fn compute_radial_gradient_geom(
    s_point: [f32; 2],
    e_point: [f32; 2],
    highlight_length: f32,
    highlight_angle: f32,
) -> RadialGradientGeom {
    let rot_m = mat3_rotate_deg_pivot(highlight_angle, s_point[0], s_point[1]);
    let rotated_e = mat3_map_point_affine(rot_m, e_point);

    let eps = SK_SCALAR_NEARLY_ZERO * 2.0_f32;
    let h_len = pin_f32(highlight_length * 0.01_f32, -1.0_f32 + eps, 1.0_f32 - eps);

    let focal_x = s_point[0] + (rotated_e[0] - s_point[0]) * h_len;
    let focal_y = s_point[1] + (rotated_e[1] - s_point[1]) * h_len;

    // SkPoint::Distance uses single-precision SkPoint::Length with f64 fallback on overflow.
    let dx = s_point[0] - rotated_e[0];
    let dy = s_point[1] - rotated_e[1];
    let mag2 = dx * dx + dy * dy;
    let end_radius = if mag2.is_finite() {
        mag2.sqrt()
    } else {
        let xx = dx as f64;
        let yy = dy as f64;
        (xx * xx + yy * yy).sqrt() as f32
    };

    RadialGradientGeom {
        focal_x,
        focal_y,
        end_center_x: s_point[0],
        end_center_y: s_point[1],
        end_radius,
    }
}

/// C-compatible color stop matching `sksg::Gradient::ColorStop`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GradientColorStop {
    pub position: f32,
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

/// Merge-sorts Lottie consolidated RGB + opacity stop arrays into `GradientColorStop`s
/// and invokes `emit` with the resolved slice. Uses a 32-entry stack buffer when possible
/// to avoid per-frame heap allocations.
pub fn resolve_gradient_stops_with(
    stops: &[f32],
    color_stop_count: usize,
    emit: impl FnOnce(&[GradientColorStop]),
) -> bool {
    let Some(c_size) = color_stop_count.checked_mul(4) else {
        return false;
    };
    let Some(rem) = stops.len().checked_sub(c_size) else {
        return false;
    };
    let o_count = rem / 2;
    let Some(o_size) = o_count.checked_mul(2) else {
        return false;
    };
    let Some(total_size) = c_size.checked_add(o_size) else {
        return false;
    };
    if stops.len() != total_size {
        return false;
    }

    let mut c_idx: Option<usize> = if color_stop_count > 0 { Some(0) } else { None };
    let mut o_idx: Option<usize> = if o_count > 0 { Some(0) } else { None };

    let mut current_stop = GradientColorStop {
        position: 0.0_f32,
        r: if c_idx.is_some() { stops[1] } else { 0.0 },
        g: if c_idx.is_some() { stops[2] } else { 0.0 },
        b: if c_idx.is_some() { stops[3] } else { 0.0 },
        a: if o_idx.is_some() { stops[c_size + 1] } else { 1.0 },
    };

    const STACK_CAP: usize = 32;
    let mut stack = [GradientColorStop {
        position: 0.0,
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 0.0,
    }; STACK_CAP];
    let mut stack_len = 0usize;
    let mut heap: Option<Vec<GradientColorStop>> = None;

    while c_idx.is_some() || o_idx.is_some() {
        let (cs_t, cs_r, cs_g, cs_b) = match c_idx {
            Some(i) => {
                let base = i * 4;
                (stops[base], stops[base + 1], stops[base + 2], stops[base + 3])
            }
            None => {
                let oi = o_idx.unwrap();
                (
                    stops[c_size + oi * 2],
                    current_stop.r,
                    current_stop.g,
                    current_stop.b,
                )
            }
        };

        let (os_t, os_a) = match o_idx {
            Some(i) => {
                let base = c_size + i * 2;
                (stops[base], stops[base + 1])
            }
            None => {
                let ci = c_idx.unwrap();
                (stops[ci * 4], current_stop.a)
            }
        };

        let c_pos = std_max_f32(cs_t, current_stop.position);
        let o_pos = std_max_f32(os_t, current_stop.position);
        let c_pos_rel = c_pos - current_stop.position;
        let o_pos_rel = o_pos - current_stop.position;
        let t_c = pin_f32(ieee_float_divide(o_pos_rel, c_pos_rel), 0.0, 1.0);
        let t_o = pin_f32(ieee_float_divide(c_pos_rel, o_pos_rel), 0.0, 1.0);

        let lerp = |a: f32, b: f32, t: f32| a + t * (b - a);

        current_stop = GradientColorStop {
            position: std_min_f32(c_pos, o_pos),
            r: lerp(current_stop.r, cs_r, t_c),
            g: lerp(current_stop.g, cs_g, t_c),
            b: lerp(current_stop.b, cs_b, t_c),
            a: lerp(current_stop.a, os_a, t_o),
        };
        if let Some(vec) = heap.as_mut() {
            vec.push(current_stop);
        } else if stack_len < STACK_CAP {
            stack[stack_len] = current_stop;
            stack_len += 1;
        } else {
            let mut vec = Vec::with_capacity(STACK_CAP * 2);
            vec.extend_from_slice(&stack[..stack_len]);
            vec.push(current_stop);
            heap = Some(vec);
        }

        if c_pos.is_nan() || c_pos <= o_pos {
            c_idx = c_idx.and_then(|i| {
                let next = i + 1;
                if next < color_stop_count { Some(next) } else { None }
            });
        }
        if o_pos.is_nan() || o_pos <= c_pos {
            o_idx = o_idx.and_then(|i| {
                let next = i + 1;
                if next < o_count { Some(next) } else { None }
            });
        }
    }

    match heap {
        Some(vec) => emit(&vec),
        None => emit(&stack[..stack_len]),
    }
    true
}

/// Merge-sorts Lottie consolidated RGB + opacity stop arrays into `GradientColorStop`s.
/// Returns `None` if `stops.len()` does not validly decompose into
/// `color_stop_count * 4 + opacity_stop_count * 2`.
pub fn resolve_gradient_stops(
    stops: &[f32],
    color_stop_count: usize,
) -> Option<Vec<GradientColorStop>> {
    let mut out = None;
    if resolve_gradient_stops_with(stops, color_stop_count, |slice| {
        out = Some(slice.to_vec());
    }) {
        out
    } else {
        None
    }
}

// ============================================================================
// MergePaths.cpp
// ============================================================================

/// Maps Lottie merge mode `mm` (1-based) to `sksg::Merge::Mode`:
/// `0=kMerge, 1=kUnion, 2=kDifference, 3=kIntersect, 4=kXOR`.
#[inline]
pub fn resolve_merge_mode(mm: usize) -> u8 {
    mm.wrapping_sub(1).min(4) as u8
}

// ============================================================================
// OffsetPaths.cpp
// ============================================================================

/// Maps Lottie offset path join `lj` (1-based signed int) to `SkPaint::Join` (`0=Miter, 1=Round, 2=Bevel`).
#[inline]
pub fn resolve_offset_join(lj: i32) -> u8 {
    pin_i32(lj.wrapping_sub(1), 0, 2) as u8
}

// ============================================================================
// Polystar.cpp
// ============================================================================

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PolystarType {
    Star = 0,
    Poly = 1,
}

/// Resolves Lottie polystar `sy` (`1 => Star`, `2 => Poly`, else `None`).
#[inline]
pub fn resolve_polystar_type(sy: usize) -> Option<PolystarType> {
    match sy.wrapping_sub(1) {
        0 => Some(PolystarType::Star),
        1 => Some(PolystarType::Poly),
        _ => None,
    }
}

/// Generates closed polystar polygon vertices into a stack buffer (for `<= 64` vertices)
/// and invokes `emit`, avoiding per-frame heap allocations for typical stars/polygons.
pub fn generate_polystar_points_with(
    star_type: PolystarType,
    point_count: f32,
    pos: [f32; 2],
    rotation: f32,
    inner_radius: f32,
    outer_radius: f32,
    emit: impl FnOnce(&[[f32; 2]]),
) {
    const MAX_POINT_COUNT: i32 = 100_000;
    let count = pin_i32(sk_float_round2int(point_count), 0, MAX_POINT_COUNT) as u32;
    let arc = ieee_float_divide(SK_FLOAT_PI * 2.0_f32, count as f32);

    let pt_on_circle = |c: [f32; 2], r: f32, a: f32| -> [f32; 2] {
        [c[0] + r * a.cos(), c[1] + r * a.sin()]
    };

    let capacity = 1 + if star_type == PolystarType::Star {
        (count as usize) * 2
    } else {
        count as usize
    };

    let mut angle = degrees_to_radians(rotation - 90.0_f32);

    const STACK_CAP: usize = 64;
    if capacity <= STACK_CAP {
        let mut stack = [[0.0_f32; 2]; STACK_CAP];
        let mut n = 0usize;
        stack[n] = pt_on_circle(pos, outer_radius, angle);
        n += 1;
        for _ in 0..count {
            if star_type == PolystarType::Star {
                stack[n] = pt_on_circle(pos, inner_radius, angle + arc * 0.5_f32);
                n += 1;
            }
            angle += arc;
            stack[n] = pt_on_circle(pos, outer_radius, angle);
            n += 1;
        }
        emit(&stack[..n]);
        return;
    }

    let mut pts = Vec::with_capacity(capacity);
    pts.push(pt_on_circle(pos, outer_radius, angle));
    for _ in 0..count {
        if star_type == PolystarType::Star {
            pts.push(pt_on_circle(pos, inner_radius, angle + arc * 0.5_f32));
        }
        angle += arc;
        pts.push(pt_on_circle(pos, outer_radius, angle));
    }
    emit(&pts);
}

/// Generates closed polystar polygon vertices (first vertex is `moveTo`, subsequent are `lineTo`, then `close`).
/// Exact match for `PolystarGeometryAdapter::onSync`.
pub fn generate_polystar_points(
    star_type: PolystarType,
    point_count: f32,
    pos: [f32; 2],
    rotation: f32,
    inner_radius: f32,
    outer_radius: f32,
) -> Vec<[f32; 2]> {
    let mut out = Vec::new();
    generate_polystar_points_with(
        star_type,
        point_count,
        pos,
        rotation,
        inner_radius,
        outer_radius,
        |pts| out.extend_from_slice(pts),
    );
    out
}

// ============================================================================
// PuckerBloat.cpp
// ============================================================================

/// Input path verb record fed from `SkPath::Iter(input, true)`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PuckerPathVerb {
    /// 0=Move, 1=Line, 2=Quad, 3=Conic, 4=Cubic, 5=Close
    pub verb: u8,
    pub pts: [[f32; 2]; 4],
}

/// Output contour command emitted by PuckerBloat.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PuckerOutCmd {
    /// 0=MoveTo(p0), 1=CubicTo(p0, p1, p2), 2=Close
    pub cmd: u8,
    pub p0: [f32; 2],
    pub p1: [f32; 2],
    pub p2: [f32; 2],
}

/// Converts AE pucker/bloat percentage to normalized amount (`ae_amount / 100.0`).
#[inline]
pub fn pucker_bloat_amount(ae_amount: f32) -> f32 {
    ae_amount / 100.0_f32
}

/// Returns `true` if `PuckerBloatEffect` is a no-op (`SkScalarNearlyZero(amount)`).
#[inline]
pub fn pucker_bloat_is_noop(amount: f32) -> bool {
    scalar_nearly_zero(amount)
}

#[inline]
fn lerp_pt(p0: [f32; 2], p1: [f32; 2], t: f32) -> [f32; 2] {
    [lerp_f32(p0[0], p1[0], t), lerp_f32(p0[1], p1[1], t)]
}

/// Transforms a normalized verb sequence using Skottie's Pucker & Bloat algorithm.
/// Exact match for `PuckerBloatEffect::onRevalidateEffect`.
pub fn pucker_bloat_transform(
    amount: f32,
    center: [f32; 2],
    verbs: &[PuckerPathVerb],
) -> Vec<PuckerOutCmd> {
    const CTRL_POS_FRACTION: f32 = 1.0_f32 / 100.0_f32;
    const CUBIC_CIRCLE_COEFF: f32 = 1.0_f32 - 0.551915024494_f32;
    const QUAD_TO_CUBIC_SCALE: f32 = (2.0_f64 / 3.0_f64) as f32;

    let mut out = Vec::new();
    let mut contour_start = [0.0_f32, 0.0_f32];
    let mut cubics: Vec<([f32; 2], [f32; 2], [f32; 2])> = Vec::new();

    let commit_contour = |contour_start: [f32; 2],
                          cubics: &mut Vec<([f32; 2], [f32; 2], [f32; 2])>,
                          out: &mut Vec<PuckerOutCmd>| {
        out.push(PuckerOutCmd {
            cmd: 0,
            p0: lerp_pt(contour_start, center, amount),
            p1: [0.0, 0.0],
            p2: [0.0, 0.0],
        });
        for &(ctrl0, ctrl1, pt) in cubics.iter() {
            out.push(PuckerOutCmd {
                cmd: 1,
                p0: lerp_pt(ctrl0, center, -amount),
                p1: lerp_pt(ctrl1, center, -amount),
                p2: lerp_pt(pt, center, amount),
            });
        }
        out.push(PuckerOutCmd {
            cmd: 2,
            p0: [0.0, 0.0],
            p1: [0.0, 0.0],
            p2: [0.0, 0.0],
        });
        cubics.clear();
    };

    for rec in verbs {
        match rec.verb {
            0 => {
                // Move
                commit_contour(contour_start, &mut cubics, &mut out);
                contour_start = rec.pts[0];
            }
            1 => {
                // Line
                let line_start = rec.pts[0];
                let line_end = rec.pts[1];
                cubics.push((
                    lerp_pt(line_start, line_end, CTRL_POS_FRACTION),
                    lerp_pt(line_start, line_end, 1.0_f32 - CTRL_POS_FRACTION),
                    line_end,
                ));
            }
            2 => {
                // Quad -> Cubic matching SkConvertQuadToCubic
                let s0 = rec.pts[0];
                let s1 = rec.pts[1];
                let s2 = rec.pts[2];
                let c0 = [
                    s0[0] + (s1[0] - s0[0]) * QUAD_TO_CUBIC_SCALE,
                    s0[1] + (s1[1] - s0[1]) * QUAD_TO_CUBIC_SCALE,
                ];
                let c1 = [
                    s2[0] + (s1[0] - s2[0]) * QUAD_TO_CUBIC_SCALE,
                    s2[1] + (s1[1] - s2[1]) * QUAD_TO_CUBIC_SCALE,
                ];
                cubics.push((c0, c1, s2));
            }
            3 => {
                // Conic (circle/ellipse quarter arc)
                let conic_start = match cubics.last() {
                    Some(&(_, _, pt)) => pt,
                    None => contour_start,
                };
                let conic_end = rec.pts[2];
                cubics.push((
                    lerp_pt(rec.pts[1], conic_start, CUBIC_CIRCLE_COEFF),
                    lerp_pt(rec.pts[1], conic_end, CUBIC_CIRCLE_COEFF),
                    conic_end,
                ));
            }
            4 => {
                // Cubic
                cubics.push((rec.pts[1], rec.pts[2], rec.pts[3]));
            }
            5 => {
                // Close
                commit_contour(contour_start, &mut cubics, &mut out);
            }
            _ => {}
        }
    }

    out
}

// ============================================================================
// Repeater.cpp
// ============================================================================

/// Repeater composite order (`0=Below`, `1=Above`).
#[inline]
pub fn resolve_repeater_composite_mode(m: i32) -> u8 {
    if m == 1 { 0 } else { 1 }
}

/// Synced repeater parameters matching `RepeaterAdapter::onSync`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RepeaterSyncedParams {
    pub count: usize,
    pub offset: f32,
    pub anchor_point: [f32; 2],
    pub position: [f32; 2],
    pub scale: [f32; 2],
    pub rotation: f32,
    pub start_opacity: f32,
    pub end_opacity: f32,
}

/// Computes synced repeater parameters matching `RepeaterAdapter::onSync`.
pub fn sync_repeater_params(
    count: f32,
    offset: f32,
    anchor_point: [f32; 2],
    position: [f32; 2],
    scale: [f32; 2],
    rotation: f32,
    start_opacity: f32,
    end_opacity: f32,
) -> RepeaterSyncedParams {
    const MAX_COUNT: f32 = 1024.0;
    RepeaterSyncedParams {
        count: (pin_f32(count, 0.0, MAX_COUNT) + 0.5_f32) as usize,
        offset,
        anchor_point,
        position,
        scale: [scale[0] * 0.01_f32, scale[1] * 0.01_f32],
        rotation,
        start_opacity: pin_f32(start_opacity * 0.01_f32, 0.0, 1.0),
        end_opacity: pin_f32(end_opacity * 0.01_f32, 0.0, 1.0),
    }
}

/// Computes the 3x3 row-major instance transform for repeater copy `i` (`RepeaterRenderNode::instanceTransform`).
pub fn compute_repeater_instance_matrix(
    offset: f32,
    anchor_point: [f32; 2],
    position: [f32; 2],
    scale: [f32; 2],
    rotation: f32,
    index: usize,
) -> [f32; 9] {
    let t = offset + (index as f32);

    let m_trans1 = [
        1.0, 0.0, t * position[0] + anchor_point[0],
        0.0, 1.0, t * position[1] + anchor_point[1],
        0.0, 0.0, 1.0,
    ];
    let m_rot = mat3_rotate_deg(t * rotation);
    let m_scale = [
        scale[0].powf(t), 0.0, 0.0,
        0.0, scale[1].powf(t), 0.0,
        0.0, 0.0, 1.0,
    ];
    let m_trans2 = [
        1.0, 0.0, -anchor_point[0],
        0.0, 1.0, -anchor_point[1],
        0.0, 0.0, 1.0,
    ];

    let m = mat3_mul(m_trans1, m_rot);
    let m = mat3_mul(m, m_scale);
    mat3_mul(m, m_trans2)
}

/// Computes the render index and opacity for repeater loop iteration `i` (`RepeaterRenderNode::onRender`).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RepeaterRenderStep {
    pub render_index: usize,
    pub opacity: f32,
}

#[inline]
pub fn compute_repeater_render_step(
    count: usize,
    mode: u8,
    start_opacity: f32,
    end_opacity: f32,
    i: usize,
) -> RepeaterRenderStep {
    // Preserve exact AE off-by-one denominator `count` (not `count - 1`).
    let d_opacity = if count > 1 {
        (end_opacity - start_opacity) / (count as f32)
    } else {
        0.0_f32
    };
    let render_index = if mode == 1 { i } else { count - i - 1 };
    let opacity = start_opacity + d_opacity * (render_index as f32);
    RepeaterRenderStep {
        render_index,
        opacity,
    }
}

// ============================================================================
// TrimPaths.cpp
// ============================================================================

/// Resolves Lottie trim multi-shape mode `m` (1-based): `0=Parallel`, `1=Serial`.
#[inline]
pub fn resolve_trim_mode(m: usize) -> u8 {
    m.wrapping_sub(1).min(1) as u8
}

/// Output trim segment parameters matching `TrimEffectAdapter::onSync`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrimParams {
    pub start_t: f32,
    pub stop_t: f32,
    pub inverted: bool,
}

/// Computes normalized trim range and inversion mode matching `TrimEffectAdapter::onSync`.
pub fn compute_trim_params(start: f32, end: f32, offset: f32) -> TrimParams {
    let s = start / 100.0_f32;
    let e = end / 100.0_f32;
    let o = offset / 360.0_f32;

    let mut start_t = std_min_f32(s, e) + o;
    let mut stop_t = std_max_f32(s, e) + o;
    let mut inverted = false;

    if stop_t - start_t < 1.0_f32 {
        start_t -= start_t.floor();
        stop_t -= stop_t.floor();

        if start_t > stop_t {
            core::mem::swap(&mut start_t, &mut stop_t);
            inverted = true;
        }
    } else {
        start_t = 0.0_f32;
        stop_t = 1.0_f32;
    }

    TrimParams {
        start_t,
        stop_t,
        inverted,
    }
}

// ============================================================================
// ShapeLayer.cpp dispatch table
// ============================================================================

/// Shape category matching `ShapeType` in `ShapeLayer.cpp`.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShapeKind {
    Geometry = 0,
    GeometryEffect = 1,
    Paint = 2,
    Group = 3,
    Transform = 4,
    DrawEffect = 5,
}

/// Dispatch metadata matching `ShapeInfo` in `ShapeLayer.cpp`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShapeDispatchInfo {
    pub found: bool,
    pub kind: u8,
    pub attacher_index: u16,
    pub flags: u16,
}

pub const SHAPE_FLAG_NONE: u16 = 0x00;
pub const SHAPE_FLAG_SUPPRESS_DRAWS: u16 = 0x01;

/// Resolves a Lottie shape `"ty"` string to its `ShapeDispatchInfo`.
pub fn find_shape_info(ty: &[u8]) -> ShapeDispatchInfo {
    let found = match ty {
        b"el" => Some((ShapeKind::Geometry, 2, SHAPE_FLAG_NONE)),
        b"fl" => Some((ShapeKind::Paint, 0, SHAPE_FLAG_NONE)),
        b"gf" => Some((ShapeKind::Paint, 2, SHAPE_FLAG_NONE)),
        b"gr" => Some((ShapeKind::Group, 0, SHAPE_FLAG_NONE)),
        b"gs" => Some((ShapeKind::Paint, 3, SHAPE_FLAG_NONE)),
        b"mm" => Some((ShapeKind::GeometryEffect, 0, SHAPE_FLAG_SUPPRESS_DRAWS)),
        b"op" => Some((ShapeKind::GeometryEffect, 3, SHAPE_FLAG_NONE)),
        b"pb" => Some((ShapeKind::GeometryEffect, 4, SHAPE_FLAG_NONE)),
        b"rc" => Some((ShapeKind::Geometry, 1, SHAPE_FLAG_NONE)),
        b"rd" => Some((ShapeKind::GeometryEffect, 2, SHAPE_FLAG_NONE)),
        b"rp" => Some((ShapeKind::DrawEffect, 0, SHAPE_FLAG_NONE)),
        b"sh" => Some((ShapeKind::Geometry, 0, SHAPE_FLAG_NONE)),
        b"sr" => Some((ShapeKind::Geometry, 3, SHAPE_FLAG_NONE)),
        b"st" => Some((ShapeKind::Paint, 1, SHAPE_FLAG_NONE)),
        b"tm" => Some((ShapeKind::GeometryEffect, 1, SHAPE_FLAG_NONE)),
        b"tr" => Some((ShapeKind::Transform, 0, SHAPE_FLAG_NONE)),
        _ => None,
    };

    match found {
        Some((kind, attacher_index, flags)) => ShapeDispatchInfo {
            found: true,
            kind: kind as u8,
            attacher_index,
            flags,
        },
        None => ShapeDispatchInfo {
            found: false,
            kind: 0,
            attacher_index: 0,
            flags: 0,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ellipse_rect_and_paint_enums() {
        assert_eq!(resolve_shape_direction(3), 1);
        assert_eq!(resolve_shape_direction(1), 0);
        assert_eq!(resolve_shape_direction(-1), 0);
        assert_eq!(centered_rect_bounds([50.0, 40.0], [20.0, 10.0]), [40.0, 35.0, 60.0, 45.0]);

        assert_eq!(resolve_stroke_join(1), 0);
        assert_eq!(resolve_stroke_join(2), 1);
        assert_eq!(resolve_stroke_join(3), 2);
        assert_eq!(resolve_stroke_join(0), 2); // underflow -> clamped to max
        assert_eq!(resolve_stroke_cap(1), 0);
        assert_eq!(resolve_stroke_cap(2), 1);
        assert_eq!(resolve_stroke_cap(3), 2);
        assert_eq!(resolve_fill_type(1), 0);
        assert_eq!(resolve_fill_type(2), 1);
        assert_eq!(resolve_merge_mode(1), 0);
        assert_eq!(resolve_merge_mode(5), 4);
        assert_eq!(resolve_offset_join(1), 0);
        assert_eq!(resolve_offset_join(0), 0);
        assert_eq!(resolve_offset_join(99), 2);
    }

    #[test]
    fn test_gradient_radial_and_stops() {
        let g = compute_radial_gradient_geom([10.0, 20.0], [110.0, 20.0], 50.0, 0.0);
        assert!((g.focal_x - 60.0).abs() < 1e-4);
        assert!((g.focal_y - 20.0).abs() < 1e-4);
        assert!((g.end_radius - 100.0).abs() < 1e-4);

        // 100% highlight clamped away from circle edge by 2*eps
        let g_clamp = compute_radial_gradient_geom([0.0, 0.0], [100.0, 0.0], 100.0, 0.0);
        assert!(g_clamp.focal_x < 100.0);
        assert!(g_clamp.focal_x > 99.9);

        // Merge color stops (0: red, 1: blue) with opacity stops (0: 1.0, 0.5: 0.5, 1: 0.0)
        let raw = [
            0.0, 1.0, 0.0, 0.0,
            1.0, 0.0, 0.0, 1.0,
            0.0, 1.0,
            0.5, 0.5,
            1.0, 0.0,
        ];
        let stops = resolve_gradient_stops(&raw, 2).unwrap();
        assert_eq!(stops.len(), 3);
        assert_eq!(stops[0].position, 0.0);
        assert!((stops[0].r - 1.0).abs() < 1e-6);
        assert!((stops[0].a - 1.0).abs() < 1e-6);
        assert!((stops[1].position - 0.5).abs() < 1e-6);
        assert!((stops[1].r - 0.5).abs() < 1e-6);
        assert!((stops[1].b - 0.5).abs() < 1e-6);
        assert!((stops[1].a - 0.5).abs() < 1e-6);
        assert!((stops[2].position - 1.0).abs() < 1e-6);
        assert!((stops[2].b - 1.0).abs() < 1e-6);
        assert!((stops[2].a - 0.0).abs() < 1e-6);

        // Invalid length
        assert!(resolve_gradient_stops(&[0.0, 1.0, 0.0], 1).is_none());
    }

    #[test]
    fn test_polystar_points() {
        assert_eq!(resolve_polystar_type(1), Some(PolystarType::Star));
        assert_eq!(resolve_polystar_type(2), Some(PolystarType::Poly));
        assert_eq!(resolve_polystar_type(0), None);
        assert_eq!(resolve_polystar_type(3), None);

        let poly = generate_polystar_points(PolystarType::Poly, 4.0, [0.0, 0.0], 0.0, 0.0, 10.0);
        assert_eq!(poly.len(), 5);
        // Starts at -90 deg = (0, -10)
        assert!(poly[0][0].abs() < 1e-5);
        assert!((poly[0][1] + 10.0).abs() < 1e-5);

        let star = generate_polystar_points(PolystarType::Star, 5.0, [0.0, 0.0], 0.0, 5.0, 10.0);
        assert_eq!(star.len(), 11);
    }

    #[test]
    fn test_pucker_bloat() {
        assert!(pucker_bloat_is_noop(0.0));
        let verbs = [
            PuckerPathVerb { verb: 0, pts: [[0.0, 0.0], [0.0; 2], [0.0; 2], [0.0; 2]] },
            PuckerPathVerb { verb: 1, pts: [[0.0, 0.0], [10.0, 0.0], [0.0; 2], [0.0; 2]] },
            PuckerPathVerb { verb: 5, pts: [[0.0; 2]; 4] },
        ];
        let cmds = pucker_bloat_transform(0.5, [5.0, 5.0], &verbs);
        // First Move commits empty contour (Move+Close), then Close commits the line contour (Move+Cubic+Close).
        assert_eq!(cmds.len(), 5);
        assert_eq!(cmds[2].cmd, 0);
        assert_eq!(cmds[2].p0, [2.5, 2.5]);
        assert_eq!(cmds[3].cmd, 1);
        assert_eq!(cmds[3].p2, [7.5, 2.5]);
    }

    #[test]
    fn test_repeater_and_trim() {
        let p = sync_repeater_params(3.0, 0.0, [0.0, 0.0], [10.0, 0.0], [100.0, 100.0], 0.0, 100.0, 10.0);
        assert_eq!(p.count, 3);
        let m2 = compute_repeater_instance_matrix(p.offset, p.anchor_point, p.position, p.scale, p.rotation, 2);
        assert!((m2[2] - 20.0).abs() < 1e-5);

        let step = compute_repeater_render_step(3, 1, 1.0, 0.1, 1);
        assert_eq!(step.render_index, 1);
        assert!((step.opacity - 0.7).abs() < 1e-5);

        // Trim wrap-around inversion
        let tr = compute_trim_params(0.0, 50.0, 270.0);
        assert!(tr.inverted);
        assert!((tr.start_t - 0.25).abs() < 1e-5);
        assert!((tr.stop_t - 0.75).abs() < 1e-5);

        // Full span >= 1
        let tr_full = compute_trim_params(0.0, 150.0, 0.0);
        assert!(!tr_full.inverted);
        assert_eq!(tr_full.start_t, 0.0);
        assert_eq!(tr_full.stop_t, 1.0);
    }

    #[test]
    fn test_pucker_bloat_all_verbs() {
        let verbs = [
            PuckerPathVerb { verb: 0, pts: [[0.0, 0.0], [0.0; 2], [0.0; 2], [0.0; 2]] },
            PuckerPathVerb { verb: 2, pts: [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0; 2]] },
            PuckerPathVerb { verb: 3, pts: [[10.0, 10.0], [10.0, 20.0], [0.0, 20.0], [0.0; 2]] },
            PuckerPathVerb { verb: 4, pts: [[0.0, 20.0], [-5.0, 15.0], [-5.0, 5.0], [0.0, 0.0]] },
            PuckerPathVerb { verb: 5, pts: [[0.0; 2]; 4] },
        ];
        let cmds = pucker_bloat_transform(0.25, [5.0, 10.0], &verbs);
        // 2 (initial empty contour) + 1 move + 3 cubics + 1 close = 7
        assert_eq!(cmds.len(), 7);
        assert_eq!(cmds[2].cmd, 0);
        assert_eq!(cmds[3].cmd, 1);
        assert_eq!(cmds[4].cmd, 1);
        assert_eq!(cmds[5].cmd, 1);
        assert_eq!(cmds[6].cmd, 2);
        assert_eq!(pucker_bloat_amount(50.0), 0.5);
    }

    #[test]
    fn test_gradient_edge_cases() {
        // Color-only stops (no opacity records)
        let color_only = [0.0, 1.0, 0.5, 0.0, 1.0, 0.0, 0.5, 1.0];
        let stops = resolve_gradient_stops(&color_only, 2).unwrap();
        assert_eq!(stops.len(), 2);
        assert_eq!(stops[0].a, 1.0);
        assert_eq!(stops[1].a, 1.0);

        // Opacity-only stops (0 color stops)
        let opacity_only = [0.0, 0.2, 1.0, 0.8];
        let stops2 = resolve_gradient_stops(&opacity_only, 0).unwrap();
        assert_eq!(stops2.len(), 2);
        assert_eq!(stops2[0].r, 0.0);
        assert!((stops2[0].a - 0.2).abs() < 1e-6);
        assert!((stops2[1].a - 0.8).abs() < 1e-6);

        // Negative highlight length + 90-degree angle
        let rg = compute_radial_gradient_geom([0.0, 0.0], [100.0, 0.0], -50.0, 90.0);
        assert!(rg.focal_x.abs() < 1e-4);
        assert!((rg.focal_y + 50.0).abs() < 1e-4);
        assert!((rg.end_radius - 100.0).abs() < 1e-4);
    }

    #[test]
    fn test_shape_dispatch() {
        for (ty, expected_kind) in [
            (&b"el"[..], ShapeKind::Geometry),
            (b"rc", ShapeKind::Geometry),
            (b"sh", ShapeKind::Geometry),
            (b"sr", ShapeKind::Geometry),
            (b"fl", ShapeKind::Paint),
            (b"st", ShapeKind::Paint),
            (b"gf", ShapeKind::Paint),
            (b"gs", ShapeKind::Paint),
            (b"mm", ShapeKind::GeometryEffect),
            (b"tm", ShapeKind::GeometryEffect),
            (b"rd", ShapeKind::GeometryEffect),
            (b"op", ShapeKind::GeometryEffect),
            (b"pb", ShapeKind::GeometryEffect),
            (b"gr", ShapeKind::Group),
            (b"tr", ShapeKind::Transform),
            (b"rp", ShapeKind::DrawEffect),
        ] {
            let info = find_shape_info(ty);
            assert!(info.found, "missing {:?}", ty);
            assert_eq!(info.kind, expected_kind as u8);
        }

        let mm = find_shape_info(b"mm");
        assert_eq!(mm.flags, SHAPE_FLAG_SUPPRESS_DRAWS);

        let unknown = find_shape_info(b"zz");
        assert!(!unknown.found);
    }

    #[test]
    fn test_stack_and_heap_gradient_and_polystar_paths() {
        // 40 color stops (> 32 stack threshold -> exercises heap fallback)
        let mut raw = Vec::with_capacity(40 * 4);
        for i in 0..40 {
            let t = (i as f32) / 39.0;
            raw.extend_from_slice(&[t, t, 1.0 - t, 0.5]);
        }
        let resolved = resolve_gradient_stops(&raw, 40).unwrap();
        assert_eq!(resolved.len(), 40);
        assert!((resolved[0].position - 0.0).abs() < 1e-6);
        assert!((resolved[39].position - 1.0).abs() < 1e-6);

        // Polystar stack path (5-point star = 11 verts) and heap path (40-point star = 81 verts)
        let small = generate_polystar_points(PolystarType::Star, 5.0, [0.0, 0.0], 0.0, 10.0, 20.0);
        assert_eq!(small.len(), 11);
        let large = generate_polystar_points(PolystarType::Star, 40.0, [0.0, 0.0], 0.0, 10.0, 20.0);
        assert_eq!(large.len(), 81);
    }
}
