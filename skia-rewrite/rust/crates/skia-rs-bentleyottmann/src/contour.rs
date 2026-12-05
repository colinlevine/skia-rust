//! Integer contour extraction from floating-point path verbs.
//!
//! Ported from `modules/bentleyottmann/src/Contour.cpp`.

/// Scale factor used to quantize floating-point path points to 32-bit integers.
pub const SCALE_FACTOR: f64 = 1024.0;

/// Largest signed 32-bit integer exactly representable in IEEE-754 `f32` (`SK_MaxS32FitsInFloat`).
const MAX_S32_FITS_IN_FLOAT: f32 = 2_147_483_520.0;
const MIN_S32_FITS_IN_FLOAT: f32 = -2_147_483_520.0;

/// Integer point in a quantized contour (`contour::Point`).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ContourPoint {
    pub x: i32,
    pub y: i32,
}

/// Integer bounding box matching `SkIRect` (`fLeft, fTop, fRight, fBottom`).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContourBounds {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl ContourBounds {
    /// Sentinel empty bounds matching `Contours::kEmptyRect`.
    pub const EMPTY: Self = Self {
        left: i32::MAX,
        top: i32::MAX,
        right: i32::MIN,
        bottom: i32::MIN,
    };

    #[inline]
    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    #[inline]
    pub fn extend(self, p: ContourPoint) -> Self {
        Self {
            left: self.left.min(p.x),
            top: self.top.min(p.y),
            right: self.right.max(p.x),
            bottom: self.bottom.max(p.y),
        }
    }
}

impl Default for ContourBounds {
    fn default() -> Self {
        Self::EMPTY
    }
}

/// Compact contour header storing bounds and exclusive end index into the points array.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CompactContour {
    pub bounds: ContourBounds,
    pub end: i32,
}

/// A single contour slice and its integer bounding box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContourView<'a> {
    pub points: &'a [ContourPoint],
    pub bounds: ContourBounds,
}

/// Mirrors Skia's `SkScalarRoundToInt(v * kScaleFactor)`:
/// `(v as f64 * SCALE_FACTOR + 0.5).floor() as f32` saturated to `[MIN_S32_FITS_IN_FLOAT, MAX_S32_FITS_IN_FLOAT]`.
#[inline]
fn round_scaled_coord(v: f32) -> i32 {
    let scaled = (v as f64) * SCALE_FACTOR;
    let rounded = (scaled + 0.5).floor() as f32;
    if rounded.is_nan() {
        return MAX_S32_FITS_IN_FLOAT as i32;
    }
    let clamped = if rounded < MAX_S32_FITS_IN_FLOAT {
        rounded
    } else {
        MAX_S32_FITS_IN_FLOAT
    };
    let clamped = if clamped > MIN_S32_FITS_IN_FLOAT {
        clamped
    } else {
        MIN_S32_FITS_IN_FLOAT
    };
    clamped as i32
}

/// Quantize a floating-point `SkPoint` by `SCALE_FACTOR` matching `Contours::RoundSkPoint`.
#[inline]
pub fn round_sk_point(x: f32, y: f32) -> ContourPoint {
    ContourPoint {
        x: round_scaled_coord(x),
        y: round_scaled_coord(y),
    }
}

/// Builder / container for quantized contours mirroring `contour::Contours`.
#[derive(Debug, Clone, Default)]
pub struct Contours {
    contour_start: ContourPoint,
    contour_bounds: ContourBounds,
    points: Vec<ContourPoint>,
    contours: Vec<CompactContour>,
}

impl Contours {
    pub fn new() -> Self {
        Self {
            contour_start: ContourPoint::default(),
            contour_bounds: ContourBounds::EMPTY,
            points: Vec::new(),
            contours: Vec::new(),
        }
    }

    #[inline]
    pub fn current_contour_is_empty(&self) -> bool {
        let last_end = self.contours.last().map_or(0, |c| c.end);
        last_end == self.points.len() as i32
    }

    pub fn move_to_start_of_contour(&mut self, x: f32, y: f32) {
        self.contour_start = round_sk_point(x, y);
    }

    pub fn add_point_to_current_contour(&mut self, x: f32, y: f32) {
        if self.current_contour_is_empty() {
            self.points.push(self.contour_start);
            self.contour_bounds = self.contour_bounds.extend(self.contour_start);
        }
        let pt = round_sk_point(x, y);
        self.points.push(pt);
        self.contour_bounds = self.contour_bounds.extend(pt);
    }

