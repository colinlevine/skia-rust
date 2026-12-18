//! Optional SkUnicode backend logic:
//! - `SkUnicode_bidi.cpp` (UTF-16 hardcoded code-unit flags)
//! - `SkUnicode_client.cpp` (pre-supplied line/grapheme breaks, UTF-8/UTF-16 flags, break iterator)
//! - `SkUnicode_icu4x.cpp` (hard-break property check, bidi region extraction & lookup, character flags)
//! - `SkUnicode_icu_runtime.cpp` (ICU symbol version probing 44..=100 & pinning)
//! - `SkUnicode_libgrapheme.cpp` (UTF-8->UTF-16 offset map, continuation-byte hard-break check,
//!   word-break state machine, break iterator state)
//! - `SkBidiFactory_icu_subset.cpp` (reorder guard)

use std::collections::HashMap;

/// Hardcoded Unicode character property tables matching
/// `modules/skunicode/src/SkUnicode_hardcoded.cpp`.
pub mod hardcoded {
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

    const WHITESPACES: &[i32] = &[
        0x0009, 0x000A, 0x000B, 0x000C, 0x000D, 0x001C, 0x001D, 0x001E, 0x001F, 0x0020, 0x1680,
        0x2000, 0x2001, 0x2002, 0x2003, 0x2004, 0x2005, 0x2006, 0x2008, 0x2009, 0x200A, 0x2028,
        0x2029, 0x205F, 0x3000,
    ];

    const SPACES: &[i32] = &[
        0x0009, 0x000A, 0x000B, 0x000C, 0x000D, 0x001C, 0x001D, 0x001E, 0x001F, 0x0020, 0x0085,
        0x00A0, 0x1680, 0x2000, 0x2001, 0x2002, 0x2003, 0x2004, 0x2005, 0x2006, 0x2007, 0x2008,
        0x2009, 0x200A, 0x2028, 0x2029, 0x202F, 0x205F, 0x3000,
    ];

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

    const IDEOGRAPHIC_RANGES: &[(i32, i32)] = &[
        (4352, 4607),
        (11904, 42191),
        (43072, 43135),
        (44032, 55215),
        (63744, 64255),
        (65072, 65103),
        (65381, 65500),
        (131072, 196607),
    ];

    #[inline]
    fn in_sorted_ranges(ranges: &[(i32, i32)], ch: i32) -> bool {
        let idx = ranges.partition_point(|&(_, end)| end < ch);
        idx < ranges.len() && ch >= ranges[idx].0
    }

    #[inline]
    pub fn is_control(ch: i32) -> bool {
        in_sorted_ranges(CONTROL_RANGES, ch)
    }

    #[inline]
    pub fn is_whitespace(ch: i32) -> bool {
        WHITESPACES.binary_search(&ch).is_ok()
    }

    #[inline]
    pub fn is_space(ch: i32) -> bool {
        SPACES.binary_search(&ch).is_ok()
    }

    #[inline]
    pub const fn is_tabulation(ch: i32) -> bool {
        ch == ('\t' as i32)
    }

    #[inline]
    pub const fn is_hard_break(ch: i32) -> bool {
        matches!(ch, 0x000A | 0x000B | 0x000C | 0x2028 | 0x2029)
    }

    #[inline]
    pub fn is_default_ignorable(ch: i32) -> bool {
        in_sorted_ranges(DEFAULT_IGNORABLE_RANGES, ch)
    }

    #[inline]
    pub fn is_ideographic(ch: i32) -> bool {
        in_sorted_ranges(IDEOGRAPHIC_RANGES, ch)
    }
}

/// `SkUnicode::CodeUnitFlags` bitmask constants matching `modules/skunicode/include/SkUnicode.h`.
pub mod code_unit_flags {
    pub const NONE: u32 = 0x00;
    pub const PART_OF_WHITESPACE_BREAK: u32 = 0x01;
    pub const GRAPHEME_START: u32 = 0x02;
    pub const SOFT_LINE_BREAK_BEFORE: u32 = 0x04;
    pub const HARD_LINE_BREAK_BEFORE: u32 = 0x08;
    pub const PART_OF_INTRA_WORD_BREAK: u32 = 0x10;
    pub const CONTROL: u32 = 0x20;
    pub const TABULATION: u32 = 0x40;
    pub const IDEOGRAPHIC: u32 = 0x100;
    pub const DEFAULT_IGNORABLE: u32 = 0x1000;
}

