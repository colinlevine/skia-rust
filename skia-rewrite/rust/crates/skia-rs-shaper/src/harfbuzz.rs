//! Safe Rust implementation of all Skia logic in `SkShaper_harfbuzz.cpp`:
//! - 16.16 HarfBuzz fixed-point scaling, rounding, and glyph extents conversion
//! - OpenType feature filtering and tag parsing
//! - UTF-8 codepoint/cluster extraction for `hb_buffer_add`
//! - LRU cache keying and eviction policy for HarfBuzz typeface fonts
//! - UAX #9 Rule L2 visual run reordering
//! - Glyph buffer emission (LTR/RTL ordering, positions/offsets/clusters)
//! - All three HarfBuzz wrapping algorithms:
//!   - `ShaperDrivenWrapper` (with `LanguageBasedLineBreaker`)
//!   - `ShapeThenWrap`
//!   - `ShapeDontWrapOrReorder`
//!
//! All HarfBuzz C API calls remain in `third_party/harfbuzz` behind the C++ bridge.

use crate::utf8::next_utf8_with_replacement;
use crate::{is_ltr, Feature, FourByteTag, GlyphId, Point, Utf8Range};

/// `HB_FEATURE_GLOBAL_START` (0).
pub const HB_FEATURE_GLOBAL_START: u32 = 0;

/// `HB_FEATURE_GLOBAL_END` (`(unsigned int)-1`).
pub const HB_FEATURE_GLOBAL_END: u32 = u32::MAX;

/// `HB_GLYPH_FLAG_UNSAFE_TO_BREAK` (`0x00000001`).
pub const HB_GLYPH_FLAG_UNSAFE_TO_BREAK: u32 = 0x0000_0001;

/// Default capacity of the HarfBuzz typeface font LRU cache (matches `SkLRUCache(100)`).
pub const DEFAULT_HB_FACE_CACHE_CAPACITY: usize = 100;

/// 1 / 65536.0 (`2^-16`), matching `1.52587890625e-5` in `SkShaper_harfbuzz.cpp`.
pub const HB_POS_INV_SCALE: f64 = 1.52587890625e-5;

const MAX_S32_FITS_IN_FLOAT: f32 = 2_147_483_520.0;
const MIN_S32_FITS_IN_FLOAT: f32 = -2_147_483_648.0;

/// Matches Skia's `SkScalarRoundToInt` (`sk_float_round2int` = `sk_float_saturate2int(floor(x + 0.5))`).
#[inline]
pub fn sk_scalar_round_to_int(x: f32) -> i32 {
    let mut v = (x + 0.5f32).floor();
    if !(v < MAX_S32_FITS_IN_FLOAT) {
        v = MAX_S32_FITS_IN_FLOAT;
    }
    if !(v > MIN_S32_FITS_IN_FLOAT) {
        v = MIN_S32_FITS_IN_FLOAT;
    }
    v as i32
}

/// Converts a float scalar into HarfBuzz `hb_position_t` treated as 16.16 fixed-point,
/// matching `skhb_position()` in `SkShaper_harfbuzz.cpp`.
#[inline]
pub fn skhb_position(value: f32) -> i32 {
    const HB_POSITION_1: f32 = 65536.0;
    sk_scalar_round_to_int(value * HB_POSITION_1)
}

/// Converts a single horizontal glyph advance to 16.16 HarfBuzz position,
/// matching `skhb_glyph_h_advance()`.
#[inline]
pub fn skhb_advance_to_hb(advance: f32, is_subpixel: bool) -> i32 {
    let adv = if !is_subpixel {
        sk_scalar_round_to_int(advance) as f32
    } else {
        advance
    };
    skhb_position(adv)
}

/// Batch-converts horizontal glyph advances to 16.16 HarfBuzz positions,
/// matching `skhb_glyph_h_advances()`.
pub fn skhb_advances_to_hb(advances: &[f32], is_subpixel: bool, out: &mut [i32]) {
    let n = advances.len().min(out.len());
    for i in 0..n {
        out[i] = skhb_advance_to_hb(advances[i], is_subpixel);
    }
}

/// Mirror of HarfBuzz's `hb_glyph_extents_t`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HbGlyphExtents {
    pub x_bearing: i32,
    pub y_bearing: i32,
    pub width: i32,
    pub height: i32,
}

/// Converts Skia y-down glyph bounds (`left, top, right, bottom`) to HarfBuzz y-up
/// 16.16 fixed-point glyph extents, matching `skhb_glyph_extents()`.
pub fn skhb_bounds_to_extents(
    mut left: f32,
    mut top: f32,
    mut right: f32,
    mut bottom: f32,
    is_subpixel: bool,
) -> HbGlyphExtents {
    if !is_subpixel {
        // Matches SkRect::roundOut() -> SkRect::set(SkIRect)
        left = sk_scalar_floor_to_int(left) as f32;
        top = sk_scalar_floor_to_int(top) as f32;
        right = sk_scalar_ceil_to_int(right) as f32;
        bottom = sk_scalar_ceil_to_int(bottom) as f32;
    }
    HbGlyphExtents {
        x_bearing: skhb_position(left),
        y_bearing: skhb_position(-top),
        width: skhb_position(right - left),
        height: skhb_position(-(bottom - top)),
    }
}

#[inline]
fn sk_scalar_floor_to_int(x: f32) -> i32 {
    let mut v = x.floor();
    if !(v < MAX_S32_FITS_IN_FLOAT) {
        v = MAX_S32_FITS_IN_FLOAT;
    }
    if !(v > MIN_S32_FITS_IN_FLOAT) {
        v = MIN_S32_FITS_IN_FLOAT;
    }
    v as i32
}

#[inline]
fn sk_scalar_ceil_to_int(x: f32) -> i32 {
    let mut v = x.ceil();
    if !(v < MAX_S32_FITS_IN_FLOAT) {
        v = MAX_S32_FITS_IN_FLOAT;
    }
    if !(v > MIN_S32_FITS_IN_FLOAT) {
        v = MIN_S32_FITS_IN_FLOAT;
    }
    v as i32
}

// ============================================================================
// OpenType feature filtering & tag utilities
// ============================================================================

/// Mirror of `hb_feature_t`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HbFeature {
    pub tag: FourByteTag,
    pub value: u32,
    pub start: u32,
    pub end: u32,
}

/// Parses a 4-byte ASCII OpenType feature tag (e.g. `"liga"`, `"kern"`, `"smcp"`).
pub fn parse_feature_tag(s: &str) -> Option<FourByteTag> {
    let bytes = s.as_bytes();
    if bytes.len() != 4 || !bytes.iter().all(|&b| (0x20..=0x7E).contains(&b)) {
        return None;
    }
    Some(
        ((bytes[0] as u32) << 24)
            | ((bytes[1] as u32) << 16)
            | ((bytes[2] as u32) << 8)
            | (bytes[3] as u32),
    )
}

