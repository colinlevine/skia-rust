//! Safe Rust port of `modules/skparagraph/src/FontArguments.cpp`.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

/// A single variation axis coordinate (`SkFontArguments::VariationPosition::Coordinate`).
#[derive(Debug, Clone, Copy)]
pub struct VariationCoordinate {
    pub axis: u32,
    pub value: f32,
}

impl PartialEq for VariationCoordinate {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        // FontCollection caches are keyed by FontArguments, so a NaN value must equal itself.
        self.axis == other.axis
            && (self.value == other.value || (self.value.is_nan() && other.value.is_nan()))
    }
}

impl Eq for VariationCoordinate {}

impl Hash for VariationCoordinate {
    #[inline]
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.axis.hash(state);
        canonical_f32_bits(self.value).hash(state);
    }
}

/// Canonical bit representation of `f32` for hashing where every NaN maps to one value
/// and `-0.0` maps to `+0.0` so equal floats always hash identically.
#[inline]
pub fn canonical_f32_bits(v: f32) -> u32 {
    if v.is_nan() {
        f32::NAN.to_bits()
    } else if v == 0.0 {
        0
    } else {
        v.to_bits()
    }
}

/// A single palette color override (`SkFontArguments::Palette::Override`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PaletteOverride {
    pub index: u16,
    pub color: u32,
}

/// Safe Rust representation of `skia::textlayout::FontArguments`.
#[derive(Debug, Clone, Default)]
pub struct FontArgs {
    pub collection_index: i32,
    pub coordinates: Vec<VariationCoordinate>,
    pub palette_index: i32,
    pub palette_overrides: Vec<PaletteOverride>,
}

impl FontArgs {
    pub fn new(
        collection_index: i32,
        coordinates: Vec<VariationCoordinate>,
        palette_index: i32,
        palette_overrides: Vec<PaletteOverride>,
    ) -> Self {
        Self {
            collection_index,
            coordinates,
            palette_index,
            palette_overrides,
        }
    }

    /// Computes a deterministic hash matching the invariants of
    /// `std::hash<skia::textlayout::FontArguments>`:
    /// every NaN coordinate hashes identically, and `-0.0` hashes identically to `+0.0`.
    pub fn hash_usize(&self) -> usize {
        hash_font_args_slices(
            self.collection_index,
            &self.coordinates,
            self.palette_index,
            &self.palette_overrides,
        )
    }
}

impl PartialEq for FontArgs {
    fn eq(&self, other: &Self) -> bool {
        font_args_eq_slices(
            self.collection_index,
            &self.coordinates,
            self.palette_index,
            &self.palette_overrides,
            other.collection_index,
            &other.coordinates,
            other.palette_index,
            &other.palette_overrides,
        )
    }
}

impl Eq for FontArgs {}

impl Hash for FontArgs {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.collection_index.hash(state);
        self.coordinates.hash(state);
        self.palette_index.hash(state);
        self.palette_overrides.hash(state);
    }
}

/// Slice-based equality check for zero-allocation FFI comparisons.
#[allow(clippy::too_many_arguments)]
pub fn font_args_eq_slices(
    a_collection_index: i32,
    a_coords: &[VariationCoordinate],
    a_palette_index: i32,
    a_overrides: &[PaletteOverride],
    b_collection_index: i32,
    b_coords: &[VariationCoordinate],
    b_palette_index: i32,
    b_overrides: &[PaletteOverride],
) -> bool {
    a_collection_index == b_collection_index
        && a_coords == b_coords
        && a_palette_index == b_palette_index
        && a_overrides == b_overrides
}

/// Slice-based hash matching `std::hash<skia::textlayout::FontArguments>`.
pub fn hash_font_args_slices(
    collection_index: i32,
    coords: &[VariationCoordinate],
    palette_index: i32,
    overrides: &[PaletteOverride],
) -> usize {
    let mut h = DefaultHasher::new();
    collection_index.hash(&mut h);
    coords.len().hash(&mut h);
    for c in coords {
        c.hash(&mut h);
    }
    palette_index.hash(&mut h);
    overrides.len().hash(&mut h);
    for o in overrides {
        o.hash(&mut h);
    }
    h.finish() as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn font_args_equality_and_nan() {
        let pos_nan = f32::NAN;
        let neg_nan = f32::from_bits(f32::NAN.to_bits() | 0x8000_0000);
        assert_ne!(pos_nan.to_bits(), neg_nan.to_bits());

        let a = FontArgs::new(
            0,
            vec![VariationCoordinate {
                axis: u32::from_be_bytes(*b"wght"),
                value: pos_nan,
            }],
            0,
            vec![],
        );
        let b = FontArgs::new(
            0,
            vec![VariationCoordinate {
                axis: u32::from_be_bytes(*b"wght"),
                value: neg_nan,
            }],
            0,
            vec![],
        );
        assert_eq!(a, b);
        assert_eq!(a.hash_usize(), b.hash_usize());

        // -0.0 and +0.0 must also compare equal and hash equal.
        let z1 = FontArgs::new(
            0,
            vec![VariationCoordinate {
                axis: 1,
                value: 0.0,
            }],
            0,
            vec![],
        );
        let z2 = FontArgs::new(
            0,
            vec![VariationCoordinate {
                axis: 1,
                value: -0.0,
            }],
            0,
            vec![],
        );
        assert_eq!(z1, z2);
        assert_eq!(z1.hash_usize(), z2.hash_usize());
    }

    #[test]
    fn font_args_inequality() {
        let base = FontArgs::new(
            1,
            vec![VariationCoordinate {
                axis: 100,
                value: 400.0,
            }],
            2,
            vec![PaletteOverride {
                index: 3,
                color: 0xFF112233,
            }],
        );
        let mut diff_collection = base.clone();
        diff_collection.collection_index = 2;
        assert_ne!(base, diff_collection);

        let mut diff_coord = base.clone();
        diff_coord.coordinates[0].value = 700.0;
        assert_ne!(base, diff_coord);

        let mut diff_palette = base.clone();
        diff_palette.palette_index = 5;
        assert_ne!(base, diff_palette);

        let mut diff_override = base.clone();
        diff_override.palette_overrides[0].color = 0xFF000000;
        assert_ne!(base, diff_override);
    }
}
