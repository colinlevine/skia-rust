//! Run iterators and `RunIteratorQueue` matching Skia's `SkShaper` run segmentation.

use crate::utf8::{next_utf8_with_replacement, to_utf16_len};
use crate::{make_four_byte_tag, FourByteTag};

/// ISO 15924 / HarfBuzz special script tags.
pub const SCRIPT_COMMON: FourByteTag = make_four_byte_tag(b'Z', b'y', b'y', b'y');
pub const SCRIPT_INHERITED: FourByteTag = make_four_byte_tag(b'Z', b'i', b'n', b'h');
pub const SCRIPT_UNKNOWN: FourByteTag = make_four_byte_tag(b'Z', b'z', b'z', b'z');

// ============================================================================
// Trivial run iterators
// ============================================================================

/// Shared state for `SkShaper::TrivialRunIterator<T>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrivialRunState {
    end: usize,
    at_end: bool,
}

impl TrivialRunState {
    #[inline]
    pub const fn new(utf8_bytes: usize) -> Self {
        Self {
            end: utf8_bytes,
            at_end: utf8_bytes == 0,
        }
    }

    #[inline]
    pub fn consume(&mut self) {
        debug_assert!(!self.at_end);
        self.at_end = true;
    }

    #[inline]
    pub const fn end_of_current_run(&self) -> usize {
        if self.at_end {
            self.end
        } else {
            0
        }
    }

    #[inline]
    pub const fn at_end(&self) -> bool {
        self.at_end
    }
}

/// Pure-Rust equivalent of `SkShaper::TrivialBiDiRunIterator`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrivialBiDiRunIterator {
    state: TrivialRunState,
    bidi_level: u8,
}

impl TrivialBiDiRunIterator {
    pub const fn new(bidi_level: u8, utf8_bytes: usize) -> Self {
        Self {
            state: TrivialRunState::new(utf8_bytes),
            bidi_level,
        }
    }

    pub fn consume(&mut self) {
        self.state.consume();
    }

    pub const fn end_of_current_run(&self) -> usize {
        self.state.end_of_current_run()
    }

    pub const fn at_end(&self) -> bool {
        self.state.at_end()
    }

    pub const fn current_level(&self) -> u8 {
        self.bidi_level
    }
}

/// Pure-Rust equivalent of `SkShaper::TrivialScriptRunIterator`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrivialScriptRunIterator {
    state: TrivialRunState,
    script: FourByteTag,
}

impl TrivialScriptRunIterator {
    pub const fn new(script: FourByteTag, utf8_bytes: usize) -> Self {
        Self {
            state: TrivialRunState::new(utf8_bytes),
            script,
        }
    }

    pub fn consume(&mut self) {
        self.state.consume();
    }

    pub const fn end_of_current_run(&self) -> usize {
        self.state.end_of_current_run()
    }

    pub const fn at_end(&self) -> bool {
        self.state.at_end()
    }

    pub const fn current_script(&self) -> FourByteTag {
        self.script
    }
}

/// Pure-Rust equivalent of `SkShaper::TrivialLanguageRunIterator`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrivialLanguageRunIterator {
    state: TrivialRunState,
    language: String,
}

impl TrivialLanguageRunIterator {
    pub fn new(language: &str, utf8_bytes: usize) -> Self {
        Self {
            state: TrivialRunState::new(utf8_bytes),
            language: language.to_string(),
        }
    }

    pub fn consume(&mut self) {
        self.state.consume();
    }

    pub const fn end_of_current_run(&self) -> usize {
        self.state.end_of_current_run()
    }

    pub const fn at_end(&self) -> bool {
        self.state.at_end()
    }

    pub fn current_language(&self) -> &str {
        &self.language
    }
}

/// Pure-Rust equivalent of `SkShaper::TrivialFontRunIterator` keyed by font handle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrivialFontRunIterator<F> {
    state: TrivialRunState,
    font: F,
}

impl<F> TrivialFontRunIterator<F> {
    pub const fn new(font: F, utf8_bytes: usize) -> Self {
        Self {
            state: TrivialRunState::new(utf8_bytes),
            font,
        }
    }

    pub fn consume(&mut self) {
        self.state.consume();
    }

    pub const fn end_of_current_run(&self) -> usize {
        self.state.end_of_current_run()
    }

    pub const fn at_end(&self) -> bool {
        self.state.at_end()
    }

    pub const fn current_font(&self) -> &F {
        &self.font
    }
}

// ============================================================================
// FontMgrRunIterator state machine
// ============================================================================

