#![forbid(unsafe_code)]

//! Safe Rust port of Skia's GPU text subsystem (`src/text/gpu/*`, 13 C++ files).
//!
//! Ported modules (Phase 4A.2 `skia-rs-gpu-text`):
//! - `DistanceFieldAdjustTable.cpp` -> [`distance_field_adjust_table`]
//! - `GlyphVector.cpp`              -> [`glyph_vector`]
//! - `SDFMaskFilter.cpp`            -> [`sdf_mask_filter`]
//! - `SkChromeRemoteGlyphCache.cpp` -> [`remote_glyph_cache`]
//! - `Slug.cpp` / `SlugImpl.cpp`    -> [`slug`]
//! - `StrikeCache.cpp`              -> [`strike_cache`]
//! - `SubRunAllocator.cpp`          -> [`sub_run_allocator`]
//! - `SubRunContainer.cpp`          -> [`sub_run_container`]
//! - `SubRunControl.cpp`            -> [`sub_run_control`]
//! - `TextBlob.cpp`                 -> [`text_blob`]
//! - `TextBlobRedrawCoordinator.cpp`-> [`text_blob_redraw_coordinator`]
//! - `VertexFiller.cpp`             -> [`vertex_filler`]

pub mod distance_field_adjust_table;
pub mod glyph_vector;
pub mod remote_glyph_cache;
pub mod sdf_mask_filter;
pub mod slug;
pub mod strike_cache;
pub mod sub_run_allocator;
pub mod sub_run_container;
pub mod sub_run_control;
pub mod text_blob;
pub mod text_blob_redraw_coordinator;
pub mod vertex_filler;

use skia_rs_geometry::{Point, Rect};
use skia_rs_text::MaskFormat as SkMaskFormat;

/// Mirrors `skgpu::MaskFormat` in `src/gpu/MaskFormat.h`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum GpuMaskFormat {
    /// 1 byte per pixel (alpha / BW / SDF coverage).
    A8 = 0,
    /// 2 bytes per pixel (RGB565 3-channel LCD coverage).
    A565 = 1,
    /// 4 bytes per pixel (RGBA8888 color glyph).
    Argb = 2,
}

impl GpuMaskFormat {
    pub const LAST: Self = Self::Argb;
    pub const COUNT: usize = 3;

    #[inline]
    pub const fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::A8),
            1 => Some(Self::A565),
            2 => Some(Self::Argb),
            _ => None,
        }
    }

    #[inline]
    pub const fn bytes_per_pixel(self) -> usize {
        match self {
            Self::A8 => 1,
            Self::A565 => 2,
            Self::Argb => 4,
        }
    }

    #[inline]
    pub const fn is_lcd(self) -> bool {
        matches!(self, Self::A565)
    }
}

/// Mirrors `sktext::gpu::FormatFromSkGlyph(SkMask::Format)` in `src/text/gpu/GlyphUtils.h`.
#[inline]
pub const fn format_from_sk_glyph(sk_mask_format: u8) -> GpuMaskFormat {
    match sk_mask_format {
        x if x == SkMaskFormat::BW as u8
            || x == SkMaskFormat::SDF as u8
            || x == SkMaskFormat::A8 as u8
            || x == SkMaskFormat::Format3D as u8 =>
        {
            GpuMaskFormat::A8
        }
        x if x == SkMaskFormat::LCD16 as u8 => GpuMaskFormat::A565,
        x if x == SkMaskFormat::ARGB32 as u8 => GpuMaskFormat::Argb,
        _ => GpuMaskFormat::A8,
    }
}

/// Mirrors `sktext::gpu::PackedGPUGlyphID` in `src/text/gpu/PackedGPUGlyphID.h`.
#[repr(transparent)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct PackedGpuGlyphId(u32);

impl PackedGpuGlyphId {
    const PACKED_GLYPH_ID_END_DATA: u32 = 20;
    const MASK_FORMAT_BITS: u32 = 2;
    const PADDING_BITS: u32 = 2;
    const SDF_BITS: u32 = 1;

    const MASK_FORMAT_OFFSET: u32 = Self::PACKED_GLYPH_ID_END_DATA;
    const PADDING_OFFSET: u32 = Self::MASK_FORMAT_OFFSET + Self::MASK_FORMAT_BITS;
    const SDF_OFFSET: u32 = Self::PADDING_OFFSET + Self::PADDING_BITS;

    const MASK_FORMAT_MASK: u32 = (1 << Self::MASK_FORMAT_BITS) - 1;
    const PADDING_MASK: u32 = (1 << Self::PADDING_BITS) - 1;
    const SDF_MASK: u32 = (1 << Self::SDF_BITS) - 1;
    const PACKED_GLYPH_ID_MASK: u32 = (1 << Self::PACKED_GLYPH_ID_END_DATA) - 1;

