//! XPS solid, gradient (linear/radial), and image/clamp visual brush geometry planning.

use crate::types::{
    matrix_map_point, matrix_map_vector, scalar_nearly_zero, sk_to_xps_tile_mode, SkLtrbRect,
    XpsColor, XpsPoint, XpsRect, XpsSize, XpsTileMode, SK_TILE_MODE_CLAMP,
};

/// Extent of the simulated clamp area in XPS visual brushes (matching `const SkScalar BIG = 1000`).
pub const CLAMP_EXTENT: f32 = 1000.0;

/// A normalized gradient stop (`color` + `offset`).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct XpsGradientStop {
    pub color: XpsColor,
    pub offset: f32,
}

/// Clamps stop offsets to `[0.0, 1.0]` and guarantees monotonic non-decreasing order.
pub fn normalize_gradient_stops(stops: &mut [XpsGradientStop]) {
    let mut prev = 0.0f32;
    for stop in stops.iter_mut() {
        let clamped = if stop.offset.is_nan() {
            prev
        } else {
            stop.offset.clamp(0.0, 1.0)
        };
        let monotonic = clamped.max(prev);
        stop.offset = monotonic;
        prev = monotonic;
    }
}

/// Projects linear gradient stop offsets through a (potentially perspective) transform.
///
/// Exact port of `transform_offsets` in `SkXPSDevice.cpp`:
/// - Uses Manhattan distance along `(endTransformed - startTransformed)`.
/// - If `startToEnd` is nearly zero, sets all offsets to `0.0`.
pub fn transform_gradient_offsets(
    offsets: &mut [f32],
    start: XpsPoint,
    end: XpsPoint,
    transform: &[f32; 9],
) {
    let start_transformed = matrix_map_point(transform, start);
    let end_transformed = matrix_map_point(transform, end);

    let start_to_end = (end_transformed.x - start_transformed.x)
        + (end_transformed.y - start_transformed.y);
    if scalar_nearly_zero(start_to_end) {
        for o in offsets.iter_mut() {
            *o = 0.0;
        }
        return;
    }

    for o in offsets.iter_mut() {
        let stop = XpsPoint::new((end.x - start.x) * (*o), (end.y - start.y) * (*o));
        let stop_transformed = matrix_map_point(transform, stop);
        let start_to_stop = (stop_transformed.x - start_transformed.x)
            + (stop_transformed.y - start_transformed.y);
        *o = start_to_stop / start_to_end;
    }
}

/// Planned geometry for `SkXPSDevice::createXpsLinearGradient`.
#[derive(Clone, Debug, PartialEq)]
pub struct XpsLinearGradientPlan {
    pub start_point: XpsPoint,
    pub end_point: XpsPoint,
    pub offsets: Vec<f32>,
}

/// Computes start/end points and (if non-affine) transformed stop offsets for a linear gradient.
pub fn plan_linear_gradient(
    start: XpsPoint,
    end: XpsPoint,
    offsets: &[f32],
    local_matrix: &[f32; 9],
    has_xps_matrix: bool,
) -> XpsLinearGradientPlan {
    let mut out_offsets = offsets.to_vec();
    if has_xps_matrix {
        XpsLinearGradientPlan {
            start_point: start,
            end_point: end,
            offsets: out_offsets,
        }
    } else {
        transform_gradient_offsets(&mut out_offsets, start, end, local_matrix);
        XpsLinearGradientPlan {
            start_point: matrix_map_point(local_matrix, start),
            end_point: matrix_map_point(local_matrix, end),
            offsets: out_offsets,
        }
    }
}

/// Planned geometry for `SkXPSDevice::createXpsRadialGradient`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct XpsRadialGradientPlan {
    pub center_point: XpsPoint,
    pub gradient_origin: XpsPoint,
    pub radii: XpsSize,
}

