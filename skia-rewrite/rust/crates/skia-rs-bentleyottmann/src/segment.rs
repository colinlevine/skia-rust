//! Exact integer segment geometry, ordering predicates, and intersection.
//!
//! Ported from `modules/bentleyottmann/src/Segment.cpp`.

use core::cmp::Ordering;

use crate::int96::multiply_i64_i32;
use crate::point::Point;

/// Undirected integer line segment defined by two endpoints.
///
/// Equality and ordering normalize endpoints via `(upper(), lower())`.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct Segment {
    pub p0: Point,
    pub p1: Point,
}

impl Segment {
    #[inline]
    pub const fn new(p0: Point, p1: Point) -> Self {
        Self { p0, p1 }
    }

    /// Higher endpoint in sweep order (`y` increases downward; leftmost for horizontal).
    #[inline]
    pub fn upper(&self) -> Point {
        if self.p0 <= self.p1 {
            self.p0
        } else {
            self.p1
        }
    }

    /// Lower endpoint in sweep order (`y` increases downward; rightmost for horizontal).
    #[inline]
    pub fn lower(&self) -> Point {
        if self.p0 >= self.p1 {
            self.p0
        } else {
            self.p1
        }
    }

    /// Bounding box `(left, top, right, bottom)`.
    #[inline]
    pub fn bounds(&self) -> (i32, i32, i32, i32) {
        let (l, r) = if self.p0.x <= self.p1.x {
            (self.p0.x, self.p1.x)
        } else {
            (self.p1.x, self.p0.x)
        };
        let (t, b) = if self.p0.y <= self.p1.y {
            (self.p0.y, self.p1.y)
        } else {
            (self.p1.y, self.p0.y)
        };
        (l, t, r, b)
    }
}

impl PartialEq for Segment {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.upper() == other.upper() && self.lower() == other.lower()
    }
}

impl Eq for Segment {}

impl Ord for Segment {
    #[inline]
    fn cmp(&self, other: &Self) -> Ordering {
        (self.upper(), self.lower()).cmp(&(other.upper(), other.lower()))
    }
}

