//! Safe Rust port of `src/pdf/SkPDFDevice.cpp`.

use skia_rs_pdf_core::{
    resource_dict::{self, ResourceType},
    types::{self, ByteSink, SliceSink},
    utils,
};

/// Reserved `SkPDF::NodeID` values from `include/docs/SkPDFDocument.h`.
pub mod node_id {
    pub const NOTHING: i32 = 0;
    pub const OTHER_ARTIFACT: i32 = -1;
    pub const PAGINATION_ARTIFACT: i32 = -2;
    pub const PAGINATION_HEADER_ARTIFACT: i32 = -3;
    pub const PAGINATION_FOOTER_ARTIFACT: i32 = -4;
    pub const PAGINATION_WATERMARK_ARTIFACT: i32 = -5;
    pub const LAYOUT_ARTIFACT: i32 = -6;
    pub const PAGE_ARTIFACT: i32 = -7;
    pub const BACKGROUND_ARTIFACT: i32 = -8;
}

/// `SkBlendMode` discriminants relevant to PDF device compositing.
pub mod blend_mode {
    pub const CLEAR: i32 = 0;
    pub const SRC: i32 = 1;
    pub const DST: i32 = 2;
    pub const SRC_OVER: i32 = 3;
    pub const DST_OVER: i32 = 4;
    pub const SRC_IN: i32 = 5;
    pub const DST_IN: i32 = 6;
    pub const SRC_OUT: i32 = 7;
    pub const DST_OUT: i32 = 8;
    pub const SRC_ATOP: i32 = 9;
    pub const DST_ATOP: i32 = 10;
    pub const XOR: i32 = 11;
    pub const PLUS: i32 = 12;
    pub const MODULATE: i32 = 13;
    pub const MULTIPLY: i32 = 24;
}

/// Exact port of `MarkedContentManager::beginMark()` structure-element opening sequence:
/// `/<escaped_struct_type> <</MCID <mcid> >>BDC\n`.
pub fn emit_struct_mark_begin(struct_type: &[u8], mcid: i32, out: &mut Vec<u8>) {
    out.push(b'/');
    types::write_name_escaped(out, struct_type);
    out.extend_from_slice(b" <</MCID ");
    types::write_int(out, mcid);
    out.extend_from_slice(b" >>BDC\n");
}

/// Exact port of `MarkedContentManager::beginMark()` artifact opening sequence.
/// Returns `true` if `elem_id` is a valid artifact NodeID and bytes were emitted.
pub fn emit_artifact_mark_begin(elem_id: i32, out: &mut Vec<u8>) -> bool {
    if !(node_id::BACKGROUND_ARTIFACT..=node_id::OTHER_ARTIFACT).contains(&elem_id) {
        return false;
    }
    out.extend_from_slice(b"/Artifact");
    match elem_id {
        node_id::OTHER_ARTIFACT => {
            out.extend_from_slice(b" BMC\n");
        }
        node_id::PAGINATION_ARTIFACT
        | node_id::PAGINATION_HEADER_ARTIFACT
        | node_id::PAGINATION_FOOTER_ARTIFACT
        | node_id::PAGINATION_WATERMARK_ARTIFACT => {
            out.extend_from_slice(b" <</Type /Pagination");
            match elem_id {
                node_id::PAGINATION_HEADER_ARTIFACT => {
                    out.extend_from_slice(b" /Subtype /Header");
                }
                node_id::PAGINATION_FOOTER_ARTIFACT => {
                    out.extend_from_slice(b" /Subtype /Footer");
                }
                node_id::PAGINATION_WATERMARK_ARTIFACT => {
                    out.extend_from_slice(b" /Subtype /Watermark");
                }
                _ => {}
            }
            out.extend_from_slice(b" >>BDC\n");
        }
        node_id::LAYOUT_ARTIFACT => {
            out.extend_from_slice(b" <</Type /Layout >>BDC\n");
        }
        node_id::PAGE_ARTIFACT => {
            out.extend_from_slice(b" <</Type /Page >>BDC\n");
        }
        node_id::BACKGROUND_ARTIFACT => {
            out.extend_from_slice(b" <</Type /Background >>BDC\n");
        }
        _ => return false,
    }
    true
}

/// Emits `"EMC\n"` to close an active marked-content sequence.
#[inline]
pub fn emit_mark_end(out: &mut Vec<u8>) {
    out.extend_from_slice(b"EMC\n");
}

