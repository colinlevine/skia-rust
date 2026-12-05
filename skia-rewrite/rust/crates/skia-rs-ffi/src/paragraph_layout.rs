//! C++/Rust FFI boundary for P5.11 (`skia-rs-paragraph-layout`).

use std::ffi::c_void;
use std::slice;

use skia_rs_paragraph_layout::builder::{
    end_run_action, finalize_needs_end_run, placeholder_needs_end_run, plan_placeholder_ranges,
    push_style_needs_new_block, EndRunAction,
};
use skia_rs_paragraph_layout::decorations::{
    calculate_gap_segments, calculate_paint, calculate_position, calculate_thickness,
    calculate_waves, gap_intercept_bounds, plan_decoration_ops, DecorationDrawOp,
    DecorationFontMetrics, DecorationPaintConfig,
};
use skia_rs_paragraph_layout::painter::{
    line_as_rect, shadow_needs_blur, DashPathEffect, DecorationPaintParams,
};
use skia_rs_paragraph_layout::paragraph::{
    apply_complex_spacing, build_cluster_table, classify_spacing_mode, compute_empty_layout_result,
    compute_empty_metrics, count_surrounding_graphemes, finalize_layout_intrinsic_widths,
    find_all_blocks, find_font_run_at, find_line_number_at, find_next_glyph_cluster_boundary,
    find_next_grapheme_boundary, find_previous_glyph_cluster_boundary,
    find_previous_grapheme_boundary, find_word_boundary, format_lines_should_clear,
    map_utf16_range_for_rects, plan_layout_state, plan_set_state, resolve_strut_metrics,
    scan_code_unit_properties, select_line_for_y, single_run_fast_path_line, text_range_mul,
    BuildClusterRunInput, SpacingBlockInput, SpacingClusterMut, SpacingMode, SpacingRunMut,
};
use skia_rs_paragraph_layout::run::{
    add_letter_spaces_evenly_cluster, add_letter_spaces_evenly_run, calculate_run_metrics,
    classify_cluster, cluster_round_pos, cluster_size_from_char, cluster_size_to_char,
    cluster_trimmed_width, compute_blob_positions, find_limiting_clusters, has_nonzero_offsets,
    is_cursive_script, is_resolved, run_calculate_width, run_position_x, shift_cluster_positions,
    update_placeholder_metrics,
};
use skia_rs_paragraph_layout::text_line::{
    affix_block, build_fast_path_blob_context, choose_affix_bidi_level,
    compute_line_metrics_summary, corrected_baseline, ends_with_hard_line_break, extend_height,
    get_glyph_position_at_coordinate, get_rects_for_placeholders, get_rects_for_range,
    init_text_line, iterate_clusters_in_glyphs_order, iterate_single_run_by_styles,
    iterate_visual_runs, justify_line, measure_text_inside_one_run, plan_ellipsis,
    plan_format_line, should_create_soft_hyphen, ClipContextData, FormatAction, LineClusterView,
    LineRunView, TextBoxData, TextLineView,
};
use skia_rs_paragraph_layout::text_wrapper::{
    break_text_into_lines, LineBreakerWithLittleRounding, WrapClusterInput, WrapConfig,
    WrapRunInput,
};
use skia_rs_paragraph_layout::{
    compare_round, IndexRange, InternalState, LineMetricStyle, LineMetricsInternal,
    PlaceholderAlignment, Point, Rect, RectHeightStyle, RectWidthStyle, StyleType, TextAlign,
    TextBaseline, TextDecorationMode, TextDecorationStyle, TextDirection, EMPTY_INDEX,
};

// ============================================================================
// Common FFI types & helpers
// ============================================================================

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaLayoutRange {
    pub start: usize,
    pub end: usize,
}

impl From<SkiaRsParaLayoutRange> for IndexRange {
    #[inline]
    fn from(r: SkiaRsParaLayoutRange) -> Self {
        IndexRange::new(r.start, r.end)
    }
}

