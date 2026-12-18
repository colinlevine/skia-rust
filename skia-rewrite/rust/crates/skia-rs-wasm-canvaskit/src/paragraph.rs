//! Paragraph style resolution, TextBox Float32Array packing, shaped-line
//! accumulation (`GetShapedLines`), client ICU break-pair unpacking, and
//! `_ShapeText` run validation (`paragraph_bindings.cpp`, `paragraph_bindings_gen.cpp`).

/// Packs an OpenType 4-byte tag from a 4-byte ASCII slice (`SkSetFourByteTag`).
/// Returns `None` if `axis.len() != 4`.
pub fn pack_four_byte_tag(axis: &[u8]) -> Option<u32> {
    if axis.len() != 4 {
        return None;
    }
    Some(
        ((axis[0] as u32) << 24)
            | ((axis[1] as u32) << 16)
            | ((axis[2] as u32) << 8)
            | (axis[3] as u32),
    )
}

/// Resolves sentinel-gated fields of CanvasKit `SimpleStrutStyle`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResolvedStrutStyle {
    pub has_font_size: bool,
    pub font_size: f32,
    pub has_height: bool,
    pub height: f32,
    pub height_override: bool,
    pub half_leading: bool,
    pub has_leading: bool,
    pub leading: f32,
    pub strut_enabled: bool,
    pub force_strut_height: bool,
}

pub fn resolve_strut_style(
    font_size: f32,
    height_multiplier: f32,
    half_leading: bool,
    leading: f32,
    strut_enabled: bool,
    force_strut_height: bool,
) -> ResolvedStrutStyle {
    let has_height = height_multiplier != -1.0;
    ResolvedStrutStyle {
        has_font_size: font_size != -1.0,
        font_size,
        has_height,
        height: height_multiplier,
        height_override: has_height,
        half_leading,
        has_leading: leading != 0.0,
        leading,
        strut_enabled,
        force_strut_height,
    }
}

/// Resolves sentinel-gated scalar fields of CanvasKit `SimpleTextStyle`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResolvedTextStyleFlags {
    pub has_font_size: bool,
    pub has_letter_spacing: bool,
    pub has_word_spacing: bool,
    pub has_height: bool,
    pub has_decoration_thickness: bool,
}

pub fn resolve_text_style_flags(
    font_size: f32,
    letter_spacing: f32,
    word_spacing: f32,
    height_multiplier: f32,
    decoration_thickness: f32,
) -> ResolvedTextStyleFlags {
    ResolvedTextStyleFlags {
        has_font_size: font_size != -1.0,
        has_letter_spacing: letter_spacing != 0.0,
        has_word_spacing: word_spacing != 0.0,
        has_height: height_multiplier != -1.0,
        has_decoration_thickness: decoration_thickness != 0.0,
    }
}

/// Resolves sentinel-gated scalar fields of CanvasKit `SimpleParagraphStyle`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedParagraphStyleFlags {
    pub has_ellipsis: bool,
    pub has_height: bool,
    pub has_max_lines: bool,
    pub has_soft_hyphen_string: bool,
}

pub fn resolve_paragraph_style_flags(
    ellipsis_len: usize,
    height_multiplier: f32,
    max_lines: usize,
    has_soft_hyphen_ptr: bool,
) -> ResolvedParagraphStyleFlags {
    ResolvedParagraphStyleFlags {
        has_ellipsis: ellipsis_len > 0,
        has_height: height_multiplier != -1.0,
        has_max_lines: max_lines != 0,
        has_soft_hyphen_string: has_soft_hyphen_ptr,
    }
}

/// A single `para::TextBox` ready for Float32Array packing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextBoxInput {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    /// `true` for RTL (`kRtl`), `false` for LTR (`kLtr`).
    pub is_rtl: bool,
}

/// Packs text boxes into `[left, top, right, bottom, dir_f32]` groups of 5 floats
/// (where `0.0 = RTL`, `1.0 = LTR`), matching `TextBoxesToFloat32Array` in
/// `paragraph_bindings.cpp`.
pub fn pack_text_boxes(boxes: &[TextBoxInput], out: &mut [f32]) -> usize {
    let count = boxes.len().min(out.len() / 5);
    for (i, b) in boxes.iter().take(count).enumerate() {
        let base = i * 5;
        out[base] = b.left;
        out[base + 1] = b.top;
        out[base + 2] = b.right;
        out[base + 3] = b.bottom;
        out[base + 4] = if b.is_rtl { 0.0 } else { 1.0 };
    }
    count * 5
}

/// Maps `TextDirection` (`is_rtl`) to CanvasKit integer dir (`0 = RTL, 1 = LTR`).
pub const fn text_direction_to_js_int(is_rtl: bool) -> i32 {
    if is_rtl { 0 } else { 1 }
}

