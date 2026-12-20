//! Break iterator caching, break classification, hard-break scanning, and
//! `computeCodeUnitFlags` logic matching `modules/skunicode/src/SkUnicode_icu.cpp`.

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

/// Fast non-cryptographic FxHasher (zero external crates.io dependencies).
#[derive(Default)]
struct FxHasher {
    hash: u64,
}

impl Hasher for FxHasher {
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        const K: u64 = 0x517c_c1b7_2722_0a95;
        let mut h = self.hash;
        let (chunks, rem) = bytes.as_chunks::<8>();
        for c in chunks {
            let v = u64::from_ne_bytes(*c);
            h = (h.rotate_left(5) ^ v).wrapping_mul(K);
        }
        for &b in rem {
            h = (h.rotate_left(5) ^ (b as u64)).wrapping_mul(K);
        }
        self.hash = h;
    }

    #[inline]
    fn write_u64(&mut self, i: u64) {
        const K: u64 = 0x517c_c1b7_2722_0a95;
        self.hash = (self.hash.rotate_left(5) ^ i).wrapping_mul(K);
    }

    #[inline]
    fn finish(&self) -> u64 {
        self.hash
    }
}

type FxHashMap<K, V> = HashMap<K, V, BuildHasherDefault<FxHasher>>;

use crate::utf::{next_utf16_with_replacement, next_utf8_with_replacement};
use crate::{
    BreakType, LineBreakType, CODE_UNIT_FLAG_CONTROL, CODE_UNIT_FLAG_DEFAULT_IGNORABLE,
    CODE_UNIT_FLAG_GRAPHEME_START, CODE_UNIT_FLAG_HARD_LINE_BREAK_BEFORE,
    CODE_UNIT_FLAG_IDEOGRAPHIC, CODE_UNIT_FLAG_NONE, CODE_UNIT_FLAG_PART_OF_INTRA_WORD_BREAK,
    CODE_UNIT_FLAG_PART_OF_WHITE_SPACE_BREAK, CODE_UNIT_FLAG_SOFT_LINE_BREAK_BEFORE,
    CODE_UNIT_FLAG_TABULATION,
};

/// Maximum number of cached `(BreakType, locale)` request keys before purging
/// (matches `SkIcuBreakIteratorCache::purgeIfNeeded` threshold of 100).
pub const MAX_CACHED_REQUESTS: usize = 100;

/// Maximum number of live logical break iterator entries before closing cached
/// native ICU handles (matches `SkIcuBreakIteratorCache::purgeIfNeeded` threshold of 4).
pub const MAX_LIVE_ITERATOR_INSTANCES: usize = 4;

/// ICU `UBRK_DONE` sentinel value (`-1`).
pub const UBRK_DONE: i32 = -1;

/// ICU `UBRK_LINE_HARD` rule status value (`100`, equal to `SkUnicode::LineBreakType::kHardLineBreak`).
pub const UBRK_LINE_HARD_STATUS: i32 = 100;

/// ICU `UBRK_LINE_SOFT` rule status value (`0`, equal to `SkUnicode::LineBreakType::kSoftLineBreak`).
pub const UBRK_LINE_SOFT_STATUS: i32 = 0;

/// Character properties queried from ICU for a single code point.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CodePointProps {
    pub is_space: bool,
    pub is_whitespace: bool,
    pub is_control: bool,
    pub is_ideographic: bool,
    pub is_default_ignorable: bool,
}

/// Converts per-code-point ICU boolean properties into `SkUnicode::CodeUnitFlags` bitmask.
///
/// `include_ideographic` is `true` for the UTF-8 overload of `computeCodeUnitFlags`
/// and `false` for the UTF-16 overload (matching `SkUnicode_icu.cpp`).
#[inline]
pub const fn code_point_flags(props: CodePointProps, include_ideographic: bool) -> u32 {
    let mut flags = CODE_UNIT_FLAG_NONE;
    if props.is_space {
        flags |= CODE_UNIT_FLAG_PART_OF_INTRA_WORD_BREAK;
    }
    if props.is_whitespace {
        flags |= CODE_UNIT_FLAG_PART_OF_WHITE_SPACE_BREAK;
    }
    if props.is_control {
        flags |= CODE_UNIT_FLAG_CONTROL;
    }
    if include_ideographic && props.is_ideographic {
        flags |= CODE_UNIT_FLAG_IDEOGRAPHIC;
    }
    if props.is_default_ignorable {
        flags |= CODE_UNIT_FLAG_DEFAULT_IGNORABLE;
    }
    flags
}

/// Classifies an ICU line break rule status into `LineBreakType`.
#[inline]
pub const fn classify_line_break_status(status: i32) -> LineBreakType {
    if status == UBRK_LINE_HARD_STATUS {
        LineBreakType::HardLineBreak
    } else {
        LineBreakType::SoftLineBreak
    }
}

