//! Basic 2D geometry primitives matching Skia's `SkPoint`, `SkIPoint`, `SkRect`, and `SkIRect`
//! semantics used by `SkPlainTextEditor`.

/// Sentinel value matching `kUnsetRect{-FLT_MAX, -FLT_MAX, -FLT_MAX, -FLT_MAX}` in `editor.cpp`
/// and `shape.cpp`.
pub const UNSET_RECT: Rect = Rect {
    left: -f32::MAX,
    top: -f32::MAX,
    right: -f32::MAX,
    bottom: -f32::MAX,
};

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };

    #[inline]
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    #[inline]
    pub const fn from_ipoint(p: IPoint) -> Self {
        Self {
            x: p.x as f32,
            y: p.y as f32,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct IPoint {
    pub x: i32,
    pub y: i32,
}

impl IPoint {
    pub const ZERO: Self = Self { x: 0, y: 0 };

    #[inline]
    pub const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }

    #[inline]
    pub const fn sub(self, rhs: Self) -> Self {
        Self {
            x: self.x.wrapping_sub(rhs.x),
            y: self.y.wrapping_sub(rhs.y),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Rect {
    pub const ZERO: Self = Self {
        left: 0.0,
        top: 0.0,
        right: 0.0,
        bottom: 0.0,
    };

    #[inline]
    pub const fn new(left: f32, top: f32, right: f32, bottom: f32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    #[inline]
    pub fn is_empty(self) -> bool {
        // Matches SkRect::isEmpty(): !(fLeft < fRight && fTop < fBottom)
        !(self.left < self.right && self.top < self.bottom)
    }

    #[inline]
    pub fn width(self) -> f32 {
        self.right - self.left
    }

    #[inline]
    pub fn height(self) -> f32 {
        self.bottom - self.top
    }

    /// Matches `SkRect::makeSorted()`.
    #[inline]
    pub fn make_sorted(self) -> Self {
        let (left, right) = if self.left <= self.right {
            (self.left, self.right)
        } else {
            (self.right, self.left)
        };
        let (top, bottom) = if self.top <= self.bottom {
            (self.top, self.bottom)
        } else {
            (self.bottom, self.top)
        };
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    /// Matches `SkRect::makeOffset(dx, dy)`.
    #[inline]
    pub fn make_offset(self, dx: f32, dy: f32) -> Self {
        Self {
            left: self.left + dx,
            top: self.top + dy,
            right: self.right + dx,
            bottom: self.bottom + dy,
        }
    }

    /// Matches `offset(SkRect r, SkIPoint p)` in `editor.cpp`.
    #[inline]
    pub fn offset_ipoint(self, p: IPoint) -> Self {
        self.make_offset(p.x as f32, p.y as f32)
    }

    /// Matches `SkRect::contains(SkScalar x, SkScalar y)`:
    /// `x >= fLeft && x < fRight && y >= fTop && y < fBottom`.
    #[inline]
    pub fn contains(self, x: f32, y: f32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }

    /// Matches `SkRect::join(const SkRect& r)`.
    #[inline]
    pub fn join(&mut self, r: Self) {
        if r.is_empty() {
            return;
        }
        if self.is_empty() {
            *self = r;
        } else {
            if r.left < self.left {
                self.left = r.left;
            }
            if r.top < self.top {
                self.top = r.top;
            }
            if r.right > self.right {
                self.right = r.right;
            }
            if r.bottom > self.bottom {
                self.bottom = r.bottom;
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct IRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl IRect {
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
    pub const fn is_empty(self) -> bool {
        self.left >= self.right || self.top >= self.bottom
    }

    #[inline]
    pub const fn offset(self, p: IPoint) -> Self {
        Self {
            left: self.left.saturating_add(p.x),
            top: self.top.saturating_add(p.y),
            right: self.right.saturating_add(p.x),
            bottom: self.bottom.saturating_add(p.y),
        }
    }

    /// Matches `SkIRect::contains(int32_t x, int32_t y)`.
    #[inline]
    pub const fn contains(self, x: i32, y: i32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }

    /// Matches `SkIRect::join(const SkIRect& r)`.
    #[inline]
    pub fn join(&mut self, r: Self) {
        if r.is_empty() {
            return;
        }
        if self.is_empty() {
            *self = r;
        } else {
            if r.left < self.left {
                self.left = r.left;
            }
            if r.top < self.top {
                self.top = r.top;
            }
            if r.right > self.right {
                self.right = r.right;
            }
            if r.bottom > self.bottom {
                self.bottom = r.bottom;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_make_sorted_and_join() {
        let r = Rect::new(10.0, 20.0, 2.0, 5.0).make_sorted();
        assert_eq!(r, Rect::new(2.0, 5.0, 10.0, 20.0));
        assert_eq!(r.width(), 8.0);
        assert_eq!(r.height(), 15.0);
        assert!(r.contains(2.0, 5.0));
        assert!(!r.contains(10.0, 5.0));
        assert!(!r.contains(2.0, 20.0));

        let mut a = Rect::ZERO;
        a.join(r);
        assert_eq!(a, r);
        a.join(Rect::new(5.0, 1.0, 15.0, 12.0));
        assert_eq!(a, Rect::new(2.0, 1.0, 15.0, 20.0));
        // Joining an empty rect is a no-op
        a.join(Rect::new(100.0, 100.0, 100.0, 200.0));
        assert_eq!(a, Rect::new(2.0, 1.0, 15.0, 20.0));
    }

    #[test]
    fn irect_contains_offset_join() {
        let mut r = IRect::new(0, 10, 100, 30);
        assert!(r.contains(0, 10));
        assert!(r.contains(99, 29));
        assert!(!r.contains(100, 10));
        assert!(!r.contains(0, 30));

        let shifted = IRect::new(5, -2, 120, 18).offset(IPoint::new(0, 10));
        assert_eq!(shifted, IRect::new(5, 8, 120, 28));
        r.join(shifted);
        assert_eq!(r, IRect::new(0, 8, 120, 30));
    }
}
