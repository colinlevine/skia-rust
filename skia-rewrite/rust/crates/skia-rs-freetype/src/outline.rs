#![forbid(unsafe_code)]

//! Outline-to-path curve decomposition and `SkFTGeometrySink` semantics matching
//! `src/ports/SkFontHost_FreeType_common.cpp` lines 1942-2023 and FreeType's
//! `FT_Outline_Decompose` midpoint rules.

use crate::fixed::ft_pos_fdot6_to_scalar;
use skia_rs_geometry::{Matrix, Point, Rect};

pub const FT_CURVE_TAG_CONIC: u8 = 0x00;
pub const FT_CURVE_TAG_ON: u8 = 0x01;
pub const FT_CURVE_TAG_CUBIC: u8 = 0x02;

#[inline]
pub fn ft_curve_tag(flag: u8) -> u8 {
    if (flag & 0x01) != 0 {
        FT_CURVE_TAG_ON
    } else {
        flag & 0x03
    }
}

/// Path verb emitted by outline decomposition in Skia Y-down coordinates.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum PathVerb {
    MoveTo(f32, f32),
    LineTo(f32, f32),
    QuadTo(f32, f32, f32, f32),
    CubicTo(f32, f32, f32, f32, f32, f32),
    Close,
}

/// Exact port of `SkFTGeometrySink` (`src/ports/SkFontHost_FreeType_common.cpp` lines 1942-2023).
///
/// Lazily emits `MoveTo` only when a non-degenerate segment leaves the current point,
/// skips zero-length segments, closes contours on subsequent `move_to` and on `finish`,
/// and negates FreeType's Y-up coordinates into Skia's Y-down coordinates.
#[derive(Clone, Debug, Default)]
pub struct GeometrySink {
    verbs: Vec<PathVerb>,
    started: bool,
    current_x: i64,
    current_y: i64,
}

impl GeometrySink {
    pub fn new() -> Self {
        Self::default()
    }

    #[inline]
    fn current_is_not(&self, x: i64, y: i64) -> bool {
        self.current_x != x || self.current_y != y
    }

    #[inline]
    fn going_to(&mut self, x: i64, y: i64) {
        if !self.started {
            self.started = true;
            self.verbs.push(PathVerb::MoveTo(
                ft_pos_fdot6_to_scalar(self.current_x),
                -ft_pos_fdot6_to_scalar(self.current_y),
            ));
        }
        self.current_x = x;
        self.current_y = y;
    }

    pub fn move_to(&mut self, x: i64, y: i64) {
        if self.started {
            self.verbs.push(PathVerb::Close);
            self.started = false;
        }
        self.current_x = x;
        self.current_y = y;
    }

    pub fn line_to(&mut self, x: i64, y: i64) {
        if self.current_is_not(x, y) {
            self.going_to(x, y);
            self.verbs.push(PathVerb::LineTo(
                ft_pos_fdot6_to_scalar(x),
                -ft_pos_fdot6_to_scalar(y),
            ));
        }
    }

    pub fn conic_to(&mut self, cx: i64, cy: i64, x: i64, y: i64) {
        if self.current_is_not(cx, cy) || self.current_is_not(x, y) {
            self.going_to(x, y);
            self.verbs.push(PathVerb::QuadTo(
                ft_pos_fdot6_to_scalar(cx),
                -ft_pos_fdot6_to_scalar(cy),
                ft_pos_fdot6_to_scalar(x),
                -ft_pos_fdot6_to_scalar(y),
            ));
        }
    }

    pub fn cubic_to(&mut self, c1x: i64, c1y: i64, c2x: i64, c2y: i64, x: i64, y: i64) {
        if self.current_is_not(c1x, c1y)
            || self.current_is_not(c2x, c2y)
            || self.current_is_not(x, y)
        {
            self.going_to(x, y);
            self.verbs.push(PathVerb::CubicTo(
                ft_pos_fdot6_to_scalar(c1x),
                -ft_pos_fdot6_to_scalar(c1y),
                ft_pos_fdot6_to_scalar(c2x),
                -ft_pos_fdot6_to_scalar(c2y),
                ft_pos_fdot6_to_scalar(x),
                -ft_pos_fdot6_to_scalar(y),
            ));
        }
    }

    /// Mirrors `builder->close()` at the end of `generateGlyphPathStatic`.
    pub fn finish(mut self) -> Vec<PathVerb> {
        self.verbs.push(PathVerb::Close);
        self.verbs
    }

    pub fn verbs(&self) -> &[PathVerb] {
        &self.verbs
    }
}

