//! Safe Rust equivalent of `skgpu::graphite::Rect` (`src/gpu/graphite/geom/Rect.h`).

use skia_rs_geometry::Rect as SkRect;

use crate::{skvx_max, skvx_min};

/// SIMD-compatible rect representation matching `skgpu::graphite::Rect`:
/// stores `[left, top, -right, -bot]`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct GraphiteRect {
    pub vals: [f32; 4],
}

/// Complementary rect representation matching `skgpu::graphite::Rect::ComplementRect`:
/// stores `[right, bot, -left, -top]`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct ComplementRect {
    pub vals: [f32; 4],
}

impl GraphiteRect {
    #[inline]
    pub fn negate_bot_right(v: [f32; 4]) -> [f32; 4] {
        [
            v[0],
            v[1],
            f32::from_bits(v[2].to_bits() ^ (1u32 << 31)),
            f32::from_bits(v[3].to_bits() ^ (1u32 << 31)),
        ]
    }

    #[inline]
    pub fn new(l: f32, t: f32, r: f32, b: f32) -> Self {
        Self {
            vals: Self::negate_bot_right([l, t, r, b]),
        }
    }

    #[inline]
    pub const fn from_vals(vals: [f32; 4]) -> Self {
        Self { vals }
    }

    #[inline]
    pub fn from_ltrb(ltrb: [f32; 4]) -> Self {
        Self {
            vals: Self::negate_bot_right(ltrb),
        }
    }

    #[inline]
    pub fn from_sk_rect(r: SkRect) -> Self {
        Self::new(r.left, r.top, r.right, r.bottom)
    }

    #[inline]
    pub fn xywh(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self::new(x, y, x + w, y + h)
    }

    #[inline]
    pub fn wh(w: f32, h: f32) -> Self {
        Self::new(0.0, 0.0, w, h)
    }

    #[inline]
    pub fn point(x: f32, y: f32) -> Self {
        Self::new(x, y, x, y)
    }

    #[inline]
    pub const fn infinite() -> Self {
        Self {
            vals: [f32::NEG_INFINITY; 4],
        }
    }

    #[inline]
    pub const fn infinite_inverted() -> Self {
        Self {
            vals: [f32::INFINITY; 4],
        }
    }

    #[inline]
    pub const fn left(self) -> f32 {
        self.vals[0]
    }

    #[inline]
    pub const fn top(self) -> f32 {
        self.vals[1]
    }

    #[inline]
    pub const fn right(self) -> f32 {
        -self.vals[2]
    }

    #[inline]
    pub const fn bot(self) -> f32 {
        -self.vals[3]
    }

    #[inline]
    pub fn ltrb(self) -> [f32; 4] {
        Self::negate_bot_right(self.vals)
    }

    #[inline]
    pub fn as_sk_rect(self) -> SkRect {
        let [l, t, r, b] = self.ltrb();
        SkRect::make_ltrb(l, t, r, b)
    }

    #[inline]
    pub fn is_empty_negative_or_nan(self) -> bool {
        !((self.vals[0] + self.vals[2] < 0.0) && (self.vals[1] + self.vals[3] < 0.0))
    }

    #[inline]
    pub fn complement(self) -> ComplementRect {
        ComplementRect {
            vals: [-self.vals[2], -self.vals[3], -self.vals[0], -self.vals[1]],
        }
    }

    #[inline]
    pub fn intersects(self, comp: ComplementRect) -> bool {
        self.vals[0] < comp.vals[0]
            && self.vals[1] < comp.vals[1]
            && self.vals[2] < comp.vals[2]
            && self.vals[3] < comp.vals[3]
    }

    #[inline]
    pub fn contains(self, other: Self) -> bool {
        self.vals[0] <= other.vals[0]
            && self.vals[1] <= other.vals[1]
            && self.vals[2] <= other.vals[2]
            && self.vals[3] <= other.vals[3]
    }

    #[inline]
    pub fn make_outset(self, dx: f32, dy: f32) -> Self {
        Self {
            vals: [
                self.vals[0] - dx,
                self.vals[1] - dy,
                self.vals[2] - dx,
                self.vals[3] - dy,
            ],
        }
    }

    #[inline]
    pub fn make_inset(self, dx: f32, dy: f32) -> Self {
        Self {
            vals: [
                self.vals[0] + dx,
                self.vals[1] + dy,
                self.vals[2] + dx,
                self.vals[3] + dy,
            ],
        }
    }

    #[inline]
    pub fn make_sorted(self) -> Self {
        let swapped_neg = [-self.vals[2], -self.vals[3], -self.vals[0], -self.vals[1]];
        Self {
            vals: [
                skvx_min(self.vals[0], swapped_neg[0]),
                skvx_min(self.vals[1], swapped_neg[1]),
                skvx_min(self.vals[2], swapped_neg[2]),
                skvx_min(self.vals[3], swapped_neg[3]),
            ],
        }
    }

    #[inline]
    pub fn make_join(self, other: Self) -> Self {
        Self {
            vals: [
                skvx_min(self.vals[0], other.vals[0]),
                skvx_min(self.vals[1], other.vals[1]),
                skvx_min(self.vals[2], other.vals[2]),
                skvx_min(self.vals[3], other.vals[3]),
            ],
        }
    }

    #[inline]
    pub fn make_intersect(self, other: Self) -> Self {
        Self {
            vals: [
                skvx_max(self.vals[0], other.vals[0]),
                skvx_max(self.vals[1], other.vals[1]),
                skvx_max(self.vals[2], other.vals[2]),
                skvx_max(self.vals[3], other.vals[3]),
            ],
        }
    }
}