impl PartialOrd for Segment {
    #[inline]
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Pair of crossing segments together with their rounded integer intersection point.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Crossing {
    pub s0: Segment,
    pub s1: Segment,
    pub crossing: Point,
}

/// Fast bounding-box rejection: if bounding boxes are disjoint or only touch at edges,
/// returns `true` (no new interior intersection).
#[inline]
pub fn no_intersection_by_bounding_box(s0: &Segment, s1: &Segment) -> bool {
    let (left0, top0, right0, bottom0) = s0.bounds();
    let (left1, top1, right1, bottom1) = s1.bounds();
    right0 <= left1 || right1 <= left0 || bottom0 <= top1 || bottom1 <= top0
}

/// Finds the interior intersection of `s0` and `s1` (excluding shared endpoints).
///
/// Exact cross-product test determines whether the two segments intersect; the returned
/// integer point is rounded to the nearest integer coordinates (halfway away from zero,
/// matching C++ `std::round`).
pub fn intersect(s0: &Segment, s1: &Segment) -> Option<Point> {
    if no_intersection_by_bounding_box(s0, s1) {
        return None;
    }

    let p0 = s0.upper();
    let p1 = s0.lower();
    let p2 = s1.upper();
    let p3 = s1.lower();

    if p0 == p2 || p1 == p3 || p1 == p2 || p3 == p0 {
        return None;
    }

    let qx = p1.x as i64 - p0.x as i64;
    let qy = p1.y as i64 - p0.y as i64;
    let rx = p2.x as i64 - p0.x as i64;
    let ry = p2.y as i64 - p0.y as i64;
    let tx = p3.x as i64 - p2.x as i64;
    let ty = p3.y as i64 - p2.y as i64;

    let cross = |x0: i64, y0: i64, x1: i64, y1: i64| -> i128 {
        (x0 as i128) * (y1 as i128) - (y0 as i128) * (x1 as i128)
    };

    let q_x_r = cross(qx, qy, rx, ry);
    let t_x_r = cross(tx, ty, rx, ry);
    let t_x_q = cross(tx, ty, qx, qy);

    if t_x_q == 0 {
        return None;
    }

    // Check t = (Q x R) / (T x Q) >= 0 and s = (T x R) / (T x Q) >= 0.
    if (q_x_r ^ t_x_q) < 0 || (t_x_r ^ t_x_q) < 0 {
        return None;
    }

    if t_x_q > 0 {
        if q_x_r > t_x_q || t_x_r > t_x_q {
            return None;
        }
    } else if q_x_r < t_x_q || t_x_r < t_x_q {
        return None;
    }

    let t = (q_x_r as f64) / (t_x_q as f64);
    debug_assert!((0.0..=1.0).contains(&t));
    let x = (t * (tx as f64) + (p2.x as f64)).round() as i32;
    let y = (t * (ty as f64) + (p2.y as f64)).round() as i32;

    Some(Point::new(x, y))
}

/// Compare two segments along the horizontal sweep line at `y`.
///
/// Both segments must span `y` vertically (`top <= y <= bottom`).
pub fn less_than_at(s0: &Segment, s1: &Segment, y: i32) -> bool {
    let (l0, t0, r0, b0) = s0.bounds();
    let (l1, t1, r1, b1) = s1.bounds();
    debug_assert!(t0 <= y && y <= b0);
    debug_assert!(t1 <= y && y <= b1);

    if r0 < l1 {
        return true;
    }
    if r1 < l0 {
        return false;
    }

    let u0 = s0.upper();
    let l_0 = s0.lower();
    let u1 = s1.upper();
    let l_1 = s1.lower();

    let s0_y_diff = y as i64 - u0.y as i64;
    let s1_y_diff = y as i64 - u1.y as i64;
    let s0_y_delta = l_0.y as i64 - u0.y as i64;
    let s1_y_delta = l_1.y as i64 - u1.y as i64;
    let s0_x_delta = l_0.x as i64 - u0.x as i64;
    let s1_x_delta = l_1.x as i64 - u1.x as i64;

    if let (Ok(d0_y32), Ok(d1_y32)) = (i32::try_from(s0_y_delta), i32::try_from(s1_y_delta)) {
        if let (Some(p0), Some(p1)) = (
            (u0.x as i64)
                .checked_mul(s0_y_delta)
                .and_then(|a| s0_y_diff.checked_mul(s0_x_delta).and_then(|b| a.checked_add(b))),
            (u1.x as i64)
                .checked_mul(s1_y_delta)
                .and_then(|a| s1_y_diff.checked_mul(s1_x_delta).and_then(|b| a.checked_add(b))),
        ) {
            let s0_factor = multiply_i64_i32(p0, d1_y32);
            let s1_factor = multiply_i64_i32(p1, d0_y32);
            return s0_factor < s1_factor;
        }
    }

    let x0_offset = (u0.x as i128) * (s0_y_delta as i128) + (s0_y_diff as i128) * (s0_x_delta as i128);
    let x2_offset = (u1.x as i128) * (s1_y_delta as i128) + (s1_y_diff as i128) * (s1_x_delta as i128);
    x0_offset * (s1_y_delta as i128) < x2_offset * (s0_y_delta as i128)
}

/// Given a horizontal line defined by `p.y`, returns true if `p.x < segment(p.y)`.
pub fn point_less_than_segment_in_x(p: Point, segment: &Segment) -> bool {
    let (l, t, r, b) = segment.bounds();
    debug_assert!(t <= p.y && p.y <= b);

    if p.x < l {
        return true;
    } else if p.x >= r {
        return false;
    }

    let u = segment.upper();
    let lw = segment.lower();

    let lhs = (p.x as i128 - u.x as i128) * (lw.y as i128 - u.y as i128);
    let rhs = (p.y as i128 - u.y as i128) * (lw.x as i128 - u.x as i128);
    lhs < rhs
}

/// Returns true iff `s(p.y) < p.x - 1/2` (lower-bound predicate for rounded search).
pub fn rounded_point_less_than_segment_in_x_lower(s: &Segment, p: Point) -> bool {
    let (l, t, r, b) = s.bounds();
    let (x, y) = (p.x, p.y);
    debug_assert!(t <= y && y <= b);

    if r < x {
        return true;
    } else if x <= l {
        return false;
    }

    let u = s.upper();
    let lw = s.lower();

    if u.y == lw.y {
        return false;
    }

    debug_assert!(u.x != lw.x && u.y != lw.y);

    let lhs = 2i128 * (lw.x as i128 - u.x as i128) * (y as i128 - u.y as i128);
    let rhs = (2i128 * (x as i128 - u.x as i128) - 1) * (lw.y as i128 - u.y as i128);
    lhs < rhs
}

/// Returns true iff `s(p.y) < p.x + 1/2` (upper-bound predicate for rounded search).
pub fn rounded_point_less_than_segment_in_x_upper(s: &Segment, p: Point) -> bool {
    let (l, t, r, b) = s.bounds();
    let (x, y) = (p.x, p.y);
    debug_assert!(t <= y && y <= b);

    if r <= x {
        return true;
    } else if x < l {
        return false;
    }

    let u = s.upper();
    let lw = s.lower();

    if u.y == lw.y {
        return false;
    }

    debug_assert!(u.x != lw.x && u.y != lw.y);

    let lhs = 2i128 * (lw.x as i128 - u.x as i128) * (y as i128 - u.y as i128);
    let rhs = (2i128 * (x as i128 - u.x as i128) + 1) * (lw.y as i128 - u.y as i128);
    lhs < rhs
}

/// Compare the inverse slopes `dx / dy` of two segments.
///
/// Horizontal segments have the largest slope (greater than all non-horizontal segments,
/// equal to each other). Returns `-1`, `0`, or `1`.
pub fn compare_slopes(s0: &Segment, s1: &Segment) -> i32 {
    let u0 = s0.upper();
    let l0 = s0.lower();
    let u1 = s1.upper();
    let l1 = s1.lower();

    let s0_dx = l0.x as i64 - u0.x as i64;
    let s0_dy = l0.y as i64 - u0.y as i64;
    let s1_dx = l1.x as i64 - u1.x as i64;
    let s1_dy = l1.y as i64 - u1.y as i64;

    if s0_dy == 0 || s1_dy == 0 {
        if s0_dy != 0 {
            return -1;
        } else if s1_dy != 0 {
            return 1;
        } else {
            return 0;
        }
    }

    let lhs = (s0_dx as i128) * (s1_dy as i128);
    let rhs = (s1_dx as i128) * (s0_dy as i128);

    match lhs.cmp(&rhs) {
        Ordering::Less => -1,
        Ordering::Greater => 1,
        Ordering::Equal => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn swap_ends(s: Segment) -> Segment {
        Segment::new(s.p1, s.p0)
    }

    #[test]
    fn segment_upper_lower() {
        let s = Segment::new(Point::new(0, 0), Point::new(1, 1));
        assert_eq!(s.upper(), s.p0);
        assert_eq!(s.lower(), s.p1);

        let s = Segment::new(Point::new(1, 0), Point::new(0, 1));
        assert_eq!(s.upper(), s.p0);
        assert_eq!(s.lower(), s.p1);

        let s = Segment::new(Point::new(1, 1), Point::new(0, 0));
        assert_eq!(s.upper(), s.p1);
        assert_eq!(s.lower(), s.p0);

        let s = Segment::new(Point::new(0, 1), Point::new(1, 0));
        assert_eq!(s.upper(), s.p1);
        assert_eq!(s.lower(), s.p0);
    }

    #[test]
    fn bounding_box_rejection() {
        let interesting = [
            Segment::new(Point::smallest(), Point::smallest() + Point::new(10, 5)),
            Segment::new(Point::largest(), Point::largest() - Point::new(10, 5)),
            Segment::new(Point::new(-10, -5), Point::new(10, 5)),
        ];

        for &s0 in &interesting {
            let (l, t, r, b) = s0.bounds();
            for p in [
                Point::new(l + 1, t + 1),
                Point::new(r - 1, t + 1),
                Point::new(r - 1, b - 1),
                Point::new(l + 1, b - 1),
            ] {
                let s1 = Segment::new(p, Point::new(0, 0));
                assert!(!no_intersection_by_bounding_box(&s0, &s1));
                assert!(!no_intersection_by_bounding_box(&s1, &s0));
                assert!(!no_intersection_by_bounding_box(
                    &swap_ends(s0),
                    &swap_ends(s1)
                ));
            }
        }

        let small = Point::smallest().x;
        let big = Point::largest().x;
        for &s0 in &interesting {
            let (l, t, r, b) = s0.bounds();
            let outside = [
                Segment::new(Point::new(r, t), Point::new(big, b)),
                Segment::new(Point::new(r, b), Point::new(big, big)),
                Segment::new(Point::new(l, b), Point::new(r, big)),
                Segment::new(Point::new(l, b), Point::new(small, big)),
                Segment::new(Point::new(l, t), Point::new(small, b)),
                Segment::new(Point::new(l, t), Point::new(small, small)),
                Segment::new(Point::new(l, t), Point::new(r, small)),
                Segment::new(Point::new(r, t), Point::new(small, small)),
            ];
            for &s1 in &outside {
                assert!(no_intersection_by_bounding_box(&s0, &s1));
                assert!(no_intersection_by_bounding_box(&s1, &s0));
                assert!(no_intersection_by_bounding_box(
                    &swap_ends(s0),
                    &swap_ends(s1)
                ));
            }
        }
    }

    #[test]
    fn intersect_basic_and_grid() {
        let check = |s0: Segment, s1: Segment, expected: Point| {
            assert_eq!(intersect(&s0, &s1), Some(expected));
            assert_eq!(intersect(&s1, &s0), Some(expected));
            assert_eq!(intersect(&swap_ends(s0), &swap_ends(s1)), Some(expected));
            assert_eq!(intersect(&swap_ends(s1), &swap_ends(s0)), Some(expected));
        };

        check(
            Segment::new(Point::new(-1, 0), Point::new(1, 0)),
            Segment::new(Point::new(0, 1), Point::new(0, -1)),
            Point::new(0, 0),
        );
        check(
            Segment::new(Point::new(-1, 0), Point::new(5, 0)),
            Segment::new(Point::new(0, 1), Point::new(0, -1)),
            Point::new(0, 0),
        );
        check(
            Segment::new(Point::new(-5, -5), Point::new(5, 5)),
            Segment::new(Point::new(-5, 5), Point::new(5, -5)),
            Point::new(0, 0),
        );

        // Exhaustive close segments grid (matching SegmentTest.cpp)
        for x0 in -10..=10 {
            for x1 in -10..=10 {
                for x2 in -10..=10 {
                    for x3 in -10..=10 {
                        let s0 = Segment::new(Point::new(x0, 0), Point::new(x1, 1));
                        let s1 = Segment::new(Point::new(x2, 0), Point::new(x3, 1));
                        let actual = intersect(&s0, &s1);
                        let expected = (x0 < x2 && x3 < x1) || (x2 < x0 && x1 < x3);
                        assert_eq!(actual.is_some(), expected);
                        if let Some(pt) = actual {
                            let y = if (x2 - x0).abs() >= (x3 - x1).abs() {
                                1
                            } else {
                                0
                            };
                            assert_eq!(pt.y, y);
                        }
                    }
                }
            }
        }

        // Non-intersecting vertical + diagonal
        let s0 = Segment::new(Point::new(0, -100), Point::new(0, -50));
        let s1 = Segment::new(Point::new(100, -100), Point::new(-100, 100));
        assert_eq!(intersect(&s0, &s1), None);
        assert_eq!(intersect(&s1, &s0), None);
    }

    #[test]
    fn less_than_at_basic() {
        let s0 = Segment::new(Point::new(-1, 1), Point::new(-1, -1));
        let s1 = Segment::new(Point::new(1, 1), Point::new(1, -1));
        for y in -1..=1 {
            assert!(less_than_at(&s0, &s1, y));
            assert!(!less_than_at(&s1, &s0, y));
        }

        let s0 = Segment::new(Point::new(-1, -1), Point::new(1, 1));
        let s1 = Segment::new(Point::new(1, -1), Point::new(-1, 1));
        assert!(less_than_at(&s0, &s1, -1));
        assert!(!less_than_at(&s1, &s0, -1));
        assert!(!less_than_at(&s0, &s1, 0));
        assert!(!less_than_at(&s1, &s0, 0));
        assert!(!less_than_at(&s0, &s1, 1));
        assert!(less_than_at(&s1, &s0, 1));

        let s0 = Segment::new(Point::new(0, -100), Point::new(0, 100));
        let s1 = Segment::new(Point::new(-3, 98), Point::new(3, 104));
        for y in 98..=100 {
            assert!(!less_than_at(&s0, &s1, y));
            assert!(less_than_at(&s1, &s0, y));
        }
    }

    #[test]
    fn compare_slopes_basic() {
        let h0 = Segment::new(Point::new(-1, 1), Point::new(0, 1));
        let h1 = Segment::new(Point::new(-2, 1), Point::new(1, 1));
        assert_eq!(compare_slopes(&h0, &h1), 0);

        let d = Segment::new(Point::new(-1, 1), Point::new(0, 0));
        assert_eq!(compare_slopes(&d, &h1), -1);
        assert_eq!(compare_slopes(&h1, &d), 1);

        let v = Segment::new(Point::new(-1, 1), Point::new(-1, 0));
        let left = Segment::new(Point::new(-2, 1), Point::new(-1, 0));
        let right = Segment::new(Point::new(2, 1), Point::new(-1, 0));
        assert_eq!(compare_slopes(&v, &left), 1);
        assert_eq!(compare_slopes(&left, &v), -1);
        assert_eq!(compare_slopes(&v, &right), -1);
        assert_eq!(compare_slopes(&right, &v), 1);

        let e0 = Segment::new(Point::new(-2, 1), Point::new(0, 0));
        let e1 = Segment::new(Point::new(-4, 2), Point::new(0, 0));
        assert_eq!(compare_slopes(&e0, &e1), 0);
    }

    #[test]
    fn rounded_point_comparisons() {
        // Vertical
        let v = Segment::new(Point::new(3, -50), Point::new(3, 50));
        assert!(rounded_point_less_than_segment_in_x_lower(&v, Point::new(4, 7)));
        assert!(!rounded_point_less_than_segment_in_x_lower(&v, Point::new(3, 7)));
        assert!(!rounded_point_less_than_segment_in_x_lower(&v, Point::new(2, 7)));
        assert!(rounded_point_less_than_segment_in_x_upper(&v, Point::new(4, 7)));
        assert!(rounded_point_less_than_segment_in_x_upper(&v, Point::new(3, 7)));
        assert!(!rounded_point_less_than_segment_in_x_upper(&v, Point::new(2, 7)));

        // Horizontal
        let h = Segment::new(Point::new(-10, 3), Point::new(10, 3));
        assert!(rounded_point_less_than_segment_in_x_lower(&h, Point::new(11, 3)));
        assert!(!rounded_point_less_than_segment_in_x_lower(&h, Point::new(10, 3)));
        assert!(rounded_point_less_than_segment_in_x_upper(&h, Point::new(11, 3)));
        assert!(rounded_point_less_than_segment_in_x_upper(&h, Point::new(10, 3)));
        assert!(!rounded_point_less_than_segment_in_x_upper(&h, Point::new(4, 3)));

        // Near-origin diagonal
        for s in [
            Segment::new(Point::new(-100, -100), Point::new(100, 100)),
            Segment::new(Point::new(-100, -100), Point::new(199, 200)),
            Segment::new(Point::new(-100, -100), Point::new(201, 200)),
        ] {
            assert!(rounded_point_less_than_segment_in_x_lower(&s, Point::new(1, 0)));
            assert!(!rounded_point_less_than_segment_in_x_lower(&s, Point::new(0, 0)));
            assert!(!rounded_point_less_than_segment_in_x_lower(&s, Point::new(-1, 0)));

            assert!(rounded_point_less_than_segment_in_x_upper(&s, Point::new(1, 0)));
            assert!(rounded_point_less_than_segment_in_x_upper(&s, Point::new(0, 0)));
            assert!(!rounded_point_less_than_segment_in_x_upper(&s, Point::new(-1, 0)));
        }
    }
}
