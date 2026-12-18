//! Apple CoreFoundation Unicode backend logic: break iterator state machine,
//! clamped UTF-16 -> UTF-8 mapper, UAX #29 GB3 CRLF grapheme coalescing,
//! and code-unit flag assembly (`modules/skunicode/src/SkUnicode_apple.cpp`).

/// `SkUnicode::CodeUnitFlags` bit values (matches `modules/skunicode/include/SkUnicode.h`).
pub const CODE_UNIT_NO_FLAG: u32 = 0x00;
pub const CODE_UNIT_PART_OF_WHITE_SPACE_BREAK: u32 = 0x01;
pub const CODE_UNIT_GRAPHEME_START: u32 = 0x02;
pub const CODE_UNIT_SOFT_LINE_BREAK_BEFORE: u32 = 0x04;
pub const CODE_UNIT_HARD_LINE_BREAK_BEFORE: u32 = 0x08;
pub const CODE_UNIT_PART_OF_INTRA_WORD_BREAK: u32 = 0x10;
pub const CODE_UNIT_CONTROL: u32 = 0x20;
pub const CODE_UNIT_TABULATION: u32 = 0x40;
pub const CODE_UNIT_IDEOGRAPHIC: u32 = 0x100;
pub const CODE_UNIT_DEFAULT_IGNORABLE: u32 = 0x1000;

/// Rust-owned state machine backing `SkBreakIterator_apple`.
#[derive(Debug, Default, Clone)]
pub struct AppleBreakIteratorState {
    breaks: Vec<i32>,
    statuses: Vec<i32>,
    index: i32,
}

impl AppleBreakIteratorState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset(&mut self) {
        self.breaks.clear();
        self.statuses.clear();
        self.index = 0;
    }

    pub fn first(&mut self) -> i32 {
        if self.breaks.is_empty() {
            0
        } else {
            self.index = 0;
            self.breaks[0]
        }
    }

    pub fn current(&self) -> i32 {
        if self.breaks.is_empty() {
            0
        } else {
            self.breaks[self.index as usize]
        }
    }

    pub fn next(&mut self) -> i32 {
        if (self.index + 1) < self.breaks.len() as i32 {
            self.index += 1;
            self.breaks[self.index as usize]
        } else {
            self.index = self.breaks.len() as i32;
            -1
        }
    }

    pub fn status(&self) -> i32 {
        if self.index >= 0 && (self.index as usize) < self.statuses.len() {
            self.statuses[self.index as usize]
        } else {
            0
        }
    }

    pub fn is_done(&self) -> bool {
        self.index >= self.breaks.len() as i32
    }

    /// Maintain strictly increasing break positions, deduplicating overlapping boundaries.
    pub fn add_break(&mut self, pos: i32, status: i32) {
        if self.breaks.last().map_or(true, |&last| last < pos) {
            self.breaks.push(pos);
            self.statuses.push(status);
        }
    }

    /// Upgrade an existing soft break at `pos` to include `kHardLineBreakBefore`,
    /// or insert a new sorted break carrying both hard and soft line-break flags.
    pub fn add_hard_break(&mut self, pos: i32) {
        match self.breaks.binary_search(&pos) {
            Ok(idx) => {
                self.statuses[idx] |= CODE_UNIT_HARD_LINE_BREAK_BEFORE as i32;
            }
            Err(idx) => {
                self.breaks.insert(idx, pos);
                self.statuses.insert(
                    idx,
                    (CODE_UNIT_HARD_LINE_BREAK_BEFORE | CODE_UNIT_SOFT_LINE_BREAK_BEFORE) as i32,
                );
            }
        }
    }

    pub fn len(&self) -> usize {
        self.breaks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.breaks.is_empty()
    }
}

/// Clamped UTF-16 code unit -> UTF-8 byte offset mapper (`Utf16ToUtf8Mapper` in `SkUnicode_apple.cpp`).
#[derive(Debug, Default, Clone)]
pub struct ClampedUtf16ToUtf8Mapper {
    u16_to_u8: Vec<usize>,
    utf8_units: usize,
}

impl ClampedUtf16ToUtf8Mapper {
    pub fn from_utf8(utf8: &[u8]) -> Self {
        let mut u16_to_u8 = Vec::with_capacity(utf8.len().saturating_add(1));
        let mut i = 0usize;
        while i < utf8.len() {
            let b = utf8[i];
            let (cp_len, u16_units) = if b < 0x80 {
                (1usize, 1usize)
            } else if (b & 0xE0) == 0xC0 {
                (2, 1)
            } else if (b & 0xF0) == 0xE0 {
                (3, 1)
            } else if (b & 0xF8) == 0xF0 {
                (4, 2)
            } else {
                (1, 1)
            };
            for _ in 0..u16_units {
                u16_to_u8.push(i);
            }
            i = (i + cp_len).min(utf8.len());
        }
        u16_to_u8.push(utf8.len());
        Self {
            u16_to_u8,
            utf8_units: utf8.len(),
        }
    }