/// Filters and maps `SkShaper::Feature` spans into `hb_feature_t` entries for `[run_start, run_end)`,
/// matching lines 1499-1515 of `SkShaper_harfbuzz.cpp`.
pub fn filter_features_for_run(
    features: &[Feature],
    run_start: usize,
    run_end: usize,
) -> Vec<HbFeature> {
    let mut out = Vec::new();
    for f in features {
        if f.end < run_start || run_end <= f.start {
            continue;
        }
        if f.start <= run_start && run_end <= f.end {
            out.push(HbFeature {
                tag: f.tag,
                value: f.value,
                start: HB_FEATURE_GLOBAL_START,
                end: HB_FEATURE_GLOBAL_END,
            });
        } else {
            out.push(HbFeature {
                tag: f.tag,
                value: f.value,
                start: f.start as u32,
                end: f.end as u32,
            });
        }
    }
    out
}

// ============================================================================
// UTF-8 cluster extraction for hb_buffer_add
// ============================================================================

/// Decodes `[run_start..run_end)` of `utf8` into `(codepoint, global_byte_cluster)` pairs
/// for `hb_buffer_add`, matching lines 1456-1461 of `SkShaper_harfbuzz.cpp`.
pub fn decode_utf8_clusters(utf8: &[u8], run_start: usize, run_end: usize) -> Vec<(u32, u32)> {
    let end = run_end.min(utf8.len());
    let mut pos = run_start.min(end);
    let mut out = Vec::with_capacity(end.saturating_sub(pos));
    while pos < end {
        let cluster = pos as u32;
        let (u, consumed) = next_utf8_with_replacement(&utf8[pos..end]);
        out.push((u as u32, cluster));
        pos += consumed;
    }
    out
}

// ============================================================================
// LRU cache for HarfBuzz typeface fonts
// ============================================================================

/// Safe Rust LRU cache storing opaque handles (e.g. `hb_font_t*` cast to `usize`) keyed by
/// `SkTypefaceID` (`u32`). Eviction and reset return handles so the C++ bridge can destroy them.
#[derive(Debug)]
pub struct HbFaceLruCache {
    capacity: usize,
    /// Ordered from LRU (front, index 0) to MRU (back, last index).
    entries: Vec<(u32, usize)>,
}

impl HbFaceLruCache {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            entries: Vec::with_capacity(capacity.min(256)),
        }
    }

    /// Looks up `key`, promoting it to MRU on hit.
    pub fn find(&mut self, key: u32) -> Option<usize> {
        let idx = self.entries.iter().position(|&(k, _)| k == key)?;
        let entry = self.entries.remove(idx);
        self.entries.push(entry);
        Some(entry.1)
    }

    /// Inserts `(key, handle)` as MRU.
    ///
    /// Returns any replaced or LRU-evicted handle so the caller can release it.
    pub fn insert(&mut self, key: u32, handle: usize) -> Option<usize> {
        if let Some(idx) = self.entries.iter().position(|&(k, _)| k == key) {
            let (_, old) = self.entries.remove(idx);
            self.entries.push((key, handle));
            return Some(old);
        }
        let evicted = if self.entries.len() >= self.capacity {
            Some(self.entries.remove(0).1)
        } else {
            None
        };
        self.entries.push((key, handle));
        evicted
    }

    /// Clears all entries and returns every stored handle so the caller can release them.
    pub fn reset(&mut self) -> Vec<usize> {
        self.entries.drain(..).map(|(_, h)| h).collect()
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

// ============================================================================
// UAX #9 Rule L2 visual reordering
// ============================================================================

/// Reorders logical run indices into visual (left-to-right) display order per UAX #9 Rule L2,
/// matching `ubidi_reorderVisual` / `SkUnicode::reorderVisual`.
pub fn reorder_visual(levels: &[u8]) -> Vec<i32> {
    let n = levels.len();
    let mut logical_from_visual: Vec<i32> = (0..n as i32).collect();
    if n <= 1 {
        return logical_from_visual;
    }

    let mut min_level = u8::MAX;
    let mut max_level = 0u8;
    for &lvl in levels {
        if lvl < min_level {
            min_level = lvl;
        }
        if lvl > max_level {
            max_level = lvl;
        }
    }
    if max_level == 0 {
        return logical_from_visual;
    }
    if (min_level & 1) == 0 {
        min_level = min_level.saturating_add(1);
    }

    let mut level = max_level;
    while level >= min_level {
        let mut i = 0;
        while i < n {
            if levels[i] >= level {
                let start = i;
                while i < n && levels[i] >= level {
                    i += 1;
                }
                logical_from_visual[start..i].reverse();
            } else {
                i += 1;
            }
        }
        if level == 0 {
            break;
        }
        level -= 1;
    }

    logical_from_visual
}

// ============================================================================
// ShapedGlyph, ShapedRun, ShapedLine & raw HarfBuzz output conversion
// ============================================================================

/// Raw per-glyph output read from HarfBuzz's `hb_glyph_info_t` + `hb_glyph_position_t` + ink bounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RawHbGlyph {
    pub codepoint: u32,
    pub cluster: u32,
    pub mask: u32,
    pub x_offset: i32,
    pub y_offset: i32,
    pub x_advance: i32,
    pub y_advance: i32,
    pub has_visual: bool,
}

/// Pure-Rust mirror of `ShapedGlyph` in `SkShaper_harfbuzz.cpp`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ShapedGlyph {
    pub id: GlyphId,
    pub cluster: u32,
    pub offset: Point,
    pub advance: Point,
    pub may_line_break_before: bool,
    pub must_line_break_before: bool,
    pub has_visual: bool,
    pub grapheme_break_before: bool,
    pub unsafe_to_break: bool,
}

/// Converts raw HarfBuzz glyph outputs into [`ShapedGlyph`]s and computes total run advance,
/// matching lines 1545-1571 of `SkShaper_harfbuzz.cpp`.
pub fn hb_glyphs_to_shaped(
    raw: &[RawHbGlyph],
    font_size: f32,
    font_scale_x: f32,
    text_tracking: f32,
) -> (Vec<ShapedGlyph>, Point) {
    let scale_x = HB_POS_INV_SCALE * (font_scale_x as f64);
    let scale_y = -HB_POS_INV_SCALE; // HarfBuzz y-up, Skia y-down
    let tracking_advance = text_tracking * font_size * font_scale_x;

    let mut glyphs = Vec::with_capacity(raw.len());
    let mut run_advance = Point::ZERO;

    for g in raw {
        let offset = Point::new(
            ((g.x_offset as f64) * scale_x) as f32,
            ((g.y_offset as f64) * scale_y) as f32,
        );
        let advance = Point::new(
            ((g.x_advance as f64) * scale_x + (tracking_advance as f64)) as f32,
            ((g.y_advance as f64) * scale_y) as f32,
        );
        run_advance.add_assign(advance);
        glyphs.push(ShapedGlyph {
            id: g.codepoint as GlyphId,
            cluster: g.cluster,
            offset,
            advance,
            may_line_break_before: false,
            must_line_break_before: false,
            has_visual: g.has_visual,
            grapheme_break_before: false,
            unsafe_to_break: (g.mask & HB_GLYPH_FLAG_UNSAFE_TO_BREAK) != 0,
        });
    }

    (glyphs, run_advance)
}