/// Decodes one UTF-8 scalar from `bytes` starting at `*pos`, matching `SkUTF::NextUTF8`
/// (returning `-1` on invalid sequence and advancing by at least 1 byte).
pub fn next_utf8(bytes: &[u8], pos: &mut usize) -> i32 {
    if *pos >= bytes.len() {
        return -1;
    }
    let b0 = bytes[*pos];
    if b0 < 0x80 {
        *pos += 1;
        return b0 as i32;
    }
    let (expected_len, min_cp, mut cp) = if (b0 & 0xE0) == 0xC0 {
        (2usize, 0x80u32, (b0 & 0x1F) as u32)
    } else if (b0 & 0xF0) == 0xE0 {
        (3usize, 0x800u32, (b0 & 0x0F) as u32)
    } else if (b0 & 0xF8) == 0xF0 {
        (4usize, 0x10000u32, (b0 & 0x07) as u32)
    } else {
        *pos += 1;
        return -1;
    };

    if *pos + expected_len > bytes.len() {
        *pos += 1;
        return -1;
    }
    for i in 1..expected_len {
        let bx = bytes[*pos + i];
        if (bx & 0xC0) != 0x80 {
            *pos += 1;
            return -1;
        }
        cp = (cp << 6) | ((bx & 0x3F) as u32);
    }
    if cp < min_cp || cp > 0x10_FFFF || (0xD800..=0xDFFF).contains(&cp) {
        *pos += 1;
        return -1;
    }
    *pos += expected_len;
    cp as i32
}

/// Hardcoded per-codepoint flags matching `CodePointFlags` in `SkUnicode_client.cpp` / `SkUnicode_bidi.cpp`.
pub fn hardcoded_codepoint_flags(unichar: i32) -> u32 {
    let mut flags = code_unit_flags::NONE;
    if hardcoded::is_space(unichar) {
        flags |= code_unit_flags::PART_OF_INTRA_WORD_BREAK;
    }
    if hardcoded::is_whitespace(unichar) {
        flags |= code_unit_flags::PART_OF_WHITESPACE_BREAK;
    }
    if hardcoded::is_control(unichar) {
        flags |= code_unit_flags::CONTROL;
    }
    if hardcoded::is_ideographic(unichar) {
        flags |= code_unit_flags::IDEOGRAPHIC;
    }
    if hardcoded::is_default_ignorable(unichar) {
        flags |= code_unit_flags::DEFAULT_IGNORABLE;
    }
    flags
}

// ============================================================================
// 1. SkUnicode_bidi & SkUnicode_client
// ============================================================================

/// A line break position + hard/soft flag matching `SkUnicode::LineBreakBefore`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClientLineBreak {
    pub pos: usize,
    pub is_hard: bool,
}

/// Computes `CodeUnitFlags` for UTF-16 text using hardcoded character properties
/// (`SkUnicode_bidi::computeCodeUnitFlags(char16_t*)`).
pub fn compute_utf16_flags_hardcoded(utf16: &[u16]) -> Vec<u32> {
    let mut out = vec![code_unit_flags::NONE; utf16.len() + 1];
    for (i, &cu) in utf16.iter().enumerate() {
        out[i] |= hardcoded_codepoint_flags(cu as i32);
    }
    out
}

/// Computes `CodeUnitFlags` for UTF-8 text in `SkUnicode_client`, applying precomputed
/// line/grapheme breaks, hardcoded properties, and optional tab -> space replacement.
pub fn compute_utf8_flags_client(
    utf8: &mut [u8],
    replace_tabs: bool,
    line_breaks: &[ClientLineBreak],
    grapheme_breaks: &[usize],
) -> Vec<u32> {
    let mut out = vec![code_unit_flags::NONE; utf8.len() + 1];
    for lb in line_breaks {
        if lb.pos < out.len() {
            out[lb.pos] |= if lb.is_hard {
                code_unit_flags::HARD_LINE_BREAK_BEFORE
            } else {
                code_unit_flags::SOFT_LINE_BREAK_BEFORE
            };
        }
    }
    for &g in grapheme_breaks {
        if g < out.len() {
            out[g] |= code_unit_flags::GRAPHEME_START;
        }
    }
    let mut pos = 0usize;
    let len = utf8.len();
    while pos < len {
        let before = pos;
        let mut ch = next_utf8(utf8, &mut pos);
        if ch < 0 {
            ch = 0xFFFD;
        }
        let after = pos;
        if replace_tabs && hardcoded::is_tabulation(ch) {
            out[before] |= code_unit_flags::TABULATION;
            ch = b' ' as i32;
            utf8[before] = b' ';
        }
        let flags = hardcoded_codepoint_flags(ch);
        for slot in &mut out[before..after] {
            *slot |= flags;
        }
    }
    out
}