/// Exact port of `GlyphPositioner` in `src/pdf/SkPDFDevice.cpp`.
#[derive(Debug, Clone)]
pub struct GlyphPositioner {
    current_matrix_origin_x: f32,
    current_matrix_origin_y: f32,
    x_advance: f32,
    viewers_agree_on_advances_in_font: bool,
    viewers_agree_on_x_advance: bool,
    text_skew_x: f32,
    in_text: bool,
    initialized: bool,
    multi_byte_glyphs: bool,
}

impl GlyphPositioner {
    pub fn new(text_skew_x: f32, origin_x: f32, origin_y: f32) -> Self {
        Self {
            current_matrix_origin_x: origin_x,
            current_matrix_origin_y: origin_y,
            x_advance: 0.0,
            viewers_agree_on_advances_in_font: true,
            viewers_agree_on_x_advance: true,
            text_skew_x,
            in_text: false,
            initialized: false,
            multi_byte_glyphs: false,
        }
    }

    #[inline]
    pub fn flush_into<S: ByteSink + ?Sized>(&mut self, out: &mut S) {
        if self.in_text {
            out.push_slice(b"> Tj\n");
            self.in_text = false;
        }
    }

    pub fn flush(&mut self, out: &mut Vec<u8>) {
        self.flush_into(out);
    }

    #[inline]
    pub fn set_font_into<S: ByteSink + ?Sized>(
        &mut self,
        multi_byte_glyphs: bool,
        converted_to_type3: bool,
        units_per_em: i32,
        out: &mut S,
    ) {
        self.flush_into(out);
        self.multi_byte_glyphs = multi_byte_glyphs;
        let thousand_em = units_per_em == 1000;
        self.viewers_agree_on_advances_in_font = thousand_em || !converted_to_type3;
    }

    pub fn set_font(
        &mut self,
        multi_byte_glyphs: bool,
        converted_to_type3: bool,
        units_per_em: i32,
        out: &mut Vec<u8>,
    ) {
        self.set_font_into(multi_byte_glyphs, converted_to_type3, units_per_em, out);
    }

    #[inline]
    pub fn write_glyph_into<S: ByteSink + ?Sized>(
        &mut self,
        glyph: u16,
        advance_width: f32,
        xy_x: f32,
        xy_y: f32,
        out: &mut S,
    ) {
        if !self.initialized {
            out.push_slice(b"1 0 ");
            utils::append_scalar_into(-self.text_skew_x, out);
            out.push_slice(b" -1 ");
            utils::append_scalar_into(self.current_matrix_origin_x, out);
            out.push_byte(b' ');
            utils::append_scalar_into(self.current_matrix_origin_y, out);
            out.push_slice(b" Tm\n");
            self.current_matrix_origin_x = 0.0;
            self.current_matrix_origin_y = 0.0;
            self.initialized = true;
        }
        let pos_x = xy_x - self.current_matrix_origin_x;
        let pos_y = xy_y - self.current_matrix_origin_y;
        if !self.viewers_agree_on_x_advance || pos_x != self.x_advance || pos_y != 0.0 {
            self.flush_into(out);
            utils::append_scalar_into(pos_x - pos_y * self.text_skew_x, out);
            out.push_byte(b' ');
            utils::append_scalar_into(-pos_y, out);
            out.push_slice(b" Td ");
            self.current_matrix_origin_x = xy_x;
            self.current_matrix_origin_y = xy_y;
            self.x_advance = 0.0;
            self.viewers_agree_on_x_advance = true;
        }
        self.x_advance += advance_width;
        if !self.viewers_agree_on_advances_in_font {
            self.viewers_agree_on_x_advance = false;
        }
        if !self.in_text {
            out.push_byte(b'<');
            self.in_text = true;
        }
        if self.multi_byte_glyphs {
            types::write_uint16_be_hex_into(out, glyph);
        } else {
            debug_assert_eq!(glyph >> 8, 0);
            types::write_uint8_hex_into(out, glyph as u8);
        }
    }

    pub fn write_glyph(
        &mut self,
        glyph: u16,
        advance_width: f32,
        xy_x: f32,
        xy_y: f32,
        out: &mut Vec<u8>,
    ) {
        self.write_glyph_into(glyph, advance_width, xy_x, xy_y, out);
    }
}