/// Host callbacks used by [`FontMgrRunState`] to query glyph coverage and fallback typefaces.
pub trait FontFallbackLookup {
    /// Returns true if the primary font has a non-zero glyph for `unichar`.
    fn primary_has_glyph(&mut self, unichar: i32) -> bool;

    /// Returns true if the currently cached fallback font is set and has a non-zero glyph for `unichar`.
    fn fallback_has_glyph(&mut self, unichar: i32) -> bool;

    /// Attempts to find a fallback typeface for `unichar`. If found, installs it as the
    /// active fallback font and returns `true`.
    fn install_fallback_for_char(&mut self, unichar: i32) -> bool;

    /// Probes whether the fallback font manager can match any typeface for `unichar`,
    /// without replacing the active fallback font.
    fn probe_fallback_for_char(&mut self, unichar: i32) -> bool;

    /// Returns true if the currently selected font (fallback when `using_fallback == true`,
    /// primary otherwise) shares the same underlying typeface as the primary font.
    fn current_is_primary_typeface(&self, using_fallback: bool) -> bool;

    /// Returns true if the currently selected font has a non-zero glyph for `unichar`.
    fn current_has_glyph(&mut self, using_fallback: bool, unichar: i32) -> bool;
}

/// Pure-Rust state machine for `FontMgrRunIterator` (`SkShaper.cpp`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FontMgrRunState {
    current: usize,
    total_len: usize,
    using_fallback: bool,
}

impl FontMgrRunState {
    pub const fn new(utf8_bytes: usize) -> Self {
        Self {
            current: 0,
            total_len: utf8_bytes,
            using_fallback: false,
        }
    }

    /// Consumes the next font run from `utf8` (whose length must equal `total_len`).
    pub fn consume(&mut self, utf8: &[u8], lookup: &mut impl FontFallbackLookup) {
        debug_assert!(self.current < utf8.len());
        if self.current >= utf8.len() {
            return;
        }
        let (u, consumed) = next_utf8_with_replacement(&utf8[self.current..]);
        self.current += consumed;

        if lookup.primary_has_glyph(u) {
            self.using_fallback = false;
        } else if lookup.fallback_has_glyph(u) {
            self.using_fallback = true;
        } else if lookup.install_fallback_for_char(u) {
            self.using_fallback = true;
        } else {
            self.using_fallback = false;
        }

        while self.current < utf8.len() {
            let prev = self.current;
            let (u, consumed) = next_utf8_with_replacement(&utf8[self.current..]);
            self.current += consumed;

            // End run if not using initial typeface and initial typeface has this character.
            if !lookup.current_is_primary_typeface(self.using_fallback)
                && lookup.primary_has_glyph(u)
            {
                self.current = prev;
                return;
            }

            // End run if current typeface does not have this character and some other font does.
            if !lookup.current_has_glyph(self.using_fallback, u)
                && lookup.probe_fallback_for_char(u)
            {
                self.current = prev;
                return;
            }
        }
    }

    #[inline]
    pub const fn end_of_current_run(&self) -> usize {
        self.current
    }

    #[inline]
    pub const fn at_end(&self) -> bool {
        self.current == self.total_len
    }

    #[inline]
    pub const fn using_fallback(&self) -> bool {
        self.using_fallback
    }
}

// ============================================================================
// SkUnicodeBidiRunIterator state machine
// ============================================================================

/// Pure-Rust state machine for `SkUnicodeBidiRunIterator` (`SkShaper_skunicode.cpp`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnicodeBidiRunState {
    end_of_current_run: usize,
    utf16_logical_pos: i32,
    utf16_len: i32,
    level: u8,
}

impl UnicodeBidiRunState {
    pub const fn new(utf16_len: i32) -> Self {
        Self {
            end_of_current_run: 0,
            utf16_logical_pos: 0,
            utf16_len,
            level: 0, // SkBidiIterator::kLTR
        }
    }

    /// Consumes the next BiDi run using `level_at(utf16_pos)` to query `SkBidiIterator::getLevelAt`.
    pub fn consume(&mut self, utf8: &[u8], mut level_at: impl FnMut(i32) -> u8) {
        debug_assert!(self.utf16_logical_pos < self.utf16_len);
        if self.utf16_logical_pos >= self.utf16_len {
            return;
        }
        self.level = level_at(self.utf16_logical_pos);
        let (u, consumed) = next_utf8_with_replacement(&utf8[self.end_of_current_run..]);
        self.end_of_current_run += consumed;
        self.utf16_logical_pos += to_utf16_len(u) as i32;

        while self.utf16_logical_pos < self.utf16_len {
            let next_level = level_at(self.utf16_logical_pos);
            if next_level != self.level {
                break;
            }
            let (u, consumed) = next_utf8_with_replacement(&utf8[self.end_of_current_run..]);
            self.end_of_current_run += consumed;
            self.utf16_logical_pos += to_utf16_len(u) as i32;
        }
    }