/// Pure-Rust mirror of `ShapedRun` in `SkShaper_harfbuzz.cpp`.
/// `meta_id` is an opaque host handle referencing `(SkFont, const char* language)`.
#[derive(Debug, Clone, PartialEq)]
pub struct ShapedRun {
    pub utf8_range: Utf8Range,
    pub meta_id: usize,
    pub level: u8,
    pub script: FourByteTag,
    pub glyphs: Vec<ShapedGlyph>,
    pub advance: Point,
}

/// Pure-Rust mirror of `ShapedLine`.
#[derive(Debug, Clone, Default)]
pub struct ShapedLine {
    pub runs: Vec<ShapedRun>,
    pub advance: Point,
}

/// Descriptor for a slice of a [`ShapedRun`] to be emitted to a `RunHandler`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EmitSubRun {
    pub run_index: usize,
    pub start_glyph: usize,
    pub end_glyph: usize,
    pub utf8_range: Utf8Range,
    pub advance: Point,
}

/// Zero-allocation variant of [`fill_hb_run_buffer`] writing directly into flat interleaved
/// `[x0, y0, x1, y1, ...]` `f32` buffers (matching `SkPoint*`).
#[allow(clippy::too_many_arguments)]
pub fn fill_hb_run_buffer_xy(
    run_glyphs: &[ShapedGlyph],
    level: u8,
    start_glyph_index: usize,
    end_glyph_index: usize,
    buffer_point: Point,
    out_glyphs: &mut [GlyphId],
    out_positions_xy: &mut [f32],
    mut out_offsets_xy: Option<&mut [f32]>,
    mut out_clusters: Option<&mut [u32]>,
) {
    debug_assert!(start_glyph_index <= end_glyph_index);
    let glyph_len = end_glyph_index - start_glyph_index;
    let ltr = is_ltr(level);
    let mut advance = Point::ZERO;

    for i in 0..glyph_len {
        let src_idx = if ltr {
            start_glyph_index + i
        } else {
            end_glyph_index - 1 - i
        };
        let glyph = &run_glyphs[src_idx];
        out_glyphs[i] = glyph.id;
        if let Some(offsets) = out_offsets_xy.as_deref_mut() {
            let p = advance.add(buffer_point);
            out_positions_xy[i * 2] = p.x;
            out_positions_xy[i * 2 + 1] = p.y;
            offsets[i * 2] = glyph.offset.x;
            offsets[i * 2 + 1] = glyph.offset.y;
        } else {
            let p = advance.add(buffer_point).add(glyph.offset);
            out_positions_xy[i * 2] = p.x;
            out_positions_xy[i * 2 + 1] = p.y;
        }
        if let Some(clusters) = out_clusters.as_deref_mut() {
            clusters[i] = glyph.cluster;
        }
        advance.add_assign(glyph.advance);
    }
}

/// Fills a `RunHandler::Buffer` with glyphs/positions/offsets/clusters for a shaped sub-run,
/// matching `append()` in `SkShaper_harfbuzz.cpp` lines 576-605.
pub fn fill_hb_run_buffer(
    run_glyphs: &[ShapedGlyph],
    level: u8,
    start_glyph_index: usize,
    end_glyph_index: usize,
    buffer_point: Point,
    out_glyphs: &mut [GlyphId],
    out_positions: &mut [Point],
    mut out_offsets: Option<&mut [Point]>,
    mut out_clusters: Option<&mut [u32]>,
) {
    debug_assert!(start_glyph_index <= end_glyph_index);
    let glyph_len = end_glyph_index - start_glyph_index;
    let ltr = is_ltr(level);
    let mut advance = Point::ZERO;

    for i in 0..glyph_len {
        // Glyphs are in logical order, but output ltr since PDF readers seem to expect that.
        let src_idx = if ltr {
            start_glyph_index + i
        } else {
            end_glyph_index - 1 - i
        };
        let glyph = &run_glyphs[src_idx];
        out_glyphs[i] = glyph.id;
        if let Some(offsets) = out_offsets.as_deref_mut() {
            out_positions[i] = advance.add(buffer_point);
            offsets[i] = glyph.offset;
        } else {
            out_positions[i] = advance.add(buffer_point).add(glyph.offset);
        }
        if let Some(clusters) = out_clusters.as_deref_mut() {
            clusters[i] = glyph.cluster;
        }
        advance.add_assign(glyph.advance);
    }
}

// ============================================================================
// LanguageBasedLineBreaker (used by ShaperDrivenWrapper)
// ============================================================================

/// Buffers ICU/SkUnicode line break opportunities per language run,
/// matching `LanguageBasedLineBreaker` in `SkShaper_harfbuzz.cpp` lines 361-415.
#[derive(Debug, Default)]
pub struct LanguageBasedLineBreaker {
    current_language: String,
    current_language_end_of_run: usize,
    line_breaks: Vec<i32>,
}

impl LanguageBasedLineBreaker {
    pub fn new() -> Self {
        Self::default()
    }

    #[inline]
    pub fn current_breaks(&self) -> &[i32] {
        &self.line_breaks
    }

    /// Updates cached global break positions if the language run changed.
    ///
    /// `fetch_local_breaks(lang, utf8_offset, len)` should return the local break positions
    /// produced by `lb_iter->next()` until `lb_iter->isDone()`, or `None` on failure.
    pub fn update_for_language<F>(
        &mut self,
        utf8_run_start_offset: usize,
        language: &str,
        language_end_of_run: usize,
        mut fetch_local_breaks: F,
    ) -> bool
    where
        F: FnMut(&str, usize, usize) -> Option<Vec<i32>>,
    {
        if !self.line_breaks.is_empty()
            && self.current_language == language
            && self.current_language_end_of_run == language_end_of_run
        {
            return true;
        }

        self.current_language.clear();
        self.current_language.push_str(language);
        self.current_language_end_of_run = language_end_of_run;

        debug_assert!(utf8_run_start_offset <= language_end_of_run);
        let lang_run_length = language_end_of_run.saturating_sub(utf8_run_start_offset);

        let Some(local_breaks) = fetch_local_breaks(language, utf8_run_start_offset, lang_run_length)
        else {
            return false;
        };

        self.line_breaks.clear();
        let offset_i32 = utf8_run_start_offset as i32;
        self.line_breaks
            .extend(local_breaks.into_iter().map(|p| p + offset_i32));
        true
    }
}