/// Exact port of `needs_new_font` in `SkPDFDevice.cpp`.
#[inline]
pub fn needs_new_font(
    has_font: bool,
    font_has_glyph: bool,
    initial_is_other: bool,
    glyph_is_empty: bool,
    has_unmodified_path: bool,
    font_is_other: bool,
) -> bool {
    if !has_font || !font_has_glyph {
        return true;
    }
    if initial_is_other {
        return false;
    }
    if glyph_is_empty {
        return false;
    }
    font_is_other == has_unmodified_path
}

/// Exact port of `treat_as_regular_pdf_blend_mode`.
#[inline]
pub fn treat_as_regular_pdf_blend_mode(mode: i32) -> bool {
    utils::blend_mode_name(mode).is_some()
}

/// Exact port of `ScopedContentEntry::needShape`.
#[inline]
pub fn scoped_entry_need_shape(mode: i32) -> bool {
    matches!(
        mode,
        blend_mode::CLEAR
            | blend_mode::SRC
            | blend_mode::SRC_IN
            | blend_mode::SRC_OUT
            | blend_mode::DST_IN
            | blend_mode::DST_OUT
            | blend_mode::SRC_ATOP
            | blend_mode::DST_ATOP
            | blend_mode::MODULATE
    )
}

/// Exact port of `ScopedContentEntry::needSource`.
#[inline]
pub fn scoped_entry_need_source(mode: i32) -> bool {
    mode != blend_mode::CLEAR
}

/// Emits PDF content stream operators for `SkPDFDevice::drawPoints`.
/// `mode`: `0` = `kPoints_PointMode`, `1` = `kLines_PointMode`, `2` = `kPolygon_PointMode`.
pub fn emit_points_content(mode: i32, points: &[[f32; 2]], out: &mut Vec<u8>) {
    let count = points.len();
    if count == 0 {
        return;
    }
    match mode {
        2 => {
            // kPolygon_PointMode
            utils::move_to(points[0][0], points[0][1], out);
            for pt in &points[1..] {
                utils::append_line(pt[0], pt[1], out);
            }
            out.extend_from_slice(b"S\n");
        }
        1 => {
            // kLines_PointMode
            for i in 0..(count / 2) {
                utils::move_to(points[i * 2][0], points[i * 2][1], out);
                utils::append_line(points[i * 2 + 1][0], points[i * 2 + 1][1], out);
                out.extend_from_slice(b"S\n");
            }
        }
        0 => {
            // kPoints_PointMode
            for pt in points {
                utils::move_to(pt[0], pt[1], out);
                utils::close_path(out);
                out.extend_from_slice(b"S\n");
            }
        }
        _ => {}
    }
}

/// Streams PDF content stream operators for `SkPDFDevice::drawPoints` in ~4 KB stack
/// chunks directly to `on_chunk`, avoiding all heap allocations even for large point clouds.
pub fn emit_points_content_streaming(
    mode: i32,
    points: &[[f32; 2]],
    mut on_chunk: impl FnMut(&[u8]),
) {
    // Each point/line operator emits at most 2 * (2 * 48 + 4) + 2 = 202 bytes;
    // flushing at >= 3840 guarantees every operator fits in the 4096-byte stack buffer.
    const FLUSH_THRESHOLD: usize = 3840;
    let count = points.len();
    if count == 0 {
        return;
    }
    let mut raw_buf = [0u8; 4096];
    let mut buf = SliceSink::new(&mut raw_buf);
    match mode {
        2 => {
            utils::move_to_into(points[0][0], points[0][1], &mut buf);
            for pt in &points[1..] {
                utils::append_line_into(pt[0], pt[1], &mut buf);
                if buf.len() >= FLUSH_THRESHOLD {
                    on_chunk(buf.as_slice());
                    buf.clear();
                }
            }
            buf.push_slice(b"S\n");
        }
        1 => {
            for i in 0..(count / 2) {
                utils::move_to_into(points[i * 2][0], points[i * 2][1], &mut buf);
                utils::append_line_into(points[i * 2 + 1][0], points[i * 2 + 1][1], &mut buf);
                buf.push_slice(b"S\n");
                if buf.len() >= FLUSH_THRESHOLD {
                    on_chunk(buf.as_slice());
                    buf.clear();
                }
            }
        }
        0 => {
            for pt in points {
                utils::move_to_into(pt[0], pt[1], &mut buf);
                utils::close_path_into(&mut buf);
                buf.push_slice(b"S\n");
                if buf.len() >= FLUSH_THRESHOLD {
                    on_chunk(buf.as_slice());
                    buf.clear();
                }
            }
        }
        _ => {}
    }
    if !buf.is_empty() {
        on_chunk(buf.as_slice());
    }
}