/// Computes `CodeUnitFlags` for UTF-16 text in `SkUnicode_client`.
pub fn compute_utf16_flags_client(
    utf16: &[u16],
    line_breaks: &[ClientLineBreak],
    grapheme_breaks: &[usize],
) -> Vec<u32> {
    let mut out = vec![code_unit_flags::NONE; utf16.len() + 1];
    for lb in line_breaks {
        if lb.pos < out.len() {
            out[lb.pos] |= if lb.is_hard {
                code_unit_flags::HARD_LINE_BREAK_BEFORE
            } else {
                code_unit_flags::SOFT_LINE_BREAK_BEFORE
            };
        }
    }
    for &g in grapheme_breaks {
        if g < out.len() {
            out[g] |= code_unit_flags::GRAPHEME_START;
        }
    }
    for (i, &cu) in utf16.iter().enumerate() {
        out[i] |= hardcoded_codepoint_flags(cu as i32);
    }
    out
}

/// State machine for `SkBreakIterator_client`.
#[derive(Debug, Clone)]
pub struct ClientBreakIteratorState {
    line_breaks: Vec<ClientLineBreak>,
    start: usize,
    end: usize,
    last_result: usize,
}

impl ClientBreakIteratorState {
    pub fn new(line_breaks: Vec<ClientLineBreak>) -> Self {
        Self {
            line_breaks,
            start: 0,
            end: 0,
            last_result: 0,
        }
    }

    pub fn set_range(&mut self, start: usize, len: usize) {
        self.start = start;
        self.end = start.saturating_add(len);
        self.last_result = 0;
    }

    pub fn first(&mut self) -> i32 {
        self.last_result = 0;
        self.line_breaks
            .get(self.start)
            .map(|lb| lb.pos as i32)
            .unwrap_or(-1)
    }

    pub fn current(&self) -> i32 {
        self.line_breaks
            .get(self.start + self.last_result)
            .map(|lb| lb.pos as i32)
            .unwrap_or(-1)
    }

    pub fn next(&self) -> i32 {
        self.line_breaks
            .get(self.start + self.last_result + 1)
            .map(|lb| lb.pos as i32)
            .unwrap_or(-1)
    }

    pub fn status(&self) -> i32 {
        let is_hard = self
            .line_breaks
            .get(self.start + self.last_result)
            .map(|lb| lb.is_hard)
            .unwrap_or(false);
        if is_hard {
            code_unit_flags::HARD_LINE_BREAK_BEFORE as i32
        } else {
            code_unit_flags::SOFT_LINE_BREAK_BEFORE as i32
        }
    }

    pub fn is_done(&self) -> bool {
        self.start + self.last_result == self.end
    }
}

// ============================================================================
// 2. SkUnicode_icu4x
// ============================================================================

/// Returns true iff an ICU4X `Line_Break` property value represents a mandatory hard break
/// (`MandatoryBreak=6, CarriageReturn=10, LineFeed=17, NextLine=29`).
pub const fn icu4x_is_hard_break_prop(line_break_val: u8) -> bool {
    matches!(line_break_val, 6 | 10 | 17 | 29)
}

/// Bidi region matching `SkUnicode::BidiRegion`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BidiRegion {
    pub start: usize,
    pub end: usize,
    pub level: u8,
}

/// Coalesces per-unit bidi levels into contiguous [`BidiRegion`] spans.
pub fn icu4x_extract_bidi_regions(levels: &[u8]) -> Vec<BidiRegion> {
    if levels.is_empty() {
        return Vec::new();
    }
    let mut regions = Vec::new();
    let mut current = levels[0];
    let mut start = 0usize;
    for (i, &lvl) in levels.iter().enumerate().skip(1) {
        if lvl != current {
            regions.push(BidiRegion {
                start,
                end: i,
                level: current,
            });
            current = lvl;
            start = i;
        }
    }
    regions.push(BidiRegion {
        start,
        end: levels.len(),
        level: current,
    });
    regions
}

