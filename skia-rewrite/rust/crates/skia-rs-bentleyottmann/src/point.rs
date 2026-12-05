//! Exact integer 2D point ordered by `(y, x)` for plane-sweep events.
//!
//! Ported from `modules/bentleyottmann/src/Point.cpp`.

use core::cmp::Ordering;
use core::ops::{Add, Sub};

/// Integer point ordered lexicographically by `(y, x)` (smallest y first, then smallest x).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

impl Point {
    #[inline]
    pub const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }

    #[inline]
    pub const fn smallest() -> Self {
        Self {
            x: i32::MIN,
            y: i32::MIN,
        }
    }

    #[inline]
    pub const fn largest() -> Self {
        Self {
            x: i32::MAX,
            y: i32::MAX,
        }
    }

    /// Returns true if `p0.x - p1.x` or `p0.y - p1.y` would overflow signed 32-bit integer range.
    #[inline]
    pub const fn difference_too_big(p0: Point, p1: Point) -> bool {
        const fn too_big(a: i32, b: i32) -> bool {
            (b > 0 && a < i32::MIN + b) || (b < 0 && a > i32::MAX + b)
        }
        too_big(p0.x, p1.x) || too_big(p0.y, p1.y)
    }
}

impl Ord for Point {
    #[inline]
    fn cmp(&self, other: &Self) -> Ordering {
        (self.y, self.x).cmp(&(other.y, other.x))
    }
}

impl PartialOrd for Point {
    #[inline]
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Add for Point {
    type Output = Self;

    #[inline]
    fn add(self, rhs: Self) -> Self {
        Self {
            x: self.x.wrapping_add(rhs.x),
            y: self.y.wrapping_add(rhs.y),
        }
    }
}

impl Sub for Point {
    type Output = Self;

    #[inline]
    fn sub(self, rhs: Self) -> Self {
        Self {
            x: self.x.wrapping_sub(rhs.x),
            y: self.y.wrapping_sub(rhs.y),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn point_ordering_and_equality() {
        let p0 = Point::new(0, 0);
        let p1 = Point::new(0, 0);
        assert!(!(p0 < p1));
        assert!(!(p1 < p0));
        assert_eq!(p0, p1);

        let p2 = Point::new(1, 1);
        assert!(p0 < p2);
        assert!(!(p2 < p0));
        assert_ne!(p0, p2);

        // Same y, different x
        let p3 = Point::new(1, 0);
        assert!(p0 < p3);
        assert!(!(p3 < p0));
        assert_ne!(p0, p3);

        // Smaller y wins even with larger x
        let p4 = Point::new(100, -1);
        assert!(p4 < p0);
        assert!(p0 > p4);
        assert!(p0 >= p4);
        assert!(p4 <= p0);
    }

    #[test]
    fn difference_too_big_cases() {
        let zero = Point::new(0, 0);
        let one = Point::new(1, 1);
        assert!(!Point::difference_too_big(Point::smallest(), zero));
        assert!(!Point::difference_too_big(Point::largest(), zero));
        assert!(Point::difference_too_big(zero, Point::smallest()));
        assert!(!Point::difference_too_big(zero, Point::largest()));
        assert!(Point::difference_too_big(Point::smallest(), Point::largest()));
        assert!(Point::difference_too_big(Point::largest(), Point::smallest()));
        assert!(!Point::difference_too_big(Point::smallest() + one, zero));
        assert!(!Point::difference_too_big(zero, Point::smallest() + one));
    }
}
