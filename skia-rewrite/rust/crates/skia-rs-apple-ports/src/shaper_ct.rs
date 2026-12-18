//! CoreText shaper UTF-16 ↔ UTF-8 cluster mapping, strict word-break padding,
//! and run glyph position/advance computation (`modules/skshaper/src/SkShaper_coretext.cpp`).

/// Maps UTF-16 code unit indices back to UTF-8 byte offsets for CoreText shaping.
#[derive(Debug, Default, Clone)]
pub struct Utf16ToUtf8Map {
    indices: Vec<usize>,
}

impl Utf16ToUtf8Map {
    /// Build a UTF-16 -> UTF-8 byte offset map from raw UTF-8 bytes.
    ///
    /// Returns `None` if `utf8.len() > i32::MAX` or `utf8` contains invalid UTF-8.
    pub fn from_utf8_bytes(utf8: &[u8]) -> Option<Self> {
        if utf8.len() > i32::MAX as usize {
            return None;
        }
        let s = std::str::from_utf8(utf8).ok()?;
        let utf16_len: usize = s.chars().map(|c| c.len_utf16()).sum();
        let mut indices = vec![0usize; utf16_len + 1];
        let mut u16_pos = 0usize;
        for (byte_idx, ch) in s.char_indices() {
            let n16 = ch.len_utf16();
            indices[u16_pos] = byte_idx;
            if n16 == 2 {
                // Keep trailing surrogate mapped to start of same codepoint (safe fallback).
                indices[u16_pos + 1] = byte_idx;
            }
            u16_pos += n16;
        }
        indices[utf16_len] = utf8.len();
        Some(Self { indices })
    }

    pub fn len(&self) -> usize {
        self.indices.len()
    }

    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    pub fn map_index(&self, utf16_index: usize) -> usize {
        if self.indices.is_empty() {
            return 0;
        }
        if utf16_index < self.indices.len() {
            self.indices[utf16_index]
        } else {
            *self.indices.last().unwrap_or(&0)
        }
    }

    pub fn map_range(&self, start_u16: usize, len_u16: usize) -> (usize, usize) {
        let utf8_start = self.map_index(start_u16);
        let utf8_end = self.map_index(start_u16.saturating_add(len_u16));
        (utf8_start, utf8_end.saturating_sub(utf8_start))
    }
}

/// Decision for a single step of `LineBreakIter::computeWordBreakPadding`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum WordBreakStep {
    /// Current word is past or ends at `line_end`; stop with `padding = 0`.
    NoPadding,
    /// Current word straddles `line_end`; pad line by `padding` UTF-16 code units.
    Pad(isize),
    /// Word finishes before/at `line_end`; advance tokenizer to next word.
    AdvanceTokenizer,
}

/// Evaluate whether a tokenizer word `[word_loc, word_loc + word_len)` straddles
/// the end of `[line_loc, line_loc + line_len)` (`LineBreakMode::kStrict`).
pub fn evaluate_word_break_step(
    line_loc: isize,
    line_len: isize,
    word_loc: isize,
    word_len: isize,
) -> WordBreakStep {
    let line_end = line_loc + line_len;
    if word_loc >= line_end {
        return WordBreakStep::NoPadding;
    }
    let word_end = word_loc + word_len;
    if word_loc < line_end && line_end < word_end {
        return WordBreakStep::Pad(word_end - line_end);
    }
    WordBreakStep::AdvanceTokenizer
}

/// Sum CoreText run glyph advances (`CGSize.width`) into total horizontal run advance.
pub fn sum_run_advances(widths: &[f64]) -> f32 {
    let mut adv = 0.0f32;
    for &w in widths {
        adv += w as f32;
    }
    adv
}

/// Compute glyph x positions for a CoreText run relative to `buffer_point_x - line_advance`.
pub fn compute_run_positions(
    ct_pos_x: &[f64],
    buffer_point_x: f32,
    buffer_point_y: f32,
    line_advance: f32,
    out_xy: &mut [f32],
) {
    let count = ct_pos_x.len().min(out_xy.len() / 2);
    for i in 0..count {
        out_xy[i * 2] = buffer_point_x + (ct_pos_x[i] as f32) - line_advance;
        out_xy[i * 2 + 1] = buffer_point_y;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf16_to_utf8_map_handles_ascii_multibyte_and_emoji() {
        // "Aé😀B" -> UTF-8 bytes: A(0..1), é(1..3), 😀(3..7), B(7..8)
        // UTF-16 units: A(0), é(1), 😀(2,3), B(4), end(5)
        let text = "Aé😀B";
        let map = Utf16ToUtf8Map::from_utf8_bytes(text.as_bytes()).unwrap();
        assert_eq!(map.len(), 6);
        assert_eq!(map.map_index(0), 0);
        assert_eq!(map.map_index(1), 1);
        assert_eq!(map.map_index(2), 3);
        assert_eq!(map.map_index(4), 7);
        assert_eq!(map.map_index(5), 8);
        assert_eq!(map.map_range(1, 3), (1, 6)); // "é😀"
    }

    #[test]
    fn utf16_to_utf8_map_rejects_invalid_utf8() {
        assert!(Utf16ToUtf8Map::from_utf8_bytes(&[0xFF, 0xFE]).is_none());
    }

    #[test]
    fn word_break_padding_decisions() {
        // Line [0, 5), word [3, 8) -> pad by 3
        assert_eq!(evaluate_word_break_step(0, 5, 3, 5), WordBreakStep::Pad(3));
        // Line [0, 5), word [0, 4) -> advance
        assert_eq!(
            evaluate_word_break_step(0, 5, 0, 4),
            WordBreakStep::AdvanceTokenizer
        );
        // Line [0, 5), word [5, 9) -> no padding
        assert_eq!(
            evaluate_word_break_step(0, 5, 5, 4),
            WordBreakStep::NoPadding
        );
    }

    #[test]
    fn run_positions_and_advances() {
        assert!((sum_run_advances(&[4.5, 5.5, 2.0]) - 12.0).abs() < 1e-6);
        let mut out = [0.0f32; 4];
        compute_run_positions(&[10.0, 22.5], 100.0, 50.0, 10.0, &mut out);
        assert_eq!(out, [100.0, 50.0, 112.5, 50.0]);
    }
}