/// Stateful accumulator for `GetShapedLines`, matching `LineAccumulate` in
/// `paragraph_bindings.cpp`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShapedLineAccumulator {
    pub line_number: i32,
    pub min_offset: u32,
    pub max_offset: u32,
    pub min_ascent: f32,
    pub max_descent: f32,
    pub baseline: f32,
}

impl Default for ShapedLineAccumulator {
    fn default() -> Self {
        Self::new()
    }
}

/// Finalized line summary emitted when `VisitorInfo == nullptr`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShapedLineSummary {
    pub first_offset: u32,
    pub last_offset: u32,
    pub top: f32,
    pub bottom: f32,
    pub baseline: f32,
}

impl ShapedLineAccumulator {
    pub const fn new() -> Self {
        Self {
            line_number: -1,
            min_offset: u32::MAX,
            max_offset: 0,
            min_ascent: 0.0,
            max_descent: 0.0,
            baseline: 0.0,
        }
    }

    /// Resets the accumulator for a new line number. Returns `true` if `new_line_num`
    /// differed from the current line number (i.e. a new line should be pushed).
    pub fn begin_line_if_changed(&mut self, new_line_num: i32) -> bool {
        if new_line_num != self.line_number {
            *self = Self::new();
            self.line_number = new_line_num;
            true
        } else {
            false
        }
    }

    /// Incorporates a glyph run's metrics and UTF-8 offset range into the current line.
    pub fn record_run(
        &mut self,
        font_ascent: f32,
        font_descent: f32,
        origin_y: f32,
        first_utf8_start: u32,
        last_utf8_start: u32,
    ) {
        if font_ascent < self.min_ascent {
            self.min_ascent = font_ascent;
        }
        if font_descent > self.max_descent {
            self.max_descent = font_descent;
        }
        self.baseline = origin_y;
        if first_utf8_start < self.min_offset {
            self.min_offset = first_utf8_start;
        }
        if last_utf8_start > self.max_offset {
            self.max_offset = last_utf8_start;
        }
    }

    /// Computes final `{textRange: {first, last}, top, bottom, baseline}` at end-of-line.
    pub fn finish_line(&self) -> ShapedLineSummary {
        ShapedLineSummary {
            first_offset: self.min_offset,
            last_offset: self.max_offset,
            top: self.baseline + self.min_ascent,
            bottom: self.baseline + self.max_descent,
            baseline: self.baseline,
        }
    }
}

/// Translates `n` run-relative glyph positions `(x, y)` by `origin` and appends the
/// trailing slot `(advance_x, last_y)`, writing `(n + 1) * 2` floats to `out_xy`.
/// Matches `GetShapedLines` in `paragraph_bindings.cpp`.
pub fn translate_run_positions(
    positions_xy: &[f32],
    glyph_count: usize,
    origin_x: f32,
    origin_y: f32,
    advance_x: f32,
    out_xy: &mut [f32],
) -> bool {
    let expected_in = glyph_count.saturating_mul(2);
    let expected_out = (glyph_count + 1).saturating_mul(2);
    if positions_xy.len() < expected_in || out_xy.len() < expected_out {
        return false;
    }
    let mut last_y = origin_y;
    for i in 0..glyph_count {
        let p = i * 2;
        let x = positions_xy[p] + origin_x;
        let y = positions_xy[p + 1] + origin_y;
        out_xy[p] = x;
        out_xy[p + 1] = y;
        last_y = y;
    }
    let tail = glyph_count * 2;
    out_xy[tail] = advance_x;
    out_xy[tail + 1] = last_y;
    true
}

/// Client-ICU line break type (`SkUnicode::LineBreakType`: Soft = 0, Hard = 100).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum ClientLineBreakType {
    Soft = 0,
    Hard = 100,
}

/// Unpacked `(position, break_type)` pair from CanvasKit `_setLineBreaksUtf8`/`Utf16`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClientLineBreakEntry {
    pub position: usize,
    pub break_type: ClientLineBreakType,
}

/// Unpacks flat `[pos0, type0, pos1, type1, ...]` client line-break pairs
/// (`type == 0 => Soft`, else `Hard`), matching `paragraph_bindings.cpp`.
pub fn unpack_client_line_breaks(raw_pairs: &[usize]) -> Vec<ClientLineBreakEntry> {
    let pair_count = raw_pairs.len() / 2;
    let mut out = Vec::with_capacity(pair_count);
    for i in 0..pair_count {
        let pos = raw_pairs[i * 2];
        let raw_ty = raw_pairs[i * 2 + 1];
        let break_type = if raw_ty == 0 {
            ClientLineBreakType::Soft
        } else {
            ClientLineBreakType::Hard
        };
        out.push(ClientLineBreakEntry {
            position: pos,
            break_type,
        });
    }
    out
}

