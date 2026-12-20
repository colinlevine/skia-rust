//! Safe Rust implementation of `SkShaperPrimitive` (`SkShaper_primitive.cpp`).

use crate::utf8::{count_utf8, next_utf8};
use crate::{GlyphId, Options, Point, Utf8Range};

/// Exact match to `is_breaking_whitespace` in `SkShaper_primitive.cpp`.
#[inline]
pub const fn is_breaking_whitespace(c: i32) -> bool {
    matches!(
        c,
        0x0020 // SPACE
        | 0x1680 // OGHAM SPACE MARK
        | 0x180E // MONGOLIAN VOWEL SEPARATOR
        | 0x2000 // EN QUAD
        | 0x2001 // EM QUAD
        | 0x2002 // EN SPACE (nut)
        | 0x2003 // EM SPACE (mutton)
        | 0x2004 // THREE-PER-EM SPACE (thick space)
        | 0x2005 // FOUR-PER-EM SPACE (mid space)
        | 0x2006 // SIX-PER-EM SPACE
        | 0x2007 // FIGURE SPACE
        | 0x2008 // PUNCTUATION SPACE
        | 0x2009 // THIN SPACE
        | 0x200A // HAIR SPACE
        | 0x200B // ZERO WIDTH SPACE
        | 0x202F // NARROW NO-BREAK SPACE
        | 0x205F // MEDIUM MATHEMATICAL SPACE
        | 0x3000 // IDEOGRAPHIC SPACE
    )
}

/// Computes how many UTF-8 bytes fit on the next line and how many trailing whitespace
/// bytes are collapsed, matching `linebreak()` in `SkShaper_primitive.cpp`.
///
/// Returns `(bytes_consumed, bytes_collapsed)`.
pub fn linebreak(text: &[u8], width: f32, advances: &[f32]) -> (usize, usize) {
    let mut accumulated_width = 0.0f32;
    let mut glyph_index = 0usize;
    let mut pos = 0usize;
    let mut word_start = 0usize;
    let mut prev_ws = true;
    let mut trailing = 0usize;

    while pos < text.len() {
        let prev_pos = pos;
        let (uni, consumed) = next_utf8(&text[pos..]);
        pos += consumed;
        if glyph_index < advances.len() {
            accumulated_width += advances[glyph_index];
        }
        glyph_index += 1;
        let curr_ws = is_breaking_whitespace(uni);

        if !curr_ws && prev_ws {
            word_start = prev_pos;
        }
        prev_ws = curr_ws;

        if width < accumulated_width {
            let mut consume_whitespace = false;
            let mut trailing_start = prev_pos;
            if curr_ws {
                // previous fit, put this and following whitespace in trailing
                if prev_pos == 0 {
                    // don't put this in trailing if it's the first thing
                    trailing_start = pos;
                }
                consume_whitespace = true;
            } else if word_start != 0 {
                // backup to the last whitespace that fit
                pos = word_start;
            } else if prev_pos > 0 {
                // backup to just before the glyph that didn't fit
                pos = prev_pos;
            } else {
                // let it overflow, put any following whitespace in trailing
                trailing_start = pos;
                consume_whitespace = true;
            }

            if consume_whitespace {
                let mut next = pos;
                while next < text.len() {
                    let (u2, c2) = next_utf8(&text[next..]);
                    if !is_breaking_whitespace(u2) {
                        break;
                    }
                    next += c2;
                    pos = next;
                }
                trailing = pos - trailing_start;
            }
            break;
        }
    }

    (pos, trailing)
}

/// One shaped line produced by [`shape_primitive_lines`].
#[derive(Debug, Clone, PartialEq)]
pub struct PrimitiveLine {
    pub utf8_range: Utf8Range,
    pub glyph_offset: usize,
    pub num_glyphs: usize,
    pub advance_x: f32,
}