/// Emits `/Span<</ActualText <text_string> >> BDC\n`.
pub fn emit_actual_text_begin(utf8_bytes: &[u8], out: &mut Vec<u8>) {
    out.extend_from_slice(b"/Span<</ActualText ");
    types::write_text_string(out, utf8_bytes);
    out.extend_from_slice(b" >> BDC\n");
}

/// Emits `/F<id> <size> Tf\n` into any `ByteSink`.
#[inline]
pub fn emit_font_select_into<S: ByteSink + ?Sized>(
    resource_index: i32,
    text_size: f32,
    out: &mut S,
) {
    resource_dict::write_resource_name_into(out, ResourceType::Font, resource_index);
    out.push_byte(b' ');
    utils::append_scalar_into(text_size, out);
    out.push_slice(b" Tf\n");
}

/// Emits `/F<id> <size> Tf\n`.
pub fn emit_font_select(resource_index: i32, text_size: f32, out: &mut Vec<u8>) {
    emit_font_select_into(resource_index, text_size, out);
}

/// Emits `/X<id> Do\n` into any `ByteSink`.
#[inline]
pub fn emit_draw_xobject_into<S: ByteSink + ?Sized>(resource_index: i32, out: &mut S) {
    resource_dict::write_resource_name_into(out, ResourceType::XObject, resource_index);
    out.push_slice(b" Do\n");
}

/// Emits `/X<id> Do\n`.
pub fn emit_draw_xobject(resource_index: i32, out: &mut Vec<u8>) {
    emit_draw_xobject_into(resource_index, out);
}

/// Computes conic-to-quad tolerance matching `internalDrawPath`.
#[inline]
pub fn path_tolerance(matrix_scale: f32) -> f32 {
    const K_TOLERANCE_SCALE: f32 = 0.0625;
    if matrix_scale > 0.0 {
        K_TOLERANCE_SCALE / matrix_scale
    } else {
        K_TOLERANCE_SCALE
    }
}

/// Exact port of `is_integral(SkRect)` in `SkPDFDevice.cpp`.
#[inline]
pub fn is_integral_rect(left: f32, top: f32, right: f32, bottom: f32) -> bool {
    left == left.trunc() && top == top.trunc() && right == right.trunc() && bottom == bottom.trunc()
}

/// Exact port of `contains(SkRect, SkPoint)` in `SkPDFDevice.cpp`.
#[inline]
pub fn rect_contains_point(left: f32, top: f32, right: f32, bottom: f32, x: f32, y: f32) -> bool {
    left <= x && x <= right && top <= y && y <= bottom
}

/// Single step in the Porter-Duff Form XObject compositing plan for `finishContentEntry`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct CompositeStep {
    /// 0 = DrawDstPlain, 1 = DrawSrcPlain, 2 = DrawDstMaskShape, 3 = DrawDstMaskSrc, 4 = DrawSrcMaskDst
    pub kind: i32,
    pub blend_mode: i32,
    pub invert_clip: bool,
}

/// Complete compositing plan for `finishContentEntry` after `srcFormXObject` is known.
#[derive(Debug, Clone, Copy)]
#[repr(C)]
pub struct CompositePlan {
    pub steps: [CompositeStep; 4],
    pub count: usize,
    pub make_src_xobject: bool,
}

