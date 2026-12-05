#![forbid(unsafe_code)]

//! Safe Rust implementation of Skia's `SkShaper` module (`modules/skshaper/`).
//!
//! All Skia logic lives here in `#![forbid(unsafe_code)]` Rust:
//! - UTF-8 / UTF-16 helpers matching `SkUTF` (`utf8`)
//! - Trivial, FontMgr fallback, BiDi, Script, and Language run iterators + `RunIteratorQueue` (`iterators`)
//! - `SkTextBlobBuilderRunHandler` layout, baseline, cluster-offset, and positioning math (`blob_handler`)
//! - Primitive text shaping engine & whitespace line-breaking (`primitive`)
//! - HarfBuzz shaping support: 16.16 fixed-point conversions, feature filtering & tag parsing,
//!   LRU face/font cache keying & eviction, UAX #9 L2 visual reordering, glyph buffer emission,
//!   and all three wrapping engines (`ShaperDrivenWrapper`, `ShapeThenWrap`, `ShapeDontWrapOrReorder`) (`harfbuzz`).
//!
//! All HarfBuzz C API calls remain strictly in `third_party/harfbuzz` across the FFI bridge.

pub mod blob_handler;
pub mod harfbuzz;
pub mod iterators;
pub mod primitive;
pub mod utf8;

/// 4-byte OpenType / ISO 15924 tag (matches `SkFourByteTag`).
pub type FourByteTag = u32;

/// Glyph identifier (matches `SkGlyphID`).
pub type GlyphId = u16;

/// Construct a big-endian 4-byte tag matching `SkSetFourByteTag(a, b, c, d)`.
#[inline]
pub const fn make_four_byte_tag(a: u8, b: u8, c: u8, d: u8) -> FourByteTag {
    ((a as u32) << 24) | ((b as u32) << 16) | ((c as u32) << 8) | (d as u32)
}

/// Returns `true` if a Unicode BiDi embedding level is left-to-right (even).
#[inline]
pub const fn is_ltr(level: u8) -> bool {
    (level & 1) == 0
}

/// 2D point / vector matching `SkPoint` / `SkVector`.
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
    pub fn add(self, rhs: Self) -> Self {
        Self {
            x: self.x + rhs.x,
            y: self.y + rhs.y,
        }
    }

    #[inline]
    pub fn sub(self, rhs: Self) -> Self {
        Self {
            x: self.x - rhs.x,
            y: self.y - rhs.y,
        }
    }

    #[inline]
    pub fn add_assign(&mut self, rhs: Self) {
        self.x += rhs.x;
        self.y += rhs.y;
    }
}

/// Half-open UTF-8 byte range matching `SkShaper::RunHandler::Range`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Utf8Range {
    pub begin: usize,
    pub size: usize,
}

impl Utf8Range {
    #[inline]
    pub const fn new(begin: usize, size: usize) -> Self {
        Self { begin, size }
    }

    #[inline]
    pub const fn end(self) -> usize {
        self.begin + self.size
    }
}

/// OpenType shaping feature matching `SkShaper::Feature`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Feature {
    pub tag: FourByteTag,
    pub value: u32,
    pub start: usize,
    pub end: usize,
}

/// Shaping options matching `SkShaper::Options`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Options {
    pub width: f32,
    pub tracking: f32,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            width: f32::MAX,
            tracking: 0.0,
        }
    }
}

/// Font vertical metrics subset used by `SkTextBlobBuilderRunHandler`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct FontMetrics {
    pub ascent: f32,
    pub descent: f32,
    pub leading: f32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_byte_tag_and_ltr() {
        let latn = make_four_byte_tag(b'L', b'a', b't', b'n');
        assert_eq!(latn, 0x4C61_746E);
        assert!(is_ltr(0));
        assert!(!is_ltr(1));
        assert!(is_ltr(2));
        assert!(!is_ltr(3));
    }

    #[test]
    fn point_and_range_ops() {
        let mut p = Point::new(1.5, -2.0);
        p.add_assign(Point::new(2.5, 4.0));
        assert_eq!(p, Point::new(4.0, 2.0));
        assert_eq!(p.sub(Point::new(1.0, 2.0)), Point::new(3.0, 0.0));

        let r = Utf8Range::new(5, 7);
        assert_eq!(r.begin, 5);
        assert_eq!(r.size, 7);
        assert_eq!(r.end(), 12);
    }
}