    #[inline]
    pub const fn new(
        packed_glyph_id: u32,
        format: GpuMaskFormat,
        padding: i32,
        is_sdf: bool,
    ) -> Self {
        let base = packed_glyph_id & Self::PACKED_GLYPH_ID_MASK;
        let gpu_bits = ((format as u32) << Self::MASK_FORMAT_OFFSET)
            | (((padding as u32) & Self::PADDING_MASK) << Self::PADDING_OFFSET)
            | ((is_sdf as u32) << Self::SDF_OFFSET);
        Self(base | gpu_bits)
    }

    #[inline]
    pub const fn raw(self) -> u32 {
        self.0
    }

    #[inline]
    pub const fn packed_glyph_id(self) -> u32 {
        self.0 & Self::PACKED_GLYPH_ID_MASK
    }

    #[inline]
    pub const fn mask_format(self) -> GpuMaskFormat {
        match (self.0 >> Self::MASK_FORMAT_OFFSET) & Self::MASK_FORMAT_MASK {
            0 => GpuMaskFormat::A8,
            1 => GpuMaskFormat::A565,
            _ => GpuMaskFormat::Argb,
        }
    }

    #[inline]
    pub const fn padding(self) -> i32 {
        ((self.0 >> Self::PADDING_OFFSET) & Self::PADDING_MASK) as i32
    }

    #[inline]
    pub const fn is_sdf(self) -> bool {
        ((self.0 >> Self::SDF_OFFSET) & Self::SDF_MASK) != 0
    }

    /// Mirrors `SkChecksum::CheapMix(fID)`.
    #[inline]
    pub const fn hash_cheap_mix(self) -> u32 {
        let mut h = self.0;
        h ^= h >> 16;
        h = h.wrapping_mul(0x85eb_ca6b);
        h ^= h >> 13;
        h = h.wrapping_mul(0xc2b2_ae35);
        h ^= h >> 16;
        h
    }
}

/// Mirrors `SkGlyphRect` (`[-left, -top, right, bottom]`) in `src/core/SkGlyph.h`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct GlyphRect {
    pub data: [f32; 4],
}

impl GlyphRect {
    #[inline]
    pub const fn new(left: f32, top: f32, right: f32, bottom: f32) -> Self {
        Self {
            data: [-left, -top, right, bottom],
        }
    }

    #[inline]
    pub const fn empty_rect() -> Self {
        Self::new(f32::MAX, f32::MAX, -f32::MAX, -f32::MAX)
    }

    #[inline]
    pub const fn full_rect() -> Self {
        Self::new(-f32::MAX, -f32::MAX, f32::MAX, f32::MAX)
    }

    #[inline]
    pub fn is_empty(self) -> bool {
        -self.data[0] >= self.data[2] || -self.data[1] >= self.data[3]
    }

    #[inline]
    pub const fn rect(self) -> Rect {
        Rect {
            left: -self.data[0],
            top: -self.data[1],
            right: self.data[2],
            bottom: self.data[3],
        }
    }

    #[inline]
    pub fn offset(self, dx: f32, dy: f32) -> Self {
        Self {
            data: [
                self.data[0] - dx,
                self.data[1] - dy,
                self.data[2] + dx,
                self.data[3] + dy,
            ],
        }
    }

    #[inline]
    pub fn offset_pt(self, pt: Point) -> Self {
        self.offset(pt.x, pt.y)
    }

    #[inline]
    pub fn inset(self, dx: f32, dy: f32) -> Self {
        Self {
            data: [
                self.data[0] - dx,
                self.data[1] - dy,
                self.data[2] - dx,
                self.data[3] - dy,
            ],
        }
    }

    #[inline]
    pub const fn left_top(self) -> Point {
        Point {
            x: -self.data[0],
            y: -self.data[1],
        }
    }

    #[inline]
    pub fn union(self, other: Self) -> Self {
        let max_f = |a: f32, b: f32| if a < b { b } else { a };
        Self {
            data: [
                max_f(self.data[0], other.data[0]),
                max_f(self.data[1], other.data[1]),
                max_f(self.data[2], other.data[2]),
                max_f(self.data[3], other.data[3]),
            ],
        }
    }

    #[inline]
    pub fn intersection(self, other: Self) -> Self {
        let min_f = |a: f32, b: f32| if b < a { b } else { a };
        Self {
            data: [
                min_f(self.data[0], other.data[0]),
                min_f(self.data[1], other.data[1]),
                min_f(self.data[2], other.data[2]),
                min_f(self.data[3], other.data[3]),
            ],
        }
    }
}

/// Mirrors `SkScalarIsInt(x)`: `x == floor(x)`.
#[inline]
pub fn scalar_is_int(x: f32) -> bool {
    x == x.floor()
}

/// Mirrors `SkPaint::Style`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PaintStyle {
    Fill = 0,
    Stroke = 1,
    StrokeAndFill = 2,
}

