//! Safe Rust port of `modules/skparagraph/src/OneLineShaper.cpp`.

use std::collections::VecDeque;

use crate::fx_hash::FxHashSet;
use crate::styles::FontStyle;

/// Sentinel index matching `skia::textlayout::EMPTY_INDEX`.
pub const EMPTY_INDEX: usize = usize::MAX;

/// `SkUnicode::CodeUnitFlags::kGraphemeStart`
pub const CODE_UNIT_GRAPHEME_START: u32 = 0x02;

/// `SkUnicode::CodeUnitFlags::kControl`
pub const CODE_UNIT_CONTROL: u32 = 0x20;

/// Half-open `[start, end)` range matching `skia::textlayout::SkRange<size_t>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct IndexRange {
    pub start: usize,
    pub end: usize,
}

pub const EMPTY_RANGE: IndexRange = IndexRange {
    start: EMPTY_INDEX,
    end: EMPTY_INDEX,
};

impl IndexRange {
    #[inline]
    pub const fn new(start: usize, end: usize) -> Self {
        Self { start, end }
    }

    #[inline]
    pub const fn width(self) -> usize {
        self.end.wrapping_sub(self.start)
    }

    #[inline]
    pub const fn empty(self) -> bool {
        self.start == EMPTY_INDEX && self.end == EMPTY_INDEX
    }

    #[inline]
    pub const fn contains(self, other: Self) -> bool {
        self.start <= other.start && self.end >= other.end
    }

    #[inline]
    pub fn intersects(self, other: Self) -> bool {
        self.start.max(other.start) <= self.end.min(other.end)
    }

    #[inline]
    pub fn intersection(self, other: Self) -> Self {
        Self {
            start: self.start.max(other.start),
            end: self.end.min(other.end),
        }
    }

    #[inline]
    pub fn shift(self, delta: isize) -> Self {
        Self {
            start: self.start.wrapping_add_signed(delta),
            end: self.end.wrapping_add_signed(delta),
        }
    }
}

/// Exact port of `SkUTF::NextUTF8` byte classification.
#[inline]
fn utf8_byte_type(c: u8) -> i32 {
    if c < 0x80 {
        1
    } else if c < 0xC0 {
        0
    } else if c >= 0xF5 || (c & 0xFE) == 0xC0 {
        -1
    } else {
        (((0xe5u32 << 24) >> (((c as u32) >> 4) << 1)) & 3) as i32 + 1
    }
}

/// Exact port of `SkUTF::NextUTF8`. Returns `(codepoint_or_neg1, bytes_consumed)`.
pub fn next_utf8(bytes: &[u8]) -> (i32, usize) {
    if bytes.is_empty() {
        return (-1, 0);
    }
    let first = bytes[0];
    if utf8_byte_type(first) <= 0 {
        return (-1, bytes.len());
    }
    let mut c = first as i32;
    let mut hic = c.wrapping_shl(24);
    let mut idx = 0usize;
    if hic < 0 {
        let mut mask: u32 = !0x3Fu32;
        hic = ((hic as u32) << 1) as i32;
        loop {
            idx += 1;
            if idx >= bytes.len() {
                return (-1, bytes.len());
            }
            let next_byte = bytes[idx];
            if utf8_byte_type(next_byte) != 0 {
                return (-1, bytes.len());
            }
            c = (c << 6) | ((next_byte & 0x3F) as i32);
            mask <<= 5;
            hic = ((hic as u32) << 1) as i32;
            if hic >= 0 {
                break;
            }
        }
        c &= !(mask as i32);
    }
    (c, idx + 1)
}

/// Exact port of `SkUTF::NextUTF8WithReplacement`.
#[inline]
pub fn next_utf8_with_replacement(bytes: &[u8]) -> (i32, usize) {
    let (val, consumed) = next_utf8(bytes);
    (if val < 0 { 0xFFFD } else { val }, consumed)
}

/// Exact port of `OneLineShaper::getEmojiSequenceStart`.
///
/// Returns `Some((codepoint, bytes_consumed))` if `bytes` begins with an emoji sequence,
/// or `None` otherwise (leaving the caller's cursor unchanged).
pub fn get_emoji_sequence_start(
    bytes: &[u8],
    is_emoji: impl Fn(i32) -> bool,
    is_emoji_component: impl Fn(i32) -> bool,
    is_regional_indicator: impl Fn(i32) -> bool,
) -> Option<(i32, usize)> {
    let (cp1, consumed1) = next_utf8_with_replacement(bytes);
    if !is_emoji(cp1) {
        return None;
    }
    if !is_emoji_component(cp1) {
        return Some((cp1, consumed1));
    }

    let rest1 = &bytes[consumed1..];
    let (cp2, consumed2) = next_utf8_with_replacement(rest1);

    // emoji_flag_sequence
    if is_regional_indicator(cp2) {
        return Some((cp1, consumed1));
    }

    // emoji_keycap_sequence: [0-9#*] U+FE0F U+20E3
    if cp2 == 0xFE0F {
        let rest2 = &rest1[consumed2..];
        let (cp3, _) = next_utf8_with_replacement(rest2);
        if cp3 == 0x20E3 {
            return Some((cp1, consumed1));
        }
    }

    None
}

