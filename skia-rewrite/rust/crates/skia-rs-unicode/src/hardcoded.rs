//! Hardcoded Unicode character property tables matching
//! `modules/skunicode/src/SkUnicode_hardcoded.cpp`.

/// Sorted inclusive `(start, end)` ranges for `IsControl`:
/// matches `u_iscntrl` across Cc (Control), Cf (Format), Zl (Line Separator),
/// and Zp (Paragraph Separator) categories.
const CONTROL_RANGES: &[(i32, i32)] = &[
    (0x0000, 0x001F),
    (0x007F, 0x009F),
    (0x00AD, 0x00AD),
    (0x0600, 0x0605),
    (0x061C, 0x061C),
    (0x06DD, 0x06DD),
    (0x070F, 0x070F),
    (0x0890, 0x0891),
    (0x08E2, 0x08E2),
    (0x180E, 0x180E),
    (0x200B, 0x200F),
    (0x2028, 0x202E),
    (0x2060, 0x2064),
    (0x2066, 0x206F),
    (0xFEFF, 0xFEFF),
    (0xFFF9, 0xFFFB),
    (0x110BD, 0x110BD),
    (0x110CD, 0x110CD),
    (0x13430, 0x1343F),
    (0x1BCA0, 0x1BCA3),
    (0x1D173, 0x1D17A),
    (0xE0001, 0xE0001),
    (0xE0020, 0xE007F),
];

/// Sorted code points matching `u_isWhitespace` (excludes U+0085, U+00A0, U+2007, U+202F).
const WHITESPACES: &[i32] = &[
    0x0009, // character tabulation
    0x000A, // line feed
    0x000B, // line tabulation
    0x000C, // form feed
    0x000D, // carriage return
    0x001C, // file separator
    0x001D, // group separator
    0x001E, // record separator
    0x001F, // unit separator
    0x0020, // space
    0x1680, // ogham space mark
    0x2000, // en quad
    0x2001, // em quad
    0x2002, // en space
    0x2003, // em space
    0x2004, // three-per-em space
    0x2005, // four-per-em space
    0x2006, // six-per-em space
    0x2008, // punctuation space
    0x2009, // thin space
    0x200A, // hair space
    0x2028, // line separator
    0x2029, // paragraph separator
    0x205F, // medium mathematical space
    0x3000, // ideographic space
];

/// Sorted code points matching `u_isspace` (includes U+0085, U+00A0, U+2007, U+202F).
const SPACES: &[i32] = &[
    0x0009, // character tabulation
    0x000A, // line feed
    0x000B, // line tabulation
    0x000C, // form feed
    0x000D, // carriage return
    0x001C, // file separator
    0x001D, // group separator
    0x001E, // record separator
    0x001F, // unit separator
    0x0020, // space
    0x0085, // next line
    0x00A0, // no-break space
    0x1680, // ogham space mark
    0x2000, // en quad
    0x2001, // em quad
    0x2002, // en space
    0x2003, // em space
    0x2004, // three-per-em space
    0x2005, // four-per-em space
    0x2006, // six-per-em space
    0x2007, // figure space
    0x2008, // punctuation space
    0x2009, // thin space
    0x200A, // hair space
    0x2028, // line separator
    0x2029, // paragraph separator
    0x202F, // narrow no-break space
    0x205F, // medium mathematical space
    0x3000, // ideographic space
];

/// Sorted inclusive ranges matching `UCHAR_DEFAULT_IGNORABLE_CODE_POINT`.
const DEFAULT_IGNORABLE_RANGES: &[(i32, i32)] = &[
    (0x00AD, 0x00AD),
    (0x034F, 0x034F),
    (0x061C, 0x061C),
    (0x115F, 0x1160),
    (0x17B4, 0x17B5),
    (0x180B, 0x180F),
    (0x200B, 0x200F),
    (0x202A, 0x202E),
    (0x2060, 0x206F),
    (0x3164, 0x3164),
    (0xFE00, 0xFE0F),
    (0xFEFF, 0xFEFF),
    (0xFFA0, 0xFFA0),
    (0xFFF0, 0xFFF8),
    (0x1BCA0, 0x1BCA3),
    (0x1D173, 0x1D17A),
    (0xE0000, 0xE0FFF),
];