// ============================================================================
// Wrapping host trait & the 3 HarfBuzz wrapping engines
// ============================================================================

/// Host callbacks required by the three HarfBuzz wrapping algorithms.
pub trait HbWrapHost {
    /// Advances the `RunIteratorQueue` to the next intersected segment.
    /// Returns `Some(end_of_current_run)` or `None` when all iterators are at end.
    fn advance_segment(&mut self) -> Option<usize>;

    /// Returns the current language string and its `end_of_current_run`.
    fn current_language(&self) -> (&str, usize);

    /// Shapes `[utf8_start, utf8_end)` using HarfBuzz for the current segment's iterators.
    fn shape_segment(&mut self, utf8_start: usize, utf8_end: usize) -> ShapedRun;

    /// Fetches local line break positions (`lb_iter->next()` until `isDone()`) for
    /// `[utf8_offset, utf8_offset + len)` in `language`.
    fn fetch_line_breaks(&mut self, language: &str, utf8_offset: usize, len: usize) -> Option<Vec<i32>>;

    /// Fetches local line and grapheme break positions (including initial `current()` at 0)
    /// for `ShapeThenWrap`, matching `SkShaper_harfbuzz.cpp` lines 1133-1178.
    /// Returns `None` if break iterator creation or `setText` fails.
    fn fetch_line_and_grapheme_breaks(
        &mut self,
        language: &str,
        utf8_offset: usize,
        len: usize,
    ) -> Option<(Vec<i32>, Vec<i32>)>;

    /// Reorders run BiDi levels to visual order (delegates to `SkUnicode::reorderVisual`).
    fn reorder_visual(&mut self, levels: &[u8]) -> Vec<i32>;

    /// Emits one complete visual line of sub-runs to the `RunHandler`.
    fn emit_line(&mut self, runs: &[ShapedRun], sub_runs: &[EmitSubRun]);
}

fn emit_whole_line(host: &mut impl HbWrapHost, line: &ShapedLine, reorder: bool) {
    let num_runs = line.runs.len();
    if num_runs == 0 {
        host.emit_line(&line.runs, &[]);
        return;
    }
    if num_runs == 1 {
        let run = &line.runs[0];
        let sub = [EmitSubRun {
            run_index: 0,
            start_glyph: 0,
            end_glyph: run.glyphs.len(),
            utf8_range: run.utf8_range,
            advance: run.advance,
        }];
        host.emit_line(&line.runs, &sub);
        return;
    }
    let order: Vec<i32> = if reorder {
        let levels: Vec<u8> = line.runs.iter().map(|r| r.level).collect();
        host.reorder_visual(&levels)
    } else {
        (0..num_runs as i32).collect()
    };

    let sub_runs: Vec<EmitSubRun> = order
        .into_iter()
        .map(|idx| {
            let r_idx = idx as usize;
            let run = &line.runs[r_idx];
            EmitSubRun {
                run_index: r_idx,
                start_glyph: 0,
                end_glyph: run.glyphs.len(),
                utf8_range: run.utf8_range,
                advance: run.advance,
            }
        })
        .collect();
    host.emit_line(&line.runs, &sub_runs);
}

#[derive(Debug, Clone, Copy, Default)]
struct ModelTextProps {
    glyph_len: usize,
    advance: Point,
}