/// Looks up the bidi level at `pos` inside sorted [`BidiRegion`]s, matching `SkBidiIterator_icu4x`.
pub fn icu4x_bidi_level_at(regions: &[BidiRegion], pos: usize) -> u8 {
    let idx = regions.partition_point(|r| r.start <= pos && r.end <= pos);
    regions
        .get(idx)
        .or_else(|| regions.last())
        .map(|r| r.level)
        .unwrap_or(0)
}

/// Computes character-level `CodeUnitFlags` for ICU4X given per-codepoint property callbacks.
pub fn icu4x_mark_characters_with<F>(
    utf8: &mut [u8],
    replace_tabs: bool,
    out_flags: &mut [u32],
    mut classify: F,
) where
    F: FnMut(i32) -> (bool, bool, bool, bool),
{
    let len = utf8.len();
    let mut pos = 0usize;
    while pos < len {
        let before = pos;
        let mut ch = next_utf8(utf8, &mut pos);
        if ch < 0 {
            ch = 0xFFFD;
        }
        let after = pos;
        if replace_tabs && hardcoded::is_tabulation(ch) {
            if before < out_flags.len() {
                out_flags[before] |= code_unit_flags::TABULATION;
            }
            ch = b' ' as i32;
            utf8[before] = b' ';
        }
        let (is_hard_break, is_space_raw, is_whitespace_raw, is_control) = classify(ch);
        let is_space = is_space_raw || is_hard_break;
        let is_whitespace = is_whitespace_raw || is_hard_break;
        let is_default_ignorable = hardcoded::is_default_ignorable(ch);
        let mut bits = 0u32;
        if is_space {
            bits |= code_unit_flags::PART_OF_INTRA_WORD_BREAK;
        }
        if is_whitespace {
            bits |= code_unit_flags::PART_OF_WHITESPACE_BREAK;
        }
        if is_control {
            bits |= code_unit_flags::CONTROL;
        }
        if is_default_ignorable {
            bits |= code_unit_flags::DEFAULT_IGNORABLE;
        }
        let end = after.min(out_flags.len());
        for slot in &mut out_flags[before..end] {
            *slot |= bits;
        }
    }
}

// ============================================================================
// 3. SkUnicode_libgrapheme
// ============================================================================

/// Builds the UTF-8 byte offset -> UTF-16 code unit offset table matching
/// `SkUnicode_libgrapheme::getUtf8To16Mapping`. Returns `None` on invalid UTF-8.
pub fn utf8_to_utf16_offset_map(utf8: &[u8]) -> Option<HashMap<usize, usize>> {
    let mut map = HashMap::with_capacity(utf8.len() + 1);
    let mut pos = 0usize;
    let mut utf16_units = 0usize;
    while pos < utf8.len() {
        map.insert(pos, utf16_units);
        let cp = next_utf8(utf8, &mut pos);
        if cp < 0 {
            return None;
        }
        utf16_units += if cp > 0xFFFF { 2 } else { 1 };
    }
    map.insert(utf8.len(), utf16_units);
    Some(map)
}

/// Checks whether the final UTF-8 codepoint in `utf8[segment_start..line_break_end]`
/// is a hard line break, stepping backward over UTF-8 continuation bytes (`0x80..=0xBF`).
pub fn libgrapheme_segment_ends_with_hard_break(
    utf8: &[u8],
    segment_start: usize,
    line_break_end: usize,
) -> bool {
    if line_break_end == 0 || line_break_end > utf8.len() || segment_start >= line_break_end {
        return false;
    }
    let mut last_start = line_break_end - 1;
    while last_start > segment_start && (utf8[last_start] & 0xC0) == 0x80 {
        last_start -= 1;
    }
    let mut p = last_start;
    let cp = next_utf8(&utf8[..line_break_end], &mut p);
    cp >= 0 && hardcoded::is_hard_break(cp)
}

