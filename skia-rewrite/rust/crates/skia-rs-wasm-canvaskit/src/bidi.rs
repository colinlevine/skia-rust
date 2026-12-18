//! Bidirectional text region packing, UAX #9 L2 visual reordering, and
//! UTF-16 code-unit flag packing for CanvasKit Bidi (`bidi_bindings.cpp`,
//! `bidi_bindings_gen.cpp`, `bidi_c_api.cpp`).

/// Maximum valid explicit bidi level plus 1 (`UBIDI_MAX_EXPLICIT_LEVEL + 1 = 126`).
pub const MAX_VALID_BIDI_LEVEL: u8 = 126;

/// Bidi base paragraph direction (`SkBidiIterator::Direction`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum BidiDirection {
    Ltr = 0,
    Rtl = 1,
}

/// Maps CanvasKit's `dir` integer (`dir == 1 ? kLTR : kRTL`, matching `bidi_c_api.h`).
pub const fn direction_from_canvaskit_dir(dir: i32) -> BidiDirection {
    if dir == 1 {
        BidiDirection::Ltr
    } else {
        BidiDirection::Rtl
    }
}

/// `SkUnicode::CodeUnitFlags` bitmask constants exposed by `bidi_bindings_gen.cpp`.
pub const CODE_UNIT_NO_FLAG: u16 = 0x00;
pub const CODE_UNIT_PART_OF_WHITE_SPACE_BREAK: u16 = 0x01;
pub const CODE_UNIT_GRAPHEME_START: u16 = 0x02;
pub const CODE_UNIT_SOFT_LINE_BREAK_BEFORE: u16 = 0x04;
pub const CODE_UNIT_HARD_LINE_BREAK_BEFORE: u16 = 0x08;
pub const CODE_UNIT_PART_OF_INTRA_WORD_BREAK: u16 = 0x10;
pub const CODE_UNIT_CONTROL: u16 = 0x20;
pub const CODE_UNIT_TABULATION: u16 = 0x40;
pub const CODE_UNIT_GLYPH_CLUSTER_START: u16 = 0x80;
pub const CODE_UNIT_IDEOGRAPHIC: u16 = 0x100;
pub const CODE_UNIT_EMOJI: u16 = 0x200;
pub const CODE_UNIT_WORD_BREAK: u16 = 0x400;
pub const CODE_UNIT_SENTENCE_BREAK: u16 = 0x800;
pub const CODE_UNIT_DEFAULT_IGNORABLE: u16 = 0x1000;

/// A single bidi run `[start, end)` with embedding level `level`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BidiRegion {
    pub start: i32,
    pub end: i32,
    pub level: u8,
}

/// Computes the required output buffer length in `i32` elements (`text_len * 3`).
pub fn bidi_regions_buffer_len(text_len: usize) -> usize {
    text_len.saturating_mul(3)
}

/// Accumulator that packs `(start, end, level)` triples into a flat `i32` output buffer.
pub struct BidiRegionPacker<'a> {
    out: &'a mut [i32],
    count: usize,
}

impl<'a> BidiRegionPacker<'a> {
    pub fn new(out: &'a mut [i32]) -> Self {
        Self { out, count: 0 }
    }

    pub fn push(&mut self, start: i32, end: i32, level: u8) -> bool {
        let base = self.count * 3;
        if base + 3 > self.out.len() {
            return false;
        }
        self.out[base] = start;
        self.out[base + 1] = end;
        self.out[base + 2] = level as i32;
        self.count += 1;
        true
    }

    pub fn region_count(&self) -> usize {
        self.count
    }

    pub fn packed_i32_len(&self) -> usize {
        self.count * 3
    }
}

/// Packs a slice of `BidiRegion`s into `out` as `[start, end, level, ...]`.
/// Returns the number of regions packed.
pub fn pack_bidi_regions(regions: &[BidiRegion], out: &mut [i32]) -> usize {
    let mut packer = BidiRegionPacker::new(out);
    for r in regions {
        if !packer.push(r.start, r.end, r.level) {
            break;
        }
    }
    packer.region_count()
}

