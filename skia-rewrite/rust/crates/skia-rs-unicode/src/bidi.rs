//! Bidirectional text region extraction and UAX #9 L2 visual reordering
//! matching `modules/skunicode/src/SkUnicode_icu_bidi.cpp` and
//! `modules/skunicode/src/SkBidiFactory_icu_full.cpp`.

use crate::utf::{next_utf8_with_replacement, utf16_len_for_unichar};
use crate::TextDirection;

/// ICU `UBIDI_LTR` paragraph level constant.
pub const UBIDI_LTR: u8 = 0;

/// ICU `UBIDI_RTL` paragraph level constant.
pub const UBIDI_RTL: u8 = 1;

/// ICU `UBIDI_MAX_EXPLICIT_LEVEL + 1` (126).
const MAX_EXPLICIT_LEVEL_PLUS_ONE: u8 = 126;

/// A contiguous UTF-8 byte range sharing a single resolved Unicode Bidi embedding level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BidiRegion {
    pub start: usize,
    pub end: usize,
    pub level: u8,
}

/// Maps `TextDirection` (`SkUnicode::TextDirection` / `SkBidiIterator::Direction`) to ICU
/// paragraph embedding level (`UBIDI_LTR` = 0 or `UBIDI_RTL` = 1).
#[inline]
pub const fn direction_to_para_level(dir: TextDirection) -> u8 {
    match dir {
        TextDirection::Ltr => UBIDI_LTR,
        TextDirection::Rtl => UBIDI_RTL,
    }
}

/// Streaming zero-allocation version of `extract_bidi_regions`.
///
/// Calls `emit(BidiRegion { start, end, level })` in order for each contiguous bidi region.
pub fn extract_bidi_regions_cb<F, E>(
    utf8: &[u8],
    utf16_len: usize,
    is_mixed: bool,
    mut get_level_at: F,
    mut emit: E,
) where
    F: FnMut(usize) -> u8,
    E: FnMut(BidiRegion),
{
    if utf16_len == 0 {
        return;
    }
    if !is_mixed {
        // The entire paragraph is unidirectional.
        emit(BidiRegion {
            start: 0,
            end: utf8.len(),
            level: get_level_at(0),
        });
        return;
    }

    let mut start8 = 0usize;
    let mut pos8 = 0usize;
    let mut pos16 = 0usize;
    let mut current_level = 0u8;

    while pos16 < utf16_len {
        let level = get_level_at(pos16);
        if pos16 == 0 {
            current_level = level;
        } else if level != current_level {
            emit(BidiRegion {
                start: pos8,
                end: start8,
                level: current_level,
            });
            current_level = level;
            pos8 = start8;
        }
        if start8 < utf8.len() && utf8[start8] < 0x80 {
            start8 += 1;
            pos16 += 1;
        } else {
            let (u, consumed) = next_utf8_with_replacement(&utf8[start8..]);
            start8 += consumed;
            let step16 = utf16_len_for_unichar(u);
            pos16 += if step16 == 0 { 1 } else { step16 };
        }
    }

    if start8 != pos8 {
        emit(BidiRegion {
            start: pos8,
            end: start8,
            level: current_level,
        });
    }
}

/// Extracts UTF-8 `BidiRegion` spans from ICU's UTF-16 bidi levels, matching
/// `SkBidiFactory::ExtractBidi`.
///
/// - `utf8`: original UTF-8 input bytes
/// - `utf16_len`: length returned by `ubidi_getLength(bidi)`
/// - `is_mixed`: true iff `ubidi_getDirection(bidi) == UBIDI_MIXED`
/// - `get_level_at`: queries `ubidi_getLevelAt(bidi, pos16)`
pub fn extract_bidi_regions<F>(
    utf8: &[u8],
    utf16_len: usize,
    is_mixed: bool,
    get_level_at: F,
) -> Vec<BidiRegion>
where
    F: FnMut(usize) -> u8,
{
    let mut regions = Vec::new();
    extract_bidi_regions_cb(utf8, utf16_len, is_mixed, get_level_at, |r| regions.push(r));
    regions
}