/// Marks character-level flags for `SkUnicode_libgrapheme::computeCodeUnitFlags`
/// (with optional tab replacement).
pub fn libgrapheme_mark_characters(utf8: &mut [u8], replace_tabs: bool, out_flags: &mut [u32]) {
    let len = utf8.len();
    let mut pos = 0usize;
    while pos < len {
        let before = pos;
        let mut ch = next_utf8(utf8, &mut pos);
        if ch < 0 {
            ch = 0xFFFD;
        }
        let after = pos;
        if replace_tabs && hardcoded::is_tabulation(ch) {
            if before < out_flags.len() {
                out_flags[before] |= code_unit_flags::TABULATION;
            }
            ch = b' ' as i32;
            utf8[before] = b' ';
        }
        let mut bits = 0u32;
        if hardcoded::is_space(ch) {
            bits |= code_unit_flags::PART_OF_INTRA_WORD_BREAK;
        }
        if hardcoded::is_whitespace(ch) {
            bits |= code_unit_flags::PART_OF_WHITESPACE_BREAK;
        }
        if hardcoded::is_control(ch) {
            bits |= code_unit_flags::CONTROL;
        }
        if hardcoded::is_default_ignorable(ch) {
            bits |= code_unit_flags::DEFAULT_IGNORABLE;
        }
        let end = after.min(out_flags.len());
        for slot in &mut out_flags[before..end] {
            *slot |= bits;
        }
    }
}

/// Computes `SkUnicode_libgrapheme::getUtf8Words` positions from pre-extracted line-break offsets.
pub fn libgrapheme_compute_utf8_words(utf8: &[u8], line_break_offsets: &[usize]) -> Vec<usize> {
    let mut breaks = vec![code_unit_flags::NONE; utf8.len() + 1];
    breaks[0] = code_unit_flags::SOFT_LINE_BREAK_BEFORE;
    for &lb in line_break_offsets {
        if lb < breaks.len() {
            breaks[lb] = code_unit_flags::SOFT_LINE_BREAK_BEFORE;
        }
    }
    breaks[utf8.len()] = code_unit_flags::SOFT_LINE_BREAK_BEFORE;

    let mut pos = 0usize;
    while pos < utf8.len() {
        let idx = pos;
        let ch = next_utf8(utf8, &mut pos);
        if ch >= 0 {
            if hardcoded::is_whitespace(ch) {
                breaks[idx] = code_unit_flags::PART_OF_WHITESPACE_BREAK;
            } else if hardcoded::is_ideographic(ch) {
                breaks[idx] = code_unit_flags::IDEOGRAPHIC;
            }
        }
    }

    let mut results = Vec::new();
    let mut whitespaces = false;
    for (i, &b) in breaks.iter().enumerate() {
        if b == code_unit_flags::SOFT_LINE_BREAK_BEFORE || b == code_unit_flags::IDEOGRAPHIC {
            results.push(i);
            whitespaces = false;
        } else if b == code_unit_flags::PART_OF_WHITESPACE_BREAK {
            if !whitespaces {
                results.push(i);
            }
            whitespaces = true;
        } else {
            whitespaces = false;
        }
    }
    results
}

/// Break iterator state for `SkBreakIterator_libgrapheme`.
#[derive(Debug, Clone, Default)]
pub struct LibgraphemeBreakIteratorState {
    /// `(pos, is_hard)`, with trailing `(-1, true)` done sentinel.
    breaks: Vec<(i32, bool)>,
    index: usize,
}

impl LibgraphemeBreakIteratorState {
    pub const DONE: i32 = -1;

    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset_with_breaks(&mut self, break_positions: &[(usize, bool)]) {
        self.breaks.clear();
        self.breaks.push((0, true));
        for &(pos, is_hard) in break_positions {
            self.breaks.push((pos as i32, is_hard));
        }
        self.breaks.push((Self::DONE, true));
        self.index = 0;
    }

    pub fn first(&mut self) -> i32 {
        self.index = 0;
        self.breaks.first().map(|b| b.0).unwrap_or(Self::DONE)
    }

    pub fn current(&self) -> i32 {
        self.breaks
            .get(self.index)
            .map(|b| b.0)
            .unwrap_or(Self::DONE)
    }

    pub fn next(&mut self) -> i32 {
        if self.index + 1 < self.breaks.len() {
            self.index += 1;
        }
        self.current()
    }

    pub fn status(&self) -> i32 {
        let is_hard = self.breaks.get(self.index).map(|b| b.1).unwrap_or(false);
        if is_hard {
            code_unit_flags::HARD_LINE_BREAK_BEFORE as i32
        } else {
            code_unit_flags::SOFT_LINE_BREAK_BEFORE as i32
        }
    }

    pub fn is_done(&self) -> bool {
        self.current() == Self::DONE
    }
}

// ============================================================================
// 4. SkUnicode_icu_runtime (dlopen symbol version discovery & pinning)
// ============================================================================