/// Classifies an ICU `UCHAR_LINE_BREAK` integer property value as a hard line break
/// (`U_LB_LINE_FEED` or `U_LB_MANDATORY_BREAK`).
#[inline]
pub const fn is_hard_line_break_property(
    line_break_prop: i32,
    lb_line_feed: i32,
    lb_mandatory_break: i32,
) -> bool {
    line_break_prop == lb_line_feed || line_break_prop == lb_mandatory_break
}

/// Scans a UTF-8 buffer for hard line break code points and returns the UTF-8 byte
/// positions immediately *after* each hard line break code point.
///
/// Matches the Skia bug #10715 workaround in `SkUnicode_icu::extractPositions`.
pub fn scan_utf8_hard_line_breaks<F>(utf8: &[u8], mut is_hard_break: F) -> Vec<usize>
where
    F: FnMut(i32) -> bool,
{
    let mut breaks = Vec::new();
    let mut pos = 0usize;
    while pos < utf8.len() {
        let (unichar, consumed) = next_utf8_with_replacement(&utf8[pos..]);
        pos += consumed;
        if is_hard_break(unichar) {
            breaks.push(pos);
        }
    }
    breaks
}

/// Fused single-pass UTF-8 code-unit property & hard-break pass.
///
/// Assumes `out_flags[..utf8.len() + 1]` has already been initialized with soft line breaks
/// and grapheme start flags (zeroed beforehand). Uses a cached 128-bit ASCII hard-break mask
/// and 128-entry ASCII flag table so ASCII bytes require zero ICU calls and only a single pass.
pub fn compute_code_unit_flags_utf8_fused<FH, FC>(
    utf8: &mut [u8],
    replace_tabs: bool,
    ascii_flags: &[u32; 128],
    ascii_hard_break_mask: u128,
    mut is_hard_break: FH,
    mut query_codepoint_flags: FC,
    out_flags: &mut [u32],
) where
    FH: FnMut(i32) -> bool,
    FC: FnMut(i32) -> u32,
{
    let expected_len = utf8.len() + 1;
    if out_flags.len() < expected_len {
        return;
    }

    let mut pos = 0usize;
    let len = utf8.len();
    while pos < len {
        let b = utf8[pos];
        if b < 0x80 {
            if ((ascii_hard_break_mask >> b) & 1) != 0 {
                out_flags[pos + 1] |= CODE_UNIT_FLAG_HARD_LINE_BREAK_BEFORE;
            }
            if replace_tabs && b == b'\t' {
                out_flags[pos] |= CODE_UNIT_FLAG_TABULATION | ascii_flags[b' ' as usize];
                utf8[pos] = b' ';
            } else {
                out_flags[pos] |= ascii_flags[b as usize];
            }
            pos += 1;
        } else {
            let before = pos;
            let (unichar, consumed) = next_utf8_with_replacement(&utf8[pos..]);
            let after = before + consumed;
            pos = after;

            if is_hard_break(unichar) && after < expected_len {
                out_flags[after] |= CODE_UNIT_FLAG_HARD_LINE_BREAK_BEFORE;
            }
            let flags = query_codepoint_flags(unichar);
            for slot in &mut out_flags[before..after] {
                *slot |= flags;
            }
        }
    }
}

/// Applies per-code-point property flags and optional tab replacement for UTF-16
/// using a precomputed 128-entry ASCII lookup table (`include_ideographic == false`).
pub fn compute_code_unit_flags_utf16_props<FC>(
    utf16: &mut [u16],
    replace_tabs: bool,
    ascii_flags: &[u32; 128],
    mut query_codepoint_flags: FC,
    out_flags: &mut [u32],
) where
    FC: FnMut(i32) -> u32,
{
    let expected_len = utf16.len() + 1;
    if out_flags.len() < expected_len {
        return;
    }
    let mut pos = 0usize;
    let len = utf16.len();
    while pos < len {
        let u = utf16[pos];
        if u < 0x80 {
            if replace_tabs && u == (b'\t' as u16) {
                out_flags[pos] |= CODE_UNIT_FLAG_TABULATION | ascii_flags[b' ' as usize];
                utf16[pos] = b' ' as u16;
            } else {
                out_flags[pos] |= ascii_flags[u as usize];
            }
            pos += 1;
        } else {
            let start = pos;
            let (unichar, consumed) = next_utf16_with_replacement(&utf16[pos..]);
            let end = start + consumed;
            pos = end;
            let flags = query_codepoint_flags(unichar);
            for slot in &mut out_flags[start..end] {
                *slot |= flags;
            }
        }
    }
}

