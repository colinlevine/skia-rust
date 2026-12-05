//! Safe Rust port of `modules/skplaintexteditor/src/shape.cpp`.
//!
//! Contains all line-wrapping baseline accumulation, `RunHandler` state machine,
//! glyph cluster selection-box geometry, and per-character cursor-box computation.

use crate::geometry::{Point, Rect, UNSET_RECT};
use crate::utf8::{count_utf8, next_utf8_codepoint_end};

/// Minimal font vertical metrics matching `SkFontMetrics` fields used by `shape.cpp`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct FontMetrics {
    pub ascent: f32,
    pub descent: f32,
    pub leading: f32,
}

/// Output of [`RunHandlerState::prepare_run_buffer`], providing clamped buffer sizes and
/// the current baseline position for `SkShaper::RunHandler::runBuffer`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RunBufferPrep {
    pub glyph_count: i32,
    pub utf8_range_size: i32,
    pub position: Point,
}

/// Pure-Rust shaping summary matching `SkPlainTextEditor::ShapeResult` (excluding `SkTextBlob`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ShapeResultData {
    pub line_break_offsets: Vec<usize>,
    pub glyph_bounds: Vec<Rect>,
    pub word_breaks: Vec<bool>,
    pub vertical_advance: i32,
}

/// Safe Rust state machine for `shape.cpp`'s `RunHandler`.
#[derive(Debug, Clone, Default)]
pub struct RunHandlerState {
    line_end_offsets: Vec<usize>,
    text_offset: usize,
    cluster_offset: i32,
    glyph_count: i32,
    max_run_ascent: f32,
    max_run_descent: f32,
    max_run_leading: f32,
    current_position: Point,
    offset: Point,
}

impl RunHandlerState {
    pub fn new() -> Self {
        Self::default()
    }

    #[inline]
    pub fn end_point(&self) -> Point {
        self.offset
    }

    #[inline]
    pub fn final_position(&self) -> Point {
        self.current_position
    }

    #[inline]
    pub fn line_end_offsets(&self) -> &[usize] {
        &self.line_end_offsets
    }

    #[inline]
    pub fn max_run_ascent(&self) -> f32 {
        self.max_run_ascent
    }

    #[inline]
    pub fn max_run_descent(&self) -> f32 {
        self.max_run_descent
    }

    #[inline]
    pub fn max_run_leading(&self) -> f32 {
        self.max_run_leading
    }

    /// Matches `RunHandler::beginLine()`.
    pub fn begin_line(&mut self) {
        self.current_position = self.offset;
        self.max_run_ascent = 0.0;
        self.max_run_descent = 0.0;
        self.max_run_leading = 0.0;
    }

    /// Matches `RunHandler::runInfo(const RunInfo&)`.
    pub fn run_info(&mut self, metrics: FontMetrics) {
        // Match C++ std::min / std::max semantics exactly.
        if metrics.ascent < self.max_run_ascent {
            self.max_run_ascent = metrics.ascent;
        }
        if self.max_run_descent < metrics.descent {
            self.max_run_descent = metrics.descent;
        }
        if self.max_run_leading < metrics.leading {
            self.max_run_leading = metrics.leading;
        }
    }

    /// Matches `RunHandler::commitRunInfo()`.
    pub fn commit_run_info(&mut self) {
        self.current_position.y -= self.max_run_ascent;
    }

    /// Matches `RunHandler::runBuffer(const RunInfo&)` sizing & state setup.
    pub fn prepare_run_buffer(
        &mut self,
        glyph_count: usize,
        utf8_range_begin: usize,
        utf8_range_size: usize,
    ) -> RunBufferPrep {
        let clamped_glyphs = if glyph_count <= i32::MAX as usize {
            glyph_count as i32
        } else {
            i32::MAX
        };
        let clamped_utf8 = if utf8_range_size <= i32::MAX as usize {
            utf8_range_size as i32
        } else {
            i32::MAX
        };
        self.glyph_count = clamped_glyphs;
        self.cluster_offset = utf8_range_begin as i32;
        RunBufferPrep {
            glyph_count: clamped_glyphs,
            utf8_range_size: clamped_utf8,
            position: self.current_position,
        }
    }

