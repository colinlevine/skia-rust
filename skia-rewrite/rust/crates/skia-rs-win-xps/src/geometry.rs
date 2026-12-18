//! XPS path contour/figure construction, quad/rect geometry, and conic-to-quad subdivision.

use crate::types::{matrix_map_point, SkLtrbRect, XpsPoint, XpsSegmentType};

/// Default conic-to-quadratic tolerance used by `SkXPSDevice::addXpsPathGeometry` (`SK_Scalar1 / 4`).
pub const CONIC_TO_QUAD_TOLERANCE: f32 = 0.25;

/// Maximum conic subdivision depth (`2^5 = 32` quads, matching Skia `kMaxConicToQuadPOW2`).
const MAX_CONIC_TO_QUAD_POW2: u32 = 5;

/// A finalized XPS geometry figure ready to pass to `IXpsOMGeometryFigure`.
#[derive(Clone, Debug, PartialEq)]
pub struct XpsFigure {
    pub start_point: XpsPoint,
    pub segment_types: Vec<XpsSegmentType>,
    pub segment_data: Vec<f32>,
    pub segment_strokes: Vec<bool>,
    pub is_closed: bool,
    pub is_filled: bool,
}

impl XpsFigure {
    pub fn has_segments(&self) -> bool {
        !self.segment_types.is_empty()
            && !self.segment_data.is_empty()
            && !self.segment_strokes.is_empty()
    }
}

/// Builds a quad `XpsFigure` from 4 corner points (matching `SkXPSDevice::createXpsQuad`).
pub fn build_quad_figure(points: [XpsPoint; 4], stroke: bool, fill: bool) -> XpsFigure {
    XpsFigure {
        start_point: points[0],
        segment_types: vec![
            XpsSegmentType::Line,
            XpsSegmentType::Line,
            XpsSegmentType::Line,
        ],
        segment_data: vec![
            points[1].x,
            points[1].y,
            points[2].x,
            points[2].y,
            points[3].x,
            points[3].y,
        ],
        segment_strokes: vec![stroke, stroke, stroke],
        is_closed: stroke,
        is_filled: fill,
    }
}

/// Builds a rect `XpsFigure` in `(L,T) -> (R,T) -> (R,B) -> (L,B)` order
/// (matching `SkXPSDevice::createXpsRect`).
pub fn build_rect_figure(rect: SkLtrbRect, stroke: bool, fill: bool) -> XpsFigure {
    let points = [
        XpsPoint::new(rect.left, rect.top),
        XpsPoint::new(rect.right, rect.top),
        XpsPoint::new(rect.right, rect.bottom),
        XpsPoint::new(rect.left, rect.bottom),
    ];
    build_quad_figure(points, stroke, fill)
}

/// Computes the 4 quad points for `SkXPSDevice::internalDrawRect`
/// (`(L,T), (L,B), (R,B), (R,T)`), transforming them in software when XPS cannot apply the matrix.
pub fn build_internal_draw_rect_points(
    rect: SkLtrbRect,
    transform_rect: bool,
    xps_transforms_path: bool,
    matrix: &[f32; 9],
) -> [XpsPoint; 4] {
    let mut points = [
        XpsPoint::new(rect.left, rect.top),
        XpsPoint::new(rect.left, rect.bottom),
        XpsPoint::new(rect.right, rect.bottom),
        XpsPoint::new(rect.right, rect.top),
    ];
    if !xps_transforms_path && transform_rect {
        for p in &mut points {
            *p = matrix_map_point(matrix, *p);
        }
    }
    points
}