/// Validates input bidi levels for `skbidi::reorderVisual`.
///
/// Mirrors the ICU `ubidi_reorderVisual` bailout condition documented in `bidi_c_api.h`:
/// any level strictly greater than `MAX_VALID_BIDI_LEVEL` (126) is rejected.
pub fn validate_reorder_levels(levels: &[u8]) -> bool {
    !levels.is_empty() && levels.iter().all(|&lvl| lvl <= MAX_VALID_BIDI_LEVEL)
}

/// Pure safe Rust UAX #9 Rule L2 visual reordering (`logical_from_visual`).
///
/// Given logical run levels `run_levels`, writes into `logical_from_visual` the
/// logical index for each visual position. Returns `true` on success; on empty input
/// or if any level exceeds `MAX_VALID_BIDI_LEVEL` (126), zero-fills `logical_from_visual`
/// and returns `false` (matching `skbidi::reorderVisual`).
pub fn reorder_visual(run_levels: &[u8], logical_from_visual: &mut [i32]) -> bool {
    let n = run_levels.len();
    if n == 0 || logical_from_visual.len() < n {
        return false;
    }
    let out = &mut logical_from_visual[..n];
    if !validate_reorder_levels(run_levels) {
        out.fill(0);
        return false;
    }

    let mut min_odd = u8::MAX;
    let mut max_level = 0u8;
    for (i, &lvl) in run_levels.iter().enumerate() {
        out[i] = i as i32;
        if lvl > max_level {
            max_level = lvl;
        }
        if (lvl & 1) != 0 && lvl < min_odd {
            min_odd = lvl;
        }
    }

    if min_odd == u8::MAX || max_level == 0 {
        return true;
    }

    let mut level = max_level;
    while level >= min_odd {
        let mut i = 0usize;
        while i < n {
            if run_levels[out[i] as usize] >= level {
                let start = i;
                while i < n && run_levels[out[i] as usize] >= level {
                    i += 1;
                }
                out[start..i].reverse();
            } else {
                i += 1;
            }
        }
        if level == 0 {
            break;
        }
        level -= 1;
    }

    true
}

/// Post-processes the output of a native `SkUnicode::reorderVisual` call that was
/// sentinel-initialized with `logical_from_visual[0] = -1`: if index 0 is still `< 0`,
/// zero-fills the slice and returns `false`, matching `bidi_c_api.h`.
pub fn finalize_native_reorder(logical_from_visual: &mut [i32]) -> bool {
    if logical_from_visual.is_empty() {
        return false;
    }
    if logical_from_visual[0] < 0 {
        logical_from_visual.fill(0);
        return false;
    }
    true
}

/// Packs 32-bit `SkUnicode::CodeUnitFlags` values into `u16` output flags.
pub fn pack_code_unit_flags(src: &[u32], dst: &mut [u16]) -> bool {
    if dst.len() < src.len() {
        return false;
    }
    for (d, &s) in dst.iter_mut().zip(src.iter()) {
        *d = s as u16;
    }
    true
}