    /// Matches `RunHandler::commitRunBuffer(const RunInfo&)` post-callback cluster normalization
    /// and cursor advancement.
    ///
    /// Note: callers that compute character bounds via [`set_character_bounds`] MUST do so
    /// BEFORE calling this method, because this method subtracts `cluster_offset` from `clusters`.
    pub fn commit_run_buffer(
        &mut self,
        utf8_range_end: usize,
        advance: Point,
        clusters: &mut [u32],
    ) {
        debug_assert!(self.cluster_offset >= 0);
        let offset_u32 = self.cluster_offset as u32;
        let count = (self.glyph_count.max(0) as usize).min(clusters.len());
        for cluster in &mut clusters[..count] {
            debug_assert!(*cluster >= offset_u32);
            *cluster = cluster.wrapping_sub(offset_u32);
        }
        self.current_position.x += advance.x;
        self.current_position.y += advance.y;
        if utf8_range_end > self.text_offset {
            self.text_offset = utf8_range_end;
        }
    }

    /// Matches `RunHandler::commitLine()`.
    pub fn commit_line(&mut self) {
        if self
            .line_end_offsets
            .last()
            .map_or(true, |&last| self.text_offset > last)
        {
            // Ensure that line_end_offsets is strictly monotonic.
            self.line_end_offsets.push(self.text_offset);
        }
        self.offset.y += self.max_run_descent + self.max_run_leading - self.max_run_ascent;
    }

    /// Matches `RunHandler::finalRect(const SkFont&)`.
    pub fn final_rect(&self, font_size: f32, fallback_metrics: FontMetrics) -> Rect {
        if self.max_run_ascent == 0.0 || self.max_run_descent == 0.0 {
            Rect::new(
                self.current_position.x,
                self.current_position.y,
                self.current_position.x + font_size,
                self.current_position.y + fallback_metrics.descent - fallback_metrics.ascent,
            )
        } else {
            Rect::new(
                self.current_position.x,
                self.current_position.y + self.max_run_ascent,
                self.current_position.x + font_size,
                self.current_position.y + self.max_run_descent,
            )
        }
    }

    /// Matches the `lineBreakOffsets` post-processing in `SkPlainTextEditor::Shape`:
    /// if there is more than one line, returns all line-end offsets except the last one.
    pub fn finish_line_break_offsets(&self) -> Vec<usize> {
        if self.line_end_offsets.len() > 1 {
            let mut out = self.line_end_offsets.clone();
            out.pop();
            out
        } else {
            Vec::new()
        }
    }

    /// Matches `height = std::max(height, runHandler.endPoint().y()); verticalAdvance = (int)ceilf(height);`
    pub fn vertical_advance(&self, font_spacing: f32, has_text: bool) -> i32 {
        let mut height = font_spacing;
        if has_text && height < self.offset.y {
            height = self.offset.y;
        }
        height.ceil() as i32
    }
}

/// Validates UTF-8 input identically to `SkUTF::CountUTF8(utf8Text, textByteLen) >= 0` in `Shape`.
#[inline]
pub fn validate_shape_input(utf8_text: Option<&[u8]>) -> bool {
    match utf8_text {
        Some(bytes) => count_utf8(bytes) >= 0,
        None => false,
    }
}

/// Allocates `len` cursor boxes initialized to `UNSET_RECT`.
pub fn init_unset_glyph_bounds(len: usize) -> Vec<Rect> {
    vec![UNSET_RECT; len]
}

/// Computes a sorted glyph selection box with a minimum width of 1.0px (preserving sign of advance).
/// Matches `selection_box` in `shape.cpp`.
pub fn selection_box(ascent: f32, descent: f32, mut advance: f32, pos: Point) -> Rect {
    if advance.abs() < 1.0 {
        advance = 1.0_f32.copysign(advance);
    }
    Rect::new(pos.x, pos.y + ascent, pos.x + advance, pos.y + descent).make_sorted()
}

