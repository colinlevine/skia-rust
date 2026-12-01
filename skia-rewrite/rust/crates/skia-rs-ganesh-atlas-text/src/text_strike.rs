//! Safe Rust port of `src/gpu/ganesh/text/TextStrike.cpp` and `src/gpu/ganesh/text/TextStrike.h`.

use crate::atlas_types::AtlasLocator;
use skia_rs_gpu_text::PackedGpuGlyphId;
use std::collections::HashMap;

/// Mirrors `skgpu::ganesh::GlyphEntry`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct GlyphEntry {
    pub key: PackedGpuGlyphId,
    pub atlas_locator: AtlasLocator,
}

impl GlyphEntry {
    #[inline]
    pub const fn new(key: PackedGpuGlyphId) -> Self {
        Self {
            key,
            atlas_locator: AtlasLocator::new(),
        }
    }
}

/// Mirrors `TextStrike::HashTraits::Hash(PackedGPUGlyphID)`.
#[inline]
pub const fn hash_packed_gpu_glyph_id(raw_id: u32) -> u32 {
    // Same CheapMix hash used by `PackedGPUGlyphID::hash()`.
    let mut h = raw_id;
    h ^= h >> 16;
    h = h.wrapping_mul(0x85eb_ca6b);
    h ^= h >> 13;
    h = h.wrapping_mul(0xc2b2_ae35);
    h ^= h >> 16;
    h
}

/// Safe Rust strike glyph table mirroring `skgpu::ganesh::TextStrike`.
#[derive(Clone, Debug, Default)]
pub struct TextStrikeTable {
    entries: Vec<GlyphEntry>,
    index: HashMap<PackedGpuGlyphId, usize>,
    memory_used: usize,
}

impl TextStrikeTable {
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns `(entry_index, newly_created)` and updates `memory_used` on insertion.
    pub fn get_or_insert(&mut self, key: PackedGpuGlyphId, entry_size_bytes: usize) -> (usize, bool) {
        if let Some(&idx) = self.index.get(&key) {
            return (idx, false);
        }
        let idx = self.entries.len();
        self.entries.push(GlyphEntry::new(key));
        self.index.insert(key, idx);
        self.memory_used += entry_size_bytes;
        (idx, true)
    }

    #[inline]
    pub fn get(&self, idx: usize) -> Option<&GlyphEntry> {
        self.entries.get(idx)
    }

    #[inline]
    pub fn get_mut(&mut self, idx: usize) -> Option<&mut GlyphEntry> {
        self.entries.get_mut(idx)
    }

    #[inline]
    pub fn find(&self, key: PackedGpuGlyphId) -> Option<&GlyphEntry> {
        self.index.get(&key).and_then(|&idx| self.entries.get(idx))
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    #[inline]
    pub fn memory_used(&self) -> usize {
        self.memory_used
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use skia_rs_gpu_text::GpuMaskFormat;

    #[test]
    fn text_strike_hash_matches_packed_gpu_glyph_id() {
        let id = PackedGpuGlyphId::new(0x1234, GpuMaskFormat::A8, 1, false);
        assert_eq!(hash_packed_gpu_glyph_id(id.raw()), id.hash_cheap_mix());
    }

    #[test]
    fn text_strike_table_caches_and_tracks_memory() {
        let mut table = TextStrikeTable::new();
        let k1 = PackedGpuGlyphId::new(42, GpuMaskFormat::A8, 0, false);
        let k2 = PackedGpuGlyphId::new(42, GpuMaskFormat::A8, 1, false);

        let (i1, created1) = table.get_or_insert(k1, 24);
        assert!(created1);
        assert_eq!(i1, 0);
        assert_eq!(table.memory_used(), 24);

        let (i1_again, created1_again) = table.get_or_insert(k1, 24);
        assert!(!created1_again);
        assert_eq!(i1_again, 0);
        assert_eq!(table.memory_used(), 24);

        let (i2, created2) = table.get_or_insert(k2, 24);
        assert!(created2);
        assert_eq!(i2, 1);
        assert_eq!(table.len(), 2);
        assert_eq!(table.memory_used(), 48);
        assert_eq!(table.find(k2).unwrap().key, k2);
    }
}