/// Computes `SkUnicode::CodeUnitFlags` for a UTF-8 buffer, matching
/// `SkUnicode_icu::computeCodeUnitFlags(char utf8[], int utf8Units, bool replaceTabs, ...)`.
///
/// - `utf8`: mutable UTF-8 slice (tabs are replaced with ASCII `' '` in-place if `replace_tabs`)
/// - `replace_tabs`: whether `'\t'` should be flagged with `kTabulation` and replaced with `' '`
/// - `line_break_positions`: soft break positions returned by ICU `UBRK_LINE` iterator
/// - `grapheme_positions`: grapheme start positions returned by ICU `UBRK_CHARACTER` iterator
/// - `ascii_flags`: precomputed 128-entry `CodeUnitFlags` lookup table for ASCII `0..128`
/// - `is_hard_break`: callback querying ICU `isHardLineBreak(unichar)`
/// - `query_codepoint_flags`: callback querying ICU `CodePointFlags(unichar)` for non-ASCII `>= 128`
/// - `out_flags`: destination slice of length `utf8.len() + 1` (cleared to `0` first)
pub fn compute_code_unit_flags_utf8<FH, FC>(
    utf8: &mut [u8],
    replace_tabs: bool,
    line_break_positions: &[usize],
    grapheme_positions: &[usize],
    ascii_flags: &[u32; 128],
    mut is_hard_break: FH,
    mut query_codepoint_flags: FC,
    out_flags: &mut [u32],
) where
    FH: FnMut(i32) -> bool,
    FC: FnMut(i32) -> u32,
{
    let expected_len = utf8.len() + 1;
    if out_flags.len() < expected_len {
        return;
    }
    for slot in &mut out_flags[..expected_len] {
        *slot = CODE_UNIT_FLAG_NONE;
    }

    // 1. Soft line breaks from ICU UBRK_LINE iterator
    for &pos in line_break_positions {
        if pos < expected_len {
            out_flags[pos] |= CODE_UNIT_FLAG_SOFT_LINE_BREAK_BEFORE;
        }
    }

    // 2. Hard line breaks scanned directly across UTF-8 code points (Skia #10715 workaround)
    let mut scan_pos = 0usize;
    while scan_pos < utf8.len() {
        let (unichar, consumed) = next_utf8_with_replacement(&utf8[scan_pos..]);
        scan_pos += consumed;
        if is_hard_break(unichar) && scan_pos < expected_len {
            out_flags[scan_pos] |= CODE_UNIT_FLAG_HARD_LINE_BREAK_BEFORE;
        }
    }

    // 3. Grapheme cluster starts from ICU UBRK_CHARACTER iterator
    for &pos in grapheme_positions {
        if pos < expected_len {
            out_flags[pos] |= CODE_UNIT_FLAG_GRAPHEME_START;
        }
    }

    // 4. Per-code-point property flags + optional in-place tab replacement
    let mut pos = 0usize;
    while pos < utf8.len() {
        let before = pos;
        let (mut unichar, consumed) = next_utf8_with_replacement(&utf8[pos..]);
        let after = before + consumed;
        pos = after;

        if replace_tabs && unichar == ('\t' as i32) {
            out_flags[before] |= CODE_UNIT_FLAG_TABULATION;
            unichar = ' ' as i32;
            utf8[before] = b' ';
        }

        let flags = if (0..128).contains(&unichar) {
            ascii_flags[unichar as usize]
        } else {
            query_codepoint_flags(unichar)
        };

        for slot in &mut out_flags[before..after] {
            *slot |= flags;
        }
    }
}

/// Computes `SkUnicode::CodeUnitFlags` for a UTF-16 buffer, matching
/// `SkUnicode_icu::computeCodeUnitFlags(char16_t utf16[], int utf16Units, bool replaceTabs, ...)`.
///
/// - `utf16`: mutable UTF-16 slice (tabs replaced with `' '` in-place if `replace_tabs`)
/// - `replace_tabs`: whether `'\t'` should be flagged with `kTabulation` and replaced with `' '`
/// - `grapheme_positions`: positions returned by ICU `UBRK_CHARACTER` iterator
/// - `line_breaks`: `(position, status)` pairs returned by ICU `UBRK_LINE` iterator
/// - `query_codepoint_flags`: callback querying ICU flags (space/whitespace/control/default_ignorable)
/// - `out_flags`: destination slice of length `utf16.len() + 1` (cleared to `0` first)
pub fn compute_code_unit_flags_utf16<FC>(
    utf16: &mut [u16],
    replace_tabs: bool,
    grapheme_positions: &[usize],
    line_breaks: &[(usize, i32)],
    mut query_codepoint_flags: FC,
    out_flags: &mut [u32],
) where
    FC: FnMut(i32) -> u32,
{
    let expected_len = utf16.len() + 1;
    if out_flags.len() < expected_len {
        return;
    }
    for slot in &mut out_flags[..expected_len] {
        *slot = CODE_UNIT_FLAG_NONE;
    }

    // 1. Per-code-point property flags + optional tab replacement (runs first so
    //    hard line break overwrite in step 3 can clear flags on pos - 1).
    let mut pos = 0usize;
    while pos < utf16.len() {
        let start = pos;
        let (mut unichar, consumed) = next_utf16_with_replacement(&utf16[pos..]);
        let end = start + consumed;
        pos = end;

        if replace_tabs && unichar == ('\t' as i32) {
            out_flags[start] |= CODE_UNIT_FLAG_TABULATION;
            unichar = ' ' as i32;
            utf16[start] = b' ' as u16;
        }

        let flags = query_codepoint_flags(unichar);
        for slot in &mut out_flags[start..end] {
            *slot |= flags;
        }
    }

    // 2. Grapheme cluster starts
    for &gpos in grapheme_positions {
        if gpos < expected_len {
            out_flags[gpos] |= CODE_UNIT_FLAG_GRAPHEME_START;
        }
    }

    // 3. Line breaks (hard line break clears all flags on pos - 1, matching SkUnicode_icu.cpp)
    for &(lpos, status) in line_breaks {
        if classify_line_break_status(status) == LineBreakType::HardLineBreak {
            if lpos > 0 && (lpos - 1) < expected_len {
                out_flags[lpos - 1] = CODE_UNIT_FLAG_HARD_LINE_BREAK_BEFORE;
            }
        } else if lpos < expected_len {
            out_flags[lpos] |= CODE_UNIT_FLAG_SOFT_LINE_BREAK_BEFORE;
        }
    }
}

