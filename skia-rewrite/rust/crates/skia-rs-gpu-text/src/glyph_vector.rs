#![forbid(unsafe_code)]

//! Port of `src/text/gpu/GlyphVector.cpp` & `src/text/gpu/GlyphVector.h`
//! sizing, deserialization validation, and packed glyph ID vector logic.

use crate::sub_run_allocator::{align_up_usize, will_count_fit};

/// Maximum backend data byte size matching `GlyphVector_Concepts::kMaxBackendDataSize`.
pub const MAX_BACKEND_DATA_SIZE: usize = 104;

/// Mirrors `GlyphVector::Size(int numGlyphs)`.
#[inline]
pub const fn glyph_vector_size(
    sizeof_glyph_vector: usize,
    max_align: usize,
    glyph_bytes_size: usize,
    num_glyphs: i32,
) -> usize {
    if num_glyphs < 0 {
        return 0;
    }
    align_up_usize(sizeof_glyph_vector, max_align) + glyph_bytes_size * (num_glyphs as usize)
}

/// Validates glyph count and available buffer bytes for `GlyphVector::MakeFromBuffer`.
///
/// Mirrors the exact 3 checks in `GlyphVector.cpp:70-86`:
/// 1. `glyph_count > 0`
/// 2. `BagOfBytes::WillCountFit<GlyphBytes>(glyph_count)`
/// 3. `glyph_count * sizeof(uint32_t) <= buffer_available`
#[inline]
pub const fn validate_glyph_vector_deserial(
    glyph_count: i32,
    glyph_bytes_size: usize,
    buffer_available: usize,
) -> bool {
    if glyph_count <= 0 {
        return false;
    }
    if !will_count_fit(glyph_count, glyph_bytes_size) {
        return false;
    }
    let Some(needed_bytes) = (glyph_count as usize).checked_mul(std::mem::size_of::<u32>()) else {
        return false;
    };
    needed_bytes <= buffer_available
}

/// Safe Rust model of an uninitialized (packed-ID) `GlyphVector`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GlyphVectorData {
    packed_ids: Vec<u32>,
}

impl GlyphVectorData {
    pub fn new(packed_ids: Vec<u32>) -> Option<Self> {
        if packed_ids.is_empty() {
            return None;
        }
        Some(Self { packed_ids })
    }

    pub fn from_le_bytes(data: &[u8], glyph_bytes_size: usize) -> Option<(Self, usize)> {
        if data.len() < 4 {
            return None;
        }
        let glyph_count = i32::from_le_bytes([data[0], data[1], data[2], data[3]]);
        let remaining = data.len() - 4;
        if !validate_glyph_vector_deserial(glyph_count, glyph_bytes_size, remaining) {
            return None;
        }
        let count = glyph_count as usize;
        let mut packed_ids = Vec::with_capacity(count);
        for i in 0..count {
            let off = 4 + i * 4;
            let raw = u32::from_le_bytes([data[off], data[off + 1], data[off + 2], data[off + 3]]);
            // SkPackedGlyphID(uint32_t) masks off bits above kEndData (20 bits).
            packed_ids.push(raw & ((1u32 << 20) - 1));
        }
        Some((Self { packed_ids }, 4 + count * 4))
    }

    pub fn to_le_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(4 + self.packed_ids.len() * 4);
        out.extend_from_slice(&(self.packed_ids.len() as i32).to_le_bytes());
        for &id in &self.packed_ids {
            out.extend_from_slice(&id.to_le_bytes());
        }
        out
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.packed_ids.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.packed_ids.is_empty()
    }

    #[inline]
    pub fn packed_ids(&self) -> &[u32] {
        &self.packed_ids
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_lengths_rejected() {
        assert!(!validate_glyph_vector_deserial(0, 8, 1024));
        assert!(!validate_glyph_vector_deserial(-5, 8, 1024));
        assert!(!validate_glyph_vector_deserial(5, 8, 12)); // needs 20 bytes
        assert!(!validate_glyph_vector_deserial(i32::MAX - 10, 8, usize::MAX));
        assert!(validate_glyph_vector_deserial(5, 8, 20));
    }

    #[test]
    fn round_trip_serialization() {
        let v = GlyphVectorData::new(vec![1, 2, 3, 42, 0xFFFF]).unwrap();
        let bytes = v.to_le_bytes();
        let (v2, consumed) = GlyphVectorData::from_le_bytes(&bytes, 8).unwrap();
        assert_eq!(consumed, bytes.len());
        assert_eq!(v, v2);
    }
}
