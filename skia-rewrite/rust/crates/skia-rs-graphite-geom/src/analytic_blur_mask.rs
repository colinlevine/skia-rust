//! Safe Rust port of `src/gpu/graphite/geom/AnalyticBlurMask.cpp`.

use skia_rs_geometry::{
    cpp_max_f32, cpp_min_f32, float_saturate2int, scalar_nearly_equal, scalar_round_to_int, ISize,
    M44, Matrix, Point, RRect, Rect as SkRect, V2, SK_SCALAR_NEARLY_ZERO,
};
use skia_rs_geometry::rrect::{CORNER_LL, CORNER_LR, CORNER_UL, CORNER_UR, TYPE_OVAL, TYPE_RECT, TYPE_SIMPLE};
use skia_rs_gpu_shared::blur_utils::compute_integral_table_width;

use crate::rect::GraphiteRect;

/// Matches `skgpu::graphite::AnalyticBlurMask::ShapeType`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum BlurShapeType {
    Rect = 0,
    RRect = 1,
    Circle = 2,
}

/// Converts a 3x3 `Matrix` to a 4x4 `M44` matching `SkM44(const SkMatrix&)`.
#[inline]
pub fn m44_from_matrix(m: &Matrix) -> M44 {
    let v = &m.mat;
    // Matrix is row-major [sx, kx, tx, ky, sy, ty, p0, p1, p2]
    M44::from_rows_scalar(
        v[0], v[1], 0.0, v[2],
        v[3], v[4], 0.0, v[5],
        0.0,  0.0,  1.0, 0.0,
        v[6], v[7], 0.0, v[8],
    )
}

/// Converts `M44` to `Matrix` matching `SkM44::asM33()`.
#[inline]
pub fn matrix_from_m44(m: &M44) -> Matrix {
    let mut out = Matrix::identity();
    out.set9(&[
        m.rc(0, 0), m.rc(0, 1), m.rc(0, 3),
        m.rc(1, 0), m.rc(1, 1), m.rc(1, 3),
        m.rc(3, 0), m.rc(3, 1), m.rc(3, 3),
    ]);
    out
}

/// Matches `outset_bounds` in `AnalyticBlurMask.cpp`.
pub fn outset_bounds(
    local_to_device: &Matrix,
    dev_sigma: f32,
    src_rect: SkRect,
) -> Option<GraphiteRect> {
    let mut outset_x = 3.0 * dev_sigma;
    let mut outset_y = 3.0 * dev_sigma;
    if local_to_device.is_scale_translate() {
        outset_x /= local_to_device.mat[0].abs();
        outset_y /= local_to_device.mat[4].abs();
    } else {
        let (scale, _) = local_to_device.decompose_scale()?;
        outset_x /= scale.width;
        outset_y /= scale.height;
    }
    Some(GraphiteRect::from_sk_rect(src_rect).make_outset(outset_x, outset_y))
}

/// Matches `quantize` in `AnalyticBlurMask.cpp`.
#[inline]
pub fn quantize(device_space_float: f32) -> f32 {
    cpp_max_f32(
        scalar_round_to_int(device_space_float * 32.0) as f32 / 32.0,
        1.0 / 32.0,
    )
}

#[inline]
pub fn rrect_is_circle(rr: &RRect) -> bool {
    rr.rtype == TYPE_OVAL && scalar_nearly_equal(rr.radii[0].x, rr.radii[0].y, SK_SCALAR_NEARLY_ZERO)
}

