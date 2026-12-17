//! Sorted sentinel-guarded cache mapping `SkUnichar` -> `SkGlyphID` with slope interpolation.
//!
//! Direct safe Rust port of `src/utils/SkCharToGlyphCache.cpp`.

/// Lower sentinel key (`0x80000000` as signed `int32_t`).
pub const SENTINEL_MIN: i32 = i32::MIN;
/// Upper sentinel key (`0x7FFFFFFF` as signed `int32_t`).
pub const SENTINEL_MAX: i32 = i32::MAX;

/// Threshold at or below which linear search is used instead of slope interpolation.
pub const SMALL_COUNT_LIMIT: usize = 16;
/// Minimum total array length (2 sentinels + 2 real entries) required for slope interpolation.
pub const MIN_COUNT_FOR_SLOPE: usize = 4;

/// Linear scan on a sentinel-bounded sorted key slice.
///
/// Returns index `>= 0` if found, or `~insert_index` (`< 0`) if not found.
pub fn find_simple(keys: &[i32], value: i32) -> i32 {
    for (index, &k) in keys.iter().enumerate() {
        if value <= k {
            return if value < k {
                !(index as i32)
            } else {
                index as i32
            };
        }
    }
    !(keys.len() as i32)
}

/// Slope-interpolated search on a sentinel-bounded sorted key slice (`keys.len() >= 4`).
///
/// Returns index `>= 0` if found, or `~insert_index` (`< 0`) if not found.
pub fn find_with_slope(keys: &[i32], value: i32, denom: f64) -> i32 {
    let count = keys.len();
    debug_assert!(count >= MIN_COUNT_FOR_SLOPE);

    if value <= keys[1] {
        return if value < keys[1] { !1 } else { 1 };
    }
    let last_real = count - 2;
    if value >= keys[last_real] {
        return if value > keys[last_real] {
            !((last_real + 1) as i32)
        } else {
            last_real as i32
        };
    }

    // Guess index from linear slope across [keys[1], keys[count - 2]].
    let guess_f = denom * ((last_real) as f64) * ((value as f64) - (keys[1] as f64));
    let mut index = (1isize + (guess_f as isize)).clamp(1, last_real as isize) as usize;

    if value >= keys[index] {
        while index < count {
            if value <= keys[index] {
                return if value < keys[index] {
                    !(index as i32)
                } else {
                    index as i32
                };
            }
            index += 1;
        }
        !(count as i32)
    } else {
        loop {
            index -= 1;
            if value >= keys[index] {
                return if value > keys[index] {
                    !((index + 1) as i32)
                } else {
                    index as i32
                };
            }
            if index == 0 {
                return !0;
            }
        }
    }
}

/// Look up `unichar` in parallel sorted `keys` and `glyphs` slices.
///
/// Returns `glyph_id as i32` (`>= 0`) if found, or `~insert_index` (`< 0`) if absent.
pub fn find_glyph_index_in_slices(keys: &[i32], glyphs: &[u16], denom: f64, unichar: i32) -> i32 {
    let count = keys.len();
    if count == 0 || glyphs.len() < count {
        return !0;
    }
    let index = if count <= SMALL_COUNT_LIMIT || count < MIN_COUNT_FOR_SLOPE {
        find_simple(keys, unichar)
    } else {
        find_with_slope(keys, unichar, denom)
    };
    if index >= 0 {
        glyphs[index as usize] as i32
    } else {
        index
    }
}

/// Recompute the inverse key span `denom` after inserting at `inserted_index`.
#[inline]
pub fn recompute_denom(keys: &[i32], inserted_index: usize, current_denom: f64) -> f64 {
    let count = keys.len();
    if count >= MIN_COUNT_FOR_SLOPE && (inserted_index == 1 || inserted_index == count - 2) {
        let span = (keys[count - 2] as f64) - (keys[1] as f64);
        if span != 0.0 {
            1.0 / span
        } else {
            0.0
        }
    } else {
        current_denom
    }
}

/// Standalone safe Rust `SkCharToGlyphCache`.
#[derive(Debug, Clone)]
pub struct CharToGlyphCache {
    keys: Vec<i32>,
    glyphs: Vec<u16>,
    denom: f64,
}

impl Default for CharToGlyphCache {
    fn default() -> Self {
        Self::new()
    }
}

impl CharToGlyphCache {
    pub fn new() -> Self {
        let mut cache = Self {
            keys: Vec::new(),
            glyphs: Vec::new(),
            denom: 0.0,
        };
        cache.reset();
        cache
    }

    /// Return the total number of entries stored (including the 2 sentinels, matching C++ `count()`).
    pub fn count(&self) -> usize {
        self.keys.len()
    }

    /// Return current inverse-span denominator.
    pub fn denom(&self) -> f64 {
        self.denom
    }

    /// Reset cache to sentinel-only state.
    pub fn reset(&mut self) {
        self.keys.clear();
        self.glyphs.clear();
        self.keys.push(SENTINEL_MIN);
        self.glyphs.push(0);
        self.keys.push(SENTINEL_MAX);
        self.glyphs.push(0);
        self.denom = 0.0;
    }

    /// Return `glyph_id as i32` (`>= 0`) if present, else `~insert_index` (`< 0`).
    pub fn find_glyph_index(&self, unichar: i32) -> i32 {
        find_glyph_index_in_slices(&self.keys, &self.glyphs, self.denom, unichar)
    }

    /// Insert `(unichar, glyph)` at `index` (obtained via `~find_glyph_index(unichar)`).
    pub fn insert_char_and_glyph(&mut self, index: usize, unichar: i32, glyph: u16) {
        debug_assert_eq!(self.keys.len(), self.glyphs.len());
        debug_assert!(index < self.keys.len());
        debug_assert!(unichar < self.keys[index]);

        self.keys.insert(index, unichar);
        self.glyphs.insert(index, glyph);
        self.denom = recompute_denom(&self.keys, index, self.denom);
    }

    /// Pre-seed an entry in the cache (idempotent if already present with the same glyph).
    pub fn add_char_and_glyph(&mut self, unichar: i32, glyph: u16) {
        let index = self.find_glyph_index(unichar);
        if index >= 0 {
            debug_assert_eq!(index as u16, glyph);
        } else {
            self.insert_char_and_glyph((!index) as usize, unichar, glyph);
        }
    }
}