/// Sorted inclusive emoji ranges matching `SkUnicodeHardCodedCharProperties::isEmoji`.
const EMOJI_RANGES: &[(i32, i32)] = &[
    (0x203C, 0x203C),
    (0x2049, 0x2049),
    (0x2122, 0x2122),
    (0x2139, 0x2139),
    (0x2194, 0x2199),
    (0x21A9, 0x21AA),
    (0x2300, 0x23FF),
    (0x25AA, 0x25AB),
    (0x25B6, 0x25B6),
    (0x25C0, 0x25C0),
    (0x25FB, 0x25FE),
    (0x2600, 0x27BF),
    (0x2934, 0x2935),
    (0x2B05, 0x2B07),
    (0x2B1B, 0x2B1C),
    (0x2B50, 0x2B50),
    (0x2B55, 0x2B55),
    (0x3030, 0x3030),
    (0x303D, 0x303D),
    (0x3297, 0x3297),
    (0x3299, 0x3299),
    (0x1F000, 0x1F02F),
    (0x1F0A0, 0x1F0FF),
    (0x1F100, 0x1F64F),
    (0x1F680, 0x1F6FF),
    (0x1F700, 0x1F77F),
    (0x1F780, 0x1F7FF),
    (0x1F800, 0x1F8FF),
    (0x1F900, 0x1FAFF),
];

/// Sorted inclusive ideographic ranges matching `SkUnicodeHardCodedCharProperties::IsIdeographic`.
const IDEOGRAPHIC_RANGES: &[(i32, i32)] = &[
    (4352, 4607),     // 0x1100..=0x11FF Hangul Jamo
    (11904, 42191),   // 0x2E80..=0xA4CF CJK_Radicals
    (43072, 43135),   // 0xA840..=0xA87F Phags_Pa
    (44032, 55215),   // 0xAC00..=0xD7AF Hangul_Syllables
    (63744, 64255),   // 0xF900..=0xFAFF CJK_Compatibility_Ideographs
    (65072, 65103),   // 0xFE30..=0xFE4F CJK_Compatibility_Forms
    (65381, 65500),   // 0xFF65..=0xFFDC Katakana_Hangul_Halfwidth
    (131072, 196607), // 0x20000..=0x2FFFF Supplementary_Ideographic_Plane
];

#[inline]
fn in_sorted_ranges(ranges: &[(i32, i32)], ch: i32) -> bool {
    let idx = ranges.partition_point(|&(_, end)| end < ch);
    idx < ranges.len() && ch >= ranges[idx].0
}

/// Returns true iff `ch` is a control or format/separator character (`Cc`, `Cf`, `Zl`, `Zp`).
#[inline]
pub fn is_control(ch: i32) -> bool {
    in_sorted_ranges(CONTROL_RANGES, ch)
}

/// Returns true iff `ch` is whitespace (matching `u_isWhitespace`).
#[inline]
pub fn is_whitespace(ch: i32) -> bool {
    WHITESPACES.binary_search(&ch).is_ok()
}

/// Returns true iff `ch` is space (matching `u_isspace`).
#[inline]
pub fn is_space(ch: i32) -> bool {
    SPACES.binary_search(&ch).is_ok()
}

/// Returns true iff `ch` is ASCII horizontal tab (`'\t'`).
#[inline]
pub const fn is_tabulation(ch: i32) -> bool {
    ch == ('\t' as i32)
}

/// Returns true iff `ch` is a UAX #14 LF (`\n`) or BK (`\v`, `\f`, U+2028, U+2029) mandatory break.
#[inline]
pub const fn is_hard_break(ch: i32) -> bool {
    matches!(ch, 0x000A | 0x000B | 0x000C | 0x2028 | 0x2029)
}