/// Computes the control-point bounding box of `verbs` after applying an optional matrix `mx`,
/// matching `SkPathBuilder::transform(*mx)` + `SkPath::getBounds()`.
pub fn verbs_control_bounds(verbs: &[PathVerb], mx: Option<&Matrix>) -> Rect {
    let mut pts = Vec::new();
    for &v in verbs {
        match v {
            PathVerb::MoveTo(x, y) | PathVerb::LineTo(x, y) => {
                pts.push(Point::new(x, y));
            }
            PathVerb::QuadTo(cx, cy, x, y) => {
                pts.push(Point::new(cx, cy));
                pts.push(Point::new(x, y));
            }
            PathVerb::CubicTo(c1x, c1y, c2x, c2y, x, y) => {
                pts.push(Point::new(c1x, c1y));
                pts.push(Point::new(c2x, c2y));
                pts.push(Point::new(x, y));
            }
            PathVerb::Close => {}
        }
    }
    if pts.is_empty() {
        return Rect::make_empty();
    }
    if let Some(m) = mx {
        let mut dst = vec![Point::new(0.0, 0.0); pts.len()];
        m.map_points(&mut dst, &pts);
        Rect::bounds_or_empty(&dst)
    } else {
        Rect::bounds_or_empty(&pts)
    }
}