/// Computes per-byte cursor rectangles for every glyph cluster in a shaped run.
/// Matches `set_character_bounds` in `shape.cpp`.
#[allow(clippy::too_many_arguments)]
pub fn set_character_bounds(
    utf8_text: &[u8],
    utf8_text_bytes: usize,
    positions: &[Point],
    advances: &[f32],
    clusters: &[u32],
    ascent: f32,
    descent: f32,
    cursors: &mut [Rect],
) {
    let glyph_count = clusters.len();
    if glyph_count == 0 {
        return;
    }
    debug_assert_eq!(positions.len(), glyph_count);
    debug_assert_eq!(advances.len(), glyph_count);

    let mut cluster_start = 0usize;
    for glyph_index in 0..glyph_count {
        if glyph_index + 1 < glyph_count && clusters[glyph_index] == clusters[glyph_index + 1] {
            continue; // multi-glyph cluster
        }
        let text_begin = clusters[glyph_index] as usize;
        let mut text_end = utf8_text_bytes;
        for &c in clusters {
            let cu = c as usize;
            if cu >= text_end {
                text_end = cu + 1;
            }
        }
        for &c in clusters {
            let cu = c as usize;
            if cu > text_begin && cu < text_end {
                text_end = cu;
                if text_end == text_begin + 1 {
                    break;
                }
            }
        }
        debug_assert!(glyph_index + 1 > cluster_start);
        let cluster_glyph_count = glyph_index + 1 - cluster_start;
        let cluster_positions = &positions[cluster_start..cluster_start + cluster_glyph_count];
        let cluster_advances = &advances[cluster_start..cluster_start + cluster_glyph_count];
        cluster_start = glyph_index + 1;

        let mut cluster_box =
            selection_box(ascent, descent, cluster_advances[0], cluster_positions[0]);
        for i in 1..cluster_glyph_count {
            cluster_box.join(selection_box(
                ascent,
                descent,
                cluster_advances[i],
                cluster_positions[i],
            ));
        }

        if text_begin + 1 == text_end {
            // single byte, fast path.
            if text_begin < cursors.len() {
                cursors[text_begin] = cluster_box;
            }
            continue;
        }

        let slice_end = text_end.min(utf8_text.len());
        if text_begin >= slice_end {
            continue;
        }
        let text_slice = &utf8_text[text_begin..slice_end];
        let code_point_count = count_utf8(text_slice);
        if code_point_count == 1 {
            // single multi-byte codepoint, fast path.
            if text_begin < cursors.len() {
                cursors[text_begin] = cluster_box;
            }
            continue;
        }
        if code_point_count <= 0 {
            continue;
        }

        let width = cluster_box.width() / (code_point_count as f32);
        let mut ptr = text_begin;
        let mut x = cluster_box.left;
        while ptr < slice_end {
            let next_ptr = next_utf8_codepoint_end(utf8_text, ptr).min(slice_end);
            let next_x = x + width;
            if ptr < cursors.len() {
                cursors[ptr] = Rect::new(x, cluster_box.top, next_x, cluster_box.bottom);
            }
            x = next_x;
            if next_ptr <= ptr {
                break;
            }
            ptr = next_ptr;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_box_clamps_small_advances_and_sorts() {
        let b = selection_box(-10.0, 3.0, 8.0, Point::new(5.0, 20.0));
        assert_eq!(b, Rect::new(5.0, 10.0, 13.0, 23.0));

        // Tiny positive advance clamped to +1
        let tiny_pos = selection_box(-10.0, 3.0, 0.25, Point::new(5.0, 20.0));
        assert_eq!(tiny_pos, Rect::new(5.0, 10.0, 6.0, 23.0));

        // Tiny negative advance clamped to -1, then sorted
        let tiny_neg = selection_box(-10.0, 3.0, -0.25, Point::new(5.0, 20.0));
        assert_eq!(tiny_neg, Rect::new(4.0, 10.0, 5.0, 23.0));

        // Negative advance sorts left/right
        let rtl = selection_box(-10.0, 3.0, -7.0, Point::new(20.0, 20.0));
        assert_eq!(rtl, Rect::new(13.0, 10.0, 20.0, 23.0));
    }

    #[test]
    fn run_handler_multi_line_and_final_rect() {
        let mut h = RunHandlerState::new();
        let metrics = FontMetrics {
            ascent: -12.0,
            descent: 4.0,
            leading: 2.0,
        };

        // Empty text fallback final_rect
        let empty_rect = h.final_rect(14.0, metrics);
        assert_eq!(empty_rect, Rect::new(0.0, 0.0, 14.0, 16.0));
        assert_eq!(h.vertical_advance(18.5, false), 19);

        // Line 1: bytes 0..5
        h.begin_line();
        h.run_info(metrics);
        h.commit_run_info();
        assert_eq!(h.final_position(), Point::new(0.0, 12.0));
        let prep = h.prepare_run_buffer(5, 0, 5);
        assert_eq!(prep.glyph_count, 5);
        assert_eq!(prep.utf8_range_size, 5);
        assert_eq!(prep.position, Point::new(0.0, 12.0));
        let mut clusters = [0, 1, 2, 3, 4];
        h.commit_run_buffer(5, Point::new(40.0, 0.0), &mut clusters);
        assert_eq!(clusters, [0, 1, 2, 3, 4]);
        h.commit_line();
        assert_eq!(h.end_point(), Point::new(0.0, 18.0));

        // Line 2: bytes 5..9
        h.begin_line();
        h.run_info(metrics);
        h.commit_run_info();
        let prep2 = h.prepare_run_buffer(4, 5, 4);
        assert_eq!(prep2.position, Point::new(0.0, 30.0));
        let mut clusters2 = [5, 6, 7, 8];
        h.commit_run_buffer(9, Point::new(32.0, 0.0), &mut clusters2);
        // Clusters normalized relative to utf8_range_begin = 5
        assert_eq!(clusters2, [0, 1, 2, 3]);
        h.commit_line();

        assert_eq!(h.line_end_offsets(), &[5, 9]);
        assert_eq!(h.finish_line_break_offsets(), vec![5]);
        assert_eq!(h.end_point(), Point::new(0.0, 36.0));
        assert_eq!(h.vertical_advance(18.0, true), 36);
        assert_eq!(
            h.final_rect(14.0, metrics),
            Rect::new(32.0, 18.0, 46.0, 34.0)
        );
    }

    #[test]
    fn set_character_bounds_ascii_multibyte_and_ligature() {
        // Text: "fié" -> 'f'(0), 'i'(1), 'é'(2..4); ligature glyph 0 covers "fi" (cluster 0),
        // glyph 1 covers "é" (cluster 2).
        let text = "fié".as_bytes();
        let mut cursors = init_unset_glyph_bounds(text.len());
        let positions = [Point::new(0.0, 10.0), Point::new(12.0, 10.0)];
        let advances = [12.0, 8.0];
        let clusters = [0u32, 2u32];

        set_character_bounds(
            text,
            text.len(),
            &positions,
            &advances,
            &clusters,
            -10.0,
            2.0,
            &mut cursors,
        );

        // Ligature "fi" split evenly into 2 codepoints of width 6.0 each
        assert_eq!(cursors[0], Rect::new(0.0, 0.0, 6.0, 12.0));
        assert_eq!(cursors[1], Rect::new(6.0, 0.0, 12.0, 12.0));
        // Multi-byte single codepoint 'é' occupies index 2; continuation byte 3 stays UNSET_RECT
        assert_eq!(cursors[2], Rect::new(12.0, 0.0, 20.0, 12.0));
        assert_eq!(cursors[3], UNSET_RECT);
    }

    #[test]
    fn set_character_bounds_multi_glyph_cluster() {
        // Two glyphs sharing cluster 0 -> union of their selection boxes
        let text = b"a";
        let mut cursors = init_unset_glyph_bounds(1);
        let positions = [Point::new(0.0, 10.0), Point::new(5.0, 10.0)];
        let advances = [6.0, 4.0];
        let clusters = [0u32, 0u32];

        set_character_bounds(
            text,
            1,
            &positions,
            &advances,
            &clusters,
            -8.0,
            2.0,
            &mut cursors,
        );
        assert_eq!(cursors[0], Rect::new(0.0, 2.0, 9.0, 12.0));
    }
}