/// Classifies basic UTF-16 code units into `CodeUnitFlags` (whitespace, space,
/// control, tabulation, CJK ideographic, default-ignorable) for fallback/unit tests.
pub fn classify_utf16_code_unit(cu: u16) -> u16 {
    let mut flags = CODE_UNIT_NO_FLAG;
    match cu {
        0x0009 => {
            flags |= CODE_UNIT_TABULATION
                | CODE_UNIT_PART_OF_WHITE_SPACE_BREAK
                | CODE_UNIT_CONTROL;
        }
        0x000A | 0x000B | 0x000C | 0x000D | 0x0085 | 0x2028 | 0x2029 => {
            flags |= CODE_UNIT_PART_OF_WHITE_SPACE_BREAK
                | CODE_UNIT_HARD_LINE_BREAK_BEFORE
                | CODE_UNIT_CONTROL;
        }
        0x0020 | 0x1680 | 0x2000..=0x200A | 0x205F | 0x3000 => {
            flags |= CODE_UNIT_PART_OF_WHITE_SPACE_BREAK | CODE_UNIT_PART_OF_INTRA_WORD_BREAK;
        }
        0x0000..=0x001F | 0x007F..=0x009F => {
            flags |= CODE_UNIT_CONTROL;
        }
        0x00AD | 0x200B..=0x200F | 0xFEFF => {
            flags |= CODE_UNIT_DEFAULT_IGNORABLE;
        }
        0x4E00..=0x9FFF | 0x3400..=0x4DBF | 0xF900..=0xFAFF => {
            flags |= CODE_UNIT_IDEOGRAPHIC;
        }
        _ => {}
    }
    flags
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direction_mapping_matches_canvaskit() {
        assert_eq!(direction_from_canvaskit_dir(1), BidiDirection::Ltr);
        assert_eq!(direction_from_canvaskit_dir(0), BidiDirection::Rtl);
        assert_eq!(direction_from_canvaskit_dir(2), BidiDirection::Rtl);
    }

    #[test]
    fn region_packing_roundtrip() {
        let regions = [
            BidiRegion {
                start: 0,
                end: 4,
                level: 0,
            },
            BidiRegion {
                start: 4,
                end: 9,
                level: 1,
            },
        ];
        let mut buf = vec![0i32; bidi_regions_buffer_len(9)];
        let count = pack_bidi_regions(&regions, &mut buf);
        assert_eq!(count, 2);
        assert_eq!(&buf[..6], &[0, 4, 0, 4, 9, 1]);
    }

    #[test]
    fn reorder_visual_ltr_rtl_nested_and_invalid() {
        // Pure LTR: identity
        let mut out = [0i32; 3];
        assert!(reorder_visual(&[0, 0, 0], &mut out));
        assert_eq!(out, [0, 1, 2]);

        // Pure RTL: reversed
        assert!(reorder_visual(&[1, 1, 1], &mut out));
        assert_eq!(out, [2, 1, 0]);

        // Mixed RTL base with LTR run in the middle: levels [1, 2, 1] -> [2, 1, 0]
        // Wait: level 2 reverses [1..2] (no-op), then level 1 reverses [0..3] -> [2, 1, 0]
        assert!(reorder_visual(&[1, 2, 1], &mut out));
        assert_eq!(out, [2, 1, 0]);

        // RTL base with two-run LTR island: levels [1, 2, 2, 1]
        // level 2 reverses indices 1..3 -> [0, 2, 1, 3]
        // level 1 reverses indices 0..4 -> [3, 1, 2, 0]
        let mut out4 = [0i32; 4];
        assert!(reorder_visual(&[1, 2, 2, 1], &mut out4));
        assert_eq!(out4, [3, 1, 2, 0]);

        // Invalid level > 126 zero-fills and returns false
        let mut bad = [9, 9];
        assert!(!reorder_visual(&[0, 127], &mut bad));
        assert_eq!(bad, [0, 0]);
    }

    #[test]
    fn native_reorder_sentinel_and_code_units() {
        let mut sentinel = [-1, 42, 99];
        assert!(!finalize_native_reorder(&mut sentinel));
        assert_eq!(sentinel, [0, 0, 0]);

        let mut ok = [2, 1, 0];
        assert!(finalize_native_reorder(&mut ok));
        assert_eq!(ok, [2, 1, 0]);

        assert_ne!(classify_utf16_code_unit(0x0020) & CODE_UNIT_PART_OF_WHITE_SPACE_BREAK, 0);
        assert_ne!(classify_utf16_code_unit(0x4E2D) & CODE_UNIT_IDEOGRAPHIC, 0);
        assert_ne!(classify_utf16_code_unit(0x0009) & CODE_UNIT_TABULATION, 0);
    }
}