/// Immutable view of a shaped run's cluster/glyph metadata needed by `OneLineShaper`.
pub struct RunShapingView<'a> {
    pub current_text_start: usize,
    pub run_text_range: IndexRange,
    pub left_to_right: bool,
    pub glyphs: &'a [u16],
    /// Length `glyphs.len() + 1` (last entry is end of run).
    pub cluster_indexes: &'a [u32],
    /// Paragraph-wide `SkUnicode::CodeUnitFlags` as `u32`.
    pub code_unit_properties: &'a [u32],
}

impl<'a> RunShapingView<'a> {
    #[inline]
    pub fn size(&self) -> usize {
        self.glyphs.len()
    }

    #[inline]
    pub fn cluster_index(&self, glyph: usize) -> usize {
        self.current_text_start + self.cluster_indexes[glyph] as usize
    }

    #[inline]
    pub fn code_unit_has_property(&self, index: usize, prop: u32) -> bool {
        if index >= self.code_unit_properties.len() {
            return false;
        }
        (self.code_unit_properties[index] & prop) == prop
    }

    #[inline]
    pub fn find_previous_grapheme_boundary(&self, mut utf8: usize) -> usize {
        while utf8 > 0 && !self.code_unit_has_property(utf8, CODE_UNIT_GRAPHEME_START) {
            utf8 -= 1;
        }
        utf8
    }

    /// Exact port of `OneLineShaper::normalizeTextRange`.
    pub fn normalize_text_range(&self, glyph_range: IndexRange) -> IndexRange {
        if self.left_to_right {
            IndexRange::new(
                self.cluster_index(glyph_range.start),
                self.cluster_index(glyph_range.end),
            )
        } else {
            let start = self.cluster_index(glyph_range.end - 1);
            let end = if glyph_range.start > 0 {
                self.cluster_index(glyph_range.start - 1)
            } else {
                self.run_text_range.end
            };
            IndexRange::new(start, end)
        }
    }

    /// Exact port of `OneLineShaper::clusteredText`.
    /// Expands both the text range to grapheme boundaries and `glyphs` to match.
    pub fn clustered_text(&self, glyphs: &mut IndexRange) -> IndexRange {
        debug_assert!(glyphs.start < glyphs.end && glyphs.end <= self.size());

        let find_base_char_left = |mut index: usize| -> usize {
            while index > self.run_text_range.start {
                if self.code_unit_has_property(index, CODE_UNIT_GRAPHEME_START) {
                    return index;
                }
                index -= 1;
            }
            self.run_text_range.start
        };

        let find_base_char_right = |mut index: usize| -> usize {
            while index < self.run_text_range.end {
                if self.code_unit_has_property(index, CODE_UNIT_GRAPHEME_START) {
                    return index;
                }
                index += 1;
            }
            self.run_text_range.end
        };

        let mut text_range = self.normalize_text_range(*glyphs);
        let run_size = self.size();
        for _ in 0..=run_size {
            text_range.start = find_base_char_left(text_range.start);
            text_range.end = find_base_char_right(text_range.end);

            let prev_glyphs = *glyphs;
            if self.left_to_right {
                while glyphs.start > 0
                    && (self.cluster_index(glyphs.start) > text_range.start
                        || self.cluster_index(glyphs.start - 1) >= text_range.start)
                {
                    glyphs.start -= 1;
                }
                while glyphs.end < run_size && self.cluster_index(glyphs.end) < text_range.end {
                    glyphs.end += 1;
                }
            } else {
                while glyphs.start > 0 && self.cluster_index(glyphs.start - 1) < text_range.end {
                    glyphs.start -= 1;
                }
                while glyphs.end < run_size
                    && (self.cluster_index(glyphs.end - 1) > text_range.start
                        || self.cluster_index(glyphs.end) >= text_range.start)
                {
                    glyphs.end += 1;
                }
            }

            if *glyphs == prev_glyphs {
                break;
            }
            let glyph_text = self.normalize_text_range(*glyphs);
            text_range.start = text_range.start.min(glyph_text.start);
            text_range.end = text_range.end.max(glyph_text.end);
        }

        text_range
    }

    /// Streaming zero-allocation port of `OneLineShaper::sortOutGlyphs`.
    /// Calls `emit(block)` for each contiguous unresolved `GlyphRange` (with control-only
    /// clusters treated as resolved). Fast-paths immediately when all glyphs are non-zero.
    pub fn sort_out_glyphs_cb(&self, mut emit: impl FnMut(IndexRange)) {
        if !self.glyphs.contains(&0) {
            return;
        }
        let mut block = EMPTY_RANGE;
        let mut grapheme_resolved = false;
        let mut grapheme_start = EMPTY_INDEX;

        for i in 0..self.size() {
            let ci = self.cluster_index(i);
            let glyph = self.glyphs[i];
            let mut glyph_resolved = glyph != 0;
            if !glyph_resolved {
                let text_range = self.normalize_text_range(IndexRange::new(i, i + 1));
                let mut is_control8 = true;
                for ch in text_range.start..text_range.end {
                    if !self.code_unit_has_property(ch, CODE_UNIT_CONTROL) {
                        is_control8 = false;
                        break;
                    }
                }
                glyph_resolved = is_control8;
            }

            let gi = self.find_previous_grapheme_boundary(ci);
            let moved_grapheme = grapheme_start == EMPTY_INDEX
                || if self.left_to_right {
                    gi > grapheme_start
                } else {
                    gi < grapheme_start
                };
            if moved_grapheme {
                grapheme_resolved = glyph_resolved;
                grapheme_start = gi;
            } else if !glyph_resolved {
                grapheme_resolved = false;
            }

            if !grapheme_resolved {
                if block.start == EMPTY_INDEX {
                    block.start = i;
                    block.end = EMPTY_INDEX;
                }
            } else if block.start != EMPTY_INDEX {
                block.end = i;
                emit(block);
                block = EMPTY_RANGE;
            }
        }

        if block.start != EMPTY_INDEX {
            block.end = self.size();
            emit(block);
        }
    }