    #[inline]
    pub const fn end_of_current_run(&self) -> usize {
        self.end_of_current_run
    }

    #[inline]
    pub const fn at_end(&self) -> bool {
        self.utf16_logical_pos == self.utf16_len
    }

    #[inline]
    pub const fn current_level(&self) -> u8 {
        self.level
    }
}

// ============================================================================
// SkUnicodeHbScriptRunIterator state machine
// ============================================================================

/// Pure-Rust state machine for `SkUnicodeHbScriptRunIterator` (`SkShaper_harfbuzz.cpp`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HbScriptRunState {
    current: usize,
    total_len: usize,
    current_script: FourByteTag,
}

impl HbScriptRunState {
    pub const fn new(utf8_bytes: usize, default_script: FourByteTag) -> Self {
        Self {
            current: 0,
            total_len: utf8_bytes,
            current_script: default_script,
        }
    }

    /// Consumes the next script run using `script_for_unichar(cp)` (wrapping `hb_unicode_script`).
    pub fn consume(&mut self, utf8: &[u8], mut script_for_unichar: impl FnMut(i32) -> FourByteTag) {
        debug_assert!(self.current < utf8.len());
        if self.current >= utf8.len() {
            return;
        }
        let (u, consumed) = next_utf8_with_replacement(&utf8[self.current..]);
        self.current += consumed;
        self.current_script = script_for_unichar(u);

        while self.current < utf8.len() {
            let prev = self.current;
            let (u, consumed) = next_utf8_with_replacement(&utf8[self.current..]);
            self.current += consumed;
            let script = script_for_unichar(u);
            if script != self.current_script {
                if self.current_script == SCRIPT_INHERITED || self.current_script == SCRIPT_COMMON {
                    self.current_script = script;
                } else if script == SCRIPT_INHERITED || script == SCRIPT_COMMON {
                    continue;
                } else {
                    self.current = prev;
                    break;
                }
            }
        }
        if self.current_script == SCRIPT_INHERITED {
            self.current_script = SCRIPT_COMMON;
        }
    }

    #[inline]
    pub const fn end_of_current_run(&self) -> usize {
        self.current
    }

    #[inline]
    pub const fn at_end(&self) -> bool {
        self.current == self.total_len
    }

    #[inline]
    pub const fn current_script(&self) -> FourByteTag {
        self.current_script
    }
}

// ============================================================================
// RunIteratorQueue
// ============================================================================

/// Entry tracked by [`RunIteratorQueue`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct QueueEntry {
    id: usize,
    priority: i32,
    end: usize,
    at_end: bool,
}

/// Priority queue of run iterators matching `RunIteratorQueue` in `SkShaper_harfbuzz.cpp`.
///
/// Entries are ordered by `(end_of_current_run, priority)` ascending so that on ties
/// lower priority values (e.g., `language = 0`) are consumed before higher values
/// (e.g., `font = 3`).
#[derive(Debug, Clone, Default)]
pub struct RunIteratorQueue {
    entries: Vec<QueueEntry>,
}

impl RunIteratorQueue {
    pub fn new() -> Self {
        Self {
            entries: Vec::with_capacity(4),
        }
    }

    /// Inserts a run iterator identified by `id` with its initial `(end, at_end)` and `priority`.
    pub fn insert(&mut self, id: usize, priority: i32, end: usize, at_end: bool) {
        self.entries.push(QueueEntry {
            id,
            priority,
            end,
            at_end,
        });
        self.sort_entries();
    }

    fn sort_entries(&mut self) {
        self.entries
            .sort_by(|a, b| a.end.cmp(&b.end).then_with(|| a.priority.cmp(&b.priority)));
    }