/// State tracker for `SkBreakIterator_icu`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BreakIteratorState {
    last_result: i32,
}

impl Default for BreakIteratorState {
    fn default() -> Self {
        Self::new()
    }
}

impl BreakIteratorState {
    #[inline]
    pub const fn new() -> Self {
        Self { last_result: 0 }
    }

    #[inline]
    pub fn record(&mut self, pos: i32) -> i32 {
        self.last_result = pos;
        pos
    }

    #[inline]
    pub fn reset(&mut self) {
        self.last_result = 0;
    }

    #[inline]
    pub const fn is_done(&self) -> bool {
        self.last_result == UBRK_DONE
    }

    #[inline]
    pub const fn last_result(&self) -> i32 {
        self.last_result
    }
}

/// Entry stored in `BreakIteratorCache`. `handle` is an opaque non-zero token
/// representing a C++ `UBreakIterator*` pointer (stored as `usize`, zero unsafe in this crate).
#[derive(Clone, Debug)]
struct CacheEntry {
    handle: Option<usize>,
}

/// Result of looking up a `(BreakType, locale)` in `BreakIteratorCache`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CacheLookup {
    /// Entry found with a live native handle ready to be cloned.
    Hit(usize),
    /// Entry found, but its native handle was previously evicted and must be recreated.
    NeedsRecreate(u64),
    /// No cached entry for this `(BreakType, locale)`.
    Miss,
}

/// Result of inserting a newly created native break iterator handle into `BreakIteratorCache`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CacheInsertResult {
    /// Handle that the caller should clone to return to its caller.
    pub handle_to_clone: usize,
    /// Native handles that were evicted or deduplicated and must be closed with `ubrk_close`.
    pub handles_to_close: Vec<usize>,
}

/// Safe Rust implementation of `SkIcuBreakIteratorCache` (deduplication, actual-locale aliasing,
/// and request/instance eviction thresholds).
///
/// Indexed by `BreakType as usize` (4 buckets) so `lookup()` borrows `&str` directly with
/// zero heap allocation and uses `FxHasher` instead of SipHash.
#[derive(Debug, Default)]
pub struct BreakIteratorCache {
    requests: [FxHashMap<String, u64>; 4],
    entries: FxHashMap<u64, CacheEntry>,
    next_entry_id: u64,
}

impl BreakIteratorCache {
    pub fn new() -> Self {
        Self::default()
    }

    #[inline]
    fn bucket_index(bt: BreakType) -> usize {
        bt as usize
    }

    /// Looks up `(break_type, icu_locale)` in the cache without heap allocation.
    pub fn lookup(&self, break_type: BreakType, icu_locale: &str) -> CacheLookup {
        if let Some(&entry_id) = self.requests[Self::bucket_index(break_type)].get(icu_locale) {
            if let Some(entry) = self.entries.get(&entry_id) {
                return match entry.handle {
                    Some(handle) => CacheLookup::Hit(handle),
                    None => CacheLookup::NeedsRecreate(entry_id),
                };
            }
        }
        CacheLookup::Miss
    }

    /// Attaches a recreated native handle to an existing entry returned by `CacheLookup::NeedsRecreate`.
    pub fn set_entry_handle(&mut self, entry_id: u64, handle: usize) {
        if let Some(entry) = self.entries.get_mut(&entry_id) {
            entry.handle = Some(handle);
        }
    }