/// Computes the subdivision exponent `pow2` (`0..=5`) for converting a conic to `2^pow2` quads,
/// matching Skia's `SkConic::computeQuadPOW2`.
pub fn conic_compute_quad_pow2(p0: XpsPoint, p1: XpsPoint, p2: XpsPoint, w: f32, tol: f32) -> u32 {
    if tol < 0.0 || !tol.is_finite() || !w.is_finite() || w <= 0.0 {
        return 0;
    }
    if !p0.x.is_finite()
        || !p0.y.is_finite()
        || !p1.x.is_finite()
        || !p1.y.is_finite()
        || !p2.x.is_finite()
        || !p2.y.is_finite()
    {
        return 0;
    }

    let a = w - 1.0;
    let k = a / (4.0 * (2.0 + a));
    let x = k * (p0.x - 2.0 * p1.x + p2.x);
    let y = k * (p0.y - 2.0 * p1.y + p2.y);

    let mut error = (x * x + y * y).sqrt();
    let mut pow2 = 0u32;
    while pow2 < MAX_CONIC_TO_QUAD_POW2 {
        if error <= tol {
            break;
        }
        error *= 0.25;
        pow2 += 1;
    }
    pow2
}

/// Subdivides a conic `(p0, p1, p2, w)` into `2^pow2` quadratic Bézier segments,
/// returning `(control, end)` point pairs.
pub fn conic_to_quads(
    p0: XpsPoint,
    p1: XpsPoint,
    p2: XpsPoint,
    w: f32,
    tol: f32,
) -> Vec<(XpsPoint, XpsPoint)> {
    let pow2 = conic_compute_quad_pow2(p0, p1, p2, w, tol);
    let mut out = Vec::with_capacity(1usize << pow2);
    subdivide_conic_into_quads(p0, p1, p2, w, pow2, &mut out);
    out
}

fn subdivide_conic_into_quads(
    p0: XpsPoint,
    p1: XpsPoint,
    p2: XpsPoint,
    w: f32,
    pow2: u32,
    out: &mut Vec<(XpsPoint, XpsPoint)>,
) {
    if pow2 == 0 {
        out.push((p1, p2));
        return;
    }
    let denom = 1.0 + w;
    if denom <= 0.0 || !denom.is_finite() {
        out.push((p1, p2));
        return;
    }
    let inv_denom = 1.0 / denom;
    let q0 = XpsPoint::new((p0.x + w * p1.x) * inv_denom, (p0.y + w * p1.y) * inv_denom);
    let q1 = XpsPoint::new((w * p1.x + p2.x) * inv_denom, (w * p1.y + p2.y) * inv_denom);
    let mid = XpsPoint::new(0.5 * (q0.x + q1.x), 0.5 * (q0.y + q1.y));
    let next_w = (0.5 * denom).sqrt();

    subdivide_conic_into_quads(p0, q0, mid, next_w, pow2 - 1, out);
    subdivide_conic_into_quads(mid, q1, p2, next_w, pow2 - 1, out);
}

/// Stateful path-to-XPS-figures builder matching `SkXPSDevice::addXpsPathGeometry`.
#[derive(Clone, Debug)]
pub struct XpsPathBuilder {
    stroke: bool,
    fill: bool,
    figures: Vec<XpsFigure>,
    current_start: Option<XpsPoint>,
    segment_types: Vec<XpsSegmentType>,
    segment_data: Vec<f32>,
    segment_strokes: Vec<bool>,
}

impl XpsPathBuilder {
    pub fn new(stroke: bool, fill: bool) -> Self {
        Self {
            stroke,
            fill,
            figures: Vec::new(),
            current_start: None,
            segment_types: Vec::new(),
            segment_data: Vec::new(),
            segment_strokes: Vec::new(),
        }
    }

    fn flush_current(&mut self) {
        if let Some(start_point) = self.current_start.take() {
            let fig = XpsFigure {
                start_point,
                segment_types: std::mem::take(&mut self.segment_types),
                segment_data: std::mem::take(&mut self.segment_data),
                segment_strokes: std::mem::take(&mut self.segment_strokes),
                is_closed: self.stroke,
                is_filled: self.fill,
            };
            self.figures.push(fig);
        }
    }

    /// Starts a new figure (`SkPath::kMove_Verb`).
    pub fn move_to(&mut self, p: XpsPoint) {
        self.flush_current();
        self.current_start = Some(p);
    }