    pub fn close_contour_if_needed(&mut self) {
        if self.current_contour_is_empty() {
            return;
        }
        self.contours.push(CompactContour {
            bounds: self.contour_bounds,
            end: self.points.len() as i32,
        });
        self.contour_bounds = ContourBounds::EMPTY;
    }

    /// Process a `kMove` path verb (closes any active contour, then sets start point).
    pub fn verb_move(&mut self, x: f32, y: f32) {
        self.close_contour_if_needed();
        self.move_to_start_of_contour(x, y);
    }

    /// Process a `kLine` path verb.
    pub fn verb_line(&mut self, x: f32, y: f32) {
        self.add_point_to_current_contour(x, y);
    }

    /// Process a `kClose` path verb.
    pub fn verb_close(&mut self) {
        self.close_contour_if_needed();
    }

    /// Finalize building (closes any open trailing contour).
    pub fn finish(&mut self) {
        self.close_contour_if_needed();
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.contours.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.contours.is_empty()
    }

    #[inline]
    pub fn points(&self) -> &[ContourPoint] {
        &self.points
    }

    #[inline]
    pub fn compact_contours(&self) -> &[CompactContour] {
        &self.contours
    }

    pub fn get(&self, i: usize) -> ContourView<'_> {
        let compact = self.contours[i];
        let start = if i == 0 {
            0usize
        } else {
            self.contours[i - 1].end as usize
        };
        let end = compact.end as usize;
        ContourView {
            points: &self.points[start..end],
            bounds: compact.bounds,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_and_moves_only() {
        let mut c = Contours::new();
        c.finish();
        assert!(c.is_empty());

        let mut c = Contours::new();
        c.verb_close();
        c.finish();
        assert!(c.is_empty());

        let mut c = Contours::new();
        c.verb_move(10.0, 10.0);
        c.verb_move(20.0, 20.0);
        c.verb_close();
        c.finish();
        assert!(c.is_empty());
    }

    #[test]
    fn line_without_and_with_close() {
        let s = SCALE_FACTOR as i32;

        // LineTo without close
        let mut c = Contours::new();
        c.verb_move(10.0, 10.0);
        c.verb_move(20.0, 20.0);
        c.verb_line(30.0, 30.0);
        c.finish();
        assert_eq!(c.len(), 1);
        let view = c.get(0);
        assert_eq!(view.points.len(), 2);
        assert_eq!(view.points[0], ContourPoint { x: 20 * s, y: 20 * s });
        assert_eq!(view.points[1], ContourPoint { x: 30 * s, y: 30 * s });
        assert_eq!(
            view.bounds,
            ContourBounds::new(20 * s, 20 * s, 30 * s, 30 * s)
        );

        // LineTo with close (SkPath::Iter emits closing lineTo(20, 20) before kClose)
        let mut c = Contours::new();
        c.verb_move(10.0, 10.0);
        c.verb_move(20.0, 20.0);
        c.verb_line(30.0, 30.0);
        c.verb_line(20.0, 20.0);
        c.verb_close();
        c.verb_move(100.0, 100.0);
        c.finish();
        assert_eq!(c.len(), 1);
        let view = c.get(0);
        assert_eq!(view.points.len(), 3);
        assert_eq!(view.points[0].x, 20 * s);
        assert_eq!(view.points[1].x, 30 * s);
        assert_eq!(view.points[2].x, 20 * s);
        assert_eq!(
            view.bounds,
            ContourBounds::new(20 * s, 20 * s, 30 * s, 30 * s)
        );
    }

    #[test]
    fn multiple_contours() {
        let s = SCALE_FACTOR as i32;
        let mut c = Contours::new();
        c.verb_move(0.0, 0.0);
        c.verb_line(1.0, 2.0);
        c.verb_move(-5.0, 3.0);
        c.verb_line(4.0, -1.0);
        c.finish();

        assert_eq!(c.len(), 2);
        assert_eq!(c.get(0).points.len(), 2);
        assert_eq!(c.get(0).bounds, ContourBounds::new(0, 0, s, 2 * s));
        assert_eq!(c.get(1).points.len(), 2);
        assert_eq!(
            c.get(1).bounds,
            ContourBounds::new(-5 * s, -s, 4 * s, 3 * s)
        );
    }
}