/// Mirrors `skglyph::ActionType` (bit-shift values in `SkGlyph.h`).
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum GlyphActionType {
    DirectMask = 0,
    DirectMaskCPU = 2,
    Mask = 4,
    Sdft = 6,
    Path = 8,
    Drawable = 10,
}

/// Mirrors `skglyph::GlyphAction`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum GlyphAction {
    Unset = 0,
    Accept = 1,
    Reject = 2,
    Drop = 3,
}

/// Mirrors `sktext::gpu::FillerType` in `src/text/gpu/VertexFiller.h`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum FillerType {
    IsDirect = 0,
    IsTransformed = 1,
}

/// Mirrors `SubRun::SubRunStreamTag` in `src/text/gpu/SubRunContainer.cpp`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SubRunStreamTag {
    Bad = 0,
    DirectMask = 1,
    Sdft = 2,
    TransformMask = 3,
    Path = 4,
    Drawable = 5,
}

#[cfg(test)]
mod tests {
    use super::*;
    use skia_rs_geometry::Matrix;

    #[test]
    fn packed_gpu_glyph_id_round_trip() {
        let base_id = 0x5_1234u32; // fits in 20 bits
        let packed = PackedGpuGlyphId::new(base_id, GpuMaskFormat::A565, 2, true);
        assert_eq!(packed.packed_glyph_id(), base_id);
        assert_eq!(packed.mask_format(), GpuMaskFormat::A565);
        assert_eq!(packed.padding(), 2);
        assert!(packed.is_sdf());
        assert_ne!(packed.hash_cheap_mix(), 0);

        let packed2 = PackedGpuGlyphId::new(base_id, GpuMaskFormat::Argb, 1, false);
        assert_eq!(packed2.mask_format(), GpuMaskFormat::Argb);
        assert_eq!(packed2.padding(), 1);
        assert!(!packed2.is_sdf());
        assert_ne!(packed, packed2);
    }

    #[test]
    fn format_from_sk_glyph_mapping() {
        assert_eq!(format_from_sk_glyph(SkMaskFormat::BW as u8), GpuMaskFormat::A8);
        assert_eq!(format_from_sk_glyph(SkMaskFormat::A8 as u8), GpuMaskFormat::A8);
        assert_eq!(format_from_sk_glyph(SkMaskFormat::SDF as u8), GpuMaskFormat::A8);
        assert_eq!(
            format_from_sk_glyph(SkMaskFormat::Format3D as u8),
            GpuMaskFormat::A8
        );
        assert_eq!(
            format_from_sk_glyph(SkMaskFormat::LCD16 as u8),
            GpuMaskFormat::A565
        );
        assert_eq!(
            format_from_sk_glyph(SkMaskFormat::ARGB32 as u8),
            GpuMaskFormat::Argb
        );
        assert_eq!(GpuMaskFormat::A8.bytes_per_pixel(), 1);
        assert_eq!(GpuMaskFormat::A565.bytes_per_pixel(), 2);
        assert_eq!(GpuMaskFormat::Argb.bytes_per_pixel(), 4);
    }

    #[test]
    fn glyph_rect_union_intersection_and_inset() {
        let a = GlyphRect::new(10.0, 20.0, 30.0, 40.0);
        let b = GlyphRect::new(15.0, 10.0, 25.0, 50.0);
        let u = a.union(b);
        assert_eq!(u.rect(), Rect::from_ltrb(10.0, 10.0, 30.0, 50.0));
        let inter = a.intersection(b);
        assert_eq!(inter.rect(), Rect::from_ltrb(15.0, 20.0, 25.0, 40.0));
        let inset = a.inset(2.0, 2.0);
        assert_eq!(inset.rect(), Rect::from_ltrb(12.0, 22.0, 28.0, 38.0));
        assert!(GlyphRect::empty_rect().is_empty());
        assert_eq!(GlyphRect::empty_rect().union(a).rect(), a.rect());
    }

    #[test]
    fn perspective_vertex_filler_and_conditioning() {
        let creation = Matrix::identity();
        let mut persp = Matrix::identity();
        persp.mat[6] = 0.001;
        persp.type_mask = skia_rs_geometry::matrix::UNKNOWN_MASK;
        let bounds = Rect::from_ltrb(0.0, 0.0, 100.0, 50.0);

        let res =
            vertex_filler::device_rect_and_check_transform(false, &creation, bounds, &persp);
        assert!(!res.is_direct);
        assert!(res.device_rect.is_finite());
        assert!(!res.device_rect.is_empty());

        let cond = sub_run_container::condition_perspective_creation_matrix(
            &persp,
            Point::new(50.0, 25.0),
        );
        assert!(!cond.has_perspective());
        assert!(sub_run_container::valid_creation_matrix(&cond));
    }
}