/// Stateful ICU runtime symbol version resolver matching `SkLoadICULib` in
/// `SkUnicode_icu_runtime.cpp` (searches versions 44..=100, pins version on first hit).
#[derive(Debug, Clone)]
pub struct IcuRuntimeResolver {
    pinned_version: Option<i32>,
    all_required_resolved: bool,
}

impl Default for IcuRuntimeResolver {
    fn default() -> Self {
        Self::new()
    }
}

impl IcuRuntimeResolver {
    pub const MIN_VERSION: i32 = 44;
    pub const MAX_VERSION: i32 = 100;

    pub const fn new() -> Self {
        Self {
            pinned_version: None,
            all_required_resolved: true,
        }
    }

    pub const fn pinned_version(&self) -> Option<i32> {
        self.pinned_version
    }

    pub const fn all_required_resolved(&self) -> bool {
        self.all_required_resolved
    }

    /// Probes versioned symbol names `"{base_name}_{ver}"` via `probe_fn`.
    /// Pins the ICU version on the first successful resolution.
    pub fn resolve_symbol<T, F>(
        &mut self,
        base_name: &str,
        required: bool,
        mut probe_fn: F,
    ) -> Option<T>
    where
        F: FnMut(&str) -> Option<T>,
    {
        let (start_ver, end_ver) = match self.pinned_version {
            Some(v) => (v, v),
            None => (Self::MIN_VERSION, Self::MAX_VERSION),
        };
        let mut ver = start_ver;
        loop {
            let sym = format!("{}_{}", base_name, ver);
            if let Some(addr) = probe_fn(&sym) {
                self.pinned_version = Some(ver);
                return Some(addr);
            }
            if ver == end_ver {
                break;
            }
            ver += 1;
        }
        // Mirror upstream behavior: after failing an unpinned search, version stays at end_ver.
        if self.pinned_version.is_none() {
            self.pinned_version = Some(end_ver);
        }
        if required {
            self.all_required_resolved = false;
        }
        None
    }

    /// Validates that all required symbols and at least one of `ubrk_clone` / `ubrk_safeClone`
    /// were resolved.
    pub const fn is_complete(&self, has_ubrk_clone: bool, has_ubrk_safe_clone: bool) -> bool {
        self.all_required_resolved && (has_ubrk_clone || has_ubrk_safe_clone)
    }
}

// ============================================================================
// 5. SkBidiFactory_icu_subset
// ============================================================================