/// Computes center, origin, and ellipse radii for a radial gradient.
///
/// When `has_xps_matrix` is `false` (perspective transform), maps the orthogonal radius vectors
/// `(r, 0)` and `(0, r)` through `local_matrix` and uses their lengths as `radii`, matching
/// `SkXPSDevice::createXpsRadialGradient`.
pub fn plan_radial_gradient(
    center: XpsPoint,
    radius: f32,
    local_matrix: &[f32; 9],
    has_xps_matrix: bool,
) -> XpsRadialGradientPlan {
    if has_xps_matrix {
        XpsRadialGradientPlan {
            center_point: center,
            gradient_origin: center,
            radii: XpsSize::new(radius, radius),
        }
    } else {
        let mapped_center = matrix_map_point(local_matrix, center);
        let (vx0, vy0) = matrix_map_vector(local_matrix, radius, 0.0);
        let (vx1, vy1) = matrix_map_vector(local_matrix, 0.0, radius);
        let d0 = (vx0 * vx0 + vy0 * vy0).sqrt();
        let d1 = (vx1 * vx1 + vy1 * vy1).sqrt();
        XpsRadialGradientPlan {
            center_point: mapped_center,
            gradient_origin: mapped_center,
            radii: XpsSize::new(d0, d1),
        }
    }
}

/// One side strip of a simulated XPS clamp image brush.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct XpsClampSide {
    pub area_to_fill: SkLtrbRect,
    pub image_viewbox: XpsRect,
}

/// One corner quadrant of a simulated XPS clamp image brush.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct XpsClampCorner {
    pub area_to_fill: SkLtrbRect,
    pub sample_x: i32,
    pub sample_y: i32,
}

/// Complete geometry plan for `SkXPSDevice::createXpsImageBrush`.
///
/// Mirrors `SkXPSDevice.cpp:671-801`:
/// - When neither X nor Y is `kClamp`, uses a single `IXpsOMImageBrush` directly.
/// - Otherwise constructs a visual brush canvas with a central image tile, optional left/right
///   and top/bottom edge-extrusion strips, and optional 4 solid-color corner quadrants.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct XpsImageBrushPlan {
    pub bitmap_rect: XpsRect,
    pub tile_mode: XpsTileMode,
    pub needs_clamp_canvas: bool,
    pub central_rect: SkLtrbRect,
    pub visual_bound: XpsRect,
    pub has_x_clamp: bool,
    pub left_side: XpsClampSide,
    pub right_side: XpsClampSide,
    pub has_y_clamp: bool,
    pub top_side: XpsClampSide,
    pub bottom_side: XpsClampSide,
    pub has_corners: bool,
    pub corners: [XpsClampCorner; 4],
}