    /// Inserts a newly opened native handle for `(break_type, requested_locale)`, optionally
    /// deduplicating against `actual_locale` (from `ubrk_getLocaleByType(ULOC_ACTUAL_LOCALE)`).
    ///
    /// Returns the handle to clone and any handles that must be closed via `ubrk_close`.
    pub fn insert(
        &mut self,
        break_type: BreakType,
        requested_locale: &str,
        actual_locale: Option<&str>,
        new_handle: usize,
    ) -> CacheInsertResult {
        let mut handles_to_close = Vec::new();
        let bidx = Self::bucket_index(break_type);

        if let Some(actual) = actual_locale {
            if actual != requested_locale {
                if let Some(&actual_entry_id) = self.requests[bidx].get(actual) {
                    if let Some(entry) = self.entries.get_mut(&actual_entry_id) {
                        let chosen_handle = if let Some(existing) = entry.handle {
                            // Duplicate iterator: keep existing, close newly created one.
                            handles_to_close.push(new_handle);
                            existing
                        } else {
                            entry.handle = Some(new_handle);
                            new_handle
                        };
                        self.requests[bidx].insert(requested_locale.to_owned(), actual_entry_id);
                        return CacheInsertResult {
                            handle_to_clone: chosen_handle,
                            handles_to_close,
                        };
                    }
                } else {
                    self.purge_if_needed(&mut handles_to_close);
                    let entry_id = self.alloc_entry(new_handle);
                    self.requests[bidx].insert(actual.to_owned(), entry_id);
                    self.requests[bidx].insert(requested_locale.to_owned(), entry_id);
                    return CacheInsertResult {
                        handle_to_clone: new_handle,
                        handles_to_close,
                    };
                }
            }
        }

        self.purge_if_needed(&mut handles_to_close);
        let entry_id = self.alloc_entry(new_handle);
        self.requests[bidx].insert(requested_locale.to_owned(), entry_id);
        CacheInsertResult {
            handle_to_clone: new_handle,
            handles_to_close,
        }
    }

    /// Drains all cached handles (e.g., on shutdown/destruction) so the caller can close them.
    pub fn clear(&mut self) -> Vec<usize> {
        let mut to_close = Vec::new();
        for bucket in &mut self.requests {
            bucket.clear();
        }
        for (_, entry) in self.entries.drain() {
            if let Some(h) = entry.handle {
                to_close.push(h);
            }
        }
        to_close
    }

    /// Number of cached request keys.
    pub fn request_count(&self) -> usize {
        self.requests.iter().map(|m| m.len()).sum()
    }

    /// Number of logical entries currently tracked.
    pub fn entry_count(&self) -> usize {
        self.entries.len()
    }

    fn alloc_entry(&mut self, handle: usize) -> u64 {
        let id = self.next_entry_id;
        self.next_entry_id = self.next_entry_id.wrapping_add(1);
        self.entries.insert(
            id,
            CacheEntry {
                handle: Some(handle),
            },
        );
        id
    }