    /// Exact port of `OneLineShaper::sortOutGlyphs`.
    /// Returns all contiguous unresolved `GlyphRange`s (with control-only clusters treated as resolved).
    pub fn sort_out_glyphs(&self) -> Vec<IndexRange> {
        let mut unresolved = Vec::new();
        self.sort_out_glyphs_cb(|r| unresolved.push(r));
        unresolved
    }
}

/// Decision returned by `merge_or_append_unresolved` (exact port of `addUnresolvedWithRun`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnresolvedMergeAction {
    /// Append a new unresolved `RunBlock` with `(text, glyphs)`.
    PushNew { text: IndexRange, glyphs: IndexRange },
    /// Extend the last unresolved `RunBlock`'s `text.end` and `glyphs.end`.
    ExtendLastEnd { new_text_end: usize, new_glyphs_end: usize },
    /// Ignore the redundant unresolved piece.
    Ignore,
    /// Union the last unresolved `RunBlock`'s glyph range and recomputed text range.
    UnionLast { new_text: IndexRange, new_glyphs: IndexRange },
}

/// Exact port of `OneLineShaper::addUnresolvedWithRun`.
#[allow(clippy::too_many_arguments)]
pub fn merge_or_append_unresolved(
    view: &RunShapingView<'_>,
    mut glyph_range: IndexRange,
    current_run_index: usize,
    last_has_same_run: bool,
    last_text: IndexRange,
    last_glyphs: IndexRange,
) -> UnresolvedMergeAction {
    let extended_text = view.clustered_text(&mut glyph_range);
    if glyph_range.width() == view.size() {
        return UnresolvedMergeAction::PushNew {
            text: extended_text,
            glyphs: glyph_range,
        };
    }

    if last_has_same_run {
        if last_text.end == extended_text.start {
            return UnresolvedMergeAction::ExtendLastEnd {
                new_text_end: extended_text.end,
                new_glyphs_end: glyph_range.end,
            };
        } else if last_text == extended_text {
            return UnresolvedMergeAction::Ignore;
        } else if last_text.contains(extended_text) {
            return UnresolvedMergeAction::Ignore;
        } else if last_text.intersects(extended_text) {
            let mut union_glyphs = IndexRange::new(
                last_glyphs.start.min(glyph_range.start),
                last_glyphs.end.max(glyph_range.end),
            );
            let union_text = view.clustered_text(&mut union_glyphs);
            let _ = current_run_index;
            return UnresolvedMergeAction::UnionLast {
                new_text: union_text,
                new_glyphs: union_glyphs,
            };
        }
    }

    UnresolvedMergeAction::PushNew {
        text: extended_text,
        glyphs: glyph_range,
    }
}

/// Decision after sorting out glyphs in `commitRunBuffer`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommitBufferAction {
    /// No unresolved blocks were added; emit full run as resolved.
    AddFullyResolved,
    /// Single unresolved block covering the entire run; preserve previous front run if present.
    PreserveFrontRun,
    /// Partially resolved; call `fill_gaps(old_unresolved_count)`.
    FillGaps,
}

/// Exact port of the post-sort branch in `OneLineShaper::commitRunBuffer`.
pub fn commit_buffer_decision(
    old_unresolved_count: usize,
    new_unresolved_count: usize,
    run_text_range: IndexRange,
    last_unresolved_text: Option<IndexRange>,
) -> CommitBufferAction {
    if old_unresolved_count == new_unresolved_count {
        CommitBufferAction::AddFullyResolved
    } else if old_unresolved_count + 1 == new_unresolved_count
        && last_unresolved_text == Some(run_text_range)
    {
        CommitBufferAction::PreserveFrontRun
    } else {
        CommitBufferAction::FillGaps
    }
}

/// A resolved piece produced by `fill_gaps`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedPiece {
    pub text: IndexRange,
    pub glyphs: IndexRange,
}

/// Output of `fill_gaps`: updated text ranges for each new unresolved block (in order)
/// and newly resolved pieces to append to `fResolvedBlocks`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FillGapsResult {
    pub updated_unresolved_texts: Vec<IndexRange>,
    pub resolved_pieces: Vec<ResolvedPiece>,
}