/// UAX #9 Rule L2 visual reordering matching ICU `ubidi_reorderVisual`.
///
/// Given `run_levels` of length `n`, populates `logical_from_visual[..n]` so that
/// visual index `v` maps to logical run index `logical_from_visual[v]`.
///
/// Matches ICU's edge-case behavior:
/// - If `run_levels.is_empty()` or `logical_from_visual.len() < run_levels.len()`, does nothing.
/// - Initializes `logical_from_visual[i] = i as i32`.
/// - Finds `min_level` and `max_level`; if all levels are identical and even, no swaps occur.
/// - Otherwise iterates `level` descending from `max_level` down to `min_level | 1`,
///   reversing every contiguous run where `run_levels[idx] >= level`.
pub fn reorder_visual(run_levels: &[u8], logical_from_visual: &mut [i32]) {
    let n = run_levels.len();
    if n == 0 || logical_from_visual.len() < n {
        return;
    }

    let mut min_level = MAX_EXPLICIT_LEVEL_PLUS_ONE;
    let mut max_level = 0u8;
    for (i, &lvl) in run_levels.iter().enumerate() {
        logical_from_visual[i] = i as i32;
        if lvl < min_level {
            min_level = lvl;
        }
        if lvl > max_level {
            max_level = lvl;
        }
    }

    if min_level == max_level && (min_level & 1) == 0 {
        return;
    }

    let min_odd = min_level | 1;
    if min_odd > max_level {
        return;
    }

    let mut level = max_level;
    loop {
        let mut i = 0usize;
        while i < n {
            if run_levels[i] >= level {
                let run_start = i;
                while i < n && run_levels[i] >= level {
                    i += 1;
                }
                logical_from_visual[run_start..i].reverse();
            } else {
                i += 1;
            }
        }
        if level == min_odd {
            break;
        }
        level -= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direction_mapping() {
        assert_eq!(direction_to_para_level(TextDirection::Ltr), UBIDI_LTR);
        assert_eq!(direction_to_para_level(TextDirection::Rtl), UBIDI_RTL);
    }

    #[test]
    fn extract_bidi_empty_and_unidirectional() {
        assert!(extract_bidi_regions(b"", 0, false, |_| 0).is_empty());

        let ltr = extract_bidi_regions(b"Hello world", 11, false, |_| 0);
        assert_eq!(
            ltr,
            vec![BidiRegion {
                start: 0,
                end: 11,
                level: 0
            }]
        );

        let rtl = extract_bidi_regions("مرحبا".as_bytes(), 5, false, |_| 1);
        assert_eq!(
            rtl,
            vec![BidiRegion {
                start: 0,
                end: "مرحبا".len(),
                level: 1
            }]
        );
    }

    #[test]
    fn extract_bidi_mixed_multibyte_and_surrogates() {
        // "ab" (2B, 2 u16, level 0) + "😀" (4B, 2 u16, level 0) + "אב" (4B, 2 u16, level 1) + "c" (1B, 1 u16, level 0)
        let text = "ab😀אבc";
        let levels = [0u8, 0, 0, 0, 1, 1, 0];
        let regions = extract_bidi_regions(text.as_bytes(), levels.len(), true, |p| levels[p]);
        assert_eq!(
            regions,
            vec![
                BidiRegion {
                    start: 0,
                    end: 6,
                    level: 0
                },
                BidiRegion {
                    start: 6,
                    end: 10,
                    level: 1
                },
                BidiRegion {
                    start: 10,
                    end: 11,
                    level: 0
                },
            ]
        );
    }

    #[test]
    fn extract_bidi_numbers_in_rtl_paragraph() {
        // Matches SkUnicode_GetBidiRegionsMix1 pattern: "1 22" with levels [2, 1, 2, 2]
        let text = "1 22";
        let levels = [2u8, 1, 2, 2];
        let regions = extract_bidi_regions(text.as_bytes(), levels.len(), true, |p| levels[p]);
        assert_eq!(
            regions,
            vec![
                BidiRegion {
                    start: 0,
                    end: 1,
                    level: 2
                },
                BidiRegion {
                    start: 1,
                    end: 2,
                    level: 1
                },
                BidiRegion {
                    start: 2,
                    end: 4,
                    level: 2
                },
            ]
        );
    }

    #[test]
    fn reorder_visual_basic_and_nested() {
        let mut out = Vec::new();
        reorder_visual(&[], &mut out);
        assert!(out.is_empty());

        let mut out1 = [99i32];
        reorder_visual(&[0], &mut out1);
        assert_eq!(out1, [0]);

        reorder_visual(&[1], &mut out1);
        assert_eq!(out1, [0]);

        // SkUnicodeTest SkUnicode_ReorderVisual: {0, 1, 0, 1} -> {0, 1, 2, 3}
        let mut out4 = [0i32; 4];
        reorder_visual(&[0, 1, 0, 1], &mut out4);
        assert_eq!(out4, [0, 1, 2, 3]);

        // Pure RTL run reverses completely
        reorder_visual(&[1, 1, 1, 1], &mut out4);
        assert_eq!(out4, [3, 2, 1, 0]);

        // Pure level-2 (even) stays identity
        reorder_visual(&[2, 2, 2, 2], &mut out4);
        assert_eq!(out4, [0, 1, 2, 3]);

        // Nested LTR (level 2) inside RTL (level 1) inside LTR (level 0):
        // logical: 0(L0) 1(R1) 2(L2) 3(L2) 4(R1) 5(L0)
        // visual:  0     4     2     3     1     5
        let mut out6 = [0i32; 6];
        reorder_visual(&[0, 1, 2, 2, 1, 0], &mut out6);
        assert_eq!(out6, [0, 4, 2, 3, 1, 5]);

        // Level 2 embedded at start of RTL paragraph: [1, 2, 2] -> [1, 2, 0]
        let mut out3 = [0i32; 3];
        reorder_visual(&[1, 2, 2], &mut out3);
        assert_eq!(out3, [1, 2, 0]);

        // Higher odd level inside even level: [2, 3, 3] -> [0, 2, 1]
        reorder_visual(&[2, 3, 3], &mut out3);
        assert_eq!(out3, [0, 2, 1]);
    }
}