/// Pure-Rust implementation of FreeType's `FT_Outline_Decompose` feeding `GeometrySink`.
///
/// Implements exact FreeType midpoint interpolation for consecutive off-curve conic
/// control points, all-off-curve conic contours, and cubic bezier sequences.
pub fn decompose_outline(
    points: &[(i64, i64)],
    tags: &[u8],
    contours: &[u16],
) -> Result<Vec<PathVerb>, ()> {
    if points.len() != tags.len() {
        return Err(());
    }
    let mut sink = GeometrySink::new();
    let mut first: usize = 0;

    for &contour_end_u16 in contours {
        let last = contour_end_u16 as usize;
        if last < first || last >= points.len() {
            return Err(());
        }

        let v_last = points[last];
        let v_first = points[first];

        let mut point_idx = first;
        let mut tag = ft_curve_tag(tags[point_idx]);

        // A contour cannot start with a cubic control point.
        if tag == FT_CURVE_TAG_CUBIC {
            return Err(());
        }

        let v_start = if tag == FT_CURVE_TAG_CONIC {
            if ft_curve_tag(tags[last]) == FT_CURVE_TAG_ON {
                // Start at last point if it is on the curve.
                v_last
            } else {
                // Both first and last are off-curve: start at their midpoint.
                ((v_first.0 + v_last.0) / 2, (v_first.1 + v_last.1) / 2)
            }
        } else {
            v_first
        };

        // Track contour end limit (if we started at last, we stop before last).
        let (end_idx, start_loop_idx) = if tag == FT_CURVE_TAG_CONIC {
            if ft_curve_tag(tags[last]) == FT_CURVE_TAG_ON {
                (last.saturating_sub(1), first)
            } else {
                (last, first)
            }
        } else {
            (last, first + 1)
        };

        sink.move_to(v_start.0, v_start.1);

        point_idx = start_loop_idx;
        let mut need_close_segment = true;
        let mut pending_conic: Option<(i64, i64)> = None;

        // Special case: single-point contour
        if first == last {
            first = last + 1;
            continue;
        }

        while point_idx <= end_idx {
            tag = ft_curve_tag(tags[point_idx]);
            let pt = points[point_idx];
            match tag {
                FT_CURVE_TAG_ON => {
                    if let Some(ctrl) = pending_conic.take() {
                        sink.conic_to(ctrl.0, ctrl.1, pt.0, pt.1);
                    } else {
                        sink.line_to(pt.0, pt.1);
                    }
                    point_idx += 1;
                }
                FT_CURVE_TAG_CONIC => {
                    if let Some(ctrl) = pending_conic {
                        let mid = ((ctrl.0 + pt.0) / 2, (ctrl.1 + pt.1) / 2);
                        sink.conic_to(ctrl.0, ctrl.1, mid.0, mid.1);
                    }
                    pending_conic = Some(pt);
                    point_idx += 1;
                }
                FT_CURVE_TAG_CUBIC => {
                    if pending_conic.is_some() {
                        return Err(());
                    }
                    if point_idx + 1 > end_idx || ft_curve_tag(tags[point_idx + 1]) != FT_CURVE_TAG_CUBIC
                    {
                        return Err(());
                    }
                    let c1 = pt;
                    let c2 = points[point_idx + 1];
                    if point_idx + 2 <= end_idx {
                        let to = points[point_idx + 2];
                        sink.cubic_to(c1.0, c1.1, c2.0, c2.1, to.0, to.1);
                        point_idx += 3;
                    } else {
                        sink.cubic_to(c1.0, c1.1, c2.0, c2.1, v_start.0, v_start.1);
                        need_close_segment = false;
                        point_idx += 2;
                    }
                }
                _ => return Err(()),
            }
        }

        if let Some(ctrl) = pending_conic {
            sink.conic_to(ctrl.0, ctrl.1, v_start.0, v_start.1);
        } else if need_close_segment {
            sink.line_to(v_start.0, v_start.1);
        }

        first = last + 1;
    }

    Ok(sink.finish())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sink_skips_degenerate_and_flips_y() {
        let mut s = GeometrySink::new();
        s.move_to(64, 128);
        // Zero-length line ignored (does not even emit MoveTo yet)
        s.line_to(64, 128);
        assert!(s.verbs().is_empty());

        s.line_to(128, 128);
        s.conic_to(128, 128, 128, 128); // degenerate quad ignored
        s.conic_to(192, 64, 256, 0);
        s.move_to(0, 0); // closes previous contour
        s.cubic_to(0, 0, 0, 0, 0, 0); // degenerate cubic ignored
        let verbs = s.finish();
        assert_eq!(
            verbs,
            vec![
                PathVerb::MoveTo(1.0, -2.0),
                PathVerb::LineTo(2.0, -2.0),
                PathVerb::QuadTo(3.0, -1.0, 4.0, 0.0),
                PathVerb::Close,
                PathVerb::Close,
            ]
        );
    }

    #[test]
    fn decompose_square_and_consecutive_conics() {
        // Simple 10x10 square
        let pts = [(0, 0), (640, 0), (640, 640), (0, 640)];
        let tags = [FT_CURVE_TAG_ON; 4];
        let contours = [3u16];
        let verbs = decompose_outline(&pts, &tags, &contours).unwrap();
        assert_eq!(
            verbs,
            vec![
                PathVerb::MoveTo(0.0, 0.0),
                PathVerb::LineTo(10.0, 0.0),
                PathVerb::LineTo(10.0, -10.0),
                PathVerb::LineTo(0.0, -10.0),
                PathVerb::LineTo(0.0, 0.0),
                PathVerb::Close,
            ]
        );

        // All-conic diamond (4 off-curve points => implicit midpoints)
        let cpts = [(0, 128), (128, 128), (128, 0), (0, 0)];
        let ctags = [FT_CURVE_TAG_CONIC; 4];
        let cverbs = decompose_outline(&cpts, &ctags, &[3]).unwrap();
        // Start midpoint between (0, 128) and (0, 0) = (0, 64) => (0.0, -1.0)
        assert_eq!(cverbs[0], PathVerb::MoveTo(0.0, -1.0));
        assert_eq!(cverbs[1], PathVerb::QuadTo(0.0, -2.0, 1.0, -2.0));
        assert_eq!(cverbs[2], PathVerb::QuadTo(2.0, -2.0, 2.0, -1.0));
        assert_eq!(cverbs[3], PathVerb::QuadTo(2.0, 0.0, 1.0, 0.0));
        assert_eq!(cverbs[4], PathVerb::QuadTo(0.0, 0.0, 0.0, -1.0));
        assert_eq!(cverbs[5], PathVerb::Close);
    }

    #[test]
    fn decompose_cubic_contour() {
        let pts = [(0, 0), (64, 128), (192, 128), (256, 0)];
        let tags = [
            FT_CURVE_TAG_ON,
            FT_CURVE_TAG_CUBIC,
            FT_CURVE_TAG_CUBIC,
            FT_CURVE_TAG_ON,
        ];
        let verbs = decompose_outline(&pts, &tags, &[3]).unwrap();
        assert_eq!(
            verbs,
            vec![
                PathVerb::MoveTo(0.0, 0.0),
                PathVerb::CubicTo(1.0, -2.0, 3.0, -2.0, 4.0, 0.0),
                PathVerb::LineTo(0.0, 0.0),
                PathVerb::Close,
            ]
        );

        let b = verbs_control_bounds(&verbs, None);
        assert_eq!(b, Rect::make_ltrb(0.0, -2.0, 4.0, 0.0));
        let tr = Matrix::translate(10.0, 20.0);
        let b2 = verbs_control_bounds(&verbs, Some(&tr));
        assert_eq!(b2, Rect::make_ltrb(10.0, 18.0, 14.0, 20.0));

        // Contour starting with cubic tag is invalid
        assert!(decompose_outline(&pts, &[FT_CURVE_TAG_CUBIC; 4], &[3]).is_err());
    }
}