/// Exact port of `OneLineShaper::fillGaps`.
/// `new_unresolved` is the slice of `(text, glyphs)` entries in `fUnresolvedBlocks[starting_count..]`.
pub fn fill_gaps(
    run_text_range: IndexRange,
    run_size: usize,
    left_to_right: bool,
    new_unresolved: &[(IndexRange, IndexRange)],
) -> FillGapsResult {
    let mut resolved_text_limits = run_text_range;
    if !left_to_right {
        std::mem::swap(&mut resolved_text_limits.start, &mut resolved_text_limits.end);
    }
    let mut resolved_text_start = resolved_text_limits.start;
    let mut resolved_glyphs_start = 0usize;

    let mut updated_unresolved_texts = Vec::with_capacity(new_unresolved.len());
    let mut resolved_pieces = Vec::new();
    let mut prev_text = EMPTY_RANGE;

    for &(mut u_text, u_glyphs) in new_unresolved {
        if u_text == prev_text {
            updated_unresolved_texts.push(EMPTY_RANGE);
            continue;
        } else {
            prev_text = u_text;
        }

        let mut resolved_text = IndexRange::new(
            resolved_text_start,
            if left_to_right {
                u_text.start
            } else {
                u_text.end
            },
        );
        if resolved_text.width() > 0 {
            if !left_to_right {
                std::mem::swap(&mut resolved_text.start, &mut resolved_text.end);
            }
            let resolved_glyphs = IndexRange::new(resolved_glyphs_start, u_glyphs.start);
            if resolved_glyphs.width() == 0 {
                if u_text.end <= resolved_text.start {
                    u_text.end = resolved_text.end;
                }
                if u_text.start >= resolved_text.end {
                    u_text.start = resolved_text.start;
                }
            } else {
                resolved_pieces.push(ResolvedPiece {
                    text: resolved_text,
                    glyphs: resolved_glyphs,
                });
            }
        }

        updated_unresolved_texts.push(u_text);
        resolved_glyphs_start = u_glyphs.end;
        resolved_text_start = if left_to_right {
            u_text.end
        } else {
            u_text.start
        };
    }

    let mut trailing_text = IndexRange::new(resolved_text_start, resolved_text_limits.end);
    if trailing_text.width() > 0 {
        if !left_to_right {
            std::mem::swap(&mut trailing_text.start, &mut trailing_text.end);
        }
        let trailing_glyphs = IndexRange::new(resolved_glyphs_start, run_size);
        resolved_pieces.push(ResolvedPiece {
            text: trailing_text,
            glyphs: trailing_glyphs,
        });
    }

    FillGapsResult {
        updated_unresolved_texts,
        resolved_pieces,
    }
}

/// Metadata for a `RunBlock` entering `finish()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FinishBlockMeta {
    pub has_run: bool,
    pub run_size: usize,
    pub text: IndexRange,
    pub glyphs: IndexRange,
    /// Original index in the combined resolved/unresolved input table.
    pub source_index: usize,
    /// True if this block came from `fUnresolvedBlocks`.
    pub from_unresolved: bool,
}

/// Output action for a single sorted block in `OneLineShaper::finish()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FinishSortedItem {
    pub source_index: usize,
    pub from_unresolved: bool,
    pub text: IndexRange,
    pub glyphs: IndexRange,
    pub is_fully_resolved: bool,
    pub has_run: bool,
}

/// Complete plan computed by `plan_finish`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FinishPlan {
    pub added_unresolved_glyphs: usize,
    pub unresolved_codepoint_ranges: Vec<IndexRange>,
    pub sorted_items: Vec<FinishSortedItem>,
}

/// Exact port of the sorting/draining logic in `OneLineShaper::finish`.
pub fn plan_finish(
    block_text_start: usize,
    resolved: &[FinishBlockMeta],
    unresolved: &[FinishBlockMeta],
) -> FinishPlan {
    let mut added_unresolved_glyphs = 0usize;
    let mut unresolved_codepoint_ranges = Vec::new();
    let mut all = Vec::with_capacity(resolved.len() + unresolved.len());
    all.extend_from_slice(resolved);

    for &u in unresolved {
        if u.text.width() == 0 {
            continue;
        }
        added_unresolved_glyphs += u.glyphs.width();
        unresolved_codepoint_ranges.push(u.text);
        all.push(u);
    }

    all.sort_by_key(|b| b.text.start);

    let mut sorted_items = Vec::with_capacity(all.len());
    for b in all {
        if b.text.end <= block_text_start {
            continue;
        }
        let is_fully_resolved = b.has_run && b.glyphs.width() == b.run_size;
        sorted_items.push(FinishSortedItem {
            source_index: b.source_index,
            from_unresolved: b.from_unresolved,
            text: b.text,
            glyphs: b.glyphs,
            is_fully_resolved,
            has_run: b.has_run,
        });
    }

    FinishPlan {
        added_unresolved_glyphs,
        unresolved_codepoint_ranges,
        sorted_items,
    }
}

/// Computes fake bold and fake italic skew (`OneLineShaper::shape`).
#[inline]
pub fn compute_fake_font_style(
    fake_missing_font_styles: bool,
    wanted: FontStyle,
    actual: FontStyle,
) -> (bool, f32) {
    if !fake_missing_font_styles {
        return (false, 0.0);
    }
    let fake_bold =
        wanted.weight >= FontStyle::WEIGHT_SEMI_BOLD && (wanted.weight - actual.weight) >= 200;
    let fake_italic =
        wanted.slant == FontStyle::SLANT_ITALIC && actual.slant != FontStyle::SLANT_ITALIC;
    (fake_bold, if fake_italic { -0.25 } else { 0.0 })
}

/// A shaping feature (`SkShaper::Feature`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShaperFeature {
    pub tag: u32,
    pub value: u32,
    pub start: usize,
    pub end: usize,
}