/// Returns true iff `ch` has Unicode `Default_Ignorable_Code_Point`.
#[inline]
pub fn is_default_ignorable(ch: i32) -> bool {
    in_sorted_ranges(DEFAULT_IGNORABLE_RANGES, ch)
}

/// Returns true iff `ch` may start an emoji sequence (matching hardcoded Skia ranges).
#[inline]
pub fn is_emoji(ch: i32) -> bool {
    if ch == ('#' as i32) || ch == ('*' as i32) || (ch >= ('0' as i32) && ch <= ('9' as i32)) {
        return true;
    }
    in_sorted_ranges(EMOJI_RANGES, ch)
}

/// Returns true iff `ch` is an emoji component (Fitzpatrick skin tone, regional indicator, ZWJ, VS16).
#[inline]
pub const fn is_emoji_component(ch: i32) -> bool {
    (ch >= 0x1F3FB && ch <= 0x1F3FF)
        || (ch >= 0x1F1E6 && ch <= 0x1F1FF)
        || ch == 0x200D
        || ch == 0xFE0F
}

/// Returns true iff `ch` is an emoji modifier (Fitzpatrick skin tone `U+1F3FB..=U+1F3FF`).
#[inline]
pub const fn is_emoji_modifier(ch: i32) -> bool {
    ch >= 0x1F3FB && ch <= 0x1F3FF
}

/// Returns true iff `ch` is an emoji modifier base (`is_emoji(ch) && !is_emoji_modifier(ch)`).
#[inline]
pub fn is_emoji_modifier_base(ch: i32) -> bool {
    is_emoji(ch) && !is_emoji_modifier(ch)
}

/// Returns true iff `ch` is a regional indicator symbol (`U+1F1E6..=U+1F1FF`).
#[inline]
pub const fn is_regional_indicator(ch: i32) -> bool {
    ch >= 0x1F1E6 && ch <= 0x1F1FF
}