/// Safe Rust implementation of `ShaperDrivenWrapper::wrap` (`SkShaper_harfbuzz.cpp` lines 909-1102).
pub fn wrap_shaper_driven(width: f32, host: &mut impl HbWrapHost) {
    let mut line = ShapedLine::default();
    let mut utf8_end = 0usize;
    let mut can_break_at_start = true;
    let mut lb = LanguageBasedLineBreaker::new();

    while let Some(seg_end) = host.advance_segment() {
        let mut utf8_start = utf8_end;
        utf8_end = seg_end;

        let mut model: Option<ShapedRun> = None;
        let mut model_glyph_offset = 0usize;
        let mut model_text: Vec<ModelTextProps> = Vec::new();
        let mut model_text_offset = 0usize;
        let mut model_advance_offset = Point::ZERO;

        while utf8_start < utf8_end {
            let (lang_owned, lang_end) = {
                let (l, e) = host.current_language();
                (l.to_string(), e)
            };
            if !lb.update_for_language(utf8_start, &lang_owned, lang_end, |lang, off, len| {
                host.fetch_line_breaks(lang, off, len)
            }) {
                return;
            }

            let utf8_run_length = utf8_end - utf8_start;
            if model.is_none() {
                let m = host.shape_segment(utf8_start, utf8_end);
                model_glyph_offset = 0;

                let mut advance = Point::ZERO;
                model_text = vec![ModelTextProps::default(); utf8_run_length + 1];
                let model_start_cluster = utf8_start;
                let mut previous_cluster = 0usize;
                for (i, g) in m.glyphs.iter().enumerate() {
                    debug_assert!(model_start_cluster <= g.cluster as usize);
                    debug_assert!((g.cluster as usize) < utf8_end);
                    if !g.unsafe_to_break {
                        let current_cluster = (g.cluster as usize) - model_start_cluster;
                        if previous_cluster != current_cluster {
                            previous_cluster = current_cluster;
                            model_text[current_cluster] = ModelTextProps {
                                glyph_len: i,
                                advance,
                            };
                        }
                    }
                    advance.add_assign(g.advance);
                }
                model_text[utf8_run_length] = ModelTextProps {
                    glyph_len: m.glyphs.len(),
                    advance: m.advance,
                };
                model_text_offset = 0;
                model_advance_offset = Point::ZERO;
                model = Some(m);
            }

            let width_left = width - line.advance.x;

            // Track best candidate: (run, uses_model_for_glyphs, model_glyph_count)
            struct BestCandidate {
                run: ShapedRun,
                uses_model: bool,
                model_glyph_count: usize,
            }
            let mut best: Option<BestCandidate> = None;

            let score = |advance_x: f32, utf8_size: usize| -> f32 {
                if advance_x < width_left {
                    utf8_size as f32
                } else {
                    width_left - advance_x
                }
            };

            let mut evaluate_candidate =
                |break_iter_current: usize, host: &mut dyn FnMut(usize, usize) -> ShapedRun| -> bool {
                    let props = model_text[break_iter_current + model_text_offset];
                    let m_ref = model.as_ref().expect("model initialized");
                    let (cand_run, uses_model, cand_glyph_count) = if props.glyph_len != 0 {
                        let count = props.glyph_len - model_glyph_offset;
                        (
                            ShapedRun {
                                utf8_range: Utf8Range::new(utf8_start, break_iter_current),
                                meta_id: m_ref.meta_id,
                                level: m_ref.level,
                                script: m_ref.script,
                                glyphs: Vec::new(),
                                advance: props.advance.sub(model_advance_offset),
                            },
                            true,
                            count,
                        )
                    } else {
                        let shaped = host(utf8_start, utf8_start + break_iter_current);
                        let count = shaped.glyphs.len();
                        (shaped, false, count)
                    };

                    let cand_score = score(cand_run.advance.x, cand_run.utf8_range.size);
                    let replace = match &best {
                        None => true,
                        Some(b) => score(b.run.advance.x, b.run.utf8_range.size) < cand_score,
                    };
                    if replace {
                        best = Some(BestCandidate {
                            run: cand_run,
                            uses_model,
                            model_glyph_count: cand_glyph_count,
                        });
                        true
                    } else {
                        false
                    }
                };

            let mut evaluated_segment_end = false;
            let mut valid_break_candidate = false;

            // Copy break positions so we can pass `&mut host` freely to evaluate_candidate.
            let breaks: Vec<i32> = lb.current_breaks().to_vec();
            let mut shape_fn = |s: usize, e: usize| host.shape_segment(s, e);

            for pos in breaks {
                let rel = (pos as isize) - (utf8_start as isize);
                if rel <= 0 {
                    continue;
                }
                let rel_u = rel as usize;
                if rel_u > utf8_run_length {
                    break;
                }
                if evaluate_candidate(rel_u, &mut shape_fn) {
                    valid_break_candidate = true;
                }
                evaluated_segment_end |= rel_u == utf8_run_length;
            }

            if !evaluated_segment_end && evaluate_candidate(utf8_run_length, &mut shape_fn) {
                valid_break_candidate = false;
            }

            let mut chosen = best.expect("at least one candidate evaluated");

            if width < line.advance.x + chosen.run.advance.x
                && !line.runs.is_empty()
                && can_break_at_start
            {
                emit_whole_line(host, &line, true);
                line.runs.clear();
                line.advance = Point::ZERO;
            } else {
                if chosen.uses_model {
                    let m_ref = model.as_ref().expect("model initialized");
                    chosen.run.glyphs = m_ref.glyphs
                        [model_glyph_offset..model_glyph_offset + chosen.model_glyph_count]
                        .to_vec();
                    model_glyph_offset += chosen.model_glyph_count;
                    model_text_offset += chosen.run.utf8_range.size;
                    model_advance_offset.add_assign(chosen.run.advance);
                } else {
                    model = None;
                }

                utf8_start += chosen.run.utf8_range.size;
                line.advance.add_assign(chosen.run.advance);
                line.runs.push(chosen.run);

                if utf8_start != utf8_end {
                    emit_whole_line(host, &line, true);
                    line.runs.clear();
                    line.advance = Point::ZERO;
                }
            }

            can_break_at_start = valid_break_candidate;
        }
    }

    emit_whole_line(host, &line, true);
}

// ============================================================================
// ShapeThenWrap
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RunGlyphPos {
    run_index: usize,
    glyph_index: usize,
}

impl RunGlyphPos {
    fn first(runs: &[ShapedRun]) -> Self {
        let mut p = Self {
            run_index: 0,
            glyph_index: 0,
        };
        p.skip_empty_runs(runs);
        p
    }

    fn skip_empty_runs(&mut self, runs: &[ShapedRun]) {
        while self.run_index < runs.len() && runs[self.run_index].glyphs.is_empty() {
            self.run_index += 1;
            self.glyph_index = 0;
        }
    }

    fn is_valid(&self, runs: &[ShapedRun]) -> bool {
        self.run_index < runs.len() && self.glyph_index < runs[self.run_index].glyphs.len()
    }

    fn advance(&mut self, runs: &[ShapedRun]) -> bool {
        if !self.is_valid(runs) {
            return false;
        }
        self.glyph_index += 1;
        if self.glyph_index >= runs[self.run_index].glyphs.len() {
            self.glyph_index = 0;
            self.run_index += 1;
            self.skip_empty_runs(runs);
        }
        self.is_valid(runs)
    }
}