impl From<IndexRange> for SkiaRsParaLayoutRange {
    #[inline]
    fn from(r: IndexRange) -> Self {
        Self {
            start: r.start,
            end: r.end,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaLayoutPoint {
    pub x: f32,
    pub y: f32,
}

impl From<SkiaRsParaLayoutPoint> for Point {
    #[inline]
    fn from(p: SkiaRsParaLayoutPoint) -> Self {
        Point::new(p.x, p.y)
    }
}

impl From<Point> for SkiaRsParaLayoutPoint {
    #[inline]
    fn from(p: Point) -> Self {
        Self { x: p.x, y: p.y }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaLayoutRect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl From<SkiaRsParaLayoutRect> for Rect {
    #[inline]
    fn from(r: SkiaRsParaLayoutRect) -> Self {
        Rect::from_ltrb(r.left, r.top, r.right, r.bottom)
    }
}

impl From<Rect> for SkiaRsParaLayoutRect {
    #[inline]
    fn from(r: Rect) -> Self {
        Self {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaLayoutLineMetrics {
    pub ascent: f32,
    pub descent: f32,
    pub leading: f32,
    pub raw_ascent: f32,
    pub raw_descent: f32,
    pub raw_leading: f32,
    pub force_strut: bool,
}

impl From<SkiaRsParaLayoutLineMetrics> for LineMetricsInternal {
    #[inline]
    fn from(m: SkiaRsParaLayoutLineMetrics) -> Self {
        Self {
            ascent: m.ascent,
            descent: m.descent,
            leading: m.leading,
            raw_ascent: m.raw_ascent,
            raw_descent: m.raw_descent,
            raw_leading: m.raw_leading,
            force_strut: m.force_strut,
        }
    }
}

impl From<LineMetricsInternal> for SkiaRsParaLayoutLineMetrics {
    #[inline]
    fn from(m: LineMetricsInternal) -> Self {
        Self {
            ascent: m.ascent,
            descent: m.descent,
            leading: m.leading,
            raw_ascent: m.raw_ascent,
            raw_descent: m.raw_descent,
            raw_leading: m.raw_leading,
            force_strut: m.force_strut,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaLayoutTextBox {
    pub rect: SkiaRsParaLayoutRect,
    pub direction: u8,
}

impl From<TextBoxData> for SkiaRsParaLayoutTextBox {
    #[inline]
    fn from(b: TextBoxData) -> Self {
        Self {
            rect: b.rect.into(),
            direction: b.direction as u8,
        }
    }
}

#[repr(C)]
pub struct SkiaRsParaLayoutTextBoxBuf {
    pub ptr: *mut SkiaRsParaLayoutTextBox,
    pub len: usize,
    pub cap: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaLayoutPosAffinity {
    pub position: i32,
    pub affinity: u8,
}

#[repr(C)]
pub struct SkiaRsParaLayoutUsizeBuf {
    pub ptr: *mut usize,
    pub len: usize,
    pub cap: usize,
}

fn into_raw_parts<T>(mut v: Vec<T>) -> (*mut T, usize, usize) {
    let ptr = v.as_mut_ptr();
    let len = v.len();
    let cap = v.capacity();
    std::mem::forget(v);
    (ptr, len, cap)
}

unsafe fn drop_raw_parts<T>(ptr: *mut T, len: usize, cap: usize) {
    if !ptr.is_null() && cap > 0 {
        drop(Vec::from_raw_parts(ptr, len, cap));
    }
}

unsafe fn slice_from_raw<'a, T>(ptr: *const T, len: usize) -> &'a [T] {
    if ptr.is_null() || len == 0 {
        &[]
    } else {
        slice::from_raw_parts(ptr, len)
    }
}

unsafe fn slice_from_raw_mut<'a, T>(ptr: *mut T, len: usize) -> &'a mut [T] {
    if ptr.is_null() || len == 0 {
        &mut []
    } else {
        slice::from_raw_parts_mut(ptr, len)
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_free_usize_buf(buf: SkiaRsParaLayoutUsizeBuf) {
    drop_raw_parts(buf.ptr, buf.len, buf.cap);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_free_text_box_buf(buf: SkiaRsParaLayoutTextBoxBuf) {
    drop_raw_parts(buf.ptr, buf.len, buf.cap);
}

#[no_mangle]
pub extern "C" fn skia_rs_para_layout_compare_round(
    a: f32,
    b: f32,
    apply_rounding_hack: bool,
) -> i32 {
    compare_round(a, b, apply_rounding_hack)
}

// ============================================================================
// Painter FFI (`ParagraphPainterImpl`)
// ============================================================================

#[repr(C)]
pub struct SkiaRsParaLayoutPainterDecorParams {
    pub color: u32,
    pub stroke_width: f32,
    pub has_dash: bool,
    pub dash_intervals: [f32; 4],
    pub anti_alias: bool,
    pub is_stroke: bool,
}

#[no_mangle]
pub extern "C" fn skia_rs_para_layout_painter_decor_params(
    color: u32,
    stroke_width: f32,
    has_dash: bool,
    on_length: f32,
    off_length: f32,
) -> SkiaRsParaLayoutPainterDecorParams {
    let dash = if has_dash {
        Some(DashPathEffect::new(on_length, off_length))
    } else {
        None
    };
    let p = DecorationPaintParams::new(color, stroke_width, dash);
    SkiaRsParaLayoutPainterDecorParams {
        color: p.color,
        stroke_width: p.stroke_width,
        has_dash: p.has_dash,
        dash_intervals: p.dash_intervals,
        anti_alias: p.anti_alias,
        is_stroke: p.is_stroke,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_para_layout_painter_shadow_needs_blur(blur_sigma: f32) -> bool {
    shadow_needs_blur(blur_sigma)
}

#[no_mangle]
pub extern "C" fn skia_rs_para_layout_painter_line_as_rect(
    x: f32,
    y: f32,
    width: f32,
    stroke_width: f32,
) -> SkiaRsParaLayoutRect {
    line_as_rect(x, y, width, stroke_width).into()
}

// ============================================================================
// Decorations FFI (`Decorations`)
// ============================================================================

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaLayoutDecorMetrics {
    pub flags: u32,
    pub x_height: f32,
    pub underline_thickness: f32,
    pub underline_position: f32,
    pub strikeout_thickness: f32,
    pub strikeout_position: f32,
}

impl From<SkiaRsParaLayoutDecorMetrics> for DecorationFontMetrics {
    fn from(m: SkiaRsParaLayoutDecorMetrics) -> Self {
        Self {
            flags: m.flags,
            x_height: m.x_height,
            underline_thickness: m.underline_thickness,
            underline_position: m.underline_position,
            strikeout_thickness: m.strikeout_thickness,
            strikeout_position: m.strikeout_position,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaLayoutDecorPaint {
    pub color: u32,
    pub stroke_width: f32,
    pub has_dash: bool,
    pub dash_on: f32,
    pub dash_off: f32,
}

impl From<DecorationPaintConfig> for SkiaRsParaLayoutDecorPaint {
    fn from(p: DecorationPaintConfig) -> Self {
        match p.dash {
            Some(d) => Self {
                color: p.color,
                stroke_width: p.stroke_width,
                has_dash: true,
                dash_on: d.on_length,
                dash_off: d.off_length,
            },
            None => Self {
                color: p.color,
                stroke_width: p.stroke_width,
                has_dash: false,
                dash_on: 0.0,
                dash_off: 0.0,
            },
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaLayoutWaveQuad {
    pub dx1: f32,
    pub dy1: f32,
    pub dx2: f32,
    pub dy2: f32,
}

#[repr(C)]
pub struct SkiaRsParaLayoutWaveBuf {
    pub ptr: *mut SkiaRsParaLayoutWaveQuad,
    pub len: usize,
    pub cap: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaLayoutGapSeg {
    pub x0: f32,
    pub x1: f32,
    pub y: f32,
}

#[repr(C)]
pub struct SkiaRsParaLayoutGapResult {
    pub initial_move_x: f32,
    pub y: f32,
    pub segs_ptr: *mut SkiaRsParaLayoutGapSeg,
    pub segs_len: usize,
    pub segs_cap: usize,
    pub has_trailing_move: bool,
    pub trailing_move_x: f32,
}

/// Op kind: 0 = Wavy, 1 = FilledRect, 2 = Line, 3 = Gaps
#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaLayoutDecorOp {
    pub kind: u8,
    pub x: f32,
    pub y: f32,
    pub x1_or_width: f32,
    pub text_shift: f32,
    pub rect1: SkiaRsParaLayoutRect,
    pub has_rect2: bool,
    pub rect2: SkiaRsParaLayoutRect,
    pub halo: f32,
    pub paint: SkiaRsParaLayoutDecorPaint,
}

#[repr(C)]
pub struct SkiaRsParaLayoutDecorPlanResult {
    pub thickness: f32,
    pub last_position: f32,
    pub ops_ptr: *mut SkiaRsParaLayoutDecorOp,
    pub ops_len: usize,
    pub ops_cap: usize,
}

#[no_mangle]
pub extern "C" fn skia_rs_para_layout_decor_thickness(
    font_size: f32,
    metrics: SkiaRsParaLayoutDecorMetrics,
    dec_type: u32,
    thickness_multiplier: f32,
) -> f32 {
    let m: DecorationFontMetrics = metrics.into();
    calculate_thickness(font_size, &m, dec_type, thickness_multiplier)
}

#[no_mangle]
pub extern "C" fn skia_rs_para_layout_decor_position(
    decoration: u32,
    ascent: f32,
    metrics: SkiaRsParaLayoutDecorMetrics,
    thickness: f32,
) -> f32 {
    let m: DecorationFontMetrics = metrics.into();
    calculate_position(decoration, ascent, &m, thickness)
}

#[no_mangle]
pub extern "C" fn skia_rs_para_layout_decor_paint(
    font_size: f32,
    dec_style: u32,
    dec_color: u32,
    text_color: u32,
    thickness: f32,
) -> SkiaRsParaLayoutDecorPaint {
    let st = TextDecorationStyle::from_u32(dec_style).unwrap_or(TextDecorationStyle::Solid);
    calculate_paint(font_size, st, dec_color, text_color, thickness).into()
}

#[no_mangle]
pub extern "C" fn skia_rs_para_layout_decor_waves(
    clip_width: f32,
    thickness: f32,
) -> SkiaRsParaLayoutWaveBuf {
    let quads: Vec<SkiaRsParaLayoutWaveQuad> = calculate_waves(clip_width, thickness)
        .into_iter()
        .map(|q| SkiaRsParaLayoutWaveQuad {
            dx1: q.dx1,
            dy1: q.dy1,
            dx2: q.dx2,
            dy2: q.dy2,
        })
        .collect();
    let (ptr, len, cap) = into_raw_parts(quads);
    SkiaRsParaLayoutWaveBuf { ptr, len, cap }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_free_wave_buf(buf: SkiaRsParaLayoutWaveBuf) {
    drop_raw_parts(buf.ptr, buf.len, buf.cap);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_decor_gap_bounds(
    rect: SkiaRsParaLayoutRect,
    baseline: f32,
    out_bounds: *mut f32,
) {
    if !out_bounds.is_null() {
        let b = gap_intercept_bounds(rect.into(), baseline);
        *out_bounds = b[0];
        *out_bounds.add(1) = b[1];
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_decor_gaps(
    rect: SkiaRsParaLayoutRect,
    halo: f32,
    intersections_ptr: *const f32,
    intersections_len: usize,
) -> SkiaRsParaLayoutGapResult {
    let intersections = slice_from_raw(intersections_ptr, intersections_len);
    let (initial_move_x, y, segs, trailing) =
        calculate_gap_segments(rect.into(), halo, intersections);
    let ffi_segs: Vec<SkiaRsParaLayoutGapSeg> = segs
        .into_iter()
        .map(|s| SkiaRsParaLayoutGapSeg {
            x0: s.x0,
            x1: s.x1,
            y: s.y,
        })
        .collect();
    let (segs_ptr, segs_len, segs_cap) = into_raw_parts(ffi_segs);
    SkiaRsParaLayoutGapResult {
        initial_move_x,
        y,
        segs_ptr,
        segs_len,
        segs_cap,
        has_trailing_move: trailing.is_some(),
        trailing_move_x: trailing.unwrap_or(0.0),
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_free_gap_result(res: SkiaRsParaLayoutGapResult) {
    drop_raw_parts(res.segs_ptr, res.segs_len, res.segs_cap);
}

#[no_mangle]
pub extern "C" fn skia_rs_para_layout_decor_plan(
    dec_type: u32,
    dec_mode: u32,
    dec_style: u32,
    dec_color: u32,
    text_color: u32,
    thickness_multiplier: f32,
    font_size: f32,
    metrics: SkiaRsParaLayoutDecorMetrics,
    run_correct_ascent: f32,
    run_ascent: f32,
    run_baseline_shift: f32,
    clip: SkiaRsParaLayoutRect,
    text_shift: f32,
) -> SkiaRsParaLayoutDecorPlanResult {
    let m: DecorationFontMetrics = metrics.into();
    let (thickness, last_position, ops) = plan_decoration_ops(
        dec_type,
        TextDecorationMode::from_u32(dec_mode),
        dec_style,
        dec_color,
        text_color,
        thickness_multiplier,
        font_size,
        &m,
        run_correct_ascent,
        run_ascent,
        run_baseline_shift,
        clip.into(),
        text_shift,
    );
    let ffi_ops: Vec<SkiaRsParaLayoutDecorOp> = ops
        .into_iter()
        .map(|op| match op {
            DecorationDrawOp::Wavy {
                x,
                y,
                clip_width,
                paint,
            } => SkiaRsParaLayoutDecorOp {
                kind: 0,
                x,
                y,
                x1_or_width: clip_width,
                text_shift: 0.0,
                rect1: Rect::empty().into(),
                has_rect2: false,
                rect2: Rect::empty().into(),
                halo: 0.0,
                paint: paint.into(),
            },
            DecorationDrawOp::FilledRect { rect, paint } => SkiaRsParaLayoutDecorOp {
                kind: 1,
                x: 0.0,
                y: 0.0,
                x1_or_width: 0.0,
                text_shift: 0.0,
                rect1: rect.into(),
                has_rect2: false,
                rect2: Rect::empty().into(),
                halo: 0.0,
                paint: paint.into(),
            },
            DecorationDrawOp::Line { x0, y, x1, paint } => SkiaRsParaLayoutDecorOp {
                kind: 2,
                x: x0,
                y,
                x1_or_width: x1,
                text_shift: 0.0,
                rect1: Rect::empty().into(),
                has_rect2: false,
                rect2: Rect::empty().into(),
                halo: 0.0,
                paint: paint.into(),
            },
            DecorationDrawOp::Gaps {
                text_shift,
                rect1,
                has_rect2,
                rect2,
                halo,
                paint,
            } => SkiaRsParaLayoutDecorOp {
                kind: 3,
                x: 0.0,
                y: 0.0,
                x1_or_width: 0.0,
                text_shift,
                rect1: rect1.into(),
                has_rect2,
                rect2: rect2.into(),
                halo,
                paint: paint.into(),
            },
        })
        .collect();
    let (ops_ptr, ops_len, ops_cap) = into_raw_parts(ffi_ops);
    SkiaRsParaLayoutDecorPlanResult {
        thickness,
        last_position,
        ops_ptr,
        ops_len,
        ops_cap,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_free_decor_plan(res: SkiaRsParaLayoutDecorPlanResult) {
    drop_raw_parts(res.ops_ptr, res.ops_len, res.ops_cap);
}

// ============================================================================
// Builder FFI (`ParagraphBuilderImpl`)
// ============================================================================

#[repr(C)]
pub struct SkiaRsParaLayoutPlaceholderPlan {
    pub call_end_run_if_needed: bool,
    pub blocks_before: SkiaRsParaLayoutRange,
    pub text_before: SkiaRsParaLayoutRange,
    pub placeholder_start: usize,
    pub emit_placeholder_glyph: bool,
}

#[no_mangle]
pub extern "C" fn skia_rs_para_layout_builder_push_needs_new_block(
    blocks_empty: bool,
    last_block_end: usize,
    utf8_len: usize,
    same_as_last_style: bool,
) -> bool {
    push_style_needs_new_block(blocks_empty, last_block_end, utf8_len, same_as_last_style)
}

#[no_mangle]
pub extern "C" fn skia_rs_para_layout_builder_end_run_action(
    blocks_empty: bool,
    last_block_start: usize,
    utf8_len: usize,
) -> u8 {
    match end_run_action(blocks_empty, last_block_start, utf8_len) {
        EndRunAction::None => 0,
        EndRunAction::PopLast => 1,
        EndRunAction::SetLastEnd(_) => 2,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_para_layout_builder_placeholder_needs_end_run(
    utf8_len: usize,
    last_one: bool,
) -> bool {
    placeholder_needs_end_run(utf8_len, last_one)
}

#[no_mangle]
pub extern "C" fn skia_rs_para_layout_builder_plan_placeholder(
    utf8_len: usize,
    blocks_len: usize,
    has_prev_placeholder: bool,
    prev_blocks_before_end: usize,
    prev_range_end: usize,
    last_one: bool,
) -> SkiaRsParaLayoutPlaceholderPlan {
    let p = plan_placeholder_ranges(
        utf8_len,
        blocks_len,
        has_prev_placeholder,
        prev_blocks_before_end,
        prev_range_end,
        last_one,
    );
    SkiaRsParaLayoutPlaceholderPlan {
        call_end_run_if_needed: p.call_end_run_if_needed,
        blocks_before: p.blocks_before.into(),
        text_before: p.text_before.into(),
        placeholder_start: p.placeholder_start,
        emit_placeholder_glyph: p.emit_placeholder_glyph,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_para_layout_builder_finalize_needs_end_run(utf8_len: usize) -> bool {
    finalize_needs_end_run(utf8_len)
}

// ============================================================================
// Run & Cluster FFI (`Run`, `Cluster`)
// ============================================================================

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaLayoutRunCorrectMetrics {
    pub correct_ascent: f32,
    pub correct_descent: f32,
    pub correct_leading: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaLayoutPlaceholderMetrics {
    pub ascent: f32,
    pub descent: f32,
    pub leading: f32,
    pub correct_ascent: f32,
    pub correct_descent: f32,
    pub correct_leading: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaLayoutLimitingClusters {
    pub found: bool,
    pub start: usize,
    pub end: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaLayoutClusterFlags {
    pub is_whitespace_break: bool,
    pub is_intra_word_break: bool,
    pub is_hard_break: bool,
    pub is_ideographic: bool,
    pub is_soft_hyphen: bool,
}

pub type SkiaRsParaLayoutMeasureUtf8Cb =
    extern "C" fn(ctx: *mut c_void, run_index: usize, start: usize, len: usize) -> f32;

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_run_has_nonzero_offsets(
    offsets_ptr: *const SkiaRsParaLayoutPoint,
    len: usize,
) -> bool {
    let raw = slice_from_raw(offsets_ptr, len);
    let pts: Vec<Point> = raw.iter().map(|&p| p.into()).collect();
    has_nonzero_offsets(&pts)
}

#[no_mangle]
pub extern "C" fn skia_rs_para_layout_run_calc_metrics(
    ascent: f32,
    descent: f32,
    leading: f32,
    height_multiplier: f32,
    font_size: f32,
    use_half_leading: bool,
) -> SkiaRsParaLayoutRunCorrectMetrics {
    let m = calculate_run_metrics(
        ascent,
        descent,
        leading,
        height_multiplier,
        font_size,
        use_half_leading,
    );
    SkiaRsParaLayoutRunCorrectMetrics {
        correct_ascent: m.correct_ascent,
        correct_descent: m.correct_descent,
        correct_leading: m.correct_leading,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_run_copy_positions(
    positions_ptr: *const SkiaRsParaLayoutPoint,
    positions_len: usize,
    offsets_ptr: *const SkiaRsParaLayoutPoint,
    offsets_len: usize,
    just_shifts_ptr: *const SkiaRsParaLayoutPoint,
    just_shifts_len: usize,
    pos: usize,
    size: usize,
    out_ptr: *mut SkiaRsParaLayoutPoint,
) {
    if size == 0 || out_ptr.is_null() {
        return;
    }
    let positions: Vec<Point> = slice_from_raw(positions_ptr, positions_len)
        .iter()
        .map(|&p| p.into())
        .collect();
    let offsets_vec: Option<Vec<Point>> = if !offsets_ptr.is_null() && offsets_len > 0 {
        Some(
            slice_from_raw(offsets_ptr, offsets_len)
                .iter()
                .map(|&p| p.into())
                .collect(),
        )
    } else {
        None
    };
    let just_vec: Option<Vec<Point>> = if !just_shifts_ptr.is_null() && just_shifts_len > 0 {
        Some(
            slice_from_raw(just_shifts_ptr, just_shifts_len)
                .iter()
                .map(|&p| p.into())
                .collect(),
        )
    } else {
        None
    };
    let mut out_pts = vec![Point::default(); size];
    compute_blob_positions(
        &positions,
        offsets_vec.as_deref(),
        just_vec.as_deref(),
        pos,
        size,
        &mut out_pts,
    );
    let out_slice = slice_from_raw_mut(out_ptr, size);
    for (dst, src) in out_slice.iter_mut().zip(out_pts.into_iter()) {
        *dst = src.into();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_run_position_x(
    positions_ptr: *const SkiaRsParaLayoutPoint,
    positions_len: usize,
    just_shifts_ptr: *const SkiaRsParaLayoutPoint,
    just_shifts_len: usize,
    pos: usize,
) -> f32 {
    let positions = slice_from_raw(positions_ptr, positions_len);
    let just = slice_from_raw(just_shifts_ptr, just_shifts_len);
    let pos_pt = positions[pos];
    let just_pt = if just.is_empty() {
        None
    } else {
        Some([Point::from(just[pos])])
    };
    let p_arr = [Point::from(pos_pt)];
    run_position_x(&p_arr, just_pt.as_ref().map(|s| s.as_slice()), 0)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_run_calc_width(
    positions_ptr: *const SkiaRsParaLayoutPoint,
    positions_len: usize,
    just_shifts_ptr: *const SkiaRsParaLayoutPoint,
    just_shifts_len: usize,
    start: usize,
    end: usize,
) -> f32 {
    let positions: Vec<Point> = slice_from_raw(positions_ptr, positions_len)
        .iter()
        .map(|&p| p.into())
        .collect();
    let just: Vec<Point> = slice_from_raw(just_shifts_ptr, just_shifts_len)
        .iter()
        .map(|&p| p.into())
        .collect();
    let j_opt = if just.is_empty() {
        None
    } else {
        Some(just.as_slice())
    };
    run_calculate_width(&positions, j_opt, start, end)
}

#[no_mangle]
pub extern "C" fn skia_rs_para_layout_run_is_cursive(script: u32) -> bool {
    is_cursive_script(script)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_run_is_resolved(
    glyphs_ptr: *const u16,
    len: usize,
) -> bool {
    is_resolved(slice_from_raw(glyphs_ptr, len))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_run_add_letter_spaces(
    positions_ptr: *mut SkiaRsParaLayoutPoint,
    run_size: usize,
    space: f32,
) -> f32 {
    let raw = slice_from_raw_mut(positions_ptr, run_size + 1);
    let mut pts: Vec<Point> = raw.iter().map(|&p| p.into()).collect();
    let shift = add_letter_spaces_evenly_run(&mut pts, run_size, space);
    for (dst, src) in raw.iter_mut().zip(pts.into_iter()) {
        *dst = src.into();
    }
    shift
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_run_add_letter_spaces_cluster(
    positions_ptr: *mut SkiaRsParaLayoutPoint,
    run_size: usize,
    start_pos: usize,
    end_pos: usize,
    space: f32,
    out_half_ls: *mut f32,
) -> f32 {
    let raw = slice_from_raw_mut(positions_ptr, run_size + 1);
    let mut pts: Vec<Point> = raw.iter().map(|&p| p.into()).collect();
    let (shift, half_ls) =
        add_letter_spaces_evenly_cluster(&mut pts, run_size, start_pos, end_pos, space);
    for (dst, src) in raw.iter_mut().zip(pts.into_iter()) {
        *dst = src.into();
    }
    if !out_half_ls.is_null() {
        *out_half_ls = half_ls;
    }
    shift
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_run_shift_cluster(
    positions_ptr: *mut SkiaRsParaLayoutPoint,
    run_size: usize,
    start_pos: usize,
    end_pos: usize,
    offset: f32,
) {
    let raw = slice_from_raw_mut(positions_ptr, run_size + 1);
    let mut pts: Vec<Point> = raw.iter().map(|&p| p.into()).collect();
    shift_cluster_positions(&mut pts, run_size, start_pos, end_pos, offset);
    for (dst, src) in raw.iter_mut().zip(pts.into_iter()) {
        *dst = src.into();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_run_find_limiting_clusters(
    text: SkiaRsParaLayoutRange,
    run_text_range: SkiaRsParaLayoutRange,
    run_cluster_range: SkiaRsParaLayoutRange,
    left_to_right: bool,
    c_from_cu_ptr: *const usize,
    c_from_cu_len: usize,
) -> SkiaRsParaLayoutLimitingClusters {
    let c_from_cu = slice_from_raw(c_from_cu_ptr, c_from_cu_len);
    let (found, start, end) = find_limiting_clusters(
        text.into(),
        run_text_range.into(),
        run_cluster_range.into(),
        left_to_right,
        c_from_cu,
    );
    SkiaRsParaLayoutLimitingClusters { found, start, end }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_run_update_placeholder_metrics(
    alignment: u8,
    baseline: u8,
    height: f32,
    baseline_offset: f32,
    cur_ascent: f32,
    cur_descent: f32,
    height_multiplier: f32,
    font_size: f32,
    use_half_leading: bool,
    baseline_shift: f32,
    endline_metrics: *mut SkiaRsParaLayoutLineMetrics,
) -> SkiaRsParaLayoutPlaceholderMetrics {
    let mut lm: LineMetricsInternal = (*endline_metrics).into();
    let res = update_placeholder_metrics(
        PlaceholderAlignment::from_u8(alignment),
        TextBaseline::from_u8(baseline),
        height,
        baseline_offset,
        cur_ascent,
        cur_descent,
        height_multiplier,
        font_size,
        use_half_leading,
        baseline_shift,
        &mut lm,
    );
    *endline_metrics = lm.into();
    SkiaRsParaLayoutPlaceholderMetrics {
        ascent: res.ascent,
        descent: res.descent,
        leading: res.leading,
        correct_ascent: res.correct_ascent,
        correct_descent: res.correct_descent,
        correct_leading: res.correct_leading,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_cluster_classify(
    text_slice_ptr: *const u8,
    text_slice_len: usize,
    text_range: SkiaRsParaLayoutRange,
    props_ptr: *const u32,
    props_len: usize,
) -> SkiaRsParaLayoutClusterFlags {
    let text_slice = slice_from_raw(text_slice_ptr, text_slice_len);
    let props = slice_from_raw(props_ptr, props_len);
    let c = classify_cluster(text_slice, text_range.into(), props);
    SkiaRsParaLayoutClusterFlags {
        is_whitespace_break: c.is_whitespace_break,
        is_intra_word_break: c.is_intra_word_break,
        is_hard_break: c.is_hard_break,
        is_ideographic: c.is_ideographic,
        is_soft_hyphen: c.is_soft_hyphen,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_para_layout_cluster_round_pos(
    s: f32,
    width: f32,
    cluster_size: usize,
) -> usize {
    cluster_round_pos(s, width, cluster_size)
}

#[no_mangle]
pub extern "C" fn skia_rs_para_layout_cluster_trimmed_width(
    pos_x_pos: f32,
    pos_x_start: f32,
    cluster_width: f32,
) -> f32 {
    cluster_trimmed_width(pos_x_pos, pos_x_start, cluster_width)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_cluster_size_to_char(
    run_index: usize,
    text_ptr: *const u8,
    text_len: usize,
    props_ptr: *const u32,
    props_len: usize,
    text_range: SkiaRsParaLayoutRange,
    cluster_width: f32,
    ch: usize,
    measure_cb: SkiaRsParaLayoutMeasureUtf8Cb,
    measure_ctx: *mut c_void,
) -> f32 {
    let text = slice_from_raw(text_ptr, text_len);
    let props = slice_from_raw(props_ptr, props_len);
    cluster_size_to_char(
        run_index,
        text,
        props,
        text_range.into(),
        cluster_width,
        ch,
        |start, len| measure_cb(measure_ctx, run_index, start, len),
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_cluster_size_from_char(
    run_index: usize,
    text_ptr: *const u8,
    text_len: usize,
    props_ptr: *const u32,
    props_len: usize,
    text_range: SkiaRsParaLayoutRange,
    cluster_width: f32,
    ch: usize,
    measure_cb: SkiaRsParaLayoutMeasureUtf8Cb,
    measure_ctx: *mut c_void,
) -> f32 {
    let text = slice_from_raw(text_ptr, text_len);
    let props = slice_from_raw(props_ptr, props_len);
    cluster_size_from_char(
        run_index,
        text,
        props,
        text_range.into(),
        cluster_width,
        ch,
        |start, len| measure_cb(measure_ctx, run_index, start, len),
    )
}

// ============================================================================
// TextWrapper FFI (`TextWrapper`)
// ============================================================================

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaLayoutWrapRunInput {
    pub is_placeholder: bool,
    pub ascent: f32,
    pub descent: f32,
    pub leading: f32,
    pub correct_ascent: f32,
    pub correct_descent: f32,
    pub correct_leading: f32,
    pub height_multiplier: f32,
    pub font_size: f32,
    pub use_half_leading: bool,
    pub baseline_shift: f32,
    pub placeholder_alignment: u8,
    pub placeholder_baseline: u8,
    pub placeholder_height: f32,
    pub placeholder_baseline_offset: f32,
}

impl From<SkiaRsParaLayoutWrapRunInput> for WrapRunInput {
    fn from(r: SkiaRsParaLayoutWrapRunInput) -> Self {
        Self {
            is_placeholder: r.is_placeholder,
            ascent: r.ascent,
            descent: r.descent,
            leading: r.leading,
            correct_ascent: r.correct_ascent,
            correct_descent: r.correct_descent,
            correct_leading: r.correct_leading,
            height_multiplier: r.height_multiplier,
            font_size: r.font_size,
            use_half_leading: r.use_half_leading,
            baseline_shift: r.baseline_shift,
            placeholder_alignment: PlaceholderAlignment::from_u8(r.placeholder_alignment),
            placeholder_baseline: TextBaseline::from_u8(r.placeholder_baseline),
            placeholder_height: r.placeholder_height,
            placeholder_baseline_offset: r.placeholder_baseline_offset,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaLayoutWrapClusterInput {
    pub run_index: usize,
    pub text_range: SkiaRsParaLayoutRange,
    pub start_pos: usize,
    pub end_pos: usize,
    pub width: f32,
    pub trimmed_width_end: f32,
    pub is_whitespace_break: bool,
    pub is_intra_word_break: bool,
    pub is_hard_break: bool,
    pub is_soft_break: bool,
    pub is_soft_hyphen: bool,
}

impl From<SkiaRsParaLayoutWrapClusterInput> for WrapClusterInput {
    fn from(c: SkiaRsParaLayoutWrapClusterInput) -> Self {
        Self {
            run_index: c.run_index,
            text_range: c.text_range.into(),
            start_pos: c.start_pos,
            end_pos: c.end_pos,
            width: c.width,
            trimmed_width_end: c.trimmed_width_end,
            is_whitespace_break: c.is_whitespace_break,
            is_intra_word_break: c.is_intra_word_break,
            is_hard_break: c.is_hard_break,
            is_soft_break: c.is_soft_break,
            is_soft_hyphen: c.is_soft_hyphen,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaLayoutWrapConfig {
    pub max_width: f32,
    pub text_len: usize,
    pub max_lines: usize,
    pub effective_align: u8,
    pub has_ellipsis: bool,
    pub has_soft_hyphen_string: bool,
    pub text_height_behavior: u32,
    pub apply_rounding_hack: bool,
    pub strut_enabled: bool,
    pub strut_force_height: bool,
    pub strut_metrics: SkiaRsParaLayoutLineMetrics,
    pub empty_metrics: SkiaRsParaLayoutLineMetrics,
    pub ignore_ellipsis_fix: bool,
    pub ignore_ellipsize_truncated_lines: bool,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaLayoutPlaceholderUpdate {
    pub run_index: usize,
    pub endline_delta_baselines: f32,
    pub metrics: SkiaRsParaLayoutPlaceholderMetrics,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaLayoutWrappedLine {
    pub text_excluding_spaces: SkiaRsParaLayoutRange,
    pub text: SkiaRsParaLayoutRange,
    pub text_including_newlines: SkiaRsParaLayoutRange,
    pub clusters: SkiaRsParaLayoutRange,
    pub clusters_with_ghosts: SkiaRsParaLayoutRange,
    pub width_with_spaces: f32,
    pub start_pos: usize,
    pub end_pos: usize,
    pub offset: SkiaRsParaLayoutPoint,
    pub advance: SkiaRsParaLayoutPoint,
    pub metrics: SkiaRsParaLayoutLineMetrics,
    pub add_ellipsis: bool,
    pub override_max_run_metrics: bool,
    pub max_run_metrics: SkiaRsParaLayoutLineMetrics,
}

#[repr(C)]
pub struct SkiaRsParaLayoutWrapResult {
    pub lines_ptr: *mut SkiaRsParaLayoutWrappedLine,
    pub lines_len: usize,
    pub lines_cap: usize,
    pub placeholder_updates_ptr: *mut SkiaRsParaLayoutPlaceholderUpdate,
    pub placeholder_updates_len: usize,
    pub placeholder_updates_cap: usize,
    pub height: f32,
    pub min_intrinsic_width: f32,
    pub max_intrinsic_width: f32,
    pub max_width_with_trailing_spaces: f32,
    pub exceeded_max_lines: bool,
    pub set_first_line_ascent_typographic: bool,
    pub set_last_line_descent_typographic: bool,
}

pub type SkiaRsParaLayoutSoftHyphenWidthCb =
    extern "C" fn(ctx: *mut c_void, cluster_index: usize) -> f32;

#[no_mangle]
pub extern "C" fn skia_rs_para_layout_line_breaker_check(
    max_width: f32,
    apply_rounding_hack: bool,
    width: f32,
) -> bool {
    LineBreakerWithLittleRounding::new(max_width, apply_rounding_hack).break_line(width)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_wrap_lines(
    runs_ptr: *const SkiaRsParaLayoutWrapRunInput,
    runs_len: usize,
    clusters_ptr: *const SkiaRsParaLayoutWrapClusterInput,
    clusters_len: usize,
    config: SkiaRsParaLayoutWrapConfig,
    shy_cb: SkiaRsParaLayoutSoftHyphenWidthCb,
    shy_ctx: *mut c_void,
) -> SkiaRsParaLayoutWrapResult {
    let mut runs: Vec<WrapRunInput> = slice_from_raw(runs_ptr, runs_len)
        .iter()
        .map(|&r| r.into())
        .collect();
    let clusters: Vec<WrapClusterInput> = slice_from_raw(clusters_ptr, clusters_len)
        .iter()
        .map(|&c| c.into())
        .collect();
    let cfg = WrapConfig {
        max_width: config.max_width,
        text_len: config.text_len,
        max_lines: config.max_lines,
        effective_align: TextAlign::from_u8(config.effective_align),
        has_ellipsis: config.has_ellipsis,
        has_soft_hyphen_string: config.has_soft_hyphen_string,
        text_height_behavior: config.text_height_behavior,
        apply_rounding_hack: config.apply_rounding_hack,
        strut_enabled: config.strut_enabled,
        strut_force_height: config.strut_force_height,
        strut_metrics: config.strut_metrics.into(),
        empty_metrics: config.empty_metrics.into(),
        ignore_ellipsis_fix: config.ignore_ellipsis_fix,
        ignore_ellipsize_truncated_lines: config.ignore_ellipsize_truncated_lines,
    };

    let res = break_text_into_lines(&mut runs, &clusters, &cfg, |ci| shy_cb(shy_ctx, ci));

    let ffi_lines: Vec<SkiaRsParaLayoutWrappedLine> = res
        .lines
        .into_iter()
        .map(|l| SkiaRsParaLayoutWrappedLine {
            text_excluding_spaces: l.text_excluding_spaces.into(),
            text: l.text.into(),
            text_including_newlines: l.text_including_newlines.into(),
            clusters: l.clusters.into(),
            clusters_with_ghosts: l.clusters_with_ghosts.into(),
            width_with_spaces: l.width_with_spaces,
            start_pos: l.start_pos,
            end_pos: l.end_pos,
            offset: l.offset.into(),
            advance: l.advance.into(),
            metrics: l.metrics.into(),
            add_ellipsis: l.add_ellipsis,
            override_max_run_metrics: l.override_max_run_metrics,
            max_run_metrics: l.max_run_metrics.into(),
        })
        .collect();
    let ffi_updates: Vec<SkiaRsParaLayoutPlaceholderUpdate> = res
        .placeholder_updates
        .into_iter()
        .map(|u| SkiaRsParaLayoutPlaceholderUpdate {
            run_index: u.run_index,
            endline_delta_baselines: u.endline_delta_baselines,
            metrics: SkiaRsParaLayoutPlaceholderMetrics {
                ascent: u.metrics.ascent,
                descent: u.metrics.descent,
                leading: u.metrics.leading,
                correct_ascent: u.metrics.correct_ascent,
                correct_descent: u.metrics.correct_descent,
                correct_leading: u.metrics.correct_leading,
            },
        })
        .collect();

    let (lines_ptr, lines_len, lines_cap) = into_raw_parts(ffi_lines);
    let (placeholder_updates_ptr, placeholder_updates_len, placeholder_updates_cap) =
        into_raw_parts(ffi_updates);

    SkiaRsParaLayoutWrapResult {
        lines_ptr,
        lines_len,
        lines_cap,
        placeholder_updates_ptr,
        placeholder_updates_len,
        placeholder_updates_cap,
        height: res.height,
        min_intrinsic_width: res.min_intrinsic_width,
        max_intrinsic_width: res.max_intrinsic_width,
        max_width_with_trailing_spaces: res.max_width_with_trailing_spaces,
        exceeded_max_lines: res.exceeded_max_lines,
        set_first_line_ascent_typographic: res.first_line_ascent_style
            == Some(LineMetricStyle::Typographic),
        set_last_line_descent_typographic: res.last_line_descent_style
            == Some(LineMetricStyle::Typographic),
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_free_wrap_result(res: SkiaRsParaLayoutWrapResult) {
    drop_raw_parts(res.lines_ptr, res.lines_len, res.lines_cap);
    drop_raw_parts(
        res.placeholder_updates_ptr,
        res.placeholder_updates_len,
        res.placeholder_updates_cap,
    );
}

// ============================================================================
// TextLine FFI (`TextLine`)
// ============================================================================

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaLayoutLineRunView {
    pub index: usize,
    pub text_range: SkiaRsParaLayoutRange,
    pub cluster_range: SkiaRsParaLayoutRange,
    pub cluster_start: usize,
    pub size: usize,
    pub advance: SkiaRsParaLayoutPoint,
    pub offset: SkiaRsParaLayoutPoint,
    pub ascent: f32,
    pub descent: f32,
    pub leading: f32,
    pub correct_ascent: f32,
    pub correct_descent: f32,
    pub correct_leading: f32,
    pub height_multiplier: f32,
    pub baseline_shift: f32,
    pub bidi_level: u8,
    pub is_ellipsis: bool,
    pub is_placeholder: bool,
    pub is_cursive_script: bool,
    pub positions_ptr: *const SkiaRsParaLayoutPoint,
    pub positions_len: usize,
    pub just_shifts_ptr: *const SkiaRsParaLayoutPoint,
    pub just_shifts_len: usize,
    pub cluster_indexes_ptr: *const u32,
    pub cluster_indexes_len: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaLayoutLineClusterView {
    pub run_index: usize,
    pub text_range: SkiaRsParaLayoutRange,
    pub start_pos: usize,
    pub end_pos: usize,
    pub width: f32,
    pub half_letter_spacing: f32,
    pub is_whitespace_break: bool,
    pub is_hard_break: bool,
    pub is_ideographic: bool,
    pub is_soft_hyphen: bool,
    pub is_zero_width_default_ignorable: bool,
}

impl From<SkiaRsParaLayoutLineClusterView> for LineClusterView {
    fn from(c: SkiaRsParaLayoutLineClusterView) -> Self {
        Self {
            run_index: c.run_index,
            text_range: c.text_range.into(),
            start_pos: c.start_pos,
            end_pos: c.end_pos,
            width: c.width,
            half_letter_spacing: c.half_letter_spacing,
            is_whitespace_break: c.is_whitespace_break,
            is_hard_break: c.is_hard_break,
            is_ideographic: c.is_ideographic,
            is_soft_hyphen: c.is_soft_hyphen,
            is_zero_width_default_ignorable: c.is_zero_width_default_ignorable,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaLayoutTextLineView {
    pub block_range: SkiaRsParaLayoutRange,
    pub text_excluding_spaces: SkiaRsParaLayoutRange,
    pub text: SkiaRsParaLayoutRange,
    pub text_including_newlines: SkiaRsParaLayoutRange,
    pub cluster_range: SkiaRsParaLayoutRange,
    pub ghost_cluster_range: SkiaRsParaLayoutRange,
    pub runs_in_visual_order_ptr: *const usize,
    pub runs_in_visual_order_len: usize,
    pub advance: SkiaRsParaLayoutPoint,
    pub offset: SkiaRsParaLayoutPoint,
    pub shift: f32,
    pub width_with_spaces: f32,
    pub has_ellipsis: bool,
    pub ellipsis_run: SkiaRsParaLayoutLineRunView,
    pub has_hyphen: bool,
    pub hyphen_run: SkiaRsParaLayoutLineRunView,
    pub sizes: SkiaRsParaLayoutLineMetrics,
    pub max_run_metrics: SkiaRsParaLayoutLineMetrics,
    pub ascent_style: u8,
    pub descent_style: u8,
    pub is_first_line: bool,
    pub is_last_line: bool,
    pub para_direction: u8,
    pub para_align: u8,
    pub apply_rounding_hack: bool,
    pub strut_enabled: bool,
    pub strut_font_size: f32,
    pub strut_metrics: SkiaRsParaLayoutLineMetrics,
    pub max_width_with_trailing_spaces: f32,
    pub total_clusters_len: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaLayoutClipContext {
    pub run_index: usize,
    pub is_affix_run: bool,
    pub pos: usize,
    pub size: usize,
    pub text_shift: f32,
    pub clip: SkiaRsParaLayoutRect,
    pub excluded_trailing_spaces: f32,
    pub clipping_needed: bool,
}

impl From<ClipContextData> for SkiaRsParaLayoutClipContext {
    fn from(c: ClipContextData) -> Self {
        Self {
            run_index: c.run_index,
            is_affix_run: c.is_affix_run,
            pos: c.pos,
            size: c.size,
            text_shift: c.text_shift,
            clip: c.clip.into(),
            excluded_trailing_spaces: c.excluded_trailing_spaces,
            clipping_needed: c.clipping_needed,
        }
    }
}

/// Owned backing storage for `LineRunView` point slices converted from FFI.
struct RunPointStorage {
    positions: Vec<Point>,
    just_shifts: Vec<Point>,
}

unsafe fn build_run_storage_and_views<'a>(
    raw_runs: &'a [SkiaRsParaLayoutLineRunView],
) -> (Vec<RunPointStorage>, Vec<&'a [u32]>) {
    let mut storage = Vec::with_capacity(raw_runs.len());
    let mut cidx_slices = Vec::with_capacity(raw_runs.len());
    for r in raw_runs {
        let positions: Vec<Point> = slice_from_raw(r.positions_ptr, r.positions_len)
            .iter()
            .map(|&p| p.into())
            .collect();
        let just_shifts: Vec<Point> = slice_from_raw(r.just_shifts_ptr, r.just_shifts_len)
            .iter()
            .map(|&p| p.into())
            .collect();
        storage.push(RunPointStorage {
            positions,
            just_shifts,
        });
        cidx_slices.push(slice_from_raw(r.cluster_indexes_ptr, r.cluster_indexes_len));
    }
    (storage, cidx_slices)
}

fn make_line_run_view<'a>(
    r: &SkiaRsParaLayoutLineRunView,
    storage: &'a RunPointStorage,
    cluster_indexes: &'a [u32],
) -> LineRunView<'a> {
    LineRunView {
        index: r.index,
        text_range: r.text_range.into(),
        cluster_range: r.cluster_range.into(),
        cluster_start: r.cluster_start,
        size: r.size,
        advance: r.advance.into(),
        offset: r.offset.into(),
        ascent: r.ascent,
        descent: r.descent,
        leading: r.leading,
        correct_ascent: r.correct_ascent,
        correct_descent: r.correct_descent,
        correct_leading: r.correct_leading,
        height_multiplier: r.height_multiplier,
        baseline_shift: r.baseline_shift,
        bidi_level: r.bidi_level,
        is_ellipsis: r.is_ellipsis,
        is_placeholder: r.is_placeholder,
        is_cursive_script: r.is_cursive_script,
        positions: &storage.positions,
        just_shifts: &storage.just_shifts,
        cluster_indexes,
    }
}

unsafe fn build_single_run_storage<'a>(
    r: &'a SkiaRsParaLayoutLineRunView,
) -> (RunPointStorage, &'a [u32]) {
    let positions: Vec<Point> = slice_from_raw(r.positions_ptr, r.positions_len)
        .iter()
        .map(|&p| p.into())
        .collect();
    let just_shifts: Vec<Point> = slice_from_raw(r.just_shifts_ptr, r.just_shifts_len)
        .iter()
        .map(|&p| p.into())
        .collect();
    let cidx = slice_from_raw(r.cluster_indexes_ptr, r.cluster_indexes_len);
    (
        RunPointStorage {
            positions,
            just_shifts,
        },
        cidx,
    )
}

unsafe fn build_text_line_view<'a>(
    raw: &'a SkiaRsParaLayoutTextLineView,
    ell_storage: &'a RunPointStorage,
    ell_cidx: &'a [u32],
    hyp_storage: &'a RunPointStorage,
    hyp_cidx: &'a [u32],
) -> TextLineView<'a> {
    let runs_in_visual_order =
        slice_from_raw(raw.runs_in_visual_order_ptr, raw.runs_in_visual_order_len);
    let ellipsis_run = if raw.has_ellipsis {
        Some(make_line_run_view(&raw.ellipsis_run, ell_storage, ell_cidx))
    } else {
        None
    };
    let hyphen_run = if raw.has_hyphen {
        Some(make_line_run_view(&raw.hyphen_run, hyp_storage, hyp_cidx))
    } else {
        None
    };
    TextLineView {
        block_range: raw.block_range.into(),
        text_excluding_spaces: raw.text_excluding_spaces.into(),
        text: raw.text.into(),
        text_including_newlines: raw.text_including_newlines.into(),
        cluster_range: raw.cluster_range.into(),
        ghost_cluster_range: raw.ghost_cluster_range.into(),
        runs_in_visual_order,
        advance: raw.advance.into(),
        offset: raw.offset.into(),
        shift: raw.shift,
        width_with_spaces: raw.width_with_spaces,
        ellipsis_run,
        hyphen_run,
        sizes: raw.sizes.into(),
        max_run_metrics: raw.max_run_metrics.into(),
        ascent_style: LineMetricStyle::from_u8(raw.ascent_style),
        descent_style: LineMetricStyle::from_u8(raw.descent_style),
        is_first_line: raw.is_first_line,
        is_last_line: raw.is_last_line,
        para_direction: TextDirection::from_u8(raw.para_direction),
        para_align: TextAlign::from_u8(raw.para_align),
        apply_rounding_hack: raw.apply_rounding_hack,
        strut_enabled: raw.strut_enabled,
        strut_font_size: raw.strut_font_size,
        strut_metrics: raw.strut_metrics.into(),
        max_width_with_trailing_spaces: raw.max_width_with_trailing_spaces,
        total_clusters_len: raw.total_clusters_len,
    }
}

#[repr(C)]
pub struct SkiaRsParaLayoutLineInitResult {
    pub runs_visual_ptr: *mut usize,
    pub runs_visual_len: usize,
    pub runs_visual_cap: usize,
    pub max_run_metrics: SkiaRsParaLayoutLineMetrics,
    pub shift: f32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_line_init(
    first_run_index: usize,
    cluster_base: usize,
    logical_order_ptr: *const i32,
    logical_order_len: usize,
    runs_ptr: *const SkiaRsParaLayoutLineRunView,
    runs_len: usize,
    clusters_ptr: *const SkiaRsParaLayoutLineClusterView,
    clusters_len: usize,
    cluster_range: SkiaRsParaLayoutRange,
    ghost_cluster_range: SkiaRsParaLayoutRange,
) -> SkiaRsParaLayoutLineInitResult {
    let logical_order = slice_from_raw(logical_order_ptr, logical_order_len);
    let raw_runs = slice_from_raw(runs_ptr, runs_len);
    let (storage, cidx_slices) = build_run_storage_and_views(raw_runs);
    let runs: Vec<LineRunView<'_>> = raw_runs
        .iter()
        .enumerate()
        .map(|(i, r)| make_line_run_view(r, &storage[i], cidx_slices[i]))
        .collect();
    let clusters: Vec<LineClusterView> = slice_from_raw(clusters_ptr, clusters_len)
        .iter()
        .map(|&c| c.into())
        .collect();
    let res = init_text_line(
        first_run_index,
        cluster_base,
        logical_order,
        &runs,
        &clusters,
        cluster_range.into(),
        ghost_cluster_range.into(),
    );
    let (runs_visual_ptr, runs_visual_len, runs_visual_cap) =
        into_raw_parts(res.runs_in_visual_order);
    SkiaRsParaLayoutLineInitResult {
        runs_visual_ptr,
        runs_visual_len,
        runs_visual_cap,
        max_run_metrics: res.max_run_metrics.into(),
        shift: res.shift,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_free_line_init(res: SkiaRsParaLayoutLineInitResult) {
    drop_raw_parts(res.runs_visual_ptr, res.runs_visual_len, res.runs_visual_cap);
}

#[repr(C)]
pub struct SkiaRsParaLayoutFormatPlan {
    /// 0 = Noop, 1 = SetShift, 2 = Justify
    pub action: u8,
    pub shift: f32,
}

#[no_mangle]
pub extern "C" fn skia_rs_para_layout_line_format_plan(
    align: u8,
    max_width: f32,
    line_width: f32,
    ends_with_hard_break: bool,
    para_direction: u8,
) -> SkiaRsParaLayoutFormatPlan {
    match plan_format_line(
        TextAlign::from_u8(align),
        max_width,
        line_width,
        ends_with_hard_break,
        TextDirection::from_u8(para_direction),
    ) {
        FormatAction::Noop => SkiaRsParaLayoutFormatPlan {
            action: 0,
            shift: 0.0,
        },
        FormatAction::SetShift(s) => SkiaRsParaLayoutFormatPlan {
            action: 1,
            shift: s,
        },
        FormatAction::Justify => SkiaRsParaLayoutFormatPlan {
            action: 2,
            shift: 0.0,
        },
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaLayoutClusterShiftOp {
    pub run_index: usize,
    pub start_pos: usize,
    pub end_pos_inclusive_end: usize,
    pub shift: f32,
    pub prev_shift: f32,
}

#[repr(C)]
pub struct SkiaRsParaLayoutJustifyResult {
    pub did_justify: bool,
    pub has_new_shift: bool,
    pub new_shift: f32,
    pub new_advance_x: f32,
    pub new_width_with_spaces: f32,
    pub ops_ptr: *mut SkiaRsParaLayoutClusterShiftOp,
    pub ops_len: usize,
    pub ops_cap: usize,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_line_justify(
    max_width: f32,
    hyphen_advance_x: f32,
    line_advance_x: f32,
    line_width_with_spaces: f32,
    para_direction: u8,
    runs_visual_ptr: *const usize,
    runs_visual_len: usize,
    run_base: usize,
    runs_ptr: *const SkiaRsParaLayoutLineRunView,
    runs_len: usize,
    cluster_base: usize,
    clusters_ptr: *const SkiaRsParaLayoutLineClusterView,
    clusters_len: usize,
    cluster_range: SkiaRsParaLayoutRange,
    ghost_cluster_range: SkiaRsParaLayoutRange,
) -> SkiaRsParaLayoutJustifyResult {
    let runs_visual = slice_from_raw(runs_visual_ptr, runs_visual_len);
    let raw_runs = slice_from_raw(runs_ptr, runs_len);
    let (storage, cidx_slices) = build_run_storage_and_views(raw_runs);
    let runs: Vec<LineRunView<'_>> = raw_runs
        .iter()
        .enumerate()
        .map(|(i, r)| make_line_run_view(r, &storage[i], cidx_slices[i]))
        .collect();
    let clusters: Vec<LineClusterView> = slice_from_raw(clusters_ptr, clusters_len)
        .iter()
        .map(|&c| c.into())
        .collect();

    let res = justify_line(
        max_width,
        hyphen_advance_x,
        line_advance_x,
        line_width_with_spaces,
        TextDirection::from_u8(para_direction),
        runs_visual,
        run_base,
        &runs,
        cluster_base,
        &clusters,
        cluster_range.into(),
        ghost_cluster_range.into(),
    );

    let ffi_ops: Vec<SkiaRsParaLayoutClusterShiftOp> = res
        .ops
        .into_iter()
        .map(|o| SkiaRsParaLayoutClusterShiftOp {
            run_index: o.run_index,
            start_pos: o.start_pos,
            end_pos_inclusive_end: o.end_pos_inclusive_end,
            shift: o.shift,
            prev_shift: o.prev_shift,
        })
        .collect();
    let (ops_ptr, ops_len, ops_cap) = into_raw_parts(ffi_ops);

    SkiaRsParaLayoutJustifyResult {
        did_justify: res.did_justify,
        has_new_shift: res.new_shift.is_some(),
        new_shift: res.new_shift.unwrap_or(0.0),
        new_advance_x: res.new_advance_x,
        new_width_with_spaces: res.new_width_with_spaces,
        ops_ptr,
        ops_len,
        ops_cap,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_free_justify_result(
    res: SkiaRsParaLayoutJustifyResult,
) {
    drop_raw_parts(res.ops_ptr, res.ops_len, res.ops_cap);
}

#[repr(C)]
pub struct SkiaRsParaLayoutEllipsisPlan {
    pub hard_broken: bool,
    pub has_update_blocks_text_end: bool,
    pub update_blocks_text_end: usize,
    pub found: bool,
    pub chosen_cluster_index: usize,
    pub shaped_cluster_index: usize,
    pub new_advance_x: f32,
    pub new_cluster_end: usize,
    pub new_ghost_cluster_end: usize,
    pub new_text_end: usize,
    pub new_text_including_newlines_end: usize,
    pub new_text_excluding_spaces_end: usize,
    pub ellipsis_cluster_start: usize,
    pub set_width_with_spaces_to_line_width: bool,
}

pub type SkiaRsParaLayoutShapeEllipsisCb =
    extern "C" fn(ctx: *mut c_void, cluster_index: usize) -> f32;

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_line_plan_ellipsis(
    max_width: f32,
    initial_advance_x: f32,
    cluster_range: SkiaRsParaLayoutRange,
    ghost_cluster_range: SkiaRsParaLayoutRange,
    text_range: SkiaRsParaLayoutRange,
    text_including_newlines: SkiaRsParaLayoutRange,
    text_excluding_spaces: SkiaRsParaLayoutRange,
    text_ptr: *const u8,
    text_len: usize,
    cluster_base: usize,
    clusters_ptr: *const SkiaRsParaLayoutLineClusterView,
    clusters_len: usize,
    ignore_ellipsize_truncated_lines: bool,
    shape_cb: SkiaRsParaLayoutShapeEllipsisCb,
    shape_ctx: *mut c_void,
) -> SkiaRsParaLayoutEllipsisPlan {
    let text = slice_from_raw(text_ptr, text_len);
    let clusters: Vec<LineClusterView> = slice_from_raw(clusters_ptr, clusters_len)
        .iter()
        .map(|&c| c.into())
        .collect();
    let p = plan_ellipsis(
        max_width,
        initial_advance_x,
        cluster_range.into(),
        ghost_cluster_range.into(),
        text_range.into(),
        text_including_newlines.into(),
        text_excluding_spaces.into(),
        text,
        cluster_base,
        &clusters,
        ignore_ellipsize_truncated_lines,
        |ci| shape_cb(shape_ctx, ci),
    );
    SkiaRsParaLayoutEllipsisPlan {
        hard_broken: p.hard_broken,
        has_update_blocks_text_end: p.update_blocks_text_end.is_some(),
        update_blocks_text_end: p.update_blocks_text_end.unwrap_or(0),
        found: p.found,
        chosen_cluster_index: p.chosen_cluster_index,
        shaped_cluster_index: p.shaped_cluster_index,
        new_advance_x: p.new_advance_x,
        new_cluster_end: p.new_cluster_end,
        new_ghost_cluster_end: p.new_ghost_cluster_end,
        new_text_end: p.new_text_end,
        new_text_including_newlines_end: p.new_text_including_newlines_end,
        new_text_excluding_spaces_end: p.new_text_excluding_spaces_end,
        ellipsis_cluster_start: p.ellipsis_cluster_start,
        set_width_with_spaces_to_line_width: p.set_width_with_spaces_to_line_width,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_para_layout_line_should_create_soft_hyphen(
    has_ellipsis: bool,
    cluster_range: SkiaRsParaLayoutRange,
    ghost_cluster_range: SkiaRsParaLayoutRange,
    text_including_newlines_end: usize,
    text_len: usize,
    last_cluster_is_soft_hyphen: bool,
    hyphen_str_empty: bool,
) -> bool {
    should_create_soft_hyphen(
        has_ellipsis,
        cluster_range.into(),
        ghost_cluster_range.into(),
        text_including_newlines_end,
        text_len,
        last_cluster_is_soft_hyphen,
        hyphen_str_empty,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_line_affix_block(
    block_ranges_ptr: *const SkiaRsParaLayoutRange,
    block_ranges_len: usize,
    block_range: SkiaRsParaLayoutRange,
    cluster_text_range: SkiaRsParaLayoutRange,
    run_ltr: bool,
) -> usize {
    let ranges: Vec<IndexRange> = slice_from_raw(block_ranges_ptr, block_ranges_len)
        .iter()
        .map(|&r| r.into())
        .collect();
    affix_block(&ranges, block_range.into(), cluster_text_range.into(), run_ltr)
}

#[no_mangle]
pub extern "C" fn skia_rs_para_layout_line_choose_affix_bidi_level(
    run_bidi_level: u8,
    single_run_in_run_dir: bool,
    single_run_in_other_dir: bool,
) -> u8 {
    choose_affix_bidi_level(run_bidi_level, single_run_in_run_dir, single_run_in_other_dir)
}

#[no_mangle]
pub extern "C" fn skia_rs_para_layout_line_corrected_baseline(
    line_baseline: f32,
    baseline_shift: f32,
) -> f32 {
    corrected_baseline(line_baseline, baseline_shift)
}

#[no_mangle]
pub extern "C" fn skia_rs_para_layout_line_extend_height(
    clip: SkiaRsParaLayoutRect,
    max_run_metrics_height: f32,
    line_height: f32,
) -> SkiaRsParaLayoutRect {
    extend_height(clip.into(), max_run_metrics_height, line_height).into()
}

#[no_mangle]
pub extern "C" fn skia_rs_para_layout_line_ends_with_hard_break(
    ghost_cluster_range: SkiaRsParaLayoutRange,
    last_ghost_is_hard_break: bool,
    has_ellipsis: bool,
    total_clusters_len: usize,
) -> bool {
    ends_with_hard_line_break(
        ghost_cluster_range.into(),
        last_ghost_is_hard_break,
        has_ellipsis,
        total_clusters_len,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_line_fast_blob_ctx(
    line_view: *const SkiaRsParaLayoutTextLineView,
    run_view: *const SkiaRsParaLayoutLineRunView,
    start_cluster: SkiaRsParaLayoutLineClusterView,
    end_cluster: SkiaRsParaLayoutLineClusterView,
) -> SkiaRsParaLayoutClipContext {
    let raw_line = &*line_view;
    let raw_run = &*run_view;
    let (ell_s, ell_c) = build_single_run_storage(&raw_line.ellipsis_run);
    let (hyp_s, hyp_c) = build_single_run_storage(&raw_line.hyphen_run);
    let line = build_text_line_view(raw_line, &ell_s, ell_c, &hyp_s, hyp_c);
    let (run_s, run_c) = build_single_run_storage(raw_run);
    let run = make_line_run_view(raw_run, &run_s, run_c);
    let sc: LineClusterView = start_cluster.into();
    let ec: LineClusterView = end_cluster.into();
    build_fast_path_blob_context(&line, &run, &sc, &ec).into()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_line_measure_run(
    line_view: *const SkiaRsParaLayoutTextLineView,
    text_range: SkiaRsParaLayoutRange,
    run_view: *const SkiaRsParaLayoutLineRunView,
    is_affix_run: bool,
    run_offset_in_line: f32,
    text_offset_in_run_in_line: f32,
    include_ghost_spaces: bool,
    adjustment: u32,
    text_ptr: *const u8,
    text_len: usize,
    props_ptr: *const u32,
    props_len: usize,
    clusters_ptr: *const SkiaRsParaLayoutLineClusterView,
    clusters_len: usize,
    c_from_cu_ptr: *const usize,
    c_from_cu_len: usize,
    measure_cb: SkiaRsParaLayoutMeasureUtf8Cb,
    measure_ctx: *mut c_void,
) -> SkiaRsParaLayoutClipContext {
    let raw_line = &*line_view;
    let raw_run = &*run_view;
    let (ell_s, ell_c) = build_single_run_storage(&raw_line.ellipsis_run);
    let (hyp_s, hyp_c) = build_single_run_storage(&raw_line.hyphen_run);
    let line = build_text_line_view(raw_line, &ell_s, ell_c, &hyp_s, hyp_c);
    let (run_s, run_c) = build_single_run_storage(raw_run);
    let run = make_line_run_view(raw_run, &run_s, run_c);

    let text = slice_from_raw(text_ptr, text_len);
    let props = slice_from_raw(props_ptr, props_len);
    let clusters: Vec<LineClusterView> = slice_from_raw(clusters_ptr, clusters_len)
        .iter()
        .map(|&c| c.into())
        .collect();
    let c_from_cu = slice_from_raw(c_from_cu_ptr, c_from_cu_len);

    let measure_fn = |ri: usize, s: usize, l: usize| measure_cb(measure_ctx, ri, s, l);
    measure_text_inside_one_run(
        &line,
        text_range.into(),
        &run,
        is_affix_run,
        run_offset_in_line,
        text_offset_in_run_in_line,
        include_ghost_spaces,
        adjustment,
        text,
        props,
        &clusters,
        c_from_cu,
        &measure_fn,
    )
    .into()
}

pub type SkiaRsParaLayoutClusterVisitCb =
    extern "C" fn(ctx: *mut c_void, cluster_index: usize, seq_index: usize, ghost: bool) -> bool;

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_line_iterate_clusters_order(
    runs_visual_ptr: *const usize,
    runs_visual_len: usize,
    run_base: usize,
    runs_ptr: *const SkiaRsParaLayoutLineRunView,
    runs_len: usize,
    cluster_range: SkiaRsParaLayoutRange,
    ghost_cluster_range: SkiaRsParaLayoutRange,
    reversed: bool,
    include_ghosts: bool,
    visit_cb: SkiaRsParaLayoutClusterVisitCb,
    visit_ctx: *mut c_void,
) {
    let runs_visual = slice_from_raw(runs_visual_ptr, runs_visual_len);
    let raw_runs = slice_from_raw(runs_ptr, runs_len);
    let (storage, cidx_slices) = build_run_storage_and_views(raw_runs);
    let runs: Vec<LineRunView<'_>> = raw_runs
        .iter()
        .enumerate()
        .map(|(i, r)| make_line_run_view(r, &storage[i], cidx_slices[i]))
        .collect();

    iterate_clusters_in_glyphs_order(
        runs_visual,
        run_base,
        &runs,
        cluster_range.into(),
        ghost_cluster_range.into(),
        reversed,
        include_ghosts,
        |ci, seq, ghost| visit_cb(visit_ctx, ci, seq, ghost),
    );
}

pub type SkiaRsParaLayoutStyleMatchCb =
    extern "C" fn(ctx: *mut c_void, block_a: usize, block_b: usize) -> bool;
pub type SkiaRsParaLayoutStyleSegmentCb = extern "C" fn(
    ctx: *mut c_void,
    text_range: SkiaRsParaLayoutRange,
    block_index: usize,
    clip_ctx: SkiaRsParaLayoutClipContext,
);

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_line_iterate_run_by_styles(
    line_view: *const SkiaRsParaLayoutTextLineView,
    adjustment: u32,
    run_view: *const SkiaRsParaLayoutLineRunView,
    is_affix_run: bool,
    run_offset: f32,
    text_range: SkiaRsParaLayoutRange,
    style_type: u32,
    block_ranges_ptr: *const SkiaRsParaLayoutRange,
    block_ranges_len: usize,
    text_ptr: *const u8,
    text_len: usize,
    props_ptr: *const u32,
    props_len: usize,
    clusters_ptr: *const SkiaRsParaLayoutLineClusterView,
    clusters_len: usize,
    c_from_cu_ptr: *const usize,
    c_from_cu_len: usize,
    measure_cb: SkiaRsParaLayoutMeasureUtf8Cb,
    measure_ctx: *mut c_void,
    match_cb: SkiaRsParaLayoutStyleMatchCb,
    match_ctx: *mut c_void,
    seg_cb: SkiaRsParaLayoutStyleSegmentCb,
    seg_ctx: *mut c_void,
) -> f32 {
    let raw_line = &*line_view;
    let raw_run = &*run_view;
    let (ell_s, ell_c) = build_single_run_storage(&raw_line.ellipsis_run);
    let (hyp_s, hyp_c) = build_single_run_storage(&raw_line.hyphen_run);
    let line = build_text_line_view(raw_line, &ell_s, ell_c, &hyp_s, hyp_c);
    let (run_s, run_c) = build_single_run_storage(raw_run);
    let run = make_line_run_view(raw_run, &run_s, run_c);

    let block_ranges: Vec<IndexRange> = slice_from_raw(block_ranges_ptr, block_ranges_len)
        .iter()
        .map(|&r| r.into())
        .collect();
    let text = slice_from_raw(text_ptr, text_len);
    let props = slice_from_raw(props_ptr, props_len);
    let clusters: Vec<LineClusterView> = slice_from_raw(clusters_ptr, clusters_len)
        .iter()
        .map(|&c| c.into())
        .collect();
    let c_from_cu = slice_from_raw(c_from_cu_ptr, c_from_cu_len);

    let measure_fn = |ri: usize, s: usize, l: usize| measure_cb(measure_ctx, ri, s, l);
    iterate_single_run_by_styles(
        &line,
        adjustment,
        &run,
        is_affix_run,
        run_offset,
        text_range.into(),
        StyleType::from_u32(style_type),
        &block_ranges,
        text,
        props,
        &clusters,
        c_from_cu,
        &measure_fn,
        |a, b| match_cb(match_ctx, a, b),
        |seg| seg_cb(seg_ctx, seg.text_range.into(), seg.block_index, seg.context.into()),
    )
}

/// Callback for `iterate_visual_runs`: `affix_kind`: 0 = normal run (`run_index`), 1 = ellipsis, 2 = hyphen.
pub type SkiaRsParaLayoutVisualRunCb = extern "C" fn(
    ctx: *mut c_void,
    run_index: usize,
    affix_kind: u8,
    run_offset: f32,
    text_range: SkiaRsParaLayoutRange,
    out_width: *mut f32,
) -> bool;

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_line_iterate_visual_runs(
    line_view: *const SkiaRsParaLayoutTextLineView,
    runs_ptr: *const SkiaRsParaLayoutLineRunView,
    runs_len: usize,
    including_ghost_spaces: bool,
    text_ptr: *const u8,
    text_len: usize,
    props_ptr: *const u32,
    props_len: usize,
    clusters_ptr: *const SkiaRsParaLayoutLineClusterView,
    clusters_len: usize,
    c_from_cu_ptr: *const usize,
    c_from_cu_len: usize,
    measure_cb: SkiaRsParaLayoutMeasureUtf8Cb,
    measure_ctx: *mut c_void,
    visit_cb: SkiaRsParaLayoutVisualRunCb,
    visit_ctx: *mut c_void,
) {
    let raw_line = &*line_view;
    let (ell_s, ell_c) = build_single_run_storage(&raw_line.ellipsis_run);
    let (hyp_s, hyp_c) = build_single_run_storage(&raw_line.hyphen_run);
    let line = build_text_line_view(raw_line, &ell_s, ell_c, &hyp_s, hyp_c);

    let raw_runs = slice_from_raw(runs_ptr, runs_len);
    let (storage, cidx_slices) = build_run_storage_and_views(raw_runs);
    let runs: Vec<LineRunView<'_>> = raw_runs
        .iter()
        .enumerate()
        .map(|(i, r)| make_line_run_view(r, &storage[i], cidx_slices[i]))
        .collect();

    let text = slice_from_raw(text_ptr, text_len);
    let props = slice_from_raw(props_ptr, props_len);
    let clusters: Vec<LineClusterView> = slice_from_raw(clusters_ptr, clusters_len)
        .iter()
        .map(|&c| c.into())
        .collect();
    let c_from_cu = slice_from_raw(c_from_cu_ptr, c_from_cu_len);

    let measure_fn = |ri: usize, s: usize, l: usize| measure_cb(measure_ctx, ri, s, l);
    iterate_visual_runs(
        &line,
        &runs,
        including_ghost_spaces,
        text,
        props,
        &clusters,
        c_from_cu,
        &measure_fn,
        |run, is_affix, run_offset, tr, w| {
            let affix_kind = if !is_affix {
                0u8
            } else if raw_line.has_ellipsis {
                1u8
            } else {
                2u8
            };
            visit_cb(visit_ctx, run.index, affix_kind, run_offset, tr.into(), w)
        },
    );
}

pub type SkiaRsParaLayoutSameFontCb = extern "C" fn(
    ctx: *mut c_void,
    run_a: usize,
    a_is_affix: bool,
    run_b: usize,
    b_is_affix: bool,
) -> bool;

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_line_get_rects_for_range(
    line_view: *const SkiaRsParaLayoutTextLineView,
    text_range: SkiaRsParaLayoutRange,
    rect_height_style: u8,
    rect_width_style: u8,
    runs_ptr: *const SkiaRsParaLayoutLineRunView,
    runs_len: usize,
    block_ranges_ptr: *const SkiaRsParaLayoutRange,
    block_ranges_len: usize,
    text_ptr: *const u8,
    text_len: usize,
    props_ptr: *const u32,
    props_len: usize,
    clusters_ptr: *const SkiaRsParaLayoutLineClusterView,
    clusters_len: usize,
    c_from_cu_ptr: *const usize,
    c_from_cu_len: usize,
    measure_cb: SkiaRsParaLayoutMeasureUtf8Cb,
    measure_ctx: *mut c_void,
    same_font_cb: SkiaRsParaLayoutSameFontCb,
    same_font_ctx: *mut c_void,
) -> SkiaRsParaLayoutTextBoxBuf {
    let raw_line = &*line_view;
    let (ell_s, ell_c) = build_single_run_storage(&raw_line.ellipsis_run);
    let (hyp_s, hyp_c) = build_single_run_storage(&raw_line.hyphen_run);
    let line = build_text_line_view(raw_line, &ell_s, ell_c, &hyp_s, hyp_c);

    let raw_runs = slice_from_raw(runs_ptr, runs_len);
    let (storage, cidx_slices) = build_run_storage_and_views(raw_runs);
    let runs: Vec<LineRunView<'_>> = raw_runs
        .iter()
        .enumerate()
        .map(|(i, r)| make_line_run_view(r, &storage[i], cidx_slices[i]))
        .collect();
    let block_ranges: Vec<IndexRange> = slice_from_raw(block_ranges_ptr, block_ranges_len)
        .iter()
        .map(|&r| r.into())
        .collect();
    let text = slice_from_raw(text_ptr, text_len);
    let props = slice_from_raw(props_ptr, props_len);
    let clusters: Vec<LineClusterView> = slice_from_raw(clusters_ptr, clusters_len)
        .iter()
        .map(|&c| c.into())
        .collect();
    let c_from_cu = slice_from_raw(c_from_cu_ptr, c_from_cu_len);

    let mut boxes = Vec::new();
    let measure_fn = |ri: usize, s: usize, l: usize| measure_cb(measure_ctx, ri, s, l);
    get_rects_for_range(
        &line,
        text_range.into(),
        RectHeightStyle::from_u8(rect_height_style),
        RectWidthStyle::from_u8(rect_width_style),
        &runs,
        &block_ranges,
        text,
        props,
        &clusters,
        c_from_cu,
        &mut boxes,
        &measure_fn,
        |ra, aa, rb, ab| same_font_cb(same_font_ctx, ra, aa, rb, ab),
    );
    let ffi_boxes: Vec<SkiaRsParaLayoutTextBox> = boxes.into_iter().map(Into::into).collect();
    let (ptr, len, cap) = into_raw_parts(ffi_boxes);
    SkiaRsParaLayoutTextBoxBuf { ptr, len, cap }
}

pub type SkiaRsParaLayoutLineSameFontCb =
    unsafe extern "C" fn(*mut c_void, usize, usize, bool, usize, bool) -> bool;

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_lines_get_rects_for_range(
    line_views_ptr: *const SkiaRsParaLayoutTextLineView,
    text_ranges_ptr: *const SkiaRsParaLayoutRange,
    line_count: usize,
    rect_height_style: u8,
    rect_width_style: u8,
    runs_ptr: *const SkiaRsParaLayoutLineRunView,
    runs_len: usize,
    block_ranges_ptr: *const SkiaRsParaLayoutRange,
    block_ranges_len: usize,
    text_ptr: *const u8,
    text_len: usize,
    props_ptr: *const u32,
    props_len: usize,
    clusters_ptr: *const SkiaRsParaLayoutLineClusterView,
    clusters_len: usize,
    c_from_cu_ptr: *const usize,
    c_from_cu_len: usize,
    measure_cb: SkiaRsParaLayoutMeasureUtf8Cb,
    measure_ctx: *mut c_void,
    same_font_cb: SkiaRsParaLayoutLineSameFontCb,
    same_font_ctx: *mut c_void,
) -> SkiaRsParaLayoutTextBoxBuf {
    let raw_lines = slice_from_raw(line_views_ptr, line_count);
    let raw_ranges = slice_from_raw(text_ranges_ptr, line_count);
    let raw_runs = slice_from_raw(runs_ptr, runs_len);
    let (storage, cidx_slices) = build_run_storage_and_views(raw_runs);
    let runs: Vec<LineRunView<'_>> = raw_runs
        .iter()
        .enumerate()
        .map(|(i, r)| make_line_run_view(r, &storage[i], cidx_slices[i]))
        .collect();
    let block_ranges: Vec<IndexRange> = slice_from_raw(block_ranges_ptr, block_ranges_len)
        .iter()
        .map(|&r| r.into())
        .collect();
    let text = slice_from_raw(text_ptr, text_len);
    let props = slice_from_raw(props_ptr, props_len);
    let clusters: Vec<LineClusterView> = slice_from_raw(clusters_ptr, clusters_len)
        .iter()
        .map(|&c| c.into())
        .collect();
    let c_from_cu = slice_from_raw(c_from_cu_ptr, c_from_cu_len);

    let height_style = RectHeightStyle::from_u8(rect_height_style);
    let width_style = RectWidthStyle::from_u8(rect_width_style);
    let mut boxes = Vec::new();
    let measure_fn = |ri: usize, s: usize, l: usize| measure_cb(measure_ctx, ri, s, l);

    for (line_idx, (raw_line, &raw_range)) in raw_lines.iter().zip(raw_ranges.iter()).enumerate() {
        let (ell_s, ell_c) = build_single_run_storage(&raw_line.ellipsis_run);
        let (hyp_s, hyp_c) = build_single_run_storage(&raw_line.hyphen_run);
        let line = build_text_line_view(raw_line, &ell_s, ell_c, &hyp_s, hyp_c);
        get_rects_for_range(
            &line,
            raw_range.into(),
            height_style,
            width_style,
            &runs,
            &block_ranges,
            text,
            props,
            &clusters,
            c_from_cu,
            &mut boxes,
            &measure_fn,
            |ra, aa, rb, ab| same_font_cb(same_font_ctx, line_idx, ra, aa, rb, ab),
        );
    }

    let ffi_boxes: Vec<SkiaRsParaLayoutTextBox> = boxes.into_iter().map(Into::into).collect();
    let (ptr, len, cap) = into_raw_parts(ffi_boxes);
    SkiaRsParaLayoutTextBoxBuf { ptr, len, cap }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_line_get_glyph_pos(
    line_view: *const SkiaRsParaLayoutTextLineView,
    dx: f32,
    runs_ptr: *const SkiaRsParaLayoutLineRunView,
    runs_len: usize,
    block_ranges_ptr: *const SkiaRsParaLayoutRange,
    block_ranges_len: usize,
    text_ptr: *const u8,
    text_len: usize,
    props_ptr: *const u32,
    props_len: usize,
    clusters_ptr: *const SkiaRsParaLayoutLineClusterView,
    clusters_len: usize,
    c_from_cu_ptr: *const usize,
    c_from_cu_len: usize,
    utf16_for_utf8_ptr: *const usize,
    utf16_for_utf8_len: usize,
    measure_cb: SkiaRsParaLayoutMeasureUtf8Cb,
    measure_ctx: *mut c_void,
) -> SkiaRsParaLayoutPosAffinity {
    let raw_line = &*line_view;
    let (ell_s, ell_c) = build_single_run_storage(&raw_line.ellipsis_run);
    let (hyp_s, hyp_c) = build_single_run_storage(&raw_line.hyphen_run);
    let line = build_text_line_view(raw_line, &ell_s, ell_c, &hyp_s, hyp_c);

    let raw_runs = slice_from_raw(runs_ptr, runs_len);
    let (storage, cidx_slices) = build_run_storage_and_views(raw_runs);
    let runs: Vec<LineRunView<'_>> = raw_runs
        .iter()
        .enumerate()
        .map(|(i, r)| make_line_run_view(r, &storage[i], cidx_slices[i]))
        .collect();
    let block_ranges: Vec<IndexRange> = slice_from_raw(block_ranges_ptr, block_ranges_len)
        .iter()
        .map(|&r| r.into())
        .collect();
    let text = slice_from_raw(text_ptr, text_len);
    let props = slice_from_raw(props_ptr, props_len);
    let clusters: Vec<LineClusterView> = slice_from_raw(clusters_ptr, clusters_len)
        .iter()
        .map(|&c| c.into())
        .collect();
    let c_from_cu = slice_from_raw(c_from_cu_ptr, c_from_cu_len);
    let utf16_for_utf8 = slice_from_raw(utf16_for_utf8_ptr, utf16_for_utf8_len);

    let measure_fn = |ri: usize, s: usize, l: usize| measure_cb(measure_ctx, ri, s, l);
    let res = get_glyph_position_at_coordinate(
        &line,
        dx,
        &runs,
        &block_ranges,
        text,
        props,
        &clusters,
        c_from_cu,
        utf16_for_utf8,
        &measure_fn,
    );
    SkiaRsParaLayoutPosAffinity {
        position: res.position,
        affinity: res.affinity as u8,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_line_get_rects_for_placeholders(
    line_view: *const SkiaRsParaLayoutTextLineView,
    runs_ptr: *const SkiaRsParaLayoutLineRunView,
    runs_len: usize,
    text_ptr: *const u8,
    text_len: usize,
    props_ptr: *const u32,
    props_len: usize,
    clusters_ptr: *const SkiaRsParaLayoutLineClusterView,
    clusters_len: usize,
    c_from_cu_ptr: *const usize,
    c_from_cu_len: usize,
    measure_cb: SkiaRsParaLayoutMeasureUtf8Cb,
    measure_ctx: *mut c_void,
) -> SkiaRsParaLayoutTextBoxBuf {
    let raw_line = &*line_view;
    let (ell_s, ell_c) = build_single_run_storage(&raw_line.ellipsis_run);
    let (hyp_s, hyp_c) = build_single_run_storage(&raw_line.hyphen_run);
    let line = build_text_line_view(raw_line, &ell_s, ell_c, &hyp_s, hyp_c);

    let raw_runs = slice_from_raw(runs_ptr, runs_len);
    let (storage, cidx_slices) = build_run_storage_and_views(raw_runs);
    let runs: Vec<LineRunView<'_>> = raw_runs
        .iter()
        .enumerate()
        .map(|(i, r)| make_line_run_view(r, &storage[i], cidx_slices[i]))
        .collect();
    let text = slice_from_raw(text_ptr, text_len);
    let props = slice_from_raw(props_ptr, props_len);
    let clusters: Vec<LineClusterView> = slice_from_raw(clusters_ptr, clusters_len)
        .iter()
        .map(|&c| c.into())
        .collect();
    let c_from_cu = slice_from_raw(c_from_cu_ptr, c_from_cu_len);

    let mut boxes = Vec::new();
    let measure_fn = |ri: usize, s: usize, l: usize| measure_cb(measure_ctx, ri, s, l);
    get_rects_for_placeholders(
        &line,
        &runs,
        text,
        props,
        &clusters,
        c_from_cu,
        &mut boxes,
        &measure_fn,
    );
    let ffi_boxes: Vec<SkiaRsParaLayoutTextBox> = boxes.into_iter().map(Into::into).collect();
    let (ptr, len, cap) = into_raw_parts(ffi_boxes);
    SkiaRsParaLayoutTextBoxBuf { ptr, len, cap }
}

#[repr(C)]
pub struct SkiaRsParaLayoutLineMetricsSummary {
    pub start_index: usize,
    pub end_excluding_whitespaces: usize,
    pub end_index: usize,
    pub end_including_newline: usize,
    pub hard_break: bool,
    pub ascent: f64,
    pub descent: f64,
    pub unscaled_ascent: f64,
    pub height: f64,
    pub width: f64,
    pub left: f64,
    pub baseline: f64,
    pub line_number: usize,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_line_metrics_summary(
    line_view: *const SkiaRsParaLayoutTextLineView,
    line_number: usize,
    hard_break: bool,
    utf16_for_utf8_ptr: *const usize,
    utf16_for_utf8_len: usize,
) -> SkiaRsParaLayoutLineMetricsSummary {
    let raw_line = &*line_view;
    let (ell_s, ell_c) = build_single_run_storage(&raw_line.ellipsis_run);
    let (hyp_s, hyp_c) = build_single_run_storage(&raw_line.hyphen_run);
    let line = build_text_line_view(raw_line, &ell_s, ell_c, &hyp_s, hyp_c);
    let utf16 = slice_from_raw(utf16_for_utf8_ptr, utf16_for_utf8_len);
    let s = compute_line_metrics_summary(&line, line_number, hard_break, utf16);
    SkiaRsParaLayoutLineMetricsSummary {
        start_index: s.start_index,
        end_excluding_whitespaces: s.end_excluding_whitespaces,
        end_index: s.end_index,
        end_including_newline: s.end_including_newline,
        hard_break: s.hard_break,
        ascent: s.ascent,
        descent: s.descent,
        unscaled_ascent: s.unscaled_ascent,
        height: s.height,
        width: s.width,
        left: s.left,
        baseline: s.baseline,
        line_number: s.line_number,
    }
}

// ============================================================================
// ParagraphImpl FFI (`ParagraphImpl`)
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_para_layout_text_range_mul(
    a: SkiaRsParaLayoutRange,
    b: SkiaRsParaLayoutRange,
) -> SkiaRsParaLayoutRange {
    text_range_mul(a.into(), b.into()).into()
}

#[repr(C)]
pub struct SkiaRsParaLayoutStatePlan {
    pub floor_width: f32,
    pub new_state: u32,
    pub has_set_width: bool,
    pub set_width: f32,
}

#[no_mangle]
pub extern "C" fn skia_rs_para_layout_plan_layout_state(
    raw_width: f32,
    apply_rounding_hack: bool,
    current_state: u32,
    lines_len: usize,
    first_line_has_ellipsis: bool,
    longest_line: f32,
    old_width: f32,
) -> SkiaRsParaLayoutStatePlan {
    let p = plan_layout_state(
        raw_width,
        apply_rounding_hack,
        InternalState::from_u32(current_state),
        lines_len,
        first_line_has_ellipsis,
        longest_line,
        old_width,
    );
    SkiaRsParaLayoutStatePlan {
        floor_width: p.floor_width,
        new_state: p.new_state as u32,
        has_set_width: p.set_width.is_some(),
        set_width: p.set_width.unwrap_or(0.0),
    }
}

#[repr(C)]
pub struct SkiaRsParaLayoutEmptyLayout {
    pub width: f32,
    pub height: f32,
    pub alphabetic_baseline: f32,
    pub ideographic_baseline: f32,
    pub longest_line: f32,
}

#[no_mangle]
pub extern "C" fn skia_rs_para_layout_empty_layout_result(
    floor_width: f32,
    empty_metrics: SkiaRsParaLayoutLineMetrics,
    strut_metrics: SkiaRsParaLayoutLineMetrics,
    strut_enabled: bool,
    force_strut_height: bool,
) -> SkiaRsParaLayoutEmptyLayout {
    let r = compute_empty_layout_result(
        floor_width,
        empty_metrics.into(),
        strut_metrics.into(),
        strut_enabled,
        force_strut_height,
    );
    SkiaRsParaLayoutEmptyLayout {
        width: r.width,
        height: r.height,
        alphabetic_baseline: r.alphabetic_baseline,
        ideographic_baseline: r.ideographic_baseline,
        longest_line: r.longest_line,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_finalize_intrinsic_widths(
    min_intrinsic: *mut f32,
    max_intrinsic: *mut f32,
    apply_rounding_hack: bool,
    max_lines: usize,
    unlimited_lines: bool,
    ellipsized: bool,
) {
    if !min_intrinsic.is_null() && !max_intrinsic.is_null() {
        let (min_w, max_w) = finalize_layout_intrinsic_widths(
            *min_intrinsic,
            *max_intrinsic,
            apply_rounding_hack,
            max_lines,
            unlimited_lines,
            ellipsized,
        );
        *min_intrinsic = min_w;
        *max_intrinsic = max_w;
    }
}

#[repr(C)]
pub struct SkiaRsParaLayoutCodeUnitScan {
    pub trailing_spaces: usize,
    pub has_line_breaks: bool,
    pub has_whitespaces_inside: bool,
    pub has_default_ignorables: bool,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_scan_code_unit_props(
    props_ptr: *const u32,
    props_len: usize,
    text_len: usize,
) -> SkiaRsParaLayoutCodeUnitScan {
    let props = slice_from_raw(props_ptr, props_len);
    let s = scan_code_unit_properties(props, text_len);
    SkiaRsParaLayoutCodeUnitScan {
        trailing_spaces: s.trailing_spaces,
        has_line_breaks: s.has_line_breaks,
        has_whitespaces_inside: s.has_whitespaces_inside,
        has_default_ignorables: s.has_default_ignorables,
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaLayoutBuildRunInput {
    pub run_index: usize,
    pub is_placeholder: bool,
    pub left_to_right: bool,
    pub size: usize,
    pub text_range: SkiaRsParaLayoutRange,
    pub utf8_begin: usize,
    pub utf8_end: usize,
    pub cluster_start: usize,
    pub advance_x: f32,
    pub cluster_indexes_ptr: *const u32,
    pub cluster_indexes_len: usize,
    pub positions_ptr: *const SkiaRsParaLayoutPoint,
    pub positions_len: usize,
    pub just_shifts_ptr: *const SkiaRsParaLayoutPoint,
    pub just_shifts_len: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaLayoutBuiltCluster {
    pub run_index: usize,
    pub text_range: SkiaRsParaLayoutRange,
    pub start_pos: usize,
    pub end_pos: usize,
    pub width: f32,
    pub half_letter_spacing: f32,
    pub is_whitespace_break: bool,
    pub is_intra_word_break: bool,
    pub is_hard_break: bool,
    pub is_ideographic: bool,
    pub is_soft_hyphen: bool,
    pub is_zero_width_default_ignorable: bool,
}

#[repr(C)]
pub struct SkiaRsParaLayoutBuildClustersResult {
    pub clusters_ptr: *mut SkiaRsParaLayoutBuiltCluster,
    pub clusters_len: usize,
    pub clusters_cap: usize,
    pub run_ranges_ptr: *mut SkiaRsParaLayoutRange,
    pub run_ranges_len: usize,
    pub run_ranges_cap: usize,
    pub c_from_cu_ptr: *mut usize,
    pub c_from_cu_len: usize,
    pub c_from_cu_cap: usize,
    pub max_intrinsic_width_delta: f32,
}

pub type SkiaRsParaLayoutIsDefaultIgnorableCb =
    extern "C" fn(ctx: *mut c_void, unichar: i32) -> bool;

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_build_cluster_table(
    text_ptr: *const u8,
    text_len: usize,
    runs_ptr: *const SkiaRsParaLayoutBuildRunInput,
    runs_len: usize,
    props_ptr: *mut u32,
    props_len: usize,
    is_ignorable_cb: SkiaRsParaLayoutIsDefaultIgnorableCb,
    is_ignorable_ctx: *mut c_void,
) -> SkiaRsParaLayoutBuildClustersResult {
    let text = slice_from_raw(text_ptr, text_len);
    let raw_runs = slice_from_raw(runs_ptr, runs_len);
    let props = slice_from_raw_mut(props_ptr, props_len);

    let mut pos_storage: Vec<Vec<Point>> = Vec::with_capacity(raw_runs.len());
    let mut just_storage: Vec<Vec<Point>> = Vec::with_capacity(raw_runs.len());
    let mut cidx_slices: Vec<&[u32]> = Vec::with_capacity(raw_runs.len());
    for r in raw_runs {
        pos_storage.push(
            slice_from_raw(r.positions_ptr, r.positions_len)
                .iter()
                .map(|&p| p.into())
                .collect(),
        );
        just_storage.push(
            slice_from_raw(r.just_shifts_ptr, r.just_shifts_len)
                .iter()
                .map(|&p| p.into())
                .collect(),
        );
        cidx_slices.push(slice_from_raw(r.cluster_indexes_ptr, r.cluster_indexes_len));
    }

    let run_inputs: Vec<BuildClusterRunInput<'_>> = raw_runs
        .iter()
        .enumerate()
        .map(|(i, r)| BuildClusterRunInput {
            run_index: r.run_index,
            is_placeholder: r.is_placeholder,
            left_to_right: r.left_to_right,
            size: r.size,
            text_range: r.text_range.into(),
            utf8_begin: r.utf8_begin,
            utf8_end: r.utf8_end,
            cluster_start: r.cluster_start,
            advance_x: r.advance_x,
            cluster_indexes: cidx_slices[i],
            positions: &pos_storage[i],
            just_shifts: &just_storage[i],
        })
        .collect();

    let res = build_cluster_table(text, &run_inputs, props, |u| {
        is_ignorable_cb(is_ignorable_ctx, u)
    });

    let ffi_clusters: Vec<SkiaRsParaLayoutBuiltCluster> = res
        .clusters
        .into_iter()
        .map(|c| SkiaRsParaLayoutBuiltCluster {
            run_index: c.run_index,
            text_range: c.text_range.into(),
            start_pos: c.start_pos,
            end_pos: c.end_pos,
            width: c.width,
            half_letter_spacing: c.half_letter_spacing,
            is_whitespace_break: c.classification.is_whitespace_break,
            is_intra_word_break: c.classification.is_intra_word_break,
            is_hard_break: c.classification.is_hard_break,
            is_ideographic: c.classification.is_ideographic,
            is_soft_hyphen: c.classification.is_soft_hyphen,
            is_zero_width_default_ignorable: c.is_zero_width_default_ignorable,
        })
        .collect();
    let ffi_ranges: Vec<SkiaRsParaLayoutRange> =
        res.run_cluster_ranges.into_iter().map(Into::into).collect();

    let (clusters_ptr, clusters_len, clusters_cap) = into_raw_parts(ffi_clusters);
    let (run_ranges_ptr, run_ranges_len, run_ranges_cap) = into_raw_parts(ffi_ranges);
    let (c_from_cu_ptr, c_from_cu_len, c_from_cu_cap) =
        into_raw_parts(res.clusters_index_from_code_unit);

    SkiaRsParaLayoutBuildClustersResult {
        clusters_ptr,
        clusters_len,
        clusters_cap,
        run_ranges_ptr,
        run_ranges_len,
        run_ranges_cap,
        c_from_cu_ptr,
        c_from_cu_len,
        c_from_cu_cap,
        max_intrinsic_width_delta: res.max_intrinsic_width_delta,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_free_build_clusters(
    res: SkiaRsParaLayoutBuildClustersResult,
) {
    drop_raw_parts(res.clusters_ptr, res.clusters_len, res.clusters_cap);
    drop_raw_parts(res.run_ranges_ptr, res.run_ranges_len, res.run_ranges_cap);
    drop_raw_parts(res.c_from_cu_ptr, res.c_from_cu_len, res.c_from_cu_cap);
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaLayoutSpacingBlock {
    pub range: SkiaRsParaLayoutRange,
    pub letter_spacing: f32,
    pub word_spacing: f32,
}

#[repr(C)]
pub struct SkiaRsParaLayoutSpacingMode {
    /// 0 = None, 1 = SimpleSingleRun, 2 = Complex
    pub mode: u8,
    pub letter_spacing: f32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_classify_spacing(
    blocks_ptr: *const SkiaRsParaLayoutSpacingBlock,
    blocks_len: usize,
    text_len: usize,
    runs_len: usize,
    has_whitespaces_inside: bool,
    letter_spacing_by_css_spec: bool,
    has_default_ignorables: bool,
) -> SkiaRsParaLayoutSpacingMode {
    let blocks: Vec<SpacingBlockInput> = slice_from_raw(blocks_ptr, blocks_len)
        .iter()
        .map(|b| SpacingBlockInput {
            range: b.range.into(),
            letter_spacing: b.letter_spacing,
            word_spacing: b.word_spacing,
        })
        .collect();
    match classify_spacing_mode(
        &blocks,
        text_len,
        runs_len,
        has_whitespaces_inside,
        letter_spacing_by_css_spec,
        has_default_ignorables,
    ) {
        SpacingMode::None => SkiaRsParaLayoutSpacingMode {
            mode: 0,
            letter_spacing: 0.0,
        },
        SpacingMode::SimpleSingleRun { letter_spacing } => SkiaRsParaLayoutSpacingMode {
            mode: 1,
            letter_spacing,
        },
        SpacingMode::Complex => SkiaRsParaLayoutSpacingMode {
            mode: 2,
            letter_spacing: 0.0,
        },
    }
}

#[repr(C)]
pub struct SkiaRsParaLayoutSpacingRunMut {
    pub is_placeholder: bool,
    pub left_to_right: bool,
    pub is_cursive_script: bool,
    pub size: usize,
    pub cluster_range: SkiaRsParaLayoutRange,
    pub advance_x: f32,
    pub positions_ptr: *mut SkiaRsParaLayoutPoint,
    pub positions_len: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaLayoutSpacingClusterMut {
    pub run_index: usize,
    pub text_range: SkiaRsParaLayoutRange,
    pub start_pos: usize,
    pub end_pos: usize,
    pub width: f32,
    pub half_letter_spacing: f32,
    pub is_whitespace_break: bool,
    pub is_soft_break: bool,
    pub is_zero_width_default_ignorable: bool,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_apply_complex_spacing(
    runs_ptr: *mut SkiaRsParaLayoutSpacingRunMut,
    runs_len: usize,
    clusters_ptr: *mut SkiaRsParaLayoutSpacingClusterMut,
    clusters_len: usize,
    blocks_ptr: *const SkiaRsParaLayoutSpacingBlock,
    blocks_len: usize,
    letter_spacing_by_css_spec: bool,
) {
    let raw_runs = slice_from_raw_mut(runs_ptr, runs_len);
    let raw_clusters = slice_from_raw_mut(clusters_ptr, clusters_len);
    let blocks: Vec<SpacingBlockInput> = slice_from_raw(blocks_ptr, blocks_len)
        .iter()
        .map(|b| SpacingBlockInput {
            range: b.range.into(),
            letter_spacing: b.letter_spacing,
            word_spacing: b.word_spacing,
        })
        .collect();

    let mut pos_vecs: Vec<Vec<Point>> = raw_runs
        .iter()
        .map(|r| {
            slice_from_raw(r.positions_ptr, r.positions_len)
                .iter()
                .map(|&p| p.into())
                .collect()
        })
        .collect();

    let mut rust_runs: Vec<SpacingRunMut<'_>> = raw_runs
        .iter()
        .zip(pos_vecs.iter_mut())
        .map(|(r, pvec)| SpacingRunMut {
            is_placeholder: r.is_placeholder,
            left_to_right: r.left_to_right,
            is_cursive_script: r.is_cursive_script,
            size: r.size,
            cluster_range: r.cluster_range.into(),
            advance_x: r.advance_x,
            positions: pvec.as_mut_slice(),
        })
        .collect();

    let mut rust_clusters: Vec<SpacingClusterMut> = raw_clusters
        .iter()
        .map(|c| SpacingClusterMut {
            run_index: c.run_index,
            text_range: c.text_range.into(),
            start_pos: c.start_pos,
            end_pos: c.end_pos,
            width: c.width,
            half_letter_spacing: c.half_letter_spacing,
            is_whitespace_break: c.is_whitespace_break,
            is_soft_break: c.is_soft_break,
            is_zero_width_default_ignorable: c.is_zero_width_default_ignorable,
        })
        .collect();

    apply_complex_spacing(
        &mut rust_runs,
        &mut rust_clusters,
        &blocks,
        letter_spacing_by_css_spec,
    );

    // Write back updated advances, positions, and cluster widths / half-letter-spacings.
    for (raw_r, rust_r) in raw_runs.iter_mut().zip(rust_runs.iter()) {
        raw_r.advance_x = rust_r.advance_x;
    }
    drop(rust_runs);
    for (raw_r, pvec) in raw_runs.iter_mut().zip(pos_vecs.into_iter()) {
        let dst = slice_from_raw_mut(raw_r.positions_ptr, raw_r.positions_len);
        for (d, s) in dst.iter_mut().zip(pvec.into_iter()) {
            *d = s.into();
        }
    }
    for (raw_c, rust_c) in raw_clusters.iter_mut().zip(rust_clusters.into_iter()) {
        raw_c.width = rust_c.width;
        raw_c.half_letter_spacing = rust_c.half_letter_spacing;
    }
}

#[repr(C)]
pub struct SkiaRsParaLayoutFastPathLine {
    pub advance: SkiaRsParaLayoutPoint,
    pub text_excluding_spaces: SkiaRsParaLayoutRange,
    pub text_range: SkiaRsParaLayoutRange,
    pub cluster_range: SkiaRsParaLayoutRange,
    pub cluster_range_with_ghosts: SkiaRsParaLayoutRange,
    pub width_with_spaces: f32,
    pub metrics: SkiaRsParaLayoutLineMetrics,
    pub longest_line: f32,
    pub max_intrinsic_width: f32,
    pub min_intrinsic_width: f32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_single_run_fast_path(
    text_len: usize,
    trailing_spaces_text_idx: usize,
    run_advance_x: f32,
    run_ascent: f32,
    run_descent: f32,
    run_leading: f32,
    run_correct_ascent: f32,
    run_correct_descent: f32,
    run_correct_leading: f32,
    run_baseline_shift: f32,
    text_height_behavior: u32,
    strut_enabled: bool,
    strut_force_height: bool,
    strut_metrics: SkiaRsParaLayoutLineMetrics,
    cluster_widths_ptr: *const f32,
    cluster_is_ws_ptr: *const bool,
    clusters_len: usize,
) -> SkiaRsParaLayoutFastPathLine {
    let widths = slice_from_raw(cluster_widths_ptr, clusters_len);
    let is_ws = slice_from_raw(cluster_is_ws_ptr, clusters_len);
    let r = single_run_fast_path_line(
        text_len,
        trailing_spaces_text_idx,
        run_advance_x,
        run_ascent,
        run_descent,
        run_leading,
        run_correct_ascent,
        run_correct_descent,
        run_correct_leading,
        run_baseline_shift,
        text_height_behavior,
        strut_enabled,
        strut_force_height,
        strut_metrics.into(),
        widths,
        is_ws,
    );
    SkiaRsParaLayoutFastPathLine {
        advance: r.advance.into(),
        text_excluding_spaces: r.text_excluding_spaces.into(),
        text_range: r.text_range.into(),
        cluster_range: r.cluster_range.into(),
        cluster_range_with_ghosts: r.cluster_range_with_ghosts.into(),
        width_with_spaces: r.width_with_spaces,
        metrics: r.metrics.into(),
        longest_line: r.longest_line,
        max_intrinsic_width: r.max_intrinsic_width,
        min_intrinsic_width: r.min_intrinsic_width,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_para_layout_format_lines_should_clear(
    max_width: f32,
    effective_align: u8,
    para_direction: u8,
) -> bool {
    format_lines_should_clear(
        max_width,
        TextAlign::from_u8(effective_align),
        TextDirection::from_u8(para_direction),
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_para_layout_resolve_strut(
    font_ascent: f32,
    font_descent: f32,
    font_leading: f32,
    strut_font_size: f32,
    strut_height: f32,
    strut_leading_param: f32,
    height_override: bool,
    half_leading: bool,
    force_strut_height: bool,
) -> SkiaRsParaLayoutLineMetrics {
    resolve_strut_metrics(
        font_ascent,
        font_descent,
        font_leading,
        strut_font_size,
        strut_height,
        strut_leading_param,
        height_override,
        half_leading,
        force_strut_height,
    )
    .into()
}

#[no_mangle]
pub extern "C" fn skia_rs_para_layout_compute_empty_metrics(
    font_ascent: f32,
    font_descent: f32,
    font_leading: f32,
    empty_paragraph: bool,
    style_font_size: f32,
    style_height: f32,
    style_height_override: bool,
    style_half_leading: bool,
    text_height_behavior: u32,
    strut_enabled: bool,
    force_strut_height: bool,
    strut_metrics: SkiaRsParaLayoutLineMetrics,
) -> SkiaRsParaLayoutLineMetrics {
    compute_empty_metrics(
        font_ascent,
        font_descent,
        font_leading,
        empty_paragraph,
        style_font_size,
        style_height,
        style_height_override,
        style_half_leading,
        text_height_behavior,
        strut_enabled,
        force_strut_height,
        strut_metrics.into(),
    )
    .into()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_find_all_blocks(
    block_ranges_ptr: *const SkiaRsParaLayoutRange,
    block_ranges_len: usize,
    text_range: SkiaRsParaLayoutRange,
) -> SkiaRsParaLayoutRange {
    let ranges: Vec<IndexRange> = slice_from_raw(block_ranges_ptr, block_ranges_len)
        .iter()
        .map(|&r| r.into())
        .collect();
    find_all_blocks(&ranges, text_range.into()).into()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_count_surrounding_graphemes(
    props_ptr: *const u32,
    props_len: usize,
    text_len: usize,
    text_range: SkiaRsParaLayoutRange,
) -> SkiaRsParaLayoutUsizeBuf {
    let props = slice_from_raw(props_ptr, props_len);
    let res = count_surrounding_graphemes(props, text_len, text_range.into());
    let (ptr, len, cap) = into_raw_parts(res);
    SkiaRsParaLayoutUsizeBuf { ptr, len, cap }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_find_prev_grapheme(
    props_ptr: *const u32,
    props_len: usize,
    utf8: usize,
) -> usize {
    find_previous_grapheme_boundary(slice_from_raw(props_ptr, props_len), utf8)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_find_next_grapheme(
    props_ptr: *const u32,
    props_len: usize,
    text_len: usize,
    utf8: usize,
) -> usize {
    find_next_grapheme_boundary(slice_from_raw(props_ptr, props_len), text_len, utf8)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_find_next_glyph_cluster(
    props_ptr: *const u32,
    props_len: usize,
    text_len: usize,
    utf8: usize,
) -> usize {
    find_next_glyph_cluster_boundary(slice_from_raw(props_ptr, props_len), text_len, utf8)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_find_prev_glyph_cluster(
    props_ptr: *const u32,
    props_len: usize,
    utf8: usize,
) -> usize {
    find_previous_glyph_cluster_boundary(slice_from_raw(props_ptr, props_len), utf8)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_map_utf16_range_for_rects(
    start: u32,
    end: u32,
    text_len: usize,
    utf8_for_utf16_ptr: *const usize,
    utf8_for_utf16_len: usize,
    props_ptr: *const u32,
    props_len: usize,
    out_range: *mut SkiaRsParaLayoutRange,
) -> bool {
    let utf8_for_utf16 = slice_from_raw(utf8_for_utf16_ptr, utf8_for_utf16_len);
    let props = slice_from_raw(props_ptr, props_len);
    match map_utf16_range_for_rects(start, end, text_len, utf8_for_utf16, props) {
        Some(r) => {
            if !out_range.is_null() {
                *out_range = r.into();
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_select_line_for_y(
    line_y_and_h_ptr: *const SkiaRsParaLayoutPoint,
    lines_len: usize,
    dy: f32,
) -> usize {
    let raw = slice_from_raw(line_y_and_h_ptr, lines_len);
    let pairs: Vec<(f32, f32)> = raw.iter().map(|p| (p.x, p.y)).collect();
    select_line_for_y(&pairs, dy).unwrap_or(EMPTY_INDEX)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_find_word_boundary(
    words_ptr: *const usize,
    words_len: usize,
    offset: u32,
) -> SkiaRsParaLayoutRange {
    find_word_boundary(slice_from_raw(words_ptr, words_len), offset).into()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_find_line_number_at(
    ranges_ptr: *const SkiaRsParaLayoutRange,
    ranges_len: usize,
    text_len: usize,
    code_unit_index: usize,
) -> i32 {
    let ranges: Vec<IndexRange> = slice_from_raw(ranges_ptr, ranges_len)
        .iter()
        .map(|&r| r.into())
        .collect();
    find_line_number_at(&ranges, text_len, code_unit_index)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_find_font_run_at(
    ranges_ptr: *const SkiaRsParaLayoutRange,
    ranges_len: usize,
    code_unit_index: usize,
) -> usize {
    let ranges: Vec<IndexRange> = slice_from_raw(ranges_ptr, ranges_len)
        .iter()
        .map(|&r| r.into())
        .collect();
    find_font_run_at(&ranges, code_unit_index).unwrap_or(EMPTY_INDEX)
}

#[repr(C)]
pub struct SkiaRsParaLayoutStateInvalidation {
    pub clear_runs_and_clusters: bool,
    pub clear_lines: bool,
    pub clear_picture: bool,
}

#[no_mangle]
pub extern "C" fn skia_rs_para_layout_plan_set_state(
    old_state: u32,
    new_state: u32,
) -> SkiaRsParaLayoutStateInvalidation {
    let inv = plan_set_state(
        InternalState::from_u32(old_state),
        InternalState::from_u32(new_state),
    );
    SkiaRsParaLayoutStateInvalidation {
        clear_runs_and_clusters: inv.clear_runs_and_clusters,
        clear_lines: inv.clear_lines,
        clear_picture: inv.clear_picture,
    }
}