    /// Appends a line segment (`SkPath::kLine_Verb`).
    ///
    /// Mirrors `if (iter.isCloseLine()) break;` in `SkXPSDevice::addXpsPathGeometry`.
    pub fn line_to(&mut self, p1: XpsPoint, is_close_line: bool) {
        if is_close_line || self.current_start.is_none() {
            return;
        }
        self.segment_types.push(XpsSegmentType::Line);
        self.segment_data.push(p1.x);
        self.segment_data.push(p1.y);
        self.segment_strokes.push(self.stroke);
    }

    /// Appends a quadratic Bézier segment (`SkPath::kQuad_Verb`).
    pub fn quad_to(&mut self, p1: XpsPoint, p2: XpsPoint) {
        if self.current_start.is_none() {
            return;
        }
        self.segment_types.push(XpsSegmentType::QuadraticBezier);
        self.segment_data.push(p1.x);
        self.segment_data.push(p1.y);
        self.segment_data.push(p2.x);
        self.segment_data.push(p2.y);
        self.segment_strokes.push(self.stroke);
    }

    /// Appends a cubic Bézier segment (`SkPath::kCubic_Verb`).
    pub fn cubic_to(&mut self, p1: XpsPoint, p2: XpsPoint, p3: XpsPoint) {
        if self.current_start.is_none() {
            return;
        }
        self.segment_types.push(XpsSegmentType::Bezier);
        self.segment_data.push(p1.x);
        self.segment_data.push(p1.y);
        self.segment_data.push(p2.x);
        self.segment_data.push(p2.y);
        self.segment_data.push(p3.x);
        self.segment_data.push(p3.y);
        self.segment_strokes.push(self.stroke);
    }

    /// Converts a conic (`SkPath::kConic_Verb`) into quadratic Bézier segments with tolerance `0.25`.
    pub fn conic_to(&mut self, p0: XpsPoint, p1: XpsPoint, p2: XpsPoint, weight: f32) {
        if self.current_start.is_none() {
            return;
        }
        let quads = conic_to_quads(p0, p1, p2, weight, CONIC_TO_QUAD_TOLERANCE);
        for (ctrl, end) in quads {
            self.quad_to(ctrl, end);
        }
    }

    /// Finishes the current contour (`SkPath::kClose_Verb` is ignored per upstream).
    pub fn close(&mut self) {
        // Upstream ignores kClose_Verb; figures are closed via SetIsClosed(stroke) on flush.
    }

    /// Finalizes any open contour and returns all built figures.
    pub fn finish(&mut self) -> &[XpsFigure] {
        self.flush_current();
        &self.figures
    }