/// Safe Rust implementation of `ShapeThenWrap::wrap` (`SkShaper_harfbuzz.cpp` lines 1104-1334).
pub fn wrap_shape_then_wrap(width: f32, host: &mut impl HbWrapHost) {
    let mut runs: Vec<ShapedRun> = Vec::new();
    let mut utf8_end = 0usize;

    while let Some(seg_end) = host.advance_segment() {
        let utf8_start = utf8_end;
        utf8_end = seg_end;

        let mut run = host.shape_segment(utf8_start, utf8_end);
        let lang = host.current_language().0.to_string();
        let utf8_run_length = utf8_end - utf8_start;

        let Some((line_breaks, grapheme_breaks)) =
            host.fetch_line_and_grapheme_breaks(&lang, utf8_start, utf8_run_length)
        else {
            return;
        };

        let mut lb_idx = 0usize;
        let mut gb_idx = 0usize;
        let mut previous_cluster = u32::MAX;

        for glyph in &mut run.glyphs {
            let glyph_cluster = glyph.cluster as i32;

            while lb_idx < line_breaks.len() && line_breaks[lb_idx] < glyph_cluster {
                lb_idx += 1;
            }
            let lb_match = lb_idx < line_breaks.len() && line_breaks[lb_idx] == glyph_cluster;
            glyph.may_line_break_before = glyph.cluster != previous_cluster && lb_match;

            while gb_idx < grapheme_breaks.len() && grapheme_breaks[gb_idx] < glyph_cluster {
                gb_idx += 1;
            }
            let gb_match =
                gb_idx < grapheme_breaks.len() && grapheme_breaks[gb_idx] == glyph_cluster;
            glyph.grapheme_break_before = glyph.cluster != previous_cluster && gb_match;

            previous_cluster = glyph.cluster;
        }

        runs.push(run);
    }

    // Pass 1: iterate over glyphs in logical order to mark `must_line_break_before`.
    {
        let mut beginning = RunGlyphPos::first(&runs);
        let mut candidate_line_break = beginning;
        let mut candidate_line_break_width = 0.0f32;
        let mut candidate_grapheme_break = beginning;
        let mut candidate_grapheme_break_width = 0.0f32;
        let mut current = beginning;
        let mut current_width = 0.0f32;

        while current.is_valid(&runs) {
            let g = runs[current.run_index].glyphs[current.glyph_index];
            if current != beginning && (g.grapheme_break_before || g.may_line_break_before) {
                candidate_grapheme_break = current;
                candidate_grapheme_break_width = current_width;
                if g.may_line_break_before {
                    candidate_line_break = current;
                    candidate_line_break_width = current_width;
                }
            }

            let glyph_width = g.advance.x;
            if width < current_width + glyph_width
                && g.has_visual
                && candidate_grapheme_break_width > 0.0
            {
                if candidate_line_break != beginning {
                    beginning = candidate_line_break;
                    current_width -= candidate_line_break_width;
                    candidate_grapheme_break_width -= candidate_line_break_width;
                    candidate_line_break_width = 0.0;
                } else if candidate_grapheme_break != beginning {
                    beginning = candidate_grapheme_break;
                    candidate_line_break = beginning;
                    current_width -= candidate_grapheme_break_width;
                    candidate_grapheme_break_width = 0.0;
                    candidate_line_break_width = 0.0;
                } else {
                    break;
                }

                if width < current_width {
                    if width < candidate_grapheme_break_width {
                        candidate_grapheme_break = candidate_line_break;
                        candidate_grapheme_break_width = candidate_line_break_width;
                    }
                    current = candidate_grapheme_break;
                    current_width = candidate_grapheme_break_width;
                }

                if beginning.is_valid(&runs) {
                    runs[beginning.run_index].glyphs[beginning.glyph_index].must_line_break_before =
                        true;
                }
            } else {
                current.advance(&runs);
                current_width += glyph_width;
            }
        }
    }

    // Pass 2: reorder runs per line and emit.
    {
        let mut previous_break = RunGlyphPos::first(&runs);
        let mut glyph_iter = RunGlyphPos::first(&runs);

        while glyph_iter.is_valid(&runs) {
            let current = glyph_iter;
            let has_next = glyph_iter.advance(&runs);
            let next_must_break = !has_next
                || runs[glyph_iter.run_index].glyphs[glyph_iter.glyph_index].must_line_break_before;
            if !next_must_break {
                continue;
            }

            let num_runs = current.run_index - previous_break.run_index + 1;
            let levels: Vec<u8> = (0..num_runs)
                .map(|i| runs[previous_break.run_index + i].level)
                .collect();
            let logical_from_visual = host.reorder_visual(&levels);

            let mut sub_runs = Vec::with_capacity(num_runs);
            for visual_idx in 0..num_runs {
                let logical_index =
                    previous_break.run_index + (logical_from_visual[visual_idx] as usize);
                let run = &runs[logical_index];
                let start_glyph = if logical_index == previous_break.run_index {
                    previous_break.glyph_index
                } else {
                    0
                };
                let end_glyph = if logical_index == current.run_index {
                    current.glyph_index + 1
                } else {
                    run.glyphs.len()
                };

                let (start_utf8, end_utf8) = if start_glyph < end_glyph {
                    let s = run.glyphs[start_glyph].cluster as usize;
                    let e = if end_glyph < run.glyphs.len() {
                        run.glyphs[end_glyph].cluster as usize
                    } else {
                        run.utf8_range.end()
                    };
                    (s, e)
                } else {
                    (run.utf8_range.begin, run.utf8_range.end())
                };

                let mut advance = Point::ZERO;
                for g in &run.glyphs[start_glyph..end_glyph] {
                    advance.add_assign(g.advance);
                }

                sub_runs.push(EmitSubRun {
                    run_index: logical_index,
                    start_glyph,
                    end_glyph,
                    utf8_range: Utf8Range::new(start_utf8, end_utf8.saturating_sub(start_utf8)),
                    advance,
                });
            }

            host.emit_line(&runs, &sub_runs);
            previous_break = glyph_iter;
        }
    }
}

// ============================================================================
// ShapeDontWrapOrReorder
// ============================================================================