/// Validation result for `_ShapeText` FontBlock run lengths.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShapeTextRunStatus {
    Ok = 0,
    ExceedsTextLength = 1,
    InsufficientCoverage = 2,
}

/// Validates that FontBlock run lengths sum to `text_len` without exceeding it mid-way,
/// matching the exact error checks in `ParagraphBuilder::_ShapeText`.
pub fn validate_shape_text_runs(text_len: usize, run_lengths: &[usize]) -> ShapeTextRunStatus {
    let mut remaining = text_len;
    for &len in run_lengths {
        if len > remaining {
            return ShapeTextRunStatus::ExceedsTextLength;
        }
        remaining -= len;
    }
    if remaining != 0 {
        return ShapeTextRunStatus::InsufficientCoverage;
    }
    ShapeTextRunStatus::Ok
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_byte_tag_and_style_sentinels() {
        assert_eq!(pack_four_byte_tag(b"wght"), Some(0x7767_6874));
        assert_eq!(pack_four_byte_tag(b"wd"), None);

        let strut = resolve_strut_style(-1.0, 1.2, true, 0.0, true, false);
        assert!(!strut.has_font_size);
        assert!(strut.has_height);
        assert!(strut.height_override);
        assert!(!strut.has_leading);

        let ts = resolve_text_style_flags(16.0, 0.0, 2.0, -1.0, 0.0);
        assert!(ts.has_font_size);
        assert!(!ts.has_letter_spacing);
        assert!(ts.has_word_spacing);
        assert!(!ts.has_height);
        assert!(!ts.has_decoration_thickness);

        let ps = resolve_paragraph_style_flags(3, -1.0, 0, true);
        assert!(ps.has_ellipsis);
        assert!(!ps.has_height);
        assert!(!ps.has_max_lines);
        assert!(ps.has_soft_hyphen_string);
    }

    #[test]
    fn pack_text_boxes_rtl_ltr() {
        let boxes = [
            TextBoxInput {
                left: 1.0,
                top: 2.0,
                right: 3.0,
                bottom: 4.0,
                is_rtl: true,
            },
            TextBoxInput {
                left: 5.0,
                top: 6.0,
                right: 7.0,
                bottom: 8.0,
                is_rtl: false,
            },
        ];
        let mut out = [0.0f32; 10];
        assert_eq!(pack_text_boxes(&boxes, &mut out), 10);
        assert_eq!(out, [1.0, 2.0, 3.0, 4.0, 0.0, 5.0, 6.0, 7.0, 8.0, 1.0]);
    }

    #[test]
    fn shaped_line_accumulator_and_positions() {
        let mut acc = ShapedLineAccumulator::new();
        assert!(acc.begin_line_if_changed(0));
        assert!(!acc.begin_line_if_changed(0));
        acc.record_run(-12.0, 4.0, 20.0, 0, 5);
        acc.record_run(-15.0, 3.0, 20.0, 5, 10);
        let summary = acc.finish_line();
        assert_eq!(summary.first_offset, 0);
        assert_eq!(summary.last_offset, 10);
        assert_eq!(summary.top, 5.0);
        assert_eq!(summary.bottom, 24.0);
        assert_eq!(summary.baseline, 20.0);

        let pos = [1.0, 2.0, 5.0, 2.0];
        let mut out = [0.0f32; 6];
        assert!(translate_run_positions(&pos, 2, 10.0, 20.0, 25.0, &mut out));
        assert_eq!(out, [11.0, 22.0, 15.0, 22.0, 25.0, 22.0]);
    }

    #[test]
    fn client_line_breaks_and_shape_text_runs() {
        let unpacked = unpack_client_line_breaks(&[0, 0, 5, 1, 10, 0]);
        assert_eq!(
            unpacked,
            vec![
                ClientLineBreakEntry {
                    position: 0,
                    break_type: ClientLineBreakType::Soft
                },
                ClientLineBreakEntry {
                    position: 5,
                    break_type: ClientLineBreakType::Hard
                },
                ClientLineBreakEntry {
                    position: 10,
                    break_type: ClientLineBreakType::Soft
                },
            ]
        );
        assert_eq!(validate_shape_text_runs(10, &[4, 6]), ShapeTextRunStatus::Ok);
        assert_eq!(
            validate_shape_text_runs(10, &[4, 7]),
            ShapeTextRunStatus::ExceedsTextLength
        );
        assert_eq!(
            validate_shape_text_runs(10, &[4, 3]),
            ShapeTextRunStatus::InsufficientCoverage
        );
    }
}