    /// Advances all run iterators whose `end_of_current_run` is `<=` the current minimum end.
    ///
    /// Calls `consume_fn(id)` which must invoke `consume()` on iterator `id` and return its
    /// updated `(end_of_current_run, at_end)`.
    /// Returns `false` if the least run iterator is already at end.
    pub fn advance_runs<F>(&mut self, mut consume_fn: F) -> bool
    where
        F: FnMut(usize) -> (usize, bool),
    {
        if self.entries.is_empty() {
            return false;
        }
        let least = self.entries[0];
        if least.at_end {
            debug_assert!(self.entries.iter().all(|e| e.at_end));
            return false;
        }
        let least_end = least.end;
        loop {
            if self.entries[0].end > least_end {
                break;
            }
            let entry = self.entries.remove(0);
            let prev_end = entry.end;
            let (new_end, new_at_end) = consume_fn(entry.id);
            debug_assert!(prev_end < new_end);
            self.entries.push(QueueEntry {
                id: entry.id,
                priority: entry.priority,
                end: new_end,
                at_end: new_at_end,
            });
            self.sort_entries();
            if new_end <= prev_end {
                break;
            }
        }
        true
    }

    /// Returns the end offset of the current intersected run segment.
    #[inline]
    pub fn end_of_current_run(&self) -> usize {
        self.entries.first().map_or(0, |e| e.end)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trivial_iterators_empty_and_nonempty() {
        let empty_bidi = TrivialBiDiRunIterator::new(1, 0);
        assert!(empty_bidi.at_end());
        assert_eq!(empty_bidi.end_of_current_run(), 0);
        assert_eq!(empty_bidi.current_level(), 1);

        let mut bidi = TrivialBiDiRunIterator::new(0, 10);
        assert!(!bidi.at_end());
        assert_eq!(bidi.end_of_current_run(), 0);
        bidi.consume();
        assert!(bidi.at_end());
        assert_eq!(bidi.end_of_current_run(), 10);
        assert_eq!(bidi.current_level(), 0);

        let latn = make_four_byte_tag(b'L', b'a', b't', b'n');
        let mut script = TrivialScriptRunIterator::new(latn, 5);
        assert!(!script.at_end());
        script.consume();
        assert!(script.at_end());
        assert_eq!(script.end_of_current_run(), 5);
        assert_eq!(script.current_script(), latn);

        let mut lang = TrivialLanguageRunIterator::new("en-US", 8);
        assert!(!lang.at_end());
        lang.consume();
        assert!(lang.at_end());
        assert_eq!(lang.end_of_current_run(), 8);
        assert_eq!(lang.current_language(), "en-US");

        let mut font = TrivialFontRunIterator::new(42u32, 3);
        assert!(!font.at_end());
        font.consume();
        assert!(font.at_end());
        assert_eq!(font.end_of_current_run(), 3);
        assert_eq!(*font.current_font(), 42u32);
    }

    struct MockFontLookup {
        // primary supports ASCII lowercase; fallback A supports digits; fallback B supports uppercase
        fallback_kind: u8, // 0 = none, 1 = digits, 2 = uppercase
    }

    impl FontFallbackLookup for MockFontLookup {
        fn primary_has_glyph(&mut self, u: i32) -> bool {
            (b'a' as i32..=b'z' as i32).contains(&u)
        }
        fn fallback_has_glyph(&mut self, u: i32) -> bool {
            match self.fallback_kind {
                1 => (b'0' as i32..=b'9' as i32).contains(&u),
                2 => (b'A' as i32..=b'Z' as i32).contains(&u),
                _ => false,
            }
        }
        fn install_fallback_for_char(&mut self, u: i32) -> bool {
            if (b'0' as i32..=b'9' as i32).contains(&u) {
                self.fallback_kind = 1;
                true
            } else if (b'A' as i32..=b'Z' as i32).contains(&u) {
                self.fallback_kind = 2;
                true
            } else {
                false
            }
        }
        fn probe_fallback_for_char(&mut self, u: i32) -> bool {
            (b'0' as i32..=b'9' as i32).contains(&u) || (b'A' as i32..=b'Z' as i32).contains(&u)
        }
        fn current_is_primary_typeface(&self, using_fallback: bool) -> bool {
            !using_fallback
        }
        fn current_has_glyph(&mut self, using_fallback: bool, u: i32) -> bool {
            if using_fallback {
                self.fallback_has_glyph(u)
            } else {
                self.primary_has_glyph(u)
            }
        }
    }

    #[test]
    fn font_mgr_run_iterator_fallback_splitting() {
        let text = b"ab12!CDxy";
        let mut state = FontMgrRunState::new(text.len());
        let mut lookup = MockFontLookup { fallback_kind: 0 };
        let mut runs = Vec::new();
        while !state.at_end() {
            let start = state.end_of_current_run();
            state.consume(text, &mut lookup);
            runs.push((start, state.end_of_current_run(), state.using_fallback(), lookup.fallback_kind));
        }
        // "ab" -> primary (0..2)
        // "12!" -> fallback digits (2..5) because '!' has no fallback so stays in current run
        // "CD" -> fallback uppercase (5..7)
        // "xy" -> primary (7..9)
        assert_eq!(
            runs,
            vec![
                (0, 2, false, 0),
                (2, 5, true, 1),
                (5, 7, true, 2),
                (7, 9, false, 2),
            ]
        );
    }

    #[test]
    fn unicode_bidi_run_iterator_with_surrogates() {
        // "A😀B" -> UTF-8 bytes: A(0..1), 😀(1..5), B(5..6)
        // UTF-16 units: A(0), high(1), low(2), B(3) -> len 4
        let text = "A😀B".as_bytes();
        let levels = [0u8, 1, 1, 0];
        let mut state = UnicodeBidiRunState::new(levels.len() as i32);
        let mut runs = Vec::new();
        while !state.at_end() {
            let start = state.end_of_current_run();
            state.consume(text, |pos| levels[pos as usize]);
            runs.push((start, state.end_of_current_run(), state.current_level()));
        }
        assert_eq!(runs, vec![(0, 1, 0), (1, 5, 1), (5, 6, 0)]);
    }

    #[test]
    fn hb_script_run_iterator_common_and_inherited() {
        let latn = make_four_byte_tag(b'L', b'a', b't', b'n');
        let arab = make_four_byte_tag(b'A', b'r', b'a', b'b');
        // " !a b\u{0301}ع!" -> leading common merges into latn, middle common stays latn,
        // inherited combining acute stays latn, arabic starts new run and trailing common merges into arab
        let text = " !a b\u{0301}ع!".as_bytes();
        let mut state = HbScriptRunState::new(text.len(), SCRIPT_UNKNOWN);
        let script_fn = |cp: i32| -> FourByteTag {
            if cp == b' ' as i32 || cp == b'!' as i32 {
                SCRIPT_COMMON
            } else if cp == 0x0301 {
                SCRIPT_INHERITED
            } else if (b'a' as i32..=b'z' as i32).contains(&cp) {
                latn
            } else {
                arab
            }
        };
        let mut runs = Vec::new();
        while !state.at_end() {
            let start = state.end_of_current_run();
            state.consume(text, script_fn);
            runs.push((start, state.end_of_current_run(), state.current_script()));
        }
        let arab_start = " !a b\u{0301}".len();
        assert_eq!(runs, vec![(0, arab_start, latn), (arab_start, text.len(), arab)]);

        // Pure inherited resolves to SCRIPT_COMMON
        let only_inh = "\u{0301}".as_bytes();
        let mut inh_state = HbScriptRunState::new(only_inh.len(), SCRIPT_UNKNOWN);
        inh_state.consume(only_inh, |_| SCRIPT_INHERITED);
        assert_eq!(inh_state.current_script(), SCRIPT_COMMON);
        assert!(inh_state.at_end());
    }

    #[test]
    fn run_iterator_queue_priority_and_intersections() {
        // Iterators with ends:
        // id 0 (lang, prio 0): [10]
        // id 1 (script, prio 1): [4, 10]
        // id 2 (bidi, prio 2): [6, 10]
        // id 3 (font, prio 3): [4, 8, 10]
        let seqs: [Vec<usize>; 4] = [vec![10], vec![4, 10], vec![6, 10], vec![4, 8, 10]];
        let mut idx = [0usize; 4];
        let mut consume_order = Vec::new();

        let mut q = RunIteratorQueue::new();
        q.insert(3, 3, 0, false);
        q.insert(2, 2, 0, false);
        q.insert(1, 1, 0, false);
        q.insert(0, 0, 0, false);

        let mut segments = Vec::new();
        let mut prev_end = 0;
        while q.advance_runs(|id| {
            consume_order.push(id);
            let end = seqs[id][idx[id]];
            idx[id] += 1;
            let at_end = idx[id] == seqs[id].len();
            (end, at_end)
        }) {
            let cur_end = q.end_of_current_run();
            segments.push((prev_end, cur_end));
            prev_end = cur_end;
        }

        // First tie at 0 must consume in priority order: 0, 1, 2, 3
        assert_eq!(&consume_order[..4], &[0, 1, 2, 3]);
        // Tie at 4 must consume script (1) before font (3)
        assert_eq!(&consume_order[4..6], &[1, 3]);
        assert_eq!(segments, vec![(0, 4), (4, 6), (6, 8), (8, 10)]);
    }
}