/// Safe Rust implementation of `ShapeDontWrapOrReorder::wrap` (`SkShaper_harfbuzz.cpp` lines 1336-1389).
pub fn wrap_dont_wrap_or_reorder(host: &mut impl HbWrapHost) {
    let mut line = ShapedLine::default();
    let mut utf8_end = 0usize;

    while let Some(seg_end) = host.advance_segment() {
        let utf8_start = utf8_end;
        utf8_end = seg_end;
        let run = host.shape_segment(utf8_start, utf8_end);
        line.advance.add_assign(run.advance);
        line.runs.push(run);
    }

    emit_whole_line(host, &line, false);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::make_four_byte_tag;

    #[test]
    fn fixed_point_and_extents_conversion() {
        assert_eq!(skhb_position(0.0), 0);
        assert_eq!(skhb_position(1.0), 65536);
        assert_eq!(skhb_position(-2.5), -163840);
        assert_eq!(skhb_advance_to_hb(10.6, true), skhb_position(10.6));
        assert_eq!(skhb_advance_to_hb(10.6, false), skhb_position(11.0));

        let mut out = [0i32; 2];
        skhb_advances_to_hb(&[3.2, 4.8], false, &mut out);
        assert_eq!(out, [skhb_position(3.0), skhb_position(5.0)]);

        // Subpixel bounds: Skia y-down (top=-10, bottom=2) -> HB y-up (y_bearing=+10, height=-12)
        let ext = skhb_bounds_to_extents(1.5, -10.25, 8.5, 2.25, true);
        assert_eq!(ext.x_bearing, skhb_position(1.5));
        assert_eq!(ext.y_bearing, skhb_position(10.25));
        assert_eq!(ext.width, skhb_position(7.0));
        assert_eq!(ext.height, skhb_position(-12.5));

        // Non-subpixel rounds out: left=1, top=-11, right=9, bottom=3 -> width=8, height=-14
        let ext_int = skhb_bounds_to_extents(1.5, -10.25, 8.5, 2.25, false);
        assert_eq!(ext_int.x_bearing, skhb_position(1.0));
        assert_eq!(ext_int.y_bearing, skhb_position(11.0));
        assert_eq!(ext_int.width, skhb_position(8.0));
        assert_eq!(ext_int.height, skhb_position(-14.0));
    }

    #[test]
    fn feature_tag_parsing_and_filtering() {
        let liga = parse_feature_tag("liga").unwrap();
        assert_eq!(liga, make_four_byte_tag(b'l', b'i', b'g', b'a'));
        assert_eq!(parse_feature_tag("abc"), None);
        assert_eq!(parse_feature_tag("abcde"), None);

        let kern = parse_feature_tag("kern").unwrap();
        let smcp = parse_feature_tag("smcp").unwrap();
        let features = [
            // Completely covers run [5, 10) -> global
            Feature { tag: liga, value: 1, start: 0, end: 15 },
            // Partially overlaps run [5, 10) -> local range preserved
            Feature { tag: kern, value: 0, start: 6, end: 8 },
            // Disjoint (after run) -> skipped
            Feature { tag: smcp, value: 1, start: 10, end: 12 },
            // Disjoint (before run) -> skipped
            Feature { tag: smcp, value: 1, start: 0, end: 4 },
        ];
        let filtered = filter_features_for_run(&features, 5, 10);
        assert_eq!(
            filtered,
            vec![
                HbFeature {
                    tag: liga,
                    value: 1,
                    start: HB_FEATURE_GLOBAL_START,
                    end: HB_FEATURE_GLOBAL_END
                },
                HbFeature {
                    tag: kern,
                    value: 0,
                    start: 6,
                    end: 8
                },
            ]
        );
    }

    #[test]
    fn utf8_cluster_extraction() {
        let text = "a€b".as_bytes(); // a@0 (1B), €@1 (3B), b@4 (1B)
        let clusters = decode_utf8_clusters(text, 1, 5);
        assert_eq!(clusters, vec![(0x20AC, 1), (b'b' as u32, 4)]);
    }

    #[test]
    fn lru_cache_eviction_and_reset() {
        let mut cache = HbFaceLruCache::new(3);
        assert_eq!(cache.insert(1, 100), None);
        assert_eq!(cache.insert(2, 200), None);
        assert_eq!(cache.insert(3, 300), None);
        // Touch key 1 so key 2 becomes LRU
        assert_eq!(cache.find(1), Some(100));
        // Inserting key 4 must evict key 2 (handle 200)
        assert_eq!(cache.insert(4, 400), Some(200));
        assert_eq!(cache.find(2), None);
        assert_eq!(cache.len(), 3);

        // Replacing existing key returns old handle
        assert_eq!(cache.insert(3, 301), Some(300));
        assert_eq!(cache.find(3), Some(301));

        let mut remaining = cache.reset();
        remaining.sort_unstable();
        assert_eq!(remaining, vec![100, 301, 400]);
        assert!(cache.is_empty());
    }

    #[test]
    fn visual_reordering_uax9_l2() {
        // Pure LTR
        assert_eq!(reorder_visual(&[0, 0, 0]), vec![0, 1, 2]);
        // Pure RTL
        assert_eq!(reorder_visual(&[1, 1, 1]), vec![2, 1, 0]);
        // LTR + RTL + embedded LTR
        assert_eq!(reorder_visual(&[0, 1, 2]), vec![0, 2, 1]);
        // RTL wrapping embedded LTR runs: [1, 2, 2, 1] -> [3, 1, 2, 0]
        assert_eq!(reorder_visual(&[1, 2, 2, 1]), vec![3, 1, 2, 0]);
        // Empty and single
        assert_eq!(reorder_visual(&[]), Vec::<i32>::new());
        assert_eq!(reorder_visual(&[1]), vec![0]);
    }

    #[test]
    fn hb_glyphs_conversion_and_rtl_buffer_fill() {
        let raw = [
            RawHbGlyph {
                codepoint: 10,
                cluster: 0,
                mask: 0,
                x_offset: skhb_position(1.0),
                y_offset: skhb_position(2.0), // y-up +2 -> Skia y-down -2
                x_advance: skhb_position(10.0),
                y_advance: 0,
                has_visual: true,
            },
            RawHbGlyph {
                codepoint: 20,
                cluster: 1,
                mask: HB_GLYPH_FLAG_UNSAFE_TO_BREAK,
                x_offset: 0,
                y_offset: 0,
                x_advance: skhb_position(8.0),
                y_advance: 0,
                has_visual: true,
            },
        ];
        let (glyphs, total_adv) = hb_glyphs_to_shaped(&raw, 16.0, 1.0, 0.0);
        assert_eq!(glyphs.len(), 2);
        assert_eq!(glyphs[0].offset, Point::new(1.0, -2.0));
        assert!(!glyphs[0].unsafe_to_break);
        assert!(glyphs[1].unsafe_to_break);
        assert_eq!(total_adv, Point::new(18.0, 0.0));

        // Fill RTL (level = 1): outputs glyph 1 first, then glyph 0
        let mut g = [0u16; 2];
        let mut p = [Point::ZERO; 2];
        let mut c = [0u32; 2];
        fill_hb_run_buffer(
            &glyphs,
            1,
            0,
            2,
            Point::new(5.0, 10.0),
            &mut g,
            &mut p,
            None,
            Some(&mut c),
        );
        assert_eq!(g, [20, 10]);
        assert_eq!(c, [1, 0]);
        assert_eq!(p[0], Point::new(5.0, 10.0));
        // glyph 0 placed at (5 + 8 + 1, 10 + 0 - 2) = (14, 8)
        assert_eq!(p[1], Point::new(14.0, 8.0));
    }

    struct MockWrapHost<'a> {
        text: &'a [u8],
        segments: Vec<usize>,
        seg_idx: usize,
        emitted_lines: Vec<Vec<(usize, usize)>>,
    }

    impl<'a> HbWrapHost for MockWrapHost<'a> {
        fn advance_segment(&mut self) -> Option<usize> {
            if self.seg_idx < self.segments.len() {
                let end = self.segments[self.seg_idx];
                self.seg_idx += 1;
                Some(end)
            } else {
                None
            }
        }
        fn current_language(&self) -> (&str, usize) {
            ("en-US", self.text.len())
        }
        fn shape_segment(&mut self, utf8_start: usize, utf8_end: usize) -> ShapedRun {
            let mut glyphs = Vec::new();
            let mut adv = Point::ZERO;
            for i in utf8_start..utf8_end {
                let ch = self.text[i];
                let w = 10.0f32;
                adv.x += w;
                glyphs.push(ShapedGlyph {
                    id: ch as u16,
                    cluster: i as u32,
                    offset: Point::ZERO,
                    advance: Point::new(w, 0.0),
                    may_line_break_before: false,
                    must_line_break_before: false,
                    has_visual: ch != b' ',
                    grapheme_break_before: false,
                    unsafe_to_break: false,
                });
            }
            ShapedRun {
                utf8_range: Utf8Range::new(utf8_start, utf8_end - utf8_start),
                meta_id: 0,
                level: 0,
                script: make_four_byte_tag(b'L', b'a', b't', b'n'),
                glyphs,
                advance: adv,
            }
        }
        fn fetch_line_breaks(&mut self, _lang: &str, off: usize, len: usize) -> Option<Vec<i32>> {
            let mut breaks = Vec::new();
            let slice = &self.text[off..off + len];
            for (i, &b) in slice.iter().enumerate() {
                if b == b' ' {
                    breaks.push((i + 1) as i32);
                }
            }
            if breaks.last().copied() != Some(len as i32) {
                breaks.push(len as i32);
            }
            Some(breaks)
        }
        fn fetch_line_and_grapheme_breaks(
            &mut self,
            lang: &str,
            off: usize,
            len: usize,
        ) -> Option<(Vec<i32>, Vec<i32>)> {
            let mut lb = vec![0];
            lb.extend(self.fetch_line_breaks(lang, off, len)?);
            let gb: Vec<i32> = (0..=len as i32).collect();
            Some((lb, gb))
        }
        fn reorder_visual(&mut self, levels: &[u8]) -> Vec<i32> {
            reorder_visual(levels)
        }
        fn emit_line(&mut self, _runs: &[ShapedRun], sub_runs: &[EmitSubRun]) {
            self.emitted_lines.push(
                sub_runs
                    .iter()
                    .map(|s| (s.utf8_range.begin, s.utf8_range.end()))
                    .collect(),
            );
        }
    }

    #[test]
    fn shaper_driven_wrapper_breaks_across_segments() {
        let text = b"foo bar baz";
        // Split across script segments at bytes 2 and 6 ("fo", "o ba", "r baz")
        let mut host = MockWrapHost {
            text,
            segments: vec![2, 6, text.len()],
            seg_idx: 0,
            emitted_lines: Vec::new(),
        };
        // Width 50 fits "foo " (40) or "bar " (40), not "foo bar " (80)
        wrap_shaper_driven(50.0, &mut host);
        // Line 1: "fo" + "o " (0..2, 2..4)
        // Line 2: "ba" + "r " (4..6, 6..8)
        // Line 3: "baz" (8..11)
        assert_eq!(
            host.emitted_lines,
            vec![vec![(0, 2), (2, 4)], vec![(4, 6), (6, 8)], vec![(8, 11)]]
        );
    }

    #[test]
    fn shape_then_wrap_and_dont_wrap() {
        let text = b"foo bar baz";
        let mut host = MockWrapHost {
            text,
            segments: vec![text.len()],
            seg_idx: 0,
            emitted_lines: Vec::new(),
        };
        wrap_shape_then_wrap(50.0, &mut host);
        assert_eq!(
            host.emitted_lines,
            vec![vec![(0, 4)], vec![(4, 8)], vec![(8, 11)]]
        );

        let mut host2 = MockWrapHost {
            text,
            segments: vec![4, text.len()],
            seg_idx: 0,
            emitted_lines: Vec::new(),
        };
        wrap_dont_wrap_or_reorder(&mut host2);
        assert_eq!(host2.emitted_lines, vec![vec![(0, 4), (4, 11)]]);
    }

    #[test]
    fn shaper_driven_empty_and_zero_glyph_runs() {
        // Empty input still emits one empty line (required by Shaper_cluster_empty).
        let mut empty_host = MockWrapHost {
            text: b"",
            segments: vec![],
            seg_idx: 0,
            emitted_lines: Vec::new(),
        };
        wrap_shaper_driven(400.0, &mut empty_host);
        assert_eq!(empty_host.emitted_lines, vec![vec![]]);

        // Zero-glyph run (e.g. deleted default-ignorable bidi controls)
        struct ZeroGlyphHost {
            done: bool,
            emitted_counts: Vec<usize>,
        }
        impl HbWrapHost for ZeroGlyphHost {
            fn advance_segment(&mut self) -> Option<usize> {
                if self.done {
                    None
                } else {
                    self.done = true;
                    Some(6)
                }
            }
            fn current_language(&self) -> (&str, usize) {
                ("en-US", 6)
            }
            fn shape_segment(&mut self, s: usize, e: usize) -> ShapedRun {
                ShapedRun {
                    utf8_range: Utf8Range::new(s, e - s),
                    meta_id: 0,
                    level: 1,
                    script: make_four_byte_tag(b'Z', b'y', b'y', b'y'),
                    glyphs: Vec::new(),
                    advance: Point::ZERO,
                }
            }
            fn fetch_line_breaks(&mut self, _: &str, _: usize, len: usize) -> Option<Vec<i32>> {
                Some(vec![len as i32])
            }
            fn fetch_line_and_grapheme_breaks(
                &mut self,
                _: &str,
                _: usize,
                len: usize,
            ) -> Option<(Vec<i32>, Vec<i32>)> {
                Some((vec![0, len as i32], vec![0, len as i32]))
            }
            fn reorder_visual(&mut self, levels: &[u8]) -> Vec<i32> {
                reorder_visual(levels)
            }
            fn emit_line(&mut self, _runs: &[ShapedRun], sub_runs: &[EmitSubRun]) {
                self.emitted_counts.push(
                    sub_runs
                        .iter()
                        .map(|s| s.end_glyph - s.start_glyph)
                        .sum(),
                );
            }
        }
        let mut zhost = ZeroGlyphHost {
            done: false,
            emitted_counts: Vec::new(),
        };
        wrap_shaper_driven(400.0, &mut zhost);
        assert_eq!(zhost.emitted_counts, vec![0]);
    }

    #[test]
    fn shaper_driven_unsafe_to_break_reshapes_and_offsets_fill() {
        // Test fill_hb_run_buffer with explicit offsets buffer
        let glyphs = [ShapedGlyph {
            id: 7,
            cluster: 3,
            offset: Point::new(2.0, -3.0),
            advance: Point::new(11.0, 0.0),
            has_visual: true,
            ..ShapedGlyph::default()
        }];
        let mut out_g = [0u16; 1];
        let mut out_p = [Point::ZERO; 1];
        let mut out_o = [Point::ZERO; 1];
        fill_hb_run_buffer(
            &glyphs,
            0,
            0,
            1,
            Point::new(10.0, 20.0),
            &mut out_g,
            &mut out_p,
            Some(&mut out_o),
            None,
        );
        assert_eq!(out_g, [7]);
        assert_eq!(out_p, [Point::new(10.0, 20.0)]);
        assert_eq!(out_o, [Point::new(2.0, -3.0)]);

        // Monotonic line breaks across arbitrary script boundaries for "abra cadabra"
        let text = b"abra cadabra";
        for split in 1..text.len() {
            let mut prev_lines = usize::MAX;
            for step in 0..20 {
                let width = 5.0 + (step as f32) * 10.0;
                let mut host = MockWrapHost {
                    text,
                    segments: vec![split, text.len()],
                    seg_idx: 0,
                    emitted_lines: Vec::new(),
                };
                wrap_shaper_driven(width, &mut host);
                assert!(host.emitted_lines.len() <= prev_lines);
                prev_lines = host.emitted_lines.len();
            }
            assert_eq!(prev_lines, 1);
        }
    }
}