/// Converts a 4-byte ASCII feature name into an OpenType tag (`SkSetFourByteTag`).
#[inline]
pub fn make_four_byte_tag(name: &[u8]) -> Option<u32> {
    if name.len() != 4 {
        return None;
    }
    Some(u32::from_be_bytes([name[0], name[1], name[2], name[3]]))
}

/// Appends features for a block (including disabling `'liga'` when `letter_spacing > 0`).
pub fn append_block_features(
    out: &mut Vec<ShaperFeature>,
    block_range: IndexRange,
    font_features: &[(&[u8], i32)],
    letter_spacing: f32,
) {
    for &(name, value) in font_features {
        if let Some(tag) = make_four_byte_tag(name) {
            out.push(ShaperFeature {
                tag,
                value: value as u32,
                start: block_range.start,
                end: block_range.end,
            });
        }
    }
    if letter_spacing > 0.0 {
        out.push(ShaperFeature {
            tag: u32::from_be_bytes(*b"liga"),
            value: 0,
            start: block_range.start,
            end: block_range.end,
        });
    }
}

/// Clips and shifts `features` to `unresolved_range` (exact port of `OneLineShaper::shape`).
pub fn adjust_features_for_range(
    features: &[ShaperFeature],
    unresolved_range: IndexRange,
) -> Vec<ShaperFeature> {
    let mut adjusted = Vec::with_capacity(features.len());
    for &feat in features {
        let feat_range = IndexRange::new(feat.start, feat.end);
        if unresolved_range.intersects(feat_range) {
            let mut r = unresolved_range.intersection(feat_range);
            r = r.shift(-(unresolved_range.start as isize));
            adjusted.push(ShaperFeature {
                tag: feat.tag,
                value: feat.value,
                start: r.start,
                end: r.end,
            });
        }
    }
    adjusted
}

/// Bidi region input for `plan_shaping_regions`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BidiRegionInput {
    pub start: usize,
    pub end: usize,
    pub level: u8,
}

/// Placeholder input for `plan_shaping_regions`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlaceholderRegionInput {
    pub text_before: IndexRange,
    pub range: IndexRange,
}

/// Ordered shaping step emitted by `plan_shaping_regions`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShapingRegionStep {
    TextRegion {
        start: usize,
        end: usize,
        bidi_level: u8,
    },
    Placeholder {
        placeholder_index: usize,
        bidi_level: u8,
    },
}

/// Streaming zero-allocation port of `OneLineShaper::iterateThroughShapingRegions`.
pub fn plan_shaping_regions_cb(
    placeholders: &[PlaceholderRegionInput],
    bidi_regions: &[BidiRegionInput],
    mut emit: impl FnMut(ShapingRegionStep),
) {
    let mut bidi_index = 0usize;

    for (ph_idx, placeholder) in placeholders.iter().enumerate() {
        if placeholder.text_before.width() > 0 {
            while bidi_index < bidi_regions.len() {
                let bidi = bidi_regions[bidi_index];
                let start = bidi.start.max(placeholder.text_before.start);
                let end = bidi.end.min(placeholder.text_before.end);

                emit(ShapingRegionStep::TextRegion {
                    start,
                    end,
                    bidi_level: bidi.level,
                });

                if end == bidi.end {
                    bidi_index += 1;
                } else {
                    break;
                }
            }
        }

        if placeholder.range.width() == 0 {
            continue;
        }

        let bidi_level = if bidi_index < bidi_regions.len() {
            bidi_regions[bidi_index].level
        } else {
            2
        };
        emit(ShapingRegionStep::Placeholder {
            placeholder_index: ph_idx,
            bidi_level,
        });
    }
}

/// Exact port of `OneLineShaper::iterateThroughShapingRegions` region/placeholder scheduling.
pub fn plan_shaping_regions(
    placeholders: &[PlaceholderRegionInput],
    bidi_regions: &[BidiRegionInput],
) -> Vec<ShapingRegionStep> {
    let mut steps = Vec::new();
    plan_shaping_regions_cb(placeholders, bidi_regions, |s| steps.push(s));
    steps
}

/// Next fallback candidate produced by `FallbackBlockScanner`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FallbackCandidate {
    /// Exhausted all bytes in the unresolved block without resolving it.
    Exhausted,
    /// Try regular fallback for `codepoint`.
    Codepoint(i32),
    /// Try emoji fallback for `emoji_start`.
    Emoji(i32),
}

/// Safe Rust state machine for the inner fallback loop of `OneLineShaper::matchResolvedFonts`.
pub struct FallbackBlockScanner {
    offset: usize,
    already_tried_codepoints: FxHashSet<i32>,
    already_tried_typefaces: FxHashSet<u32>,
}

impl Default for FallbackBlockScanner {
    fn default() -> Self {
        Self::new()
    }
}

impl FallbackBlockScanner {
    pub fn new() -> Self {
        Self {
            offset: 0,
            already_tried_codepoints: FxHashSet::default(),
            already_tried_typefaces: FxHashSet::default(),
        }
    }