/// Computes tracking-adjusted advances and partitions `utf8` into lines for `SkShaperPrimitive`.
///
/// `measure_text(utf8_offset, bytes_visible)` should return `font.measureText(...)` for the
/// visible slice so advance rounding matches Skia bit-for-bit.
pub fn shape_primitive_lines<F>(
    utf8: &[u8],
    advances: &mut [f32],
    font_size: f32,
    font_scale_x: f32,
    opts: Options,
    mut measure_text: F,
) -> Vec<PrimitiveLine>
where
    F: FnMut(usize, usize) -> f32,
{
    let tracking_advance = opts.tracking * font_size * font_scale_x;
    if tracking_advance != 0.0 {
        for adv in advances.iter_mut() {
            *adv += tracking_advance;
        }
    }

    let mut lines = Vec::new();
    let mut glyph_offset = 0usize;
    let mut utf8_offset = 0usize;

    loop {
        let remaining = &utf8[utf8_offset..];
        let (bytes_consumed, bytes_collapsed) =
            linebreak(remaining, opts.width, &advances[glyph_offset..]);
        let bytes_visible = bytes_consumed - bytes_collapsed;

        let num_glyphs = count_utf8(&remaining[..bytes_visible]).max(0) as usize;
        let advance_x =
            measure_text(utf8_offset, bytes_visible) + (num_glyphs as f32) * tracking_advance;

        lines.push(PrimitiveLine {
            utf8_range: Utf8Range::new(utf8_offset, bytes_visible),
            glyph_offset,
            num_glyphs,
            advance_x,
        });

        glyph_offset += count_utf8(&remaining[..bytes_consumed]).max(0) as usize;
        utf8_offset += bytes_consumed;
        if utf8_offset >= utf8.len() {
            break;
        }
    }

    lines
}

/// Zero-allocation variant of [`fill_primitive_line_buffer`] writing directly into a flat
/// `[x0, y0, x1, y1, ...]` `f32` position slice (matching `SkPoint*`).
#[allow(clippy::too_many_arguments)]
pub fn fill_primitive_line_buffer_xy(
    utf8: &[u8],
    line: &PrimitiveLine,
    all_glyphs: &[GlyphId],
    all_advances: &[f32],
    buffer_point: Point,
    out_glyphs: &mut [GlyphId],
    out_positions_xy: &mut [f32],
    mut out_clusters: Option<&mut [u32]>,
) {
    let n = line.num_glyphs;
    out_glyphs[..n].copy_from_slice(&all_glyphs[line.glyph_offset..line.glyph_offset + n]);

    let mut pos = buffer_point;
    for i in 0..n {
        out_positions_xy[i * 2] = pos.x;
        out_positions_xy[i * 2 + 1] = pos.y;
        pos.x += all_advances[line.glyph_offset + i];
    }

    if let Some(clusters) = out_clusters.as_deref_mut() {
        let mut cursor = line.utf8_range.begin;
        for c in clusters.iter_mut().take(n) {
            *c = cursor as u32;
            if cursor < utf8.len() && utf8[cursor] < 0x80 {
                cursor += 1;
            } else {
                let (_, consumed) = next_utf8(&utf8[cursor..]);
                cursor += consumed;
            }
        }
    }
}