    fn purge_if_needed(&mut self, handles_to_close: &mut Vec<usize>) {
        if self.request_count() > MAX_CACHED_REQUESTS {
            for bucket in &mut self.requests {
                bucket.clear();
            }
            for (_, entry) in self.entries.drain() {
                if let Some(h) = entry.handle {
                    handles_to_close.push(h);
                }
            }
        }
        if self.entries.len() > MAX_LIVE_ITERATOR_INSTANCES {
            for entry in self.entries.values_mut() {
                if let Some(h) = entry.handle.take() {
                    handles_to_close.push(h);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hardcoded;

    fn mock_props(ch: i32) -> CodePointProps {
        CodePointProps {
            is_space: hardcoded::is_space(ch),
            is_whitespace: hardcoded::is_whitespace(ch),
            is_control: hardcoded::is_control(ch),
            is_ideographic: hardcoded::is_ideographic(ch),
            is_default_ignorable: hardcoded::is_default_ignorable(ch),
        }
    }

    fn mock_ascii_table() -> [u32; 128] {
        let mut table = [0u32; 128];
        for c in 0..128 {
            table[c] = code_point_flags(mock_props(c as i32), true);
        }
        table
    }

    #[test]
    fn compute_utf8_flags_with_tabs_hard_breaks_and_multibyte() {
        // "1\n\t中" -> bytes: [0:'1', 1:'\n', 2:'\t', 3..6:'中'] (len 6)
        let mut text = b"1\n\t\xE4\xB8\xAD".to_vec();
        let line_breaks = [0, 2, 3, 6];
        let graphemes = [0, 1, 2, 3, 6];
        let ascii = mock_ascii_table();
        let mut flags = vec![0u32; text.len() + 1];

        compute_code_unit_flags_utf8(
            &mut text,
            true,
            &line_breaks,
            &graphemes,
            &ascii,
            hardcoded::is_hard_break,
            |c| code_point_flags(mock_props(c), true),
            &mut flags,
        );

        // Tab at index 2 was replaced in-place with ASCII space.
        assert_eq!(text[2], b' ');

        // Index 0: '1' -> grapheme + soft line break
        assert_eq!(
            flags[0],
            CODE_UNIT_FLAG_GRAPHEME_START | CODE_UNIT_FLAG_SOFT_LINE_BREAK_BEFORE
        );
        // Index 1: '\n' -> grapheme + control + whitespace + intra-word break
        assert_eq!(
            flags[1],
            CODE_UNIT_FLAG_GRAPHEME_START
                | CODE_UNIT_FLAG_CONTROL
                | CODE_UNIT_FLAG_PART_OF_WHITE_SPACE_BREAK
                | CODE_UNIT_FLAG_PART_OF_INTRA_WORD_BREAK
        );
        // Index 2: '\t' -> after '\n', so hard+soft break + grapheme + tab + space flags
        assert_eq!(
            flags[2],
            CODE_UNIT_FLAG_GRAPHEME_START
                | CODE_UNIT_FLAG_SOFT_LINE_BREAK_BEFORE
                | CODE_UNIT_FLAG_HARD_LINE_BREAK_BEFORE
                | CODE_UNIT_FLAG_TABULATION
                | CODE_UNIT_FLAG_PART_OF_WHITE_SPACE_BREAK
                | CODE_UNIT_FLAG_PART_OF_INTRA_WORD_BREAK
        );
        // Indices 3..6: '中' (3 bytes) -> every byte gets kIdeographic; byte 3 gets grapheme+soft break
        assert_eq!(
            flags[3],
            CODE_UNIT_FLAG_GRAPHEME_START
                | CODE_UNIT_FLAG_SOFT_LINE_BREAK_BEFORE
                | CODE_UNIT_FLAG_IDEOGRAPHIC
        );
        assert_eq!(flags[4], CODE_UNIT_FLAG_IDEOGRAPHIC);
        assert_eq!(flags[5], CODE_UNIT_FLAG_IDEOGRAPHIC);
        // Sentinel index 6
        assert_eq!(
            flags[6],
            CODE_UNIT_FLAG_GRAPHEME_START | CODE_UNIT_FLAG_SOFT_LINE_BREAK_BEFORE
        );
    }

    #[test]
    fn compute_utf8_flags_empty_input() {
        let mut text = Vec::new();
        let ascii = mock_ascii_table();
        let mut flags = vec![0xFFFFu32; 1];
        compute_code_unit_flags_utf8(
            &mut text,
            false,
            &[0],
            &[0],
            &ascii,
            hardcoded::is_hard_break,
            |c| code_point_flags(mock_props(c), true),
            &mut flags,
        );
        assert_eq!(
            flags,
            vec![CODE_UNIT_FLAG_SOFT_LINE_BREAK_BEFORE | CODE_UNIT_FLAG_GRAPHEME_START]
        );
    }

    #[test]
    fn compute_utf8_flags_multibyte_hard_break_u2028() {
        // "ab\u{2028}cd": U+2028 is 3 bytes at [2..5], hard break lands at index 5
        let mut text = "ab\u{2028}cd".as_bytes().to_vec();
        let ascii = mock_ascii_table();
        let mut flags = vec![0u32; text.len() + 1];
        compute_code_unit_flags_utf8(
            &mut text,
            false,
            &[0, 5, 7],
            &[0, 1, 2, 5, 6, 7],
            &ascii,
            hardcoded::is_hard_break,
            |c| code_point_flags(mock_props(c), true),
            &mut flags,
        );
        for (i, &f) in flags.iter().enumerate() {
            assert_eq!(
                (f & CODE_UNIT_FLAG_HARD_LINE_BREAK_BEFORE) != 0,
                i == 5,
                "index {}",
                i
            );
        }
    }

    #[test]
    fn compute_utf16_flags_surrogate_pair_and_hard_break_overwrite() {
        // 'a', U+1D173 (0xD834, 0xDD73 = control & default ignorable), '\n', 'b'
        let mut text = [b'a' as u16, 0xD834, 0xDD73, b'\n' as u16, b'b' as u16];
        let graphemes = [0, 1, 3, 4, 5];
        let lines = [(0, UBRK_LINE_SOFT_STATUS), (4, UBRK_LINE_HARD_STATUS), (5, UBRK_LINE_SOFT_STATUS)];
        let mut flags = vec![0u32; text.len() + 1];

        compute_code_unit_flags_utf16(
            &mut text,
            false,
            &graphemes,
            &lines,
            |c| code_point_flags(mock_props(c), false),
            &mut flags,
        );

        // Both UTF-16 code units of surrogate pair U+1D173 get kControl | kDefaultIgnorable
        assert_eq!(
            flags[1] & (CODE_UNIT_FLAG_CONTROL | CODE_UNIT_FLAG_DEFAULT_IGNORABLE),
            CODE_UNIT_FLAG_CONTROL | CODE_UNIT_FLAG_DEFAULT_IGNORABLE
        );
        assert_eq!(
            flags[2] & (CODE_UNIT_FLAG_CONTROL | CODE_UNIT_FLAG_DEFAULT_IGNORABLE),
            CODE_UNIT_FLAG_CONTROL | CODE_UNIT_FLAG_DEFAULT_IGNORABLE
        );
        // Hard break at pos=4 overwrites flags[3] to ONLY kHardLineBreakBefore
        assert_eq!(flags[3], CODE_UNIT_FLAG_HARD_LINE_BREAK_BEFORE);
        // Sentinel at pos=5 gets grapheme + soft break
        assert_eq!(
            flags[5],
            CODE_UNIT_FLAG_GRAPHEME_START | CODE_UNIT_FLAG_SOFT_LINE_BREAK_BEFORE
        );
    }

    #[test]
    fn scan_utf8_hard_line_breaks_detects_all_mandatory_breaks() {
        let s = "a\nb\x0Bc\x0Cd\u{2028}e\u{2029}";
        let positions = scan_utf8_hard_line_breaks(s.as_bytes(), hardcoded::is_hard_break);
        // a(0) \n(1->2) b(2) \v(3->4) c(4) \f(5->6) d(6) U+2028(7..10->10) e(10) U+2029(11..14->14)
        assert_eq!(positions, vec![2, 4, 6, 10, 14]);
    }

    #[test]
    fn break_iterator_state_transitions() {
        let mut st = BreakIteratorState::new();
        assert!(!st.is_done());
        assert_eq!(st.record(0), 0);
        assert!(!st.is_done());
        assert_eq!(st.record(UBRK_DONE), UBRK_DONE);
        assert!(st.is_done());
        st.reset();
        assert!(!st.is_done());
        assert_eq!(st.last_result(), 0);
    }

    #[test]
    fn break_iterator_cache_dedup_and_purge() {
        let mut cache = BreakIteratorCache::new();
        assert_eq!(cache.lookup(BreakType::Lines, "en_US"), CacheLookup::Miss);

        // Insert en_US with actual locale "root"
        let r1 = cache.insert(BreakType::Lines, "en_US", Some("root"), 100);
        assert_eq!(r1.handle_to_clone, 100);
        assert!(r1.handles_to_close.is_empty());
        assert_eq!(cache.lookup(BreakType::Lines, "en_US"), CacheLookup::Hit(100));
        assert_eq!(cache.lookup(BreakType::Lines, "root"), CacheLookup::Hit(100));
        assert_eq!(cache.entry_count(), 1);
        assert_eq!(cache.request_count(), 2);

        // Request fr_FR which also resolves to "root" -> deduplicates and closes new handle 101
        let r2 = cache.insert(BreakType::Lines, "fr_FR", Some("root"), 101);
        assert_eq!(r2.handle_to_clone, 100);
        assert_eq!(r2.handles_to_close, vec![101]);
        assert_eq!(cache.lookup(BreakType::Lines, "fr_FR"), CacheLookup::Hit(100));
        assert_eq!(cache.entry_count(), 1);

        // Add 4 more distinct entries so entry_count exceeds MAX_LIVE_ITERATOR_INSTANCES (4)
        for i in 0..4usize {
            let loc = format!("loc_{}", i);
            let _ = cache.insert(BreakType::Words, &loc, None, 200 + i);
        }
        assert_eq!(cache.entry_count(), 5);

        // Next insert triggers purge of live handles (since entry_count == 5 > 4)
        let r_purge = cache.insert(BreakType::Words, "loc_trigger", None, 300);
        assert_eq!(r_purge.handle_to_clone, 300);
        assert_eq!(r_purge.handles_to_close.len(), 5);

        // Previously cached entry now reports NeedsRecreate
        match cache.lookup(BreakType::Lines, "en_US") {
            CacheLookup::NeedsRecreate(id) => {
                cache.set_entry_handle(id, 400);
                assert_eq!(cache.lookup(BreakType::Lines, "en_US"), CacheLookup::Hit(400));
            }
            other => panic!("expected NeedsRecreate, got {:?}", other),
        }

        let drained = cache.clear();
        assert_eq!(drained.len(), 2); // handles 300 and 400
    }

    #[test]
    fn break_iterator_cache_purges_over_100_requests() {
        let mut cache = BreakIteratorCache::new();
        let mut closed_total = 0usize;
        for i in 0..=MAX_CACHED_REQUESTS + 5 {
            let loc = format!("en_X{:03}", i);
            let res = cache.insert(BreakType::Lines, &loc, None, 1000 + i);
            closed_total += res.handles_to_close.len();
        }
        assert!(closed_total > 0);
        // After purging at >100, request count must remain well below 100
        assert!(cache.request_count() < MAX_CACHED_REQUESTS);
        let remaining = cache.clear();
        assert_eq!(cache.request_count(), 0);
        assert_eq!(cache.entry_count(), 0);
        assert_eq!(closed_total + remaining.len(), MAX_CACHED_REQUESTS + 6);
    }

    #[test]
    fn compute_utf8_flags_invalid_utf8_and_no_tab_replace() {
        // Tab followed by invalid UTF-8 byte 0x80 and trailing 'a'
        let mut text = vec![b'\t', 0x80, b'a'];
        let ascii = mock_ascii_table();
        let mut flags = vec![0u32; text.len() + 1];

        compute_code_unit_flags_utf8(
            &mut text,
            false,
            &[0, 3],
            &[0, 1, 3],
            &ascii,
            hardcoded::is_hard_break,
            |c| code_point_flags(mock_props(c), true),
            &mut flags,
        );

        // replace_tabs == false => tab stays '\t', no kTabulation, still control + whitespace + space
        assert_eq!(text[0], b'\t');
        assert_eq!(flags[0] & CODE_UNIT_FLAG_TABULATION, 0);
        assert_ne!(flags[0] & CODE_UNIT_FLAG_CONTROL, 0);
        assert_ne!(flags[0] & CODE_UNIT_FLAG_PART_OF_WHITE_SPACE_BREAK, 0);
        // Invalid sequence starting at index 1 gets U+FFFD flags (0) across indices 1..3
        assert_eq!(flags[1] & CODE_UNIT_FLAG_CONTROL, 0);
        assert_eq!(flags[2] & CODE_UNIT_FLAG_CONTROL, 0);
    }

    #[test]
    fn compute_utf16_flags_tab_replacement_and_unpaired_surrogate() {
        let mut text = [b'\t' as u16, 0xD800u16, b'x' as u16];
        let mut flags = vec![0u32; text.len() + 1];

        compute_code_unit_flags_utf16(
            &mut text,
            true,
            &[0, 1, 3],
            &[(0, UBRK_LINE_SOFT_STATUS), (3, UBRK_LINE_SOFT_STATUS)],
            |c| code_point_flags(mock_props(c), false),
            &mut flags,
        );

        assert_eq!(text[0], b' ' as u16);
        assert_ne!(flags[0] & CODE_UNIT_FLAG_TABULATION, 0);
        assert_ne!(flags[0] & CODE_UNIT_FLAG_PART_OF_WHITE_SPACE_BREAK, 0);
        assert_eq!(flags[0] & CODE_UNIT_FLAG_CONTROL, 0);
    }

    #[test]
    fn hard_line_break_property_classification() {
        assert!(is_hard_line_break_property(17, 17, 6));
        assert!(is_hard_line_break_property(6, 17, 6));
        assert!(!is_hard_line_break_property(10, 17, 6));
        assert_eq!(
            classify_line_break_status(UBRK_LINE_HARD_STATUS),
            LineBreakType::HardLineBreak
        );
        assert_eq!(
            classify_line_break_status(UBRK_LINE_SOFT_STATUS),
            LineBreakType::SoftLineBreak
        );
    }

    #[test]
    fn compute_utf8_flags_fused_matches_reference_bit_for_bit() {
        let ascii = mock_ascii_table();
        let mut hard_mask = 0u128;
        for c in 0..128 {
            if hardcoded::is_hard_break(c as i32) {
                hard_mask |= 1u128 << c;
            }
        }
        let cases: &[(&[u8], bool)] = &[
            (b"", false),
            (b"Hello\tworld\nLine2\x0BLine3\x0CLine4", true),
            (b"Hello\tworld\nLine2", false),
            ("1\n\t中\u{2028}😀\u{2029}x".as_bytes(), true),
            (b"\t\x80abc\n\xFF", true),
            (b"\t\x80abc\n\xFF", false),
        ];
        for &(input, replace_tabs) in cases {
            let mut text_ref = input.to_vec();
            let mut text_fused = input.to_vec();
            let line_breaks = [0, input.len()];
            let graphemes = [0, input.len()];
            let mut flags_ref = vec![0u32; input.len() + 1];
            let mut flags_fused = vec![0u32; input.len() + 1];

            compute_code_unit_flags_utf8(
                &mut text_ref,
                replace_tabs,
                &line_breaks,
                &graphemes,
                &ascii,
                hardcoded::is_hard_break,
                |c| code_point_flags(mock_props(c), true),
                &mut flags_ref,
            );

            for &p in &line_breaks {
                if p < flags_fused.len() {
                    flags_fused[p] |= CODE_UNIT_FLAG_SOFT_LINE_BREAK_BEFORE;
                }
            }
            for &p in &graphemes {
                if p < flags_fused.len() {
                    flags_fused[p] |= CODE_UNIT_FLAG_GRAPHEME_START;
                }
            }
            compute_code_unit_flags_utf8_fused(
                &mut text_fused,
                replace_tabs,
                &ascii,
                hard_mask,
                hardcoded::is_hard_break,
                |c| code_point_flags(mock_props(c), true),
                &mut flags_fused,
            );

            assert_eq!(text_fused, text_ref);
            assert_eq!(flags_fused, flags_ref);
        }
    }
}