    /// Advances to the next untried codepoint or emoji sequence in `bytes`.
    pub fn next_candidate(
        &mut self,
        bytes: &[u8],
        is_emoji: impl Fn(i32) -> bool,
        is_emoji_component: impl Fn(i32) -> bool,
        is_regional_indicator: impl Fn(i32) -> bool,
    ) -> FallbackCandidate {
        if self.offset >= bytes.len() {
            return FallbackCandidate::Exhausted;
        }

        let mut codepoint: i32 = -1;
        let mut emoji_start: i32 = -1;
        while self.offset < bytes.len() {
            let slice = &bytes[self.offset..];
            if let Some((ep, consumed)) =
                get_emoji_sequence_start(slice, &is_emoji, &is_emoji_component, &is_regional_indicator)
            {
                self.offset += consumed;
                emoji_start = ep;
                break;
            } else {
                let (cp, consumed) = next_utf8_with_replacement(slice);
                self.offset += consumed;
                codepoint = cp;
                if self.already_tried_codepoints.insert(cp) {
                    break;
                }
            }
        }

        if emoji_start != -1 {
            FallbackCandidate::Emoji(emoji_start)
        } else if codepoint != -1 {
            FallbackCandidate::Codepoint(codepoint)
        } else {
            FallbackCandidate::Exhausted
        }
    }

    /// Returns `true` if `typeface_id` has not yet been tried on this block (and records it).
    pub fn mark_typeface_tried(&mut self, typeface_id: u32) -> bool {
        self.already_tried_typefaces.insert(typeface_id)
    }
}

/// Complete self-contained pure-Rust state machine for testing the full `OneLineShaper`
/// unresolved/resolved queue workflow end-to-end.
#[derive(Debug, Clone)]
pub struct SimRunBlock {
    pub run_id: Option<usize>,
    pub run_size: usize,
    pub text: IndexRange,
    pub glyphs: IndexRange,
}

#[derive(Default)]
pub struct OneLineShaperState {
    pub unresolved: VecDeque<SimRunBlock>,
    pub resolved: Vec<SimRunBlock>,
}

impl OneLineShaperState {
    pub fn new(initial_text: IndexRange) -> Self {
        let mut unresolved = VecDeque::new();
        unresolved.push_back(SimRunBlock {
            run_id: None,
            run_size: 0,
            text: initial_text,
            glyphs: IndexRange::default(),
        });
        Self {
            unresolved,
            resolved: Vec::new(),
        }
    }