/// Exact port of the non-regular Porter-Duff compositing decision tree in
/// `SkPDFDevice::finishContentEntry` (lines 1502-1587 of `SkPDFDevice.cpp`).
pub fn plan_finish_content_entry(
    mut mode: i32,
    is_content_empty: bool,
    has_shape: bool,
) -> CompositePlan {
    let empty_step = CompositeStep {
        kind: 0,
        blend_mode: blend_mode::SRC_OVER,
        invert_clip: false,
    };
    let mut plan = CompositePlan {
        steps: [empty_step; 4],
        count: 0,
        make_src_xobject: false,
    };

    if is_content_empty {
        if !has_shape || mode == blend_mode::DST_OUT || mode == blend_mode::SRC_ATOP {
            plan.steps[0] = CompositeStep {
                kind: 0, // DrawDstPlain
                blend_mode: blend_mode::SRC_OVER,
                invert_clip: false,
            };
            plan.count = 1;
            return plan;
        } else {
            mode = blend_mode::CLEAR;
        }
    } else {
        plan.make_src_xobject = true;
    }

    if mode == blend_mode::SRC_ATOP {
        plan.steps[plan.count] = CompositeStep {
            kind: 4, // DrawSrcMaskDst
            blend_mode: blend_mode::SRC_OVER,
            invert_clip: true,
        };
        plan.count += 1;
    } else if has_shape {
        plan.steps[plan.count] = CompositeStep {
            kind: 2, // DrawDstMaskShape
            blend_mode: blend_mode::SRC_OVER,
            invert_clip: true,
        };
        plan.count += 1;
    } else {
        plan.steps[plan.count] = CompositeStep {
            kind: 3, // DrawDstMaskSrc
            blend_mode: blend_mode::SRC_OVER,
            invert_clip: true,
        };
        plan.count += 1;
    }

    if mode == blend_mode::CLEAR {
        return plan;
    } else if mode == blend_mode::SRC || mode == blend_mode::DST_ATOP {
        plan.steps[plan.count] = CompositeStep {
            kind: 1, // DrawSrcPlain
            blend_mode: blend_mode::SRC_OVER,
            invert_clip: false,
        };
        plan.count += 1;
        if mode == blend_mode::SRC {
            return plan;
        }
    } else if mode == blend_mode::SRC_ATOP {
        plan.steps[plan.count] = CompositeStep {
            kind: 0, // DrawDstPlain
            blend_mode: blend_mode::SRC_OVER,
            invert_clip: false,
        };
        plan.count += 1;
    }

    if mode == blend_mode::SRC_IN || mode == blend_mode::SRC_OUT || mode == blend_mode::SRC_ATOP {
        plan.steps[plan.count] = CompositeStep {
            kind: 4, // DrawSrcMaskDst
            blend_mode: blend_mode::SRC_OVER,
            invert_clip: mode == blend_mode::SRC_OUT,
        };
        plan.count += 1;
    } else {
        let mut draw_mode = blend_mode::SRC_OVER;
        if mode == blend_mode::MODULATE {
            plan.steps[plan.count] = CompositeStep {
                kind: 4, // DrawSrcMaskDst
                blend_mode: blend_mode::SRC_OVER,
                invert_clip: false,
            };
            plan.count += 1;
            draw_mode = blend_mode::MULTIPLY;
        }
        plan.steps[plan.count] = CompositeStep {
            kind: 3, // DrawDstMaskSrc
            blend_mode: draw_mode,
            invert_clip: mode == blend_mode::DST_OUT,
        };
        plan.count += 1;
    }

    plan
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_artifact_and_struct_marks() {
        let mut out = Vec::new();
        assert!(emit_artifact_mark_begin(node_id::OTHER_ARTIFACT, &mut out));
        assert!(emit_artifact_mark_begin(
            node_id::PAGINATION_HEADER_ARTIFACT,
            &mut out
        ));
        assert!(emit_artifact_mark_begin(node_id::LAYOUT_ARTIFACT, &mut out));
        assert!(emit_artifact_mark_begin(
            node_id::BACKGROUND_ARTIFACT,
            &mut out
        ));
        assert!(!emit_artifact_mark_begin(0, &mut out));
        assert!(!emit_artifact_mark_begin(-9, &mut out));
        emit_struct_mark_begin(b"P", 7, &mut out);
        emit_mark_end(&mut out);

        assert_eq!(
            String::from_utf8(out).unwrap(),
            "/Artifact BMC\n\
/Artifact <</Type /Pagination /Subtype /Header >>BDC\n\
/Artifact <</Type /Layout >>BDC\n\
/Artifact <</Type /Background >>BDC\n\
/P <</MCID 7 >>BDC\n\
EMC\n"
        );
    }

    #[test]
    fn test_glyph_positioner_multibyte_and_advances() {
        let mut gp = GlyphPositioner::new(0.25, 10.0, 20.0);
        let mut out = Vec::new();
        gp.set_font(true, false, 1000, &mut out);
        gp.write_glyph(0x0041, 12.0, 0.0, 0.0, &mut out);
        gp.write_glyph(0x0042, 12.0, 12.0, 0.0, &mut out); // matches advance -> same hex string
        gp.write_glyph(0x0043, 12.0, 30.0, 5.0, &mut out); // moved -> flush + Td
        gp.flush(&mut out);

        assert_eq!(
            String::from_utf8(out).unwrap(),
            "1 0 -.25 -1 10 20 Tm\n<00410042> Tj\n28.75 -5 Td <0043> Tj\n"
        );
    }

    #[test]
    fn test_glyph_positioner_type3_non_1000_em() {
        let mut gp = GlyphPositioner::new(0.0, 0.0, 0.0);
        let mut out = Vec::new();
        gp.set_font(false, true, 2048, &mut out);
        gp.write_glyph(0x01, 10.0, 0.0, 0.0, &mut out);
        gp.write_glyph(0x02, 10.0, 10.0, 0.0, &mut out); // forces Td because Type3 != 1000 em
        gp.flush(&mut out);

        assert_eq!(
            String::from_utf8(out).unwrap(),
            "1 0 0 -1 0 0 Tm\n<01> Tj\n10 0 Td <02> Tj\n"
        );
    }

    #[test]
    fn test_points_and_text_helpers() {
        let mut out = Vec::new();
        emit_points_content(0, &[[1.0, 2.0], [3.0, 4.0]], &mut out);
        emit_points_content(1, &[[0.0, 0.0], [5.0, 6.0]], &mut out);
        emit_points_content(2, &[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]], &mut out);
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "1 2 m\nh\nS\n3 4 m\nh\nS\n0 0 m\n5 6 l\nS\n0 0 m\n10 0 l\n10 10 l\nS\n"
        );

        let mut text = Vec::new();
        emit_actual_text_begin(b"Hello", &mut text);
        emit_font_select(3, 12.5, &mut text);
        emit_draw_xobject(9, &mut text);
        assert_eq!(
            String::from_utf8(text).unwrap(),
            "/Span<</ActualText (Hello) >> BDC\n/F3 12.5 Tf\n/X9 Do\n"
        );
    }

    #[test]
    fn test_blend_mode_compositing_plans() {
        assert!(treat_as_regular_pdf_blend_mode(blend_mode::SRC_OVER));
        assert!(!treat_as_regular_pdf_blend_mode(blend_mode::SRC_IN));
        assert!(scoped_entry_need_shape(blend_mode::CLEAR));
        assert!(!scoped_entry_need_source(blend_mode::CLEAR));
        assert!(scoped_entry_need_source(blend_mode::SRC));

        let p_mod = plan_finish_content_entry(blend_mode::MODULATE, false, true);
        assert!(p_mod.make_src_xobject);
        assert_eq!(p_mod.count, 3);
        assert_eq!(p_mod.steps[0].kind, 2); // DrawDstMaskShape
        assert_eq!(p_mod.steps[1].kind, 4); // DrawSrcMaskDst
        assert_eq!(p_mod.steps[2].kind, 3); // DrawDstMaskSrc with Multiply
        assert_eq!(p_mod.steps[2].blend_mode, blend_mode::MULTIPLY);

        let p_empty_src = plan_finish_content_entry(blend_mode::SRC, true, true);
        assert!(!p_empty_src.make_src_xobject);
        assert_eq!(p_empty_src.count, 1);
        assert_eq!(p_empty_src.steps[0].kind, 2); // reduced to Clear with shape
    }

    #[test]
    fn test_emit_points_streaming_bit_exact_parity() {
        let pts: Vec<[f32; 2]> = (0..1000)
            .map(|i| [i as f32 * 1.25, (i % 13) as f32 * 0.5])
            .collect();
        for mode in [0, 1, 2] {
            let mut expected = Vec::new();
            emit_points_content(mode, &pts, &mut expected);
            let mut streamed = Vec::new();
            let mut chunks = 0usize;
            emit_points_content_streaming(mode, &pts, |c| {
                chunks += 1;
                streamed.extend_from_slice(c);
            });
            assert_eq!(streamed, expected, "mode={mode}");
            assert!(chunks > 1, "expected multi-chunk streaming for mode={mode}");
        }
    }
}