    /// Consumes the builder and returns all built figures.
    pub fn into_figures(mut self) -> Vec<XpsFigure> {
        self.flush_current();
        self.figures
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_and_internal_draw_rect_point_orders() {
        let r = SkLtrbRect::new(10.0, 20.0, 50.0, 80.0);
        let fig = build_rect_figure(r, false, true);
        assert_eq!(fig.start_point, XpsPoint::new(10.0, 20.0));
        assert_eq!(fig.segment_types.len(), 3);
        assert_eq!(fig.segment_data, vec![50.0, 20.0, 50.0, 80.0, 10.0, 80.0]);
        assert!(!fig.is_closed);
        assert!(fig.is_filled);

        // internalDrawRect order: (L,T), (L,B), (R,B), (R,T), with software transform
        let scale2 = [2.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 1.0];
        let pts = build_internal_draw_rect_points(r, true, false, &scale2);
        assert_eq!(pts[0], XpsPoint::new(20.0, 40.0));
        assert_eq!(pts[1], XpsPoint::new(20.0, 160.0));
        assert_eq!(pts[2], XpsPoint::new(100.0, 160.0));
        assert_eq!(pts[3], XpsPoint::new(100.0, 40.0));
    }

    #[test]
    fn conic_quarter_circle_subdivides_smoothly() {
        // Quarter circle of radius 100 from (100,0) to (0,100), control (100,100), w = sqrt(2)/2
        let p0 = XpsPoint::new(100.0, 0.0);
        let p1 = XpsPoint::new(100.0, 100.0);
        let p2 = XpsPoint::new(0.0, 100.0);
        let w = std::f32::consts::FRAC_1_SQRT_2;

        let quads = conic_to_quads(p0, p1, p2, w, CONIC_TO_QUAD_TOLERANCE);
        assert!(quads.len() >= 2);
        assert!(quads.len().is_power_of_two());
        // Last endpoint must equal p2
        let last = quads.last().unwrap().1;
        assert!((last.x - p2.x).abs() < 1e-4);
        assert!((last.y - p2.y).abs() < 1e-4);

        // All intermediate endpoints lie on the circle of radius 100
        for &(_, end) in &quads {
            let r = (end.x * end.x + end.y * end.y).sqrt();
            assert!((r - 100.0).abs() < 1e-3, "radius mismatch: {r}");
        }
    }

    #[test]
    fn path_builder_multiple_contours_and_close_line_skip() {
        let mut b = XpsPathBuilder::new(true, true);
        b.move_to(XpsPoint::new(0.0, 0.0));
        b.line_to(XpsPoint::new(10.0, 0.0), false);
        b.line_to(XpsPoint::new(0.0, 0.0), true); // close line ignored
        b.close();

        b.move_to(XpsPoint::new(20.0, 20.0));
        b.quad_to(XpsPoint::new(30.0, 10.0), XpsPoint::new(40.0, 20.0));
        b.cubic_to(
            XpsPoint::new(45.0, 30.0),
            XpsPoint::new(50.0, 30.0),
            XpsPoint::new(55.0, 20.0),
        );
        b.conic_to(
            XpsPoint::new(55.0, 20.0),
            XpsPoint::new(65.0, 20.0),
            XpsPoint::new(65.0, 30.0),
            std::f32::consts::FRAC_1_SQRT_2,
        );

        let figs = b.into_figures();
        assert_eq!(figs.len(), 2);
        assert_eq!(figs[0].segment_types, vec![XpsSegmentType::Line]);
        assert_eq!(figs[0].segment_data, vec![10.0, 0.0]);
        assert!(figs[0].is_closed && figs[0].is_filled);

        assert_eq!(figs[1].segment_types[0], XpsSegmentType::QuadraticBezier);
        assert_eq!(figs[1].segment_types[1], XpsSegmentType::Bezier);
        assert!(figs[1].segment_types.len() >= 3);
        // Verify data count invariant: 2 per line, 4 per quad, 6 per cubic
        let expected_floats: usize = figs[1]
            .segment_types
            .iter()
            .map(|t| match t {
                XpsSegmentType::Line => 2,
                XpsSegmentType::QuadraticBezier => 4,
                XpsSegmentType::Bezier => 6,
            })
            .sum();
        assert_eq!(figs[1].segment_data.len(), expected_floats);
        assert_eq!(figs[1].segment_strokes.len(), figs[1].segment_types.len());
    }

    #[test]
    fn empty_contour_has_no_segments_flag() {
        let mut b = XpsPathBuilder::new(false, true);
        b.move_to(XpsPoint::new(1.0, 2.0));
        let figs = b.into_figures();
        assert_eq!(figs.len(), 1);
        assert!(!figs[0].has_segments());
    }

    #[test]
    fn conic_degenerate_weights_do_not_panic() {
        let p0 = XpsPoint::new(0.0, 0.0);
        let p1 = XpsPoint::new(50.0, 0.0);
        let p2 = XpsPoint::new(50.0, 50.0);

        // w == 1.0 is an exact quadratic -> pow2 == 0 -> 1 quad
        assert_eq!(conic_compute_quad_pow2(p0, p1, p2, 1.0, 0.25), 0);
        let q1 = conic_to_quads(p0, p1, p2, 1.0, 0.25);
        assert_eq!(q1, vec![(p1, p2)]);

        // Invalid weights (<= 0 or NaN) safely fall back to single quad
        assert_eq!(conic_to_quads(p0, p1, p2, 0.0, 0.25), vec![(p1, p2)]);
        assert_eq!(conic_to_quads(p0, p1, p2, -1.0, 0.25), vec![(p1, p2)]);
        assert_eq!(conic_to_quads(p0, p1, p2, f32::NAN, 0.25), vec![(p1, p2)]);
    }
}
