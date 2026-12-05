#![forbid(unsafe_code)]
//! Safe Rust implementation of Skia's `skunicode` module logic:
//! - UTF-8 / UTF-16 conversions & bidirectional index conversion tables (`utf`)
//! - Hardcoded Unicode character property tables (`hardcoded`)
//! - Bidi region extraction & UAX #9 L2 visual reordering (`bidi`)
//! - Break iterator cache management, break classification, and `computeCodeUnitFlags` (`breaks`)

pub mod bidi;
pub mod breaks;
pub mod hardcoded;
pub mod utf;

/// Bitmask constants matching `SkUnicode::CodeUnitFlags` in `modules/skunicode/include/SkUnicode.h`.
pub const CODE_UNIT_FLAG_NONE: u32 = 0x00;
pub const CODE_UNIT_FLAG_PART_OF_WHITE_SPACE_BREAK: u32 = 0x01;
pub const CODE_UNIT_FLAG_GRAPHEME_START: u32 = 0x02;
pub const CODE_UNIT_FLAG_SOFT_LINE_BREAK_BEFORE: u32 = 0x04;
pub const CODE_UNIT_FLAG_HARD_LINE_BREAK_BEFORE: u32 = 0x08;
pub const CODE_UNIT_FLAG_PART_OF_INTRA_WORD_BREAK: u32 = 0x10;
pub const CODE_UNIT_FLAG_CONTROL: u32 = 0x20;
pub const CODE_UNIT_FLAG_TABULATION: u32 = 0x40;
pub const CODE_UNIT_FLAG_GLYPH_CLUSTER_START: u32 = 0x80;
pub const CODE_UNIT_FLAG_IDEOGRAPHIC: u32 = 0x100;
pub const CODE_UNIT_FLAG_EMOJI: u32 = 0x200;
pub const CODE_UNIT_FLAG_WORD_BREAK: u32 = 0x400;
pub const CODE_UNIT_FLAG_SENTENCE_BREAK: u32 = 0x800;
pub const CODE_UNIT_FLAG_DEFAULT_IGNORABLE: u32 = 0x1000;

/// Mirrors `SkUnicode::TextDirection` and `SkBidiIterator::Direction`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(i32)]
pub enum TextDirection {
    Ltr = 0,
    Rtl = 1,
}

impl TextDirection {
    #[inline]
    pub const fn from_i32(v: i32) -> Self {
        if v == 1 {
            Self::Rtl
        } else {
            Self::Ltr
        }
    }
}

/// Mirrors `SkUnicode::BreakType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(i32)]
pub enum BreakType {
    Words = 0,
    Graphemes = 1,
    Lines = 2,
    Sentences = 3,
}

impl BreakType {
    #[inline]
    pub const fn from_i32(v: i32) -> Self {
        match v {
            0 => Self::Words,
            1 => Self::Graphemes,
            2 => Self::Lines,
            3 => Self::Sentences,
            _ => Self::Graphemes,
        }
    }
}

/// Mirrors `SkUnicode::LineBreakType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(i32)]
pub enum LineBreakType {
    SoftLineBreak = 0,
    HardLineBreak = 100,
}

#[inline]
pub const fn has_tabulation_flag(flags: u32) -> bool {
    (flags & CODE_UNIT_FLAG_TABULATION) == CODE_UNIT_FLAG_TABULATION
}

#[inline]
pub const fn has_hard_line_break_flag(flags: u32) -> bool {
    (flags & CODE_UNIT_FLAG_HARD_LINE_BREAK_BEFORE) == CODE_UNIT_FLAG_HARD_LINE_BREAK_BEFORE
}

#[inline]
pub const fn has_soft_line_break_flag(flags: u32) -> bool {
    (flags & CODE_UNIT_FLAG_SOFT_LINE_BREAK_BEFORE) == CODE_UNIT_FLAG_SOFT_LINE_BREAK_BEFORE
}

#[inline]
pub const fn has_grapheme_start_flag(flags: u32) -> bool {
    (flags & CODE_UNIT_FLAG_GRAPHEME_START) == CODE_UNIT_FLAG_GRAPHEME_START
}

#[inline]
pub const fn has_control_flag(flags: u32) -> bool {
    (flags & CODE_UNIT_FLAG_CONTROL) == CODE_UNIT_FLAG_CONTROL
}

#[inline]
pub const fn has_part_of_white_space_break_flag(flags: u32) -> bool {
    (flags & CODE_UNIT_FLAG_PART_OF_WHITE_SPACE_BREAK) == CODE_UNIT_FLAG_PART_OF_WHITE_SPACE_BREAK
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_unit_flag_helpers() {
        assert!(has_tabulation_flag(CODE_UNIT_FLAG_TABULATION));
        assert!(!has_tabulation_flag(CODE_UNIT_FLAG_NONE));

        assert!(has_hard_line_break_flag(CODE_UNIT_FLAG_HARD_LINE_BREAK_BEFORE));
        assert!(!has_hard_line_break_flag(CODE_UNIT_FLAG_SOFT_LINE_BREAK_BEFORE));

        assert!(has_soft_line_break_flag(CODE_UNIT_FLAG_SOFT_LINE_BREAK_BEFORE));
        assert!(!has_soft_line_break_flag(CODE_UNIT_FLAG_HARD_LINE_BREAK_BEFORE));

        assert!(has_grapheme_start_flag(CODE_UNIT_FLAG_GRAPHEME_START));
        assert!(!has_grapheme_start_flag(CODE_UNIT_FLAG_CONTROL));

        assert!(has_control_flag(CODE_UNIT_FLAG_CONTROL));
        assert!(!has_control_flag(CODE_UNIT_FLAG_GRAPHEME_START));

        assert!(has_part_of_white_space_break_flag(
            CODE_UNIT_FLAG_PART_OF_WHITE_SPACE_BREAK
        ));
        assert!(!has_part_of_white_space_break_flag(
            CODE_UNIT_FLAG_PART_OF_INTRA_WORD_BREAK
        ));

        let combined = CODE_UNIT_FLAG_TABULATION
            | CODE_UNIT_FLAG_HARD_LINE_BREAK_BEFORE
            | CODE_UNIT_FLAG_SOFT_LINE_BREAK_BEFORE
            | CODE_UNIT_FLAG_GRAPHEME_START
            | CODE_UNIT_FLAG_CONTROL
            | CODE_UNIT_FLAG_PART_OF_WHITE_SPACE_BREAK;
        assert!(has_tabulation_flag(combined));
        assert!(has_hard_line_break_flag(combined));
        assert!(has_soft_line_break_flag(combined));
        assert!(has_grapheme_start_flag(combined));
        assert!(has_control_flag(combined));
        assert!(has_part_of_white_space_break_flag(combined));
    }
}