/// Populates glyph IDs, positions, and optional cluster offsets for one primitive line.
pub fn fill_primitive_line_buffer(
    utf8: &[u8],
    line: &PrimitiveLine,
    all_glyphs: &[GlyphId],
    all_advances: &[f32],
    buffer_point: Point,
    out_glyphs: &mut [GlyphId],
    out_positions: &mut [Point],
    mut out_clusters: Option<&mut [u32]>,
) {
    let n = line.num_glyphs;
    out_glyphs[..n].copy_from_slice(&all_glyphs[line.glyph_offset..line.glyph_offset + n]);

    let mut pos = buffer_point;
    for i in 0..n {
        out_positions[i] = pos;
        pos.x += all_advances[line.glyph_offset + i];
    }

    if let Some(clusters) = out_clusters.as_deref_mut() {
        let mut cursor = line.utf8_range.begin;
        for c in clusters.iter_mut().take(n) {
            *c = cursor as u32;
            let (_, consumed) = next_utf8(&utf8[cursor..]);
            cursor += consumed;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn breaking_whitespace_table() {
        assert!(is_breaking_whitespace(0x0020));
        assert!(is_breaking_whitespace(0x200B));
        assert!(is_breaking_whitespace(0x3000));
        assert!(!is_breaking_whitespace(0x00A0)); // NBSP
        assert!(!is_breaking_whitespace(0xFEFF)); // ZWNBSP
        assert!(!is_breaking_whitespace(b'a' as i32));
        assert!(!is_breaking_whitespace(-1));
    }

    #[test]
    fn primitive_linebreak_word_wrap_and_trailing_ws() {
        let text = b"foo   bar baz";
        let advances = vec![10.0f32; text.len()];
        // Width 35 fits "foo" (30), space at index 3 overflows (40 > 35), collapses 3 spaces!
        let (consumed, collapsed) = linebreak(text, 35.0, &advances);
        assert_eq!(consumed, 6); // "foo   "
        assert_eq!(collapsed, 3); // "   "

        // Width 50 fits "foo  " (50), 3rd space overflows -> collapses 1 space? Wait:
        // At index 5 (' '), accumulated = 60 > 50, currWS = true, trailing = 1
        let (consumed2, collapsed2) = linebreak(text, 50.0, &advances);
        assert_eq!(consumed2, 6);
        assert_eq!(collapsed2, 1);

        // Width 25 forces mid-word break inside "foo" -> "fo" (20)
        let (consumed3, collapsed3) = linebreak(text, 25.0, &advances);
        assert_eq!(consumed3, 2);
        assert_eq!(collapsed3, 0);

        // Width 5 (smaller than 1st glyph) overflows 1 glyph without losing progress
        let (consumed4, collapsed4) = linebreak(text, 5.0, &advances);
        assert_eq!(consumed4, 1);
        assert_eq!(collapsed4, 0);

        // First char is space and overflows: must not collapse the first space itself,
        // but collapses subsequent spaces.
        let ws_first = b"   a";
        let ws_adv = vec![10.0f32; ws_first.len()];
        let (c5, col5) = linebreak(ws_first, 5.0, &ws_adv);
        assert_eq!(c5, 3);
        assert_eq!(col5, 2);
    }

    #[test]
    fn shape_primitive_full_flow_and_tracking() {
        let text = "hi €!".as_bytes(); // 5 codepoints, 7 bytes
        let glyphs = [1u16, 2, 3, 4, 5];
        let mut advances = [10.0f32, 10.0, 10.0, 10.0, 10.0];
        let opts = Options {
            width: 35.0,
            tracking: 0.1, // +2.0 per glyph at size 20, scaleX 1
        };
        let lines = shape_primitive_lines(text, &mut advances, 20.0, 1.0, opts, |off, len| {
            let n = count_utf8(&text[off..off + len]) as f32;
            n * 10.0
        });
        // Each glyph advance is now 12.0.
        // "hi" = 24, " " = 36 > 35 -> line 1 is "hi" (consumed "hi ", collapsed " ")
        // line 2 is "€!" = 24 <= 35
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].utf8_range, Utf8Range::new(0, 2));
        assert_eq!(lines[0].num_glyphs, 2);
        assert_eq!(lines[0].advance_x, 24.0);
        assert_eq!(lines[1].utf8_range, Utf8Range::new(3, 4));
        assert_eq!(lines[1].num_glyphs, 2);
        assert_eq!(lines[1].advance_x, 24.0);

        let mut out_g = [0u16; 2];
        let mut out_p = [Point::ZERO; 2];
        let mut out_c = [0u32; 2];
        fill_primitive_line_buffer(
            text,
            &lines[1],
            &glyphs,
            &advances,
            Point::new(5.0, 15.0),
            &mut out_g,
            &mut out_p,
            Some(&mut out_c),
        );
        assert_eq!(out_g, [4, 5]);
        assert_eq!(out_p, [Point::new(5.0, 15.0), Point::new(17.0, 15.0)]);
        assert_eq!(out_c, [3, 6]); // '€' at byte 3 (3 bytes), '!' at byte 6
    }

    #[test]
    fn shape_primitive_empty_emits_one_empty_line() {
        let mut adv = [];
        let lines = shape_primitive_lines(b"", &mut adv, 12.0, 1.0, Options::default(), |_, _| 0.0);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].num_glyphs, 0);
        assert_eq!(lines[0].utf8_range, Utf8Range::new(0, 0));
    }
}