/// Builds the complete image/clamp brush geometry plan for a bitmap of `(width, height)`.
pub fn plan_image_brush(width: i32, height: i32, tmx: u32, tmy: u32) -> XpsImageBrushPlan {
    let w = width as f32;
    let h = height as f32;
    let bitmap_rect = XpsRect::new(0.0, 0.0, w, h);
    let tile_mode = sk_to_xps_tile_mode(tmx, tmy);
    let clamp_x = tmx == SK_TILE_MODE_CLAMP;
    let clamp_y = tmy == SK_TILE_MODE_CLAMP;
    let needs_clamp_canvas = clamp_x || clamp_y;

    let mut bound = XpsRect::new(0.0, 0.0, w, h);
    let mut left_side = XpsClampSide::default();
    let mut right_side = XpsClampSide::default();
    let mut top_side = XpsClampSide::default();
    let mut bottom_side = XpsClampSide::default();

    if clamp_x {
        left_side = XpsClampSide {
            area_to_fill: SkLtrbRect::new(-CLAMP_EXTENT, 0.0, 0.0, h),
            image_viewbox: XpsRect::new(0.0, 0.0, 1.0, h),
        };
        right_side = XpsClampSide {
            area_to_fill: SkLtrbRect::new(w, 0.0, CLAMP_EXTENT, h),
            image_viewbox: XpsRect::new(w - 1.0, 0.0, 1.0, h),
        };
        bound.x -= CLAMP_EXTENT;
        bound.width = w + 2.0 * CLAMP_EXTENT;
    }

    if clamp_y {
        top_side = XpsClampSide {
            area_to_fill: SkLtrbRect::new(0.0, -CLAMP_EXTENT, w, 0.0),
            image_viewbox: XpsRect::new(0.0, 0.0, w, 1.0),
        };
        bottom_side = XpsClampSide {
            area_to_fill: SkLtrbRect::new(0.0, h, w, CLAMP_EXTENT),
            image_viewbox: XpsRect::new(0.0, h - 1.0, w, 1.0),
        };
        bound.y = -CLAMP_EXTENT;
        bound.height = h + 2.0 * CLAMP_EXTENT;
    }

    let has_corners = clamp_x && clamp_y;
    let max_x = (width - 1).max(0);
    let max_y = (height - 1).max(0);
    let corners = [
        // Top-left
        XpsClampCorner {
            area_to_fill: SkLtrbRect::new(-CLAMP_EXTENT, -CLAMP_EXTENT, 0.0, 0.0),
            sample_x: 0,
            sample_y: 0,
        },
        // Top-right
        XpsClampCorner {
            area_to_fill: SkLtrbRect::new(w, -CLAMP_EXTENT, CLAMP_EXTENT, 0.0),
            sample_x: max_x,
            sample_y: 0,
        },
        // Bottom-right
        XpsClampCorner {
            area_to_fill: SkLtrbRect::new(w, h, CLAMP_EXTENT, CLAMP_EXTENT),
            sample_x: max_x,
            sample_y: max_y,
        },
        // Bottom-left
        XpsClampCorner {
            area_to_fill: SkLtrbRect::new(-CLAMP_EXTENT, h, 0.0, CLAMP_EXTENT),
            sample_x: 0,
            sample_y: max_y,
        },
    ];

    XpsImageBrushPlan {
        bitmap_rect,
        tile_mode,
        needs_clamp_canvas,
        central_rect: SkLtrbRect::new(0.0, 0.0, w, h),
        visual_bound: bound,
        has_x_clamp: clamp_x,
        left_side,
        right_side,
        has_y_clamp: clamp_y,
        top_side,
        bottom_side,
        has_corners,
        corners,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{SK_TILE_MODE_MIRROR, SK_TILE_MODE_REPEAT};

    #[test]
    fn linear_gradient_affine_vs_perspective() {
        let id = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
        let start = XpsPoint::new(0.0, 0.0);
        let end = XpsPoint::new(100.0, 0.0);
        let offsets = [0.0, 0.5, 1.0];

        let aff = plan_linear_gradient(start, end, &offsets, &id, true);
        assert_eq!(aff.start_point, start);
        assert_eq!(aff.end_point, end);
        assert_eq!(aff.offsets, vec![0.0, 0.5, 1.0]);

        // Perspective matrix scaling w with x: x' = x / (0.01*x + 1)
        // At x=0 -> 0; at x=50 -> 50/1.5 = 33.333; at x=100 -> 100/2 = 50 -> midpoint ratio = 2/3
        let persp = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.01, 0.0, 1.0];
        let non_aff = plan_linear_gradient(start, end, &offsets, &persp, false);
        assert!((non_aff.start_point.x - 0.0).abs() < 1e-5);
        assert!((non_aff.end_point.x - 50.0).abs() < 1e-4);
        assert!((non_aff.offsets[0] - 0.0).abs() < 1e-5);
        assert!((non_aff.offsets[1] - (2.0 / 3.0)).abs() < 1e-4);
        assert!((non_aff.offsets[2] - 1.0).abs() < 1e-5);
    }

    #[test]
    fn transform_offsets_degenerate_endpoints_zero_out() {
        let id = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
        let mut offsets = [0.0, 0.5, 1.0];
        transform_gradient_offsets(
            &mut offsets,
            XpsPoint::new(10.0, 10.0),
            XpsPoint::new(10.0, 10.0),
            &id,
        );
        assert_eq!(offsets, [0.0, 0.0, 0.0]);
    }

    #[test]
    fn radial_gradient_affine_and_non_affine_radii() {
        let m = [2.0, 0.0, 10.0, 0.0, 3.0, 20.0, 0.0, 0.0, 1.0];
        let center = XpsPoint::new(5.0, 6.0);
        let aff = plan_radial_gradient(center, 10.0, &m, true);
        assert_eq!(aff.center_point, center);
        assert_eq!(aff.radii, XpsSize::new(10.0, 10.0));

        let non_aff = plan_radial_gradient(center, 10.0, &m, false);
        assert_eq!(non_aff.center_point, XpsPoint::new(20.0, 38.0));
        assert_eq!(non_aff.gradient_origin, XpsPoint::new(20.0, 38.0));
        assert!((non_aff.radii.width - 20.0).abs() < 1e-5);
        assert!((non_aff.radii.height - 30.0).abs() < 1e-5);
    }

    #[test]
    fn image_brush_direct_and_clamp_plans() {
        let direct = plan_image_brush(64, 32, SK_TILE_MODE_REPEAT, SK_TILE_MODE_MIRROR);
        assert!(!direct.needs_clamp_canvas);
        assert_eq!(direct.tile_mode, XpsTileMode::FlipY);
        assert_eq!(direct.bitmap_rect, XpsRect::new(0.0, 0.0, 64.0, 32.0));

        let clamp_both = plan_image_brush(64, 32, SK_TILE_MODE_CLAMP, SK_TILE_MODE_CLAMP);
        assert!(clamp_both.needs_clamp_canvas);
        assert!(clamp_both.has_x_clamp && clamp_both.has_y_clamp && clamp_both.has_corners);
        assert_eq!(
            clamp_both.visual_bound,
            XpsRect::new(-1000.0, -1000.0, 2064.0, 2032.0)
        );
        assert_eq!(clamp_both.right_side.image_viewbox, XpsRect::new(63.0, 0.0, 1.0, 32.0));
        assert_eq!(clamp_both.bottom_side.image_viewbox, XpsRect::new(0.0, 31.0, 64.0, 1.0));
        assert_eq!(clamp_both.corners[2].sample_x, 63);
        assert_eq!(clamp_both.corners[2].sample_y, 31);

        let clamp_x_only = plan_image_brush(16, 8, SK_TILE_MODE_CLAMP, SK_TILE_MODE_REPEAT);
        assert!(clamp_x_only.needs_clamp_canvas);
        assert!(clamp_x_only.has_x_clamp && !clamp_x_only.has_y_clamp && !clamp_x_only.has_corners);
        assert_eq!(
            clamp_x_only.visual_bound,
            XpsRect::new(-1000.0, 0.0, 2016.0, 8.0)
        );
    }

    #[test]
    fn gradient_stop_normalization() {
        let mut stops = [
            XpsGradientStop {
                color: XpsColor::from_rgba(1.0, 0.0, 0.0, 1.0),
                offset: -0.2,
            },
            XpsGradientStop {
                color: XpsColor::from_rgba(0.0, 1.0, 0.0, 1.0),
                offset: 0.6,
            },
            XpsGradientStop {
                color: XpsColor::from_rgba(0.0, 0.0, 1.0, 1.0),
                offset: 0.4,
            },
            XpsGradientStop {
                color: XpsColor::from_rgba(1.0, 1.0, 1.0, 1.0),
                offset: 1.5,
            },
        ];
        normalize_gradient_stops(&mut stops);
        assert_eq!(stops[0].offset, 0.0);
        assert_eq!(stops[1].offset, 0.6);
        assert_eq!(stops[2].offset, 0.6);
        assert_eq!(stops[3].offset, 1.0);
    }
}
