//! Safe Rust port of `src/pdf/SkPDFMakeCIDGlyphWidthsArray.cpp`.
//!
//! Compresses CID glyph advances into PDF's `/W` array format (runs and ranges)
//! and computes the integer default width `/DW`.

/// Scales a glyph metric from font em-units to PDF's 1000-unit glyph space.
#[inline]
pub fn from_font_units(scaled: f32, em_size: u16) -> f32 {
    if em_size == 1000 {
        scaled
    } else {
        scaled * 1000.0 / (em_size as f32)
    }
}

/// Finds the mode of a sorted slice of advances, or `0.0` if empty.
/// Strictly greater count is required to beat an earlier advance (smallest wins ties).
pub fn find_mode_or_0(sorted_advances: &[f32]) -> f32 {
    if sorted_advances.is_empty() {
        return 0.0;
    }

    let mut current_advance = sorted_advances[0];
    let mut current_mode_advance = sorted_advances[0];
    let mut current_count = 1usize;
    let mut current_mode_count = 1usize;

    for &adv in &sorted_advances[1..] {
        if adv == current_advance {
            current_count += 1;
        } else {
            if current_count > current_mode_count {
                current_mode_advance = current_advance;
                current_mode_count = current_count;
            }
            current_advance = adv;
            current_count = 1;
        }
    }
    if current_count > current_mode_count {
        current_advance
    } else {
        current_mode_advance
    }
}

/// One encoded entry in a PDF CIDFont `/W` array.
#[derive(Debug, Clone, PartialEq)]
pub enum CidWidthEntry {
    /// `first_gid last_gid advance`
    Run {
        first_gid: u16,
        last_gid: u16,
        advance: f32,
    },
    /// `first_gid [w0 w1 ...]`
    Range {
        first_gid: u16,
        widths: Vec<f32>,
    },
}

/// Result of computing CID glyph widths: `(default_advance, entries)`.
#[derive(Debug, Clone, PartialEq)]
pub struct CidGlyphWidths {
    pub default_advance: i32,
    pub entries: Vec<CidWidthEntry>,
}

/// Computes the `/DW` default advance and `/W` array entries from sorted
/// `glyph_ids` and their corresponding raw advances in `em_size` units.
pub fn compute_cid_glyph_widths(
    glyph_ids: &[u16],
    raw_advances: &[f32],
    em_size: u16,
) -> CidGlyphWidths {
    debug_assert_eq!(glyph_ids.len(), raw_advances.len());
    let n = glyph_ids.len();

    // Find the integer mode advance (Poppler enforces integer /DW).
    let mut int_advances = Vec::with_capacity(n);
    for &raw in raw_advances {
        let current = from_font_units(raw, em_size);
        if (current as i32) as f32 == current {
            int_advances.push(current);
        }
    }
    int_advances.sort_by(|a, b| a.total_cmp(b));
    let mode_advance = find_mode_or_0(&int_advances) as i32;
    let mode_advance_f = mode_advance as f32;

    // Pre-convert all advances to 1000-unit PDF space.
    let advances: Vec<f32> = raw_advances
        .iter()
        .map(|&raw| from_font_units(raw, em_size))
        .collect();

    let mut entries = Vec::new();
    let mut i = 0usize;
    while i < n {
        let advance = advances[i];

        // a. Skipping defaults is a win.
        if advance == mode_advance_f {
            i += 1;
            continue;
        }

        // b. 2+ repeats create a run as long as possible, else start a range.
        let mut j = i + 1;
        while j < n && advances[j] == advance {
            j += 1;
        }
        if j - i >= 2 {
            entries.push(CidWidthEntry::Run {
                first_gid: glyph_ids[i],
                last_gid: glyph_ids[j - 1],
                advance,
            });
            i = j;
            continue;
        }

        // Start a range: first_gid [advance ...]
        let first_gid = glyph_ids[i];
        let mut widths = vec![advance];
        let mut j = i + 1;
        while j < n {
            let adv = advances[j];

            // c. end range if default seen
            if adv == mode_advance_f {
                break;
            }

            let mut dont_cares = (glyph_ids[j] as i32) - (glyph_ids[j - 1] as i32) - 1;
            // d. end range if 4+ don't cares
            if dont_cares >= 4 {
                break;
            }

            let mut next_advance = 0.0f32;
            // e. end range for 2+ repeats with 4+ don't cares
            if j + 1 < n {
                next_advance = advances[j + 1];
                let next_dont_cares = (glyph_ids[j + 1] as i32) - (glyph_ids[j] as i32) - 1;
                if adv == next_advance && dont_cares + next_dont_cares >= 4 {
                    break;
                }
            }

            // f. end range for 3+ repeats
            if j + 2 < n && adv == next_advance && adv == advances[j + 2] {
                break;
            }

            while dont_cares > 0 {
                widths.push(0.0);
                dont_cares -= 1;
            }
            widths.push(adv);
            j += 1;
        }
        entries.push(CidWidthEntry::Range { first_gid, widths });
        i = j;
    }

    CidGlyphWidths {
        default_advance: mode_advance,
        entries,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_find_mode() {
        assert_eq!(find_mode_or_0(&[]), 0.0);
        assert_eq!(find_mode_or_0(&[500.0]), 500.0);
        assert_eq!(find_mode_or_0(&[200.0, 200.0, 500.0, 500.0]), 200.0);
        assert_eq!(find_mode_or_0(&[200.0, 500.0, 500.0, 500.0]), 500.0);
    }

    #[test]
    fn test_cid_widths_runs_and_ranges() {
        // Default mode will be 600 (appears 4 times)
        let gids = [1u16, 2, 3, 4, 5, 6, 7, 10, 11, 12];
        let advs = [600.0, 600.0, 600.0, 600.0, 400.0, 400.0, 300.0, 350.0, 350.0, 350.0];
        let w = compute_cid_glyph_widths(&gids, &advs, 1000);
        assert_eq!(w.default_advance, 600);
        assert_eq!(
            w.entries,
            vec![
                CidWidthEntry::Run {
                    first_gid: 5,
                    last_gid: 6,
                    advance: 400.0,
                },
                CidWidthEntry::Range {
                    first_gid: 7,
                    widths: vec![300.0],
                },
                CidWidthEntry::Run {
                    first_gid: 10,
                    last_gid: 12,
                    advance: 350.0,
                },
            ]
        );
    }

    #[test]
    fn test_cid_widths_dont_cares_padding() {
        // Mode = 500 (count 3); gids 1 (300) and 4 (350) have 2 don't cares (< 4) -> padded with two 0s
        let gids = [0u16, 1, 4, 10, 11, 12];
        let advs = [500.0, 300.0, 350.0, 500.0, 500.0, 700.0];
        let w = compute_cid_glyph_widths(&gids, &advs, 1000);
        assert_eq!(w.default_advance, 500);
        assert_eq!(
            w.entries,
            vec![
                CidWidthEntry::Range {
                    first_gid: 1,
                    widths: vec![300.0, 0.0, 0.0, 350.0],
                },
                CidWidthEntry::Range {
                    first_gid: 12,
                    widths: vec![700.0],
                },
            ]
        );
    }

    #[test]
    fn test_from_font_units_scaling() {
        assert_eq!(from_font_units(500.0, 1000), 500.0);
        assert_eq!(from_font_units(1024.0, 2048), 500.0);
    }
}