    /// Map a UTF-16 `CFIndex` to a clamped UTF-8 byte offset in `[0, utf8_units]`.
    pub fn map(&self, pos16: isize) -> usize {
        if pos16 <= 0 {
            return 0;
        }
        let idx = pos16 as usize;
        if idx < self.u16_to_u8.len() {
            self.u16_to_u8[idx]
        } else {
            self.utf8_units
        }
    }
}

/// Compute the maximum tokenizer loop guard (`2 * len16 + 2`).
pub fn tokenizer_max_steps(len16: isize) -> isize {
    len16.saturating_mul(2).saturating_add(2)
}

/// Advance a grapheme cluster scan across UTF-16 `idx`, guaranteeing forward progress
/// and coalescing CRLF (`\r\n`) per UAX #29 GB3.
pub fn advance_grapheme_index(
    idx: isize,
    range_loc: isize,
    range_len: isize,
    len16: isize,
    char_at_idx: u16,
    char_at_next: u16,
) -> isize {
    let mut next = (idx + 1).max(range_loc + range_len.max(1));
    if next < len16 && char_at_idx == b'\r' as u16 && char_at_next == b'\n' as u16 {
        next += 1;
    }
    next
}

/// Combine per-codepoint Unicode property booleans into `SkUnicode::CodeUnitFlags`
/// (`applyCodepointFlags` in `SkUnicode_apple.cpp`).
pub fn combine_codepoint_flags(
    is_space: bool,
    is_whitespace: bool,
    is_control: bool,
    is_ideographic: bool,
    is_default_ignorable: bool,
) -> u32 {
    let mut flags = CODE_UNIT_NO_FLAG;
    if is_space {
        flags |= CODE_UNIT_PART_OF_INTRA_WORD_BREAK;
    }
    if is_whitespace {
        flags |= CODE_UNIT_PART_OF_WHITE_SPACE_BREAK;
    }
    if is_control {
        flags |= CODE_UNIT_CONTROL;
    }
    if is_ideographic {
        flags |= CODE_UNIT_IDEOGRAPHIC;
    }
    if is_default_ignorable {
        flags |= CODE_UNIT_DEFAULT_IGNORABLE;
    }
    flags
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn break_iterator_dedup_and_hard_break_insertion() {
        let mut it = AppleBreakIteratorState::new();
        it.add_break(0, CODE_UNIT_SOFT_LINE_BREAK_BEFORE as i32);
        it.add_break(0, CODE_UNIT_SOFT_LINE_BREAK_BEFORE as i32); // deduped
        it.add_break(5, CODE_UNIT_SOFT_LINE_BREAK_BEFORE as i32);
        it.add_break(10, CODE_UNIT_SOFT_LINE_BREAK_BEFORE as i32);

        // Upgrade existing position 5 and insert missing position 7.
        it.add_hard_break(5);
        it.add_hard_break(7);

        assert_eq!(it.first(), 0);
        assert_eq!(it.status(), CODE_UNIT_SOFT_LINE_BREAK_BEFORE as i32);
        assert!(!it.is_done());

        assert_eq!(it.next(), 5);
        assert_eq!(
            it.status(),
            (CODE_UNIT_SOFT_LINE_BREAK_BEFORE | CODE_UNIT_HARD_LINE_BREAK_BEFORE) as i32
        );

        assert_eq!(it.next(), 7);
        assert_eq!(
            it.status(),
            (CODE_UNIT_SOFT_LINE_BREAK_BEFORE | CODE_UNIT_HARD_LINE_BREAK_BEFORE) as i32
        );

        assert_eq!(it.next(), 10);
        assert_eq!(it.next(), -1);
        assert!(it.is_done());
        assert_eq!(it.status(), 0);
    }

    #[test]
    fn clamped_mapper_and_grapheme_crlf_coalescing() {
        let mapper = ClampedUtf16ToUtf8Mapper::from_utf8("Hi😀!".as_bytes());
        assert_eq!(mapper.map(-1), 0);
        assert_eq!(mapper.map(0), 0);
        assert_eq!(mapper.map(1), 1);
        assert_eq!(mapper.map(2), 2);
        assert_eq!(mapper.map(3), 2); // low surrogate maps to start of emoji
        assert_eq!(mapper.map(4), 6); // '!'
        assert_eq!(mapper.map(5), 7); // end
        assert_eq!(mapper.map(99), 7); // clamped

        // CRLF coalescing: "\r\n" at idx 0..2 with len16=2
        assert_eq!(
            advance_grapheme_index(0, 0, 1, 2, b'\r' as u16, b'\n' as u16),
            2
        );
        // Zero-length range still makes forward progress.
        assert_eq!(advance_grapheme_index(3, 3, 0, 10, b'a' as u16, b'b' as u16), 4);
    }

    #[test]
    fn codepoint_flag_combination() {
        let flags = combine_codepoint_flags(true, true, false, true, true);
        assert_eq!(
            flags,
            CODE_UNIT_PART_OF_INTRA_WORD_BREAK
                | CODE_UNIT_PART_OF_WHITE_SPACE_BREAK
                | CODE_UNIT_IDEOGRAPHIC
                | CODE_UNIT_DEFAULT_IGNORABLE
        );
    }
}