    pub fn commit_run(&mut self, run_id: usize, view: &RunShapingView<'_>) {
        let old_unresolved_count = self.unresolved.len();
        let unresolved_glyph_ranges = view.sort_out_glyphs();
        for g in unresolved_glyph_ranges {
            if g.width() == 0 {
                continue;
            }
            let (last_same, last_text, last_glyphs) = match self.unresolved.back() {
                Some(b) if b.run_id == Some(run_id) => (true, b.text, b.glyphs),
                _ => (false, EMPTY_RANGE, EMPTY_RANGE),
            };
            match merge_or_append_unresolved(view, g, run_id, last_same, last_text, last_glyphs) {
                UnresolvedMergeAction::PushNew { text, glyphs } => {
                    self.unresolved.push_back(SimRunBlock {
                        run_id: Some(run_id),
                        run_size: view.size(),
                        text,
                        glyphs,
                    });
                }
                UnresolvedMergeAction::ExtendLastEnd {
                    new_text_end,
                    new_glyphs_end,
                } => {
                    if let Some(last) = self.unresolved.back_mut() {
                        last.text.end = new_text_end;
                        last.glyphs.end = new_glyphs_end;
                    }
                }
                UnresolvedMergeAction::Ignore => {}
                UnresolvedMergeAction::UnionLast {
                    new_text,
                    new_glyphs,
                } => {
                    if let Some(last) = self.unresolved.back_mut() {
                        last.text = new_text;
                        last.glyphs = new_glyphs;
                    }
                }
            }
        }

        let last_text = self.unresolved.back().map(|b| b.text);
        match commit_buffer_decision(
            old_unresolved_count,
            self.unresolved.len(),
            view.run_text_range,
            last_text,
        ) {
            CommitBufferAction::AddFullyResolved => {
                if !view.run_text_range.empty() {
                    self.resolved.push(SimRunBlock {
                        run_id: Some(run_id),
                        run_size: view.size(),
                        text: view.run_text_range,
                        glyphs: IndexRange::new(0, view.size()),
                    });
                }
            }
            CommitBufferAction::PreserveFrontRun => {
                let front_info = self
                    .unresolved
                    .front()
                    .and_then(|f| f.run_id.map(|id| (id, f.run_size, f.glyphs)));
                if let (Some((fid, fsize, fglyphs)), Some(back)) =
                    (front_info, self.unresolved.back_mut())
                {
                    back.run_id = Some(fid);
                    back.run_size = fsize;
                    back.glyphs = fglyphs;
                }
            }
            CommitBufferAction::FillGaps => {
                let new_slice: Vec<(IndexRange, IndexRange)> = self
                    .unresolved
                    .iter()
                    .skip(old_unresolved_count)
                    .map(|b| (b.text, b.glyphs))
                    .collect();
                let res = fill_gaps(
                    view.run_text_range,
                    view.size(),
                    view.left_to_right,
                    &new_slice,
                );
                for (block, new_t) in self
                    .unresolved
                    .iter_mut()
                    .skip(old_unresolved_count)
                    .zip(res.updated_unresolved_texts)
                {
                    block.text = new_t;
                }
                for piece in res.resolved_pieces {
                    self.resolved.push(SimRunBlock {
                        run_id: Some(run_id),
                        run_size: view.size(),
                        text: piece.text,
                        glyphs: piece.glyphs,
                    });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emoji_sequence_detection() {
        let is_emoji = |cp: i32| {
            matches!(
                cp,
                0x30..=0x39 | 0x23 | 0x2A | 0x1F600 | 0x1F1F7 | 0x1F1FA
            )
        };
        let is_emoji_comp = |cp: i32| matches!(cp, 0x30..=0x39 | 0x23 | 0x2A | 0x1F1F7 | 0x1F1FA);
        let is_ri = |cp: i32| matches!(cp, 0x1F1F7 | 0x1F1FA);

        // Plain digit is not an emoji sequence
        assert_eq!(
            get_emoji_sequence_start(b"0abc", is_emoji, is_emoji_comp, is_ri),
            None
        );
        // Keycap sequence: '0' + U+FE0F + U+20E3
        let keycap = "0\u{FE0F}\u{20E3}";
        assert_eq!(
            get_emoji_sequence_start(keycap.as_bytes(), is_emoji, is_emoji_comp, is_ri),
            Some((b'0' as i32, 1))
        );
        // Flag sequence: two regional indicators
        let flag = "\u{1F1F7}\u{1F1FA}";
        assert_eq!(
            get_emoji_sequence_start(flag.as_bytes(), is_emoji, is_emoji_comp, is_ri),
            Some((0x1F1F7, 4))
        );
        // Simple non-component emoji
        let smile = "\u{1F600}abc";
        assert_eq!(
            get_emoji_sequence_start(smile.as_bytes(), is_emoji, is_emoji_comp, is_ri),
            Some((0x1F600, 4))
        );
    }

    #[test]
    fn sort_out_glyphs_and_fill_gaps_ltr_and_control_crlf() {
        // Text: "a\r\nb?c" -> bytes 0..6, every byte is a grapheme start except LF after CR
        let props = vec![
            CODE_UNIT_GRAPHEME_START,                     // 0: 'a'
            CODE_UNIT_GRAPHEME_START | CODE_UNIT_CONTROL, // 1: '\r'
            CODE_UNIT_CONTROL,                            // 2: '\n' (same grapheme as CR)
            CODE_UNIT_GRAPHEME_START,                     // 3: 'b'
            CODE_UNIT_GRAPHEME_START,                     // 4: '?' (unresolved)
            CODE_UNIT_GRAPHEME_START,                     // 5: 'c'
        ];
        // Glyphs: 'a'=10, '\r'=0(ctrl), '\n'=0(ctrl), 'b'=11, '?'=0(unresolved), 'c'=12
        let glyphs = vec![10u16, 0, 0, 11, 0, 12];
        let clusters = vec![0u32, 1, 2, 3, 4, 5, 6];
        let view = RunShapingView {
            current_text_start: 0,
            run_text_range: IndexRange::new(0, 6),
            left_to_right: true,
            glyphs: &glyphs,
            cluster_indexes: &clusters,
            code_unit_properties: &props,
        };

        let unresolved = view.sort_out_glyphs();
        // CR and LF are control codepoints -> treated as resolved; only glyph 4 ('?') is unresolved
        assert_eq!(unresolved, vec![IndexRange::new(4, 5)]);

        let mut state = OneLineShaperState::new(IndexRange::new(0, 6));
        state.commit_run(1, &view);
        state.unresolved.pop_front(); // pop the initial block we just attempted

        assert_eq!(state.unresolved.len(), 1);
        assert_eq!(state.unresolved[0].text, IndexRange::new(4, 5));
        assert_eq!(state.resolved.len(), 2);
        assert_eq!(state.resolved[0].text, IndexRange::new(0, 4));
        assert_eq!(state.resolved[0].glyphs, IndexRange::new(0, 4));
        assert_eq!(state.resolved[1].text, IndexRange::new(5, 6));
        assert_eq!(state.resolved[1].glyphs, IndexRange::new(5, 6));
    }

    #[test]
    fn rtl_clustered_text_and_fill_gaps() {
        // RTL run covering text [0..4): visual glyphs 0..4 map to clusters 3, 2, 1, 0
        let props = vec![CODE_UNIT_GRAPHEME_START; 4];
        // Glyph 1 (cluster 2) is unresolved; glyphs 0 (cluster 3), 2 (cluster 1), 3 (cluster 0) resolved
        let glyphs = vec![20u16, 0, 22, 23];
        let clusters = vec![3u32, 2, 1, 0, 0];
        let view = RunShapingView {
            current_text_start: 0,
            run_text_range: IndexRange::new(0, 4),
            left_to_right: false,
            glyphs: &glyphs,
            cluster_indexes: &clusters,
            code_unit_properties: &props,
        };

        let unresolved = view.sort_out_glyphs();
        assert_eq!(unresolved, vec![IndexRange::new(1, 2)]);

        let mut g = unresolved[0];
        let text = view.clustered_text(&mut g);
        assert_eq!(g, IndexRange::new(1, 2));
        assert_eq!(text, IndexRange::new(2, 3));

        let fg = fill_gaps(IndexRange::new(0, 4), 4, false, &[(text, g)]);
        assert_eq!(fg.resolved_pieces.len(), 2);
        // First resolved gap in visual order: glyph [0..1) -> text [3..4)
        assert_eq!(fg.resolved_pieces[0].text, IndexRange::new(3, 4));
        assert_eq!(fg.resolved_pieces[0].glyphs, IndexRange::new(0, 1));
        // Second resolved gap in visual order: glyph [2..4) -> text [0..2)
        assert_eq!(fg.resolved_pieces[1].text, IndexRange::new(0, 2));
        assert_eq!(fg.resolved_pieces[1].glyphs, IndexRange::new(2, 4));
    }

    #[test]
    fn features_and_shaping_regions_and_fake_styles() {
        let mut feats = Vec::new();
        append_block_features(
            &mut feats,
            IndexRange::new(2, 10),
            &[(b"tnum", 1), (b"bad", 1)],
            1.5,
        );
        assert_eq!(feats.len(), 2);
        assert_eq!(feats[0].tag, u32::from_be_bytes(*b"tnum"));
        assert_eq!(feats[1].tag, u32::from_be_bytes(*b"liga"));
        assert_eq!(feats[1].value, 0);

        let adjusted = adjust_features_for_range(&feats, IndexRange::new(4, 8));
        assert_eq!(adjusted.len(), 2);
        assert_eq!(adjusted[0].start, 0);
        assert_eq!(adjusted[0].end, 4);

        let steps = plan_shaping_regions(
            &[
                PlaceholderRegionInput {
                    text_before: IndexRange::new(0, 5),
                    range: IndexRange::new(5, 6),
                },
                PlaceholderRegionInput {
                    text_before: IndexRange::new(6, 10),
                    range: IndexRange::new(10, 10),
                },
            ],
            &[
                BidiRegionInput {
                    start: 0,
                    end: 3,
                    level: 0,
                },
                BidiRegionInput {
                    start: 3,
                    end: 10,
                    level: 1,
                },
            ],
        );
        assert_eq!(
            steps,
            vec![
                ShapingRegionStep::TextRegion {
                    start: 0,
                    end: 3,
                    bidi_level: 0
                },
                ShapingRegionStep::TextRegion {
                    start: 3,
                    end: 5,
                    bidi_level: 1
                },
                ShapingRegionStep::Placeholder {
                    placeholder_index: 0,
                    bidi_level: 1
                },
                ShapingRegionStep::TextRegion {
                    start: 6,
                    end: 10,
                    bidi_level: 1
                },
            ]
        );

        // Fake bold / italic rules
        assert_eq!(
            compute_fake_font_style(
                true,
                FontStyle::new(700, 5, FontStyle::SLANT_ITALIC),
                FontStyle::new(400, 5, FontStyle::SLANT_UPRIGHT),
            ),
            (true, -0.25)
        );
        assert_eq!(
            compute_fake_font_style(
                false,
                FontStyle::new(700, 5, FontStyle::SLANT_ITALIC),
                FontStyle::new(400, 5, FontStyle::SLANT_UPRIGHT),
            ),
            (false, 0.0)
        );
    }

    #[test]
    fn fallback_scanner_dedups_codepoints_and_typefaces() {
        let mut scanner = FallbackBlockScanner::new();
        let text = "aab".as_bytes();
        let no = |_: i32| false;
        assert_eq!(
            scanner.next_candidate(text, no, no, no),
            FallbackCandidate::Codepoint('a' as i32)
        );
        // Second 'a' is skipped, advances to 'b'
        assert_eq!(
            scanner.next_candidate(text, no, no, no),
            FallbackCandidate::Codepoint('b' as i32)
        );
        assert_eq!(
            scanner.next_candidate(text, no, no, no),
            FallbackCandidate::Exhausted
        );

        assert!(scanner.mark_typeface_tried(42));
        assert!(!scanner.mark_typeface_tried(42));
    }

    #[test]
    fn plan_finish_drains_and_sorts_blocks() {
        let resolved = vec![FinishBlockMeta {
            has_run: true,
            run_size: 2,
            text: IndexRange::new(5, 7),
            glyphs: IndexRange::new(0, 2),
            source_index: 0,
            from_unresolved: false,
        }];
        let unresolved = vec![
            FinishBlockMeta {
                has_run: true,
                run_size: 4,
                text: IndexRange::new(0, 5),
                glyphs: IndexRange::new(0, 3),
                source_index: 0,
                from_unresolved: true,
            },
            FinishBlockMeta {
                has_run: false,
                run_size: 0,
                text: IndexRange::new(7, 7), // zero-width ignored
                glyphs: IndexRange::new(0, 0),
                source_index: 1,
                from_unresolved: true,
            },
        ];
        let plan = plan_finish(0, &resolved, &unresolved);
        assert_eq!(plan.added_unresolved_glyphs, 3);
        assert_eq!(plan.unresolved_codepoint_ranges, vec![IndexRange::new(0, 5)]);
        assert_eq!(plan.sorted_items.len(), 2);
        assert_eq!(plan.sorted_items[0].text, IndexRange::new(0, 5));
        assert!(!plan.sorted_items[0].is_fully_resolved);
        assert_eq!(plan.sorted_items[1].text, IndexRange::new(5, 7));
        assert!(plan.sorted_items[1].is_fully_resolved);
    }
}