/// Validates arguments before invoking `ubidi_reorderVisual`.
pub const fn bidi_subset_should_reorder(levels_count: i32, has_run_levels: bool) -> bool {
    levels_count > 0 && has_run_levels
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf16_and_client_flags() {
        let utf16: Vec<u16> = "A \t中".encode_utf16().collect();
        let flags = compute_utf16_flags_hardcoded(&utf16);
        assert_eq!(flags.len(), utf16.len() + 1);
        assert_eq!(flags[0], 0);
        assert_ne!(flags[1] & code_unit_flags::PART_OF_WHITESPACE_BREAK, 0);
        assert_ne!(flags[2] & code_unit_flags::CONTROL, 0);
        assert_ne!(flags[3] & code_unit_flags::IDEOGRAPHIC, 0);

        let mut text = b"a\tb\nc".to_vec();
        let lbs = [ClientLineBreak {
            pos: 4,
            is_hard: true,
        }];
        let gbs = [0usize, 1, 2, 3, 4];
        let cflags = compute_utf8_flags_client(&mut text, true, &lbs, &gbs);
        assert_eq!(&text, b"a b\nc");
        assert_ne!(cflags[1] & code_unit_flags::TABULATION, 0);
        assert_ne!(cflags[4] & code_unit_flags::HARD_LINE_BREAK_BEFORE, 0);
        assert_ne!(cflags[0] & code_unit_flags::GRAPHEME_START, 0);
    }

    #[test]
    fn client_break_iterator_state() {
        let mut it = ClientBreakIteratorState::new(vec![
            ClientLineBreak {
                pos: 0,
                is_hard: false,
            },
            ClientLineBreak {
                pos: 5,
                is_hard: true,
            },
        ]);
        it.set_range(0, 1);
        assert_eq!(it.first(), 0);
        assert_eq!(it.current(), 0);
        assert_eq!(it.next(), 5);
        assert_eq!(it.status(), code_unit_flags::SOFT_LINE_BREAK_BEFORE as i32);
        assert!(!it.is_done());
    }

    #[test]
    fn icu4x_bidi_regions_and_hard_breaks() {
        assert!(icu4x_is_hard_break_prop(6));
        assert!(icu4x_is_hard_break_prop(17));
        assert!(!icu4x_is_hard_break_prop(1));

        let regions = icu4x_extract_bidi_regions(&[0, 0, 1, 1, 1, 0]);
        assert_eq!(
            regions,
            vec![
                BidiRegion {
                    start: 0,
                    end: 2,
                    level: 0
                },
                BidiRegion {
                    start: 2,
                    end: 5,
                    level: 1
                },
                BidiRegion {
                    start: 5,
                    end: 6,
                    level: 0
                },
            ]
        );
        assert_eq!(icu4x_bidi_level_at(&regions, 0), 0);
        assert_eq!(icu4x_bidi_level_at(&regions, 3), 1);
        assert_eq!(icu4x_bidi_level_at(&regions, 5), 0);
    }

    #[test]
    fn libgrapheme_helpers_and_words() {
        let s = "hi\u{2028}ok".as_bytes();
        // U+2028 is 3 bytes at indices 2..5
        assert!(libgrapheme_segment_ends_with_hard_break(s, 0, 5));
        assert!(!libgrapheme_segment_ends_with_hard_break(s, 5, 7));

        let map = utf8_to_utf16_offset_map("A😀B".as_bytes()).unwrap();
        assert_eq!(map[&0], 0);
        assert_eq!(map[&1], 1);
        assert_eq!(map[&5], 3);
        assert_eq!(map[&6], 4);

        let words = libgrapheme_compute_utf8_words(b"hi   world", &[5, 10]);
        assert_eq!(words, vec![0, 2, 5, 10]);

        let mut it = LibgraphemeBreakIteratorState::new();
        it.reset_with_breaks(&[(3, false), (6, true)]);
        assert_eq!(it.first(), 0);
        assert!(!it.is_done());
        assert_eq!(it.next(), 3);
        assert_eq!(it.status(), code_unit_flags::SOFT_LINE_BREAK_BEFORE as i32);
        assert_eq!(it.next(), 6);
        assert_eq!(it.status(), code_unit_flags::HARD_LINE_BREAK_BEFORE as i32);
        assert_eq!(it.next(), -1);
        assert!(it.is_done());
    }

    #[test]
    fn icu_runtime_version_pinning() {
        let mut r = IcuRuntimeResolver::new();
        let sym = r.resolve_symbol("u_errorName", true, |s| {
            if s == "u_errorName_72" {
                Some(0x1000usize)
            } else {
                None
            }
        });
        assert_eq!(sym, Some(0x1000));
        assert_eq!(r.pinned_version(), Some(72));

        let mut probed = Vec::new();
        let sym2 = r.resolve_symbol("ubrk_open", true, |s| {
            probed.push(s.to_string());
            Some(0x2000usize)
        });
        assert_eq!(sym2, Some(0x2000));
        assert_eq!(probed, vec!["ubrk_open_72".to_string()]);
        assert!(r.is_complete(true, false));
        assert!(!r.is_complete(false, false));

        assert!(!bidi_subset_should_reorder(0, true));
        assert!(bidi_subset_should_reorder(4, true));
    }

    #[test]
    fn invalid_utf8_and_icu4x_mark_characters() {
        // Invalid UTF-8 byte sequence replaced with U+FFFD, no panic
        let mut bad = vec![0xFF, b'\t', b'a'];
        let mut flags = vec![0u32; bad.len() + 1];
        icu4x_mark_characters_with(&mut bad, true, &mut flags, |cp| {
            (cp == '\n' as i32, cp == ' ' as i32, cp == ' ' as i32, false)
        });
        assert_eq!(bad[1], b' ');
        assert_ne!(flags[1] & code_unit_flags::TABULATION, 0);
        assert_ne!(flags[1] & code_unit_flags::PART_OF_WHITESPACE_BREAK, 0);
        assert!(utf8_to_utf16_offset_map(&[0xFF, 0xFE]).is_none());

        // ICU runtime failure marks required_resolved = false
        let mut r = IcuRuntimeResolver::new();
        assert_eq!(r.resolve_symbol("missing_sym", true, |_| None::<usize>), None);
        assert!(!r.all_required_resolved());
        assert!(!r.is_complete(true, true));
    }
}