#[inline]
pub fn rrect_is_simple_circular(rr: &RRect) -> bool {
    rr.rtype == TYPE_SIMPLE
        && scalar_nearly_equal(rr.radii[0].x, rr.radii[0].y, SK_SCALAR_NEARLY_ZERO)
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct RectBlurPlan {
    pub draw_bounds: GraphiteRect,
    pub dev_to_scaled_shape: M44,
    pub shape_data: GraphiteRect,
    pub blur_data: V2,
    pub table_width: i32,
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct CircleBlurPlan {
    pub draw_bounds: GraphiteRect,
    pub dev_to_scaled_shape: M44,
    pub shape_data: GraphiteRect,
    pub blur_data: V2,
    pub quantized_radius: f32,
    pub quantized_dev_sigma: f32,
    pub solid_radius: f32,
    pub texture_radius: f32,
    pub use_half_plane_approx: bool,
    pub key_words: [u32; 2],
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct RRectBlurPlan {
    pub draw_bounds: GraphiteRect,
    pub dev_to_scaled_shape: M44,
    pub shape_data: GraphiteRect,
    pub blur_data: V2,
    pub rrect_to_draw: RRect,
    pub dimensions: ISize,
    pub dev_sigma: f32,
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub enum BlurPlan {
    Rect(RectBlurPlan),
    Circle(CircleBlurPlan),
    RRect(RRectBlurPlan),
}

/// Computes `AnalyticBlurMask::MakeRect` parameters.
pub fn plan_rect_blur(
    local_to_device: &Matrix,
    dev_sigma: f32,
    src_rect: SkRect,
    float_is_32_bits: bool,
) -> Option<RectBlurPlan> {
    debug_assert!(src_rect.is_sorted());

    let dev_rect: SkRect;
    let dev_to_scaled_shape: Matrix;
    if local_to_device.rect_stays_rect() {
        let (mapped, _) = local_to_device.map_rect_non_perspective(src_rect)?;
        dev_rect = mapped;
        dev_to_scaled_shape = Matrix::identity();
    } else {
        let (scale, m) = local_to_device.decompose_scale()?;
        dev_to_scaled_shape = m.invert()?;
        dev_rect = SkRect::make_ltrb(
            src_rect.left * scale.width,
            src_rect.top * scale.height,
            src_rect.right * scale.width,
            src_rect.bottom * scale.height,
        );
    }

    if !float_is_32_bits
        && (dev_rect.left.abs() > 16000.0
            || dev_rect.top.abs() > 16000.0
            || dev_rect.right.abs() > 16000.0
            || dev_rect.bottom.abs() > 16000.0)
    {
        return None;
    }

    let six_sigma = 6.0 * dev_sigma;
    let table_width = compute_integral_table_width(six_sigma);

    let three_sigma = 3.0 * dev_sigma;
    let shape_data = GraphiteRect::new(
        dev_rect.left + three_sigma,
        dev_rect.top + three_sigma,
        dev_rect.right - three_sigma,
        dev_rect.bottom - three_sigma,
    );
    let is_fast = shape_data.left() <= shape_data.right() && shape_data.top() <= shape_data.bot();
    let inv_six_sigma = 1.0 / six_sigma;
    let draw_bounds = outset_bounds(local_to_device, dev_sigma, src_rect)?;

    Some(RectBlurPlan {
        draw_bounds,
        dev_to_scaled_shape: m44_from_matrix(&dev_to_scaled_shape),
        shape_data,
        blur_data: V2 {
            x: if is_fast { 1.0 } else { 0.0 },
            y: inv_six_sigma,
        },
        table_width,
    })
}

/// Computes `AnalyticBlurMask::MakeCircle` parameters.
pub fn plan_circle_blur(
    local_to_device: &Matrix,
    dev_sigma: f32,
    src_rect: SkRect,
    dev_rect: SkRect,
) -> Option<CircleBlurPlan> {
    let radius = dev_rect.width() / 2.0;
    if !radius.is_finite() || radius < SK_SCALAR_NEARLY_ZERO {
        return None;
    }

    let quantized_radius = quantize(radius);
    let mut quantized_dev_sigma = quantize(dev_sigma);
    debug_assert!(quantized_radius > 0.0);

    const HALF_PLANE_THRESHOLD: f32 = 0.1;
    let sigma_to_radius_ratio = cpp_min_f32(quantized_dev_sigma / quantized_radius, 8.0);
    let (use_half_plane_approx, solid_radius, texture_radius) =
        if sigma_to_radius_ratio <= HALF_PLANE_THRESHOLD {
            (
                true,
                quantized_radius - 3.0 * quantized_dev_sigma,
                6.0 * quantized_dev_sigma,
            )
        } else {
            quantized_dev_sigma = quantized_radius * sigma_to_radius_ratio;
            (
                false,
                0.0,
                quantized_radius + 3.0 * quantized_dev_sigma,
            )
        };

    let key_words = if use_half_plane_approx {
        [0.0_f32.to_bits(), 0.0_f32.to_bits()]
    } else {
        [quantized_dev_sigma.to_bits(), quantized_radius.to_bits()]
    };

    let shape_data = GraphiteRect::new(
        dev_rect.center_x(),
        dev_rect.center_y(),
        1.0 / texture_radius,
        (solid_radius - 0.5) / texture_radius,
    );

    let draw_bounds = outset_bounds(local_to_device, quantized_dev_sigma, src_rect)?;

    Some(CircleBlurPlan {
        draw_bounds,
        dev_to_scaled_shape: M44::identity(),
        shape_data,
        blur_data: V2 { x: 0.0, y: 0.0 },
        quantized_radius,
        quantized_dev_sigma,
        solid_radius,
        texture_radius,
        use_half_plane_approx,
        key_words,
    })
}

/// Computes `AnalyticBlurMask::MakeRRect` parameters.
pub fn plan_rrect_blur(
    local_to_device: &Matrix,
    dev_sigma: f32,
    src_rrect: &RRect,
    dev_rrect: &RRect,
) -> Option<RRectBlurPlan> {
    let dev_blur_radius = 3 * float_saturate2int((dev_sigma - 1.0 / 6.0).ceil());

    let dev_radii_ul = dev_rrect.radii[CORNER_UL];
    let dev_radii_ur = dev_rrect.radii[CORNER_UR];
    let dev_radii_lr = dev_rrect.radii[CORNER_LR];
    let dev_radii_ll = dev_rrect.radii[CORNER_LL];

    let dev_left = float_saturate2int(cpp_max_f32(dev_radii_ul.x, dev_radii_ll.x).ceil());
    let dev_top = float_saturate2int(cpp_max_f32(dev_radii_ul.y, dev_radii_ur.y).ceil());
    let dev_right = float_saturate2int(cpp_max_f32(dev_radii_ur.x, dev_radii_lr.x).ceil());
    let dev_bot = float_saturate2int(cpp_max_f32(dev_radii_ll.y, dev_radii_lr.y).ceil());

    let dev_orig = dev_rrect.rect;
    if dev_orig.left + (dev_left + dev_blur_radius) as f32
        >= dev_orig.right - (dev_right + dev_blur_radius) as f32
        || dev_orig.top + (dev_top + dev_blur_radius) as f32
            >= dev_orig.bottom - (dev_bot + dev_blur_radius) as f32
    {
        return None;
    }

    let new_rr_width = 2 * dev_blur_radius + dev_left + dev_right + 1;
    let new_rr_height = 2 * dev_blur_radius + dev_top + dev_bot + 1;

    let new_rect = SkRect::make_ltrb(
        dev_blur_radius as f32,
        dev_blur_radius as f32,
        (dev_blur_radius + new_rr_width) as f32,
        (dev_blur_radius + new_rr_height) as f32,
    );
    let new_radii = [
        Point::new(dev_radii_ul.x.ceil(), dev_radii_ul.y.ceil()),
        Point::new(dev_radii_ur.x.ceil(), dev_radii_ur.y.ceil()),
        Point::new(dev_radii_lr.x.ceil(), dev_radii_lr.y.ceil()),
        Point::new(dev_radii_ll.x.ceil(), dev_radii_ll.y.ceil()),
    ];

    let mut rrect_to_draw = RRect::make_empty();
    rrect_to_draw.set_rect_radii(new_rect, &new_radii);

    let dimensions = ISize {
        width: new_rr_width + 2 * dev_blur_radius,
        height: new_rr_height + 2 * dev_blur_radius,
    };

    let blur_radius = 3.0 * (dev_sigma - 1.0 / 6.0).ceil();
    let edge_size = 2.0 * blur_radius + dev_rrect.radii[0].x + 0.5;
    let shape_data = GraphiteRect::from_sk_rect(dev_rrect.rect).make_outset(blur_radius, blur_radius);
    let draw_bounds = outset_bounds(local_to_device, dev_sigma, src_rrect.rect)?;

    Some(RRectBlurPlan {
        draw_bounds,
        dev_to_scaled_shape: M44::identity(),
        shape_data,
        blur_data: V2 {
            x: edge_size,
            y: 0.0,
        },
        rrect_to_draw,
        dimensions,
        dev_sigma,
    })
}

/// Top-level classification and planning matching `AnalyticBlurMask::Make`.
/// `dev_rrect` should be `src_rrect.transform(local_to_device)`.
pub fn plan_analytic_blur(
    local_to_device_m44: &M44,
    dev_sigma: f32,
    src_rrect: &RRect,
    dev_rrect: Option<&RRect>,
    float_is_32_bits: bool,
) -> Option<BlurPlan> {
    let local_to_device = matrix_from_m44(local_to_device_m44);
    if !local_to_device.is_similarity(SK_SCALAR_NEARLY_ZERO) {
        return None;
    }

    if src_rrect.rtype == TYPE_RECT && local_to_device.preserves_right_angles(SK_SCALAR_NEARLY_ZERO) {
        return plan_rect_blur(&local_to_device, dev_sigma, src_rrect.rect, float_is_32_bits)
            .map(BlurPlan::Rect);
    }

    if let Some(drr) = dev_rrect {
        if rrect_is_circle(drr) {
            return plan_circle_blur(&local_to_device, dev_sigma, src_rrect.rect, drr.rect)
                .map(BlurPlan::Circle);
        }
    }

    if rrect_is_circle(src_rrect) && local_to_device.is_similarity(SK_SCALAR_NEARLY_ZERO) {
        let src_rect = src_rrect.rect;
        let mut dev_center = [Point::ZERO];
        local_to_device.map_points(
            &mut dev_center,
            &[Point::new(src_rect.center_x(), src_rect.center_y())],
        );
        let mut dev_vec = [Point::ZERO];
        local_to_device.map_vectors(&mut dev_vec, &[Point::new(0.0, src_rect.width() / 2.0)]);
        let dev_radius = (dev_vec[0].x * dev_vec[0].x + dev_vec[0].y * dev_vec[0].y).sqrt();
        let dev_rect = SkRect::make_ltrb(
            dev_center[0].x - dev_radius,
            dev_center[0].y - dev_radius,
            dev_center[0].x + dev_radius,
            dev_center[0].y + dev_radius,
        );
        return plan_circle_blur(&local_to_device, dev_sigma, src_rect, dev_rect)
            .map(BlurPlan::Circle);
    }

    if let Some(drr) = dev_rrect {
        if rrect_is_simple_circular(drr) && local_to_device.is_scale_translate() {
            return plan_rrect_blur(&local_to_device, dev_sigma, src_rrect, drr)
                .map(BlurPlan::RRect);
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_circle_and_rrect_blur_plans() {
        let id = M44::identity();

        // Rect blur
        let mut rr = RRect::make_empty();
        rr.set_rect(SkRect::make_ltrb(10.0, 20.0, 110.0, 100.0));
        let plan = plan_analytic_blur(&id, 5.0, &rr, Some(&rr), true);
        match plan {
            Some(BlurPlan::Rect(rp)) => {
                assert_eq!(rp.blur_data.x, 1.0); // fast path (100 >= 30, 80 >= 30)
                assert!((rp.blur_data.y - 1.0 / 30.0).abs() < 1e-6);
                assert_eq!(rp.draw_bounds.ltrb(), [-5.0, 5.0, 125.0, 115.0]);
            }
            _ => panic!("Expected rect blur plan"),
        }

        // Circle blur (half-plane threshold)
        let mut circ = RRect::make_empty();
        circ.set_oval(SkRect::make_ltrb(0.0, 0.0, 200.0, 200.0));
        let cplan = plan_analytic_blur(&id, 2.0, &circ, Some(&circ), true);
        match cplan {
            Some(BlurPlan::Circle(cp)) => {
                assert!(cp.use_half_plane_approx);
                assert_eq!(cp.key_words, [0, 0]);
                assert!((cp.solid_radius - 94.0).abs() < 1e-5);
            }
            _ => panic!("Expected circle blur plan"),
        }

        // Simple circular RRect blur
        let mut srr = RRect::make_empty();
        srr.set_rect_xy(SkRect::make_ltrb(0.0, 0.0, 100.0, 100.0), 8.0, 8.0);
        let rrplan = plan_analytic_blur(&id, 3.0, &srr, Some(&srr), true);
        match rrplan {
            Some(BlurPlan::RRect(rp)) => {
                assert!(rp.dimensions.width > 0 && rp.dimensions.height > 0);
                assert!(rp.blur_data.x > 0.0);
            }
            _ => panic!("Expected rrect blur plan"),
        }
    }
}