/// Returns true iff `ch` falls within the hardcoded ideographic blocks.
#[inline]
pub fn is_ideographic(ch: i32) -> bool {
    in_sorted_ranges(IDEOGRAPHIC_RANGES, ch)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_are_strictly_sorted_and_disjoint() {
        for table in [
            CONTROL_RANGES,
            DEFAULT_IGNORABLE_RANGES,
            EMOJI_RANGES,
            IDEOGRAPHIC_RANGES,
        ] {
            for w in table.windows(2) {
                assert!(w[0].0 <= w[0].1);
                assert!(w[0].1 < w[1].0, "ranges not sorted/disjoint: {:?} vs {:?}", w[0], w[1]);
            }
            if let Some(last) = table.last() {
                assert!(last.0 <= last.1);
            }
        }
        for slice in [WHITESPACES, SPACES] {
            for w in slice.windows(2) {
                assert!(w[0] < w[1], "values not strictly sorted: {} vs {}", w[0], w[1]);
            }
        }
    }

    #[test]
    fn control_properties_match_skia_test() {
        for &c in &[
            0x00, 0x1F, 0x7F, 0x9F, 0x00AD, 0x0600, 0x061C, 0x180E, 0x200B, 0x200D, 0x2028,
            0x2029, 0x202E, 0x2060, 0x2066, 0xFEFF, 0xFFF9, 0xE0001, 0xE0020, 0xE007F,
        ] {
            assert!(is_control(c), "expected control for U+{:04X}", c);
        }
        for &c in &[-1, 0xE0100, 0xE0101, 0xE0120, 'A' as i32, ' ' as i32] {
            assert!(!is_control(c), "expected non-control for {}", c);
        }
    }

    #[test]
    fn space_and_whitespace_match_skia_test() {
        for &c in &[
            ' ' as i32,
            '\t' as i32,
            '\n' as i32,
            0x001C,
            0x001F,
            0x00A0,
            0x202F,
            0x3000,
        ] {
            assert!(is_space(c), "expected space for U+{:04X}", c);
        }
        assert!(!is_space(0x200B));
        assert!(!is_space('A' as i32));
        assert!(!is_space(-1));

        for &c in &[' ' as i32, '\t' as i32, '\n' as i32, 0x001C, 0x001F, 0x3000] {
            assert!(is_whitespace(c), "expected whitespace for U+{:04X}", c);
        }
        for &c in &[0x00A0, 0x2007, 0x200B, 0x202F, 0x0085, 'A' as i32, -1] {
            assert!(!is_whitespace(c), "expected non-whitespace for {}", c);
        }
    }

    #[test]
    fn hard_break_and_tabulation() {
        assert!(is_tabulation('\t' as i32));
        assert!(!is_tabulation(' ' as i32));

        for &c in &['\n' as i32, 0x0B, 0x0C, 0x2028, 0x2029] {
            assert!(is_hard_break(c));
        }
        for &c in &['\r' as i32, 0x0085, ' ' as i32, 'A' as i32] {
            assert!(!is_hard_break(c));
        }
    }

    #[test]
    fn default_ignorable_matches_skia_test() {
        for &c in &[
            0x00AD, 0x034F, 0x061C, 0x115F, 0x1160, 0x17B4, 0x17B5, 0x180B, 0x180E, 0x180F,
            0x200B, 0x200C, 0x200D, 0x200E, 0x200F, 0x202A, 0x202E, 0x2060, 0x2066, 0x2069,
            0x206F, 0x3164, 0xFE00, 0xFE0F, 0xFEFF, 0xFFA0, 0xFFF0, 0xFFF8, 0x1BCA0, 0x1D173,
            0xE0000, 0xE0001, 0xE0FFF,
        ] {
            assert!(is_default_ignorable(c), "expected ignorable for U+{:04X}", c);
        }
        for &c in &[
            'A' as i32,
            ' ' as i32,
            '\n' as i32,
            0x00A0,
            0x200A,
            0x2010,
            -1,
        ] {
            assert!(!is_default_ignorable(c), "expected non-ignorable for {}", c);
        }
    }

    #[test]
    fn emoji_and_ideographic_properties() {
        for c in ['#', '*', '0', '5', '9', '😄', '😁', '😆', '😅', '😂', '🤣'] {
            assert!(is_emoji(c as i32), "expected emoji for {:?}", c);
        }
        for c in ['満', '毎', '行', '昼', '本', '可'] {
            assert!(!is_emoji(c as i32));
            assert!(is_ideographic(c as i32));
        }
        // Inclusive ideographic block upper bounds
        for &c in &[0x11FF, 0xA4CF, 0xD7AF, 0x2FFFF] {
            assert!(is_ideographic(c), "expected ideographic for U+{:04X}", c);
        }
        for &c in &[0x1200, 0x30000, 'A' as i32, -1] {
            assert!(!is_ideographic(c), "expected non-ideographic for {}", c);
        }
        // Emoji components/modifiers/regional indicators
        assert!(is_emoji_modifier(0x1F3FB));
        assert!(is_emoji_modifier(0x1F3FF));
        assert!(!is_emoji_modifier(0x1F600));
        assert!(is_emoji_modifier_base(0x1F600));
        assert!(!is_emoji_modifier_base(0x1F3FB));
        assert!(is_emoji_component(0x1F3FC));
        assert!(is_emoji_component(0x1F1E6));
        assert!(is_emoji_component(0x200D));
        assert!(is_emoji_component(0xFE0F));
        assert!(!is_emoji_component('A' as i32));
        assert!(is_regional_indicator(0x1F1E6));
        assert!(is_regional_indicator(0x1F1FF));
        assert!(!is_regional_indicator(0x1F1E5));
    }
}
