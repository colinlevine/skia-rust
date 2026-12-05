//! C++/Rust FFI bindings for `skia-rs-paragraph-layout` (`P5.11`).
//!
//! Owns persistent `ParagraphState` behind an opaque handle (`SkiaRsParagraphState`)
//! on `ParagraphImpl`, eliminating per-call C++ -> Rust repacking of runs, clusters,
//! style block ranges, and text lines.

use std::ffi::c_void;
use std::slice;

use skia_rs_paragraph_layout::builder;
use skia_rs_paragraph_layout::decorations::{self, DecorationDrawOp, DecorationFontMetrics};
use skia_rs_paragraph_layout::painter::{self, DashPathEffect, DecorationPaintParams};
use skia_rs_paragraph_layout::paragraph::{self, SpacingBlockInput};
use skia_rs_paragraph_layout::run::{self, PlaceholderRunMetrics};
use skia_rs_paragraph_layout::state::{OwnedRun, ParagraphState};
use skia_rs_paragraph_layout::text_line::{
    self, ClipContextData, LineClusterView, LineMetricsSummary, TextBoxData,
};
use skia_rs_paragraph_layout::text_wrapper::WrapConfig;
use skia_rs_paragraph_layout::{
    IndexRange, InternalState, LineMetricStyle, LineMetricsInternal, PlaceholderAlignment, Point,
    Rect, RectHeightStyle, RectWidthStyle, StyleType, TextAlign, TextBaseline, TextDecorationMode,
    TextDirection,
};

// ============================================================================
// Common FFI POD types & buffer helpers
// ============================================================================

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SkiaRsParaLayoutRange {
    pub start: usize,
    pub end: usize,
}

impl From<SkiaRsParaLayoutRange> for IndexRange {
    #[inline]
    fn from(r: SkiaRsParaLayoutRange) -> Self {
        Self::new(r.start, r.end)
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
#[derive(Clone, Copy, Default)]
pub struct SkiaRsParaLayoutPoint {
    pub x: f32,
    pub y: f32,
}

impl From<SkiaRsParaLayoutPoint> for Point {
    #[inline]
    fn from(p: SkiaRsParaLayoutPoint) -> Self {
        Self::new(p.x, p.y)
    }
}

impl From<Point> for SkiaRsParaLayoutPoint {
    #[inline]
    fn from(p: Point) -> Self {
        Self { x: p.x, y: p.y }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SkiaRsParaLayoutRect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl From<SkiaRsParaLayoutRect> for Rect {
    #[inline]
    fn from(r: SkiaRsParaLayoutRect) -> Self {
        Self {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        }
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
pub struct SkiaRsParaLayoutUsizeBuf {
    pub ptr: *mut usize,
    pub len: usize,
    pub cap: usize,
}

impl SkiaRsParaLayoutUsizeBuf {
    fn from_vec(mut v: Vec<usize>) -> Self {
        let out = Self {
            ptr: v.as_mut_ptr(),
            len: v.len(),
            cap: v.capacity(),
        };
        std::mem::forget(v);
        out
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_free_usize_buf(buf: SkiaRsParaLayoutUsizeBuf) {
    if !buf.ptr.is_null() && buf.cap > 0 {
        drop(Vec::from_raw_parts(buf.ptr, buf.len, buf.cap));
    }
}

#[inline]
unsafe fn slice_from_raw<'a, T>(ptr: *const T, len: usize) -> &'a [T] {
    if ptr.is_null() || len == 0 {
        &[]
    } else {
        slice::from_raw_parts(ptr, len)
    }
}

#[inline]
unsafe fn slice_from_raw_mut<'a, T>(ptr: *mut T, len: usize) -> &'a mut [T] {
    if ptr.is_null() || len == 0 {
        &mut []
    } else {
        slice::from_raw_parts_mut(ptr, len)
    }
}

// ============================================================================
// 1. ParagraphPainterImpl FFI
// ============================================================================

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaLayoutPainterDecorParams {
    pub color: u32,
    pub stroke_width: f32,
    pub is_stroke: bool,
    pub anti_alias: bool,
    pub has_dash: bool,
    pub dash_intervals: [f32; 4],
}

#[no_mangle]
pub extern "C" fn skia_rs_para_layout_painter_decor_params(
    color: u32,
    stroke_width: f32,
    has_dash: bool,
    dash_on: f32,
    dash_off: f32,
) -> SkiaRsParaLayoutPainterDecorParams {
    let p = DecorationPaintParams::new(
        color,
        stroke_width,
        has_dash.then_some(DashPathEffect::new(dash_on, dash_off)),
    );
    SkiaRsParaLayoutPainterDecorParams {
        color: p.color,
        stroke_width: p.stroke_width,
        is_stroke: p.is_stroke,
        anti_alias: p.anti_alias,
        has_dash: p.has_dash,
        dash_intervals: p.dash_intervals,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_para_layout_painter_shadow_needs_blur(blur_sigma: f32) -> bool {
    painter::shadow_needs_blur(blur_sigma)
}

// ============================================================================
// 2. Decorations FFI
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

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaLayoutDecorOp {
    pub kind: u8, // 0=Wavy, 1=FilledRect, 2=Line, 3=Gaps
    pub paint: SkiaRsParaLayoutDecorPaint,
    pub x: f32,
    pub y: f32,
    pub x1_or_width: f32,
    pub text_shift: f32,
    pub halo: f32,
    pub rect1: SkiaRsParaLayoutRect,
    pub has_rect2: bool,
    pub rect2: SkiaRsParaLayoutRect,
}

#[repr(C)]
pub struct SkiaRsParaLayoutDecorPlan {
    pub thickness: f32,
    pub last_position: f32,
    pub ops_ptr: *mut SkiaRsParaLayoutDecorOp,
    pub ops_len: usize,
    pub ops_cap: usize,
}

#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn skia_rs_para_layout_decor_plan(
    decoration_type: u32,
    decoration_mode: u32,
    decoration_style: u32,
    decoration_color: u32,
    text_color: u32,
    thickness_multiplier: f32,
    font_size: f32,
    metrics: SkiaRsParaLayoutDecorMetrics,
    run_correct_ascent: f32,
    run_ascent: f32,
    run_baseline_shift: f32,
    clip: SkiaRsParaLayoutRect,
    text_shift: f32,
) -> SkiaRsParaLayoutDecorPlan {
    let mode = TextDecorationMode::from_u32(decoration_mode);
    let (thickness, last_position, plan_ops) = decorations::plan_decoration_ops(
        decoration_type,
        mode,
        decoration_style,
        decoration_color,
        text_color,
        thickness_multiplier,
        font_size,
        &DecorationFontMetrics::from(metrics),
        run_correct_ascent,
        run_ascent,
        run_baseline_shift,
        Rect::from(clip),
        text_shift,
    );
    let mut ops: Vec<SkiaRsParaLayoutDecorOp> = plan_ops
        .into_iter()
        .map(|op| {
            let conv_paint = |p: decorations::DecorationPaintConfig| SkiaRsParaLayoutDecorPaint {
                color: p.color,
                stroke_width: p.stroke_width,
                has_dash: p.dash.is_some(),
                dash_on: p.dash.map_or(0.0, |d| d.on_length),
                dash_off: p.dash.map_or(0.0, |d| d.off_length),
            };
            match op {
                DecorationDrawOp::Wavy {
                    x,
                    y,
                    clip_width,
                    paint,
                } => SkiaRsParaLayoutDecorOp {
                    kind: 0,
                    paint: conv_paint(paint),
                    x,
                    y,
                    x1_or_width: clip_width,
                    text_shift: 0.0,
                    halo: 0.0,
                    rect1: SkiaRsParaLayoutRect::default(),
                    has_rect2: false,
                    rect2: SkiaRsParaLayoutRect::default(),
                },
                DecorationDrawOp::FilledRect { rect, paint } => SkiaRsParaLayoutDecorOp {
                    kind: 1,
                    paint: conv_paint(paint),
                    x: 0.0,
                    y: 0.0,
                    x1_or_width: 0.0,
                    text_shift: 0.0,
                    halo: 0.0,
                    rect1: rect.into(),
                    has_rect2: false,
                    rect2: SkiaRsParaLayoutRect::default(),
                },
                DecorationDrawOp::Line { x0, y, x1, paint } => SkiaRsParaLayoutDecorOp {
                    kind: 2,
                    paint: conv_paint(paint),
                    x: x0,
                    y,
                    x1_or_width: x1,
                    text_shift: 0.0,
                    halo: 0.0,
                    rect1: SkiaRsParaLayoutRect::default(),
                    has_rect2: false,
                    rect2: SkiaRsParaLayoutRect::default(),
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
                    paint: conv_paint(paint),
                    x: 0.0,
                    y: 0.0,
                    x1_or_width: 0.0,
                    text_shift,
                    halo,
                    rect1: rect1.into(),
                    has_rect2,
                    rect2: rect2.into(),
                },
            }
        })
        .collect();
    let out = SkiaRsParaLayoutDecorPlan {
        thickness,
        last_position,
        ops_ptr: ops.as_mut_ptr(),
        ops_len: ops.len(),
        ops_cap: ops.capacity(),
    };
    std::mem::forget(ops);
    out
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_free_decor_plan(plan: SkiaRsParaLayoutDecorPlan) {
    if !plan.ops_ptr.is_null() && plan.ops_cap > 0 {
        drop(Vec::from_raw_parts(plan.ops_ptr, plan.ops_len, plan.ops_cap));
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

#[no_mangle]
pub extern "C" fn skia_rs_para_layout_decor_waves(
    clip_width: f32,
    thickness: f32,
) -> SkiaRsParaLayoutWaveBuf {
    let mut quads: Vec<SkiaRsParaLayoutWaveQuad> = decorations::calculate_waves(clip_width, thickness)
        .into_iter()
        .map(|q| SkiaRsParaLayoutWaveQuad {
            dx1: q.dx1,
            dy1: q.dy1,
            dx2: q.dx2,
            dy2: q.dy2,
        })
        .collect();
    let out = SkiaRsParaLayoutWaveBuf {
        ptr: quads.as_mut_ptr(),
        len: quads.len(),
        cap: quads.capacity(),
    };
    std::mem::forget(quads);
    out
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_free_wave_buf(buf: SkiaRsParaLayoutWaveBuf) {
    if !buf.ptr.is_null() && buf.cap > 0 {
        drop(Vec::from_raw_parts(buf.ptr, buf.len, buf.cap));
    }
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
    pub has_trailing_move: bool,
    pub trailing_move_x: f32,
    pub segs_ptr: *mut SkiaRsParaLayoutGapSeg,
    pub segs_len: usize,
    pub segs_cap: usize,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_decor_gap_bounds(
    rect: SkiaRsParaLayoutRect,
    baseline: f32,
    out_bounds: *mut f32,
) {
    if out_bounds.is_null() {
        return;
    }
    let b = decorations::gap_intercept_bounds(Rect::from(rect), baseline);
    *out_bounds = b[0];
    *out_bounds.add(1) = b[1];
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_decor_gaps(
    rect: SkiaRsParaLayoutRect,
    halo: f32,
    intersections_ptr: *const f32,
    intersections_len: usize,
) -> SkiaRsParaLayoutGapResult {
    let intersections = slice_from_raw(intersections_ptr, intersections_len);
    let (initial_move_x, y, segments, trailing_move_x) =
        decorations::calculate_gap_segments(Rect::from(rect), halo, intersections);
    let mut segs: Vec<SkiaRsParaLayoutGapSeg> = segments
        .into_iter()
        .map(|s| SkiaRsParaLayoutGapSeg {
            x0: s.x0,
            x1: s.x1,
            y: s.y,
        })
        .collect();
    let out = SkiaRsParaLayoutGapResult {
        initial_move_x,
        y,
        has_trailing_move: trailing_move_x.is_some(),
        trailing_move_x: trailing_move_x.unwrap_or(0.0),
        segs_ptr: segs.as_mut_ptr(),
        segs_len: segs.len(),
        segs_cap: segs.capacity(),
    };
    std::mem::forget(segs);
    out
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_free_gap_result(res: SkiaRsParaLayoutGapResult) {
    if !res.segs_ptr.is_null() && res.segs_cap > 0 {
        drop(Vec::from_raw_parts(res.segs_ptr, res.segs_len, res.segs_cap));
    }
}

// ============================================================================
// 3. ParagraphBuilderImpl FFI
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_para_layout_builder_push_needs_new_block(
    blocks_empty: bool,
    last_block_end: usize,
    utf8_len: usize,
    style_equals_last: bool,
) -> bool {
    builder::push_style_needs_new_block(blocks_empty, last_block_end, utf8_len, style_equals_last)
}

#[no_mangle]
pub extern "C" fn skia_rs_para_layout_builder_end_run_action(
    blocks_empty: bool,
    last_block_start: usize,
    utf8_len: usize,
) -> u8 {
    match builder::end_run_action(blocks_empty, last_block_start, utf8_len) {
        builder::EndRunAction::None => 0,
        builder::EndRunAction::PopLast => 1,
        builder::EndRunAction::SetLastEnd(_) => 2,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_para_layout_builder_placeholder_needs_end_run(
    utf8_len: usize,
    last_one: bool,
) -> bool {
    builder::placeholder_needs_end_run(utf8_len, last_one)
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaLayoutPlaceholderPlan {
    pub blocks_before: SkiaRsParaLayoutRange,
    pub text_before: SkiaRsParaLayoutRange,
    pub emit_placeholder_glyph: bool,
    pub placeholder_start: usize,
}

#[no_mangle]
pub extern "C" fn skia_rs_para_layout_builder_plan_placeholder(
    utf8_len: usize,
    styled_blocks_len: usize,
    has_prev_placeholder: bool,
    prev_blocks_before_end: usize,
    prev_placeholder_range_end: usize,
    last_one: bool,
) -> SkiaRsParaLayoutPlaceholderPlan {
    let p = builder::plan_placeholder_ranges(
        utf8_len,
        styled_blocks_len,
        has_prev_placeholder,
        prev_blocks_before_end,
        prev_placeholder_range_end,
        last_one,
    );
    SkiaRsParaLayoutPlaceholderPlan {
        blocks_before: p.blocks_before.into(),
        text_before: p.text_before.into(),
        emit_placeholder_glyph: p.emit_placeholder_glyph,
        placeholder_start: p.placeholder_start,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_para_layout_builder_finalize_needs_end_run(utf8_len: usize) -> bool {
    builder::finalize_needs_end_run(utf8_len)
}

// ============================================================================
// 4. Run & Cluster stateless FFI (for direct Run/Cluster method calls)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_run_has_nonzero_offsets(
    offsets_ptr: *const SkiaRsParaLayoutPoint,
    len: usize,
) -> bool {
    let raw = slice_from_raw(offsets_ptr, len);
    let pts: Vec<Point> = raw.iter().copied().map(Point::from).collect();
    run::has_nonzero_offsets(&pts)
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaLayoutRunMetrics {
    pub correct_ascent: f32,
    pub correct_descent: f32,
    pub correct_leading: f32,
}

#[no_mangle]
pub extern "C" fn skia_rs_para_layout_run_calc_metrics(
    ascent: f32,
    descent: f32,
    leading: f32,
    height_multiplier: f32,
    font_size: f32,
    use_half_leading: bool,
) -> SkiaRsParaLayoutRunMetrics {
    let m = run::calculate_run_metrics(
        ascent,
        descent,
        leading,
        height_multiplier,
        font_size,
        use_half_leading,
    );
    SkiaRsParaLayoutRunMetrics {
        correct_ascent: m.correct_ascent,
        correct_descent: m.correct_descent,
        correct_leading: m.correct_leading,
    }
}

#[no_mangle]
#[allow(clippy::too_many_arguments)]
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
        .copied()
        .map(Point::from)
        .collect();
    let offsets_opt: Option<Vec<Point>> = if offsets_ptr.is_null() || offsets_len == 0 {
        None
    } else {
        Some(
            slice_from_raw(offsets_ptr, offsets_len)
                .iter()
                .copied()
                .map(Point::from)
                .collect(),
        )
    };
    let shifts_opt: Option<Vec<Point>> = if just_shifts_ptr.is_null() || just_shifts_len == 0 {
        None
    } else {
        Some(
            slice_from_raw(just_shifts_ptr, just_shifts_len)
                .iter()
                .copied()
                .map(Point::from)
                .collect(),
        )
    };
    let mut out_pts = vec![Point::new(0.0, 0.0); size];
    run::compute_blob_positions(
        &positions,
        offsets_opt.as_deref(),
        shifts_opt.as_deref(),
        pos,
        size,
        &mut out_pts,
    );
    let out_raw = slice_from_raw_mut(out_ptr, size);
    for (dst, src) in out_raw.iter_mut().zip(out_pts.iter()) {
        *dst = (*src).into();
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
    let raw_pos = slice_from_raw(positions_ptr, positions_len);
    let raw_sh = slice_from_raw(just_shifts_ptr, just_shifts_len);
    let x = raw_pos.get(pos).map_or(0.0, |p| p.x);
    let s = raw_sh.get(pos).map_or(0.0, |p| p.y);
    x + s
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
    let raw_pos = slice_from_raw(positions_ptr, positions_len);
    let raw_sh = slice_from_raw(just_shifts_ptr, just_shifts_len);
    let end_x = raw_pos.get(end).map_or(0.0, |p| p.x) + raw_sh.get(end).map_or(0.0, |p| p.y);
    let start_x = raw_pos.get(start).map_or(0.0, |p| p.x) + raw_sh.get(start).map_or(0.0, |p| p.y);
    end_x - start_x
}

#[no_mangle]
pub extern "C" fn skia_rs_para_layout_run_is_cursive(script: u32) -> bool {
    run::is_cursive_script(script)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_run_is_resolved(
    glyphs_ptr: *const u16,
    len: usize,
) -> bool {
    run::is_resolved(slice_from_raw(glyphs_ptr, len))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_run_add_letter_spaces(
    positions_ptr: *mut SkiaRsParaLayoutPoint,
    run_size: usize,
    space: f32,
) -> f32 {
    let raw = slice_from_raw_mut(positions_ptr, run_size + 1);
    let mut pts: Vec<Point> = raw.iter().copied().map(Point::from).collect();
    let shift = run::add_letter_spaces_evenly_run(&mut pts, run_size, space);
    for (dst, src) in raw.iter_mut().zip(pts.iter()) {
        *dst = (*src).into();
    }
    shift
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_run_add_letter_spaces_cluster(
    positions_ptr: *mut SkiaRsParaLayoutPoint,
    run_size: usize,
    cluster_start: usize,
    cluster_end: usize,
    space: f32,
    out_half_letter_spacing: *mut f32,
) -> f32 {
    let raw = slice_from_raw_mut(positions_ptr, run_size + 1);
    let mut pts: Vec<Point> = raw.iter().copied().map(Point::from).collect();
    let (shift, half) =
        run::add_letter_spaces_evenly_cluster(&mut pts, run_size, cluster_start, cluster_end, space);
    for (dst, src) in raw.iter_mut().zip(pts.iter()) {
        *dst = (*src).into();
    }
    if !out_half_letter_spacing.is_null() {
        *out_half_letter_spacing = half;
    }
    shift
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_run_shift_cluster(
    positions_ptr: *mut SkiaRsParaLayoutPoint,
    run_size: usize,
    cluster_start: usize,
    cluster_end: usize,
    offset: f32,
) {
    let raw = slice_from_raw_mut(positions_ptr, run_size + 1);
    let mut pts: Vec<Point> = raw.iter().copied().map(Point::from).collect();
    run::shift_cluster_positions(&mut pts, run_size, cluster_start, cluster_end, offset);
    for (dst, src) in raw.iter_mut().zip(pts.iter()) {
        *dst = (*src).into();
    }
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

impl From<PlaceholderRunMetrics> for SkiaRsParaLayoutPlaceholderMetrics {
    fn from(m: PlaceholderRunMetrics) -> Self {
        Self {
            ascent: m.ascent,
            descent: m.descent,
            leading: m.leading,
            correct_ascent: m.correct_ascent,
            correct_descent: m.correct_descent,
            correct_leading: m.correct_leading,
        }
    }
}

#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn skia_rs_para_layout_run_update_placeholder_metrics(
    alignment: u8,
    baseline: u8,
    height: f32,
    baseline_offset: f32,
    run_ascent: f32,
    run_descent: f32,
    height_multiplier: f32,
    font_size: f32,
    use_half_leading: bool,
    baseline_shift: f32,
    endline_metrics: *const SkiaRsParaLayoutLineMetrics,
) -> SkiaRsParaLayoutPlaceholderMetrics {
    let mut endline = if endline_metrics.is_null() {
        LineMetricsInternal::default()
    } else {
        LineMetricsInternal::from(*endline_metrics)
    };
    run::update_placeholder_metrics(
        PlaceholderAlignment::from_u8(alignment),
        TextBaseline::from_u8(baseline),
        height,
        baseline_offset,
        run_ascent,
        run_descent,
        height_multiplier,
        font_size,
        use_half_leading,
        baseline_shift,
        &mut endline,
    )
    .into()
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

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_cluster_classify(
    text_ptr: *const u8,
    text_len: usize,
    text_range: SkiaRsParaLayoutRange,
    props_ptr: *const u32,
    props_len: usize,
) -> SkiaRsParaLayoutClusterFlags {
    let c = run::classify_cluster(
        slice_from_raw(text_ptr, text_len),
        IndexRange::from(text_range),
        slice_from_raw(props_ptr, props_len),
    );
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
    run::cluster_round_pos(s, width, cluster_size)
}

#[no_mangle]
pub extern "C" fn skia_rs_para_layout_cluster_trimmed_width(
    pos_x_pos: f32,
    pos_x_start: f32,
    cluster_width: f32,
) -> f32 {
    run::cluster_trimmed_width(pos_x_pos, pos_x_start, cluster_width)
}

pub type SkiaRsParaLayoutMeasureUtf8Cb = extern "C" fn(*mut c_void, usize, usize, usize) -> f32;

#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn skia_rs_para_layout_cluster_size_to_char(
    run_index: usize,
    text_ptr: *const u8,
    text_len: usize,
    props_ptr: *const u32,
    props_len: usize,
    text_range: SkiaRsParaLayoutRange,
    width: f32,
    ch: usize,
    measure_cb: SkiaRsParaLayoutMeasureUtf8Cb,
    measure_ctx: *mut c_void,
) -> f32 {
    run::cluster_size_to_char(
        run_index,
        slice_from_raw(text_ptr, text_len),
        slice_from_raw(props_ptr, props_len),
        IndexRange::from(text_range),
        width,
        ch,
        |s, l| measure_cb(measure_ctx, run_index, s, l),
    )
}

#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn skia_rs_para_layout_cluster_size_from_char(
    run_index: usize,
    text_ptr: *const u8,
    text_len: usize,
    props_ptr: *const u32,
    props_len: usize,
    text_range: SkiaRsParaLayoutRange,
    width: f32,
    ch: usize,
    measure_cb: SkiaRsParaLayoutMeasureUtf8Cb,
    measure_ctx: *mut c_void,
) -> f32 {
    run::cluster_size_from_char(
        run_index,
        slice_from_raw(text_ptr, text_len),
        slice_from_raw(props_ptr, props_len),
        IndexRange::from(text_range),
        width,
        ch,
        |s, l| measure_cb(measure_ctx, run_index, s, l),
    )
}

// ============================================================================
// 5. Stateless small helpers (layout state machine, metrics, range ops)
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_para_layout_text_range_mul(
    a: SkiaRsParaLayoutRange,
    b: SkiaRsParaLayoutRange,
) -> SkiaRsParaLayoutRange {
    paragraph::text_range_mul(IndexRange::from(a), IndexRange::from(b)).into()
}

#[no_mangle]
pub extern "C" fn skia_rs_para_layout_line_corrected_baseline(
    line_baseline: f32,
    baseline_shift: f32,
) -> f32 {
    text_line::corrected_baseline(line_baseline, baseline_shift)
}

#[no_mangle]
pub extern "C" fn skia_rs_para_layout_line_extend_height(
    clip: SkiaRsParaLayoutRect,
    max_run_metrics_height: f32,
    line_height: f32,
) -> SkiaRsParaLayoutRect {
    text_line::extend_height(Rect::from(clip), max_run_metrics_height, line_height).into()
}

#[no_mangle]
pub extern "C" fn skia_rs_para_layout_line_ends_with_hard_break(
    ghost_cluster_range: SkiaRsParaLayoutRange,
    last_ghost_is_hard_break: bool,
    has_ellipsis: bool,
    total_clusters_len: usize,
) -> bool {
    text_line::ends_with_hard_line_break(
        IndexRange::from(ghost_cluster_range),
        last_ghost_is_hard_break,
        has_ellipsis,
        total_clusters_len,
    )
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaLayoutFormatPlan {
    pub action: u8, // 0=none, 1=set_shift, 2=justify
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
    match text_line::plan_format_line(
        TextAlign::from_u8(align),
        max_width,
        line_width,
        ends_with_hard_break,
        TextDirection::from_u8(para_direction),
    ) {
        text_line::FormatAction::Noop => SkiaRsParaLayoutFormatPlan {
            action: 0,
            shift: 0.0,
        },
        text_line::FormatAction::SetShift(s) => SkiaRsParaLayoutFormatPlan {
            action: 1,
            shift: s,
        },
        text_line::FormatAction::Justify => SkiaRsParaLayoutFormatPlan {
            action: 2,
            shift: 0.0,
        },
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_para_layout_line_should_create_soft_hyphen(
    has_ellipsis: bool,
    cluster_range: SkiaRsParaLayoutRange,
    ghost_cluster_range: SkiaRsParaLayoutRange,
    text_including_newlines_end: usize,
    total_text_len: usize,
    last_cluster_is_soft_hyphen: bool,
    hyphen_str_empty: bool,
) -> bool {
    text_line::should_create_soft_hyphen(
        has_ellipsis,
        IndexRange::from(cluster_range),
        IndexRange::from(ghost_cluster_range),
        text_including_newlines_end,
        total_text_len,
        last_cluster_is_soft_hyphen,
        hyphen_str_empty,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_para_layout_line_choose_affix_bidi_level(
    run_bidi_level: u8,
    single_in_run_dir: bool,
    single_in_other_dir: bool,
) -> u8 {
    text_line::choose_affix_bidi_level(run_bidi_level, single_in_run_dir, single_in_other_dir)
}

#[repr(C)]
#[derive(Clone, Copy)]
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
    let p = paragraph::plan_layout_state(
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
#[derive(Clone, Copy)]
pub struct SkiaRsParaLayoutEmptyResult {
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
) -> SkiaRsParaLayoutEmptyResult {
    let r = paragraph::compute_empty_layout_result(
        floor_width,
        LineMetricsInternal::from(empty_metrics),
        LineMetricsInternal::from(strut_metrics),
        strut_enabled,
        force_strut_height,
    );
    SkiaRsParaLayoutEmptyResult {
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
    if min_intrinsic.is_null() || max_intrinsic.is_null() {
        return;
    }
    let (mn, mx) = paragraph::finalize_layout_intrinsic_widths(
        *min_intrinsic,
        *max_intrinsic,
        apply_rounding_hack,
        max_lines,
        unlimited_lines,
        ellipsized,
    );
    *min_intrinsic = mn;
    *max_intrinsic = mx;
}

#[no_mangle]
pub extern "C" fn skia_rs_para_layout_format_lines_should_clear(
    max_width: f32,
    effective_align: u8,
    para_direction: u8,
) -> bool {
    paragraph::format_lines_should_clear(
        max_width,
        TextAlign::from_u8(effective_align),
        TextDirection::from_u8(para_direction),
    )
}

#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn skia_rs_para_layout_resolve_strut(
    ascent: f32,
    descent: f32,
    leading: f32,
    font_size: f32,
    height: f32,
    strut_leading: f32,
    height_override: bool,
    half_leading: bool,
    force_strut_height: bool,
) -> SkiaRsParaLayoutLineMetrics {
    paragraph::resolve_strut_metrics(
        ascent,
        descent,
        leading,
        font_size,
        height,
        strut_leading,
        height_override,
        half_leading,
        force_strut_height,
    )
    .into()
}

#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn skia_rs_para_layout_compute_empty_metrics(
    ascent: f32,
    descent: f32,
    leading: f32,
    empty_paragraph: bool,
    font_size: f32,
    height: f32,
    height_override: bool,
    half_leading: bool,
    text_height_behavior: u32,
    strut_enabled: bool,
    force_strut_height: bool,
    strut_metrics: SkiaRsParaLayoutLineMetrics,
) -> SkiaRsParaLayoutLineMetrics {
    paragraph::compute_empty_metrics(
        ascent,
        descent,
        leading,
        empty_paragraph,
        font_size,
        height,
        height_override,
        half_leading,
        text_height_behavior,
        strut_enabled,
        force_strut_height,
        LineMetricsInternal::from(strut_metrics),
    )
    .into()
}

#[repr(C)]
#[derive(Clone, Copy)]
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
    let inv = paragraph::plan_set_state(
        InternalState::from_u32(old_state),
        InternalState::from_u32(new_state),
    );
    SkiaRsParaLayoutStateInvalidation {
        clear_runs_and_clusters: inv.clear_runs_and_clusters,
        clear_lines: inv.clear_lines,
        clear_picture: inv.clear_picture,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_find_word_boundary(
    words_ptr: *const usize,
    words_len: usize,
    offset: u32,
) -> SkiaRsParaLayoutRange {
    paragraph::find_word_boundary(slice_from_raw(words_ptr, words_len), offset).into()
}

// ============================================================================
// 6. Persistent Rust-owned `SkiaRsParagraphState` FFI
// ============================================================================

pub struct SkiaRsParagraphState {
    inner: ParagraphState,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaRunSync {
    pub index: usize,
    pub text_range: SkiaRsParaLayoutRange,
    pub cluster_range: SkiaRsParaLayoutRange,
    pub utf8_begin: usize,
    pub utf8_end: usize,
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
    pub font_size: f32,
    pub use_half_leading: bool,
    pub baseline_shift: f32,
    pub bidi_level: u8,
    pub is_ellipsis: bool,
    pub is_placeholder: bool,
    pub is_cursive_script: bool,
    pub placeholder_alignment: u8,
    pub placeholder_baseline: u8,
    pub placeholder_height: f32,
    pub placeholder_baseline_offset: f32,
    pub positions_ptr: *const SkiaRsParaLayoutPoint,
    pub positions_len: usize,
    pub just_shifts_ptr: *const SkiaRsParaLayoutPoint,
    pub just_shifts_len: usize,
    pub cluster_indexes_ptr: *const u32,
    pub cluster_indexes_len: usize,
}

unsafe fn owned_run_from_sync(r: &SkiaRsParaRunSync) -> OwnedRun {
    let positions = slice_from_raw(r.positions_ptr, r.positions_len)
        .iter()
        .copied()
        .map(Point::from)
        .collect();
    let just_shifts = slice_from_raw(r.just_shifts_ptr, r.just_shifts_len)
        .iter()
        .copied()
        .map(Point::from)
        .collect();
    let cluster_indexes = slice_from_raw(r.cluster_indexes_ptr, r.cluster_indexes_len).to_vec();
    OwnedRun {
        index: r.index,
        text_range: r.text_range.into(),
        cluster_range: r.cluster_range.into(),
        utf8_begin: r.utf8_begin,
        utf8_end: r.utf8_end,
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
        font_size: r.font_size,
        use_half_leading: r.use_half_leading,
        baseline_shift: r.baseline_shift,
        bidi_level: r.bidi_level,
        is_ellipsis: r.is_ellipsis,
        is_placeholder: r.is_placeholder,
        is_cursive_script: r.is_cursive_script,
        placeholder_alignment: PlaceholderAlignment::from_u8(r.placeholder_alignment),
        placeholder_baseline: TextBaseline::from_u8(r.placeholder_baseline),
        placeholder_height: r.placeholder_height,
        placeholder_baseline_offset: r.placeholder_baseline_offset,
        positions,
        just_shifts,
        cluster_indexes,
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaClusterSync {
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

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_state_new(
    block_ranges_ptr: *const SkiaRsParaLayoutRange,
    block_ranges_len: usize,
    para_direction: u8,
    para_align: u8,
    apply_rounding_hack: bool,
    strut_enabled: bool,
    strut_font_size: f32,
) -> *mut SkiaRsParagraphState {
    let block_ranges: Vec<IndexRange> = slice_from_raw(block_ranges_ptr, block_ranges_len)
        .iter()
        .copied()
        .map(IndexRange::from)
        .collect();
    Box::into_raw(Box::new(SkiaRsParagraphState {
        inner: ParagraphState::new(
            block_ranges,
            TextDirection::from_u8(para_direction),
            TextAlign::from_u8(para_align),
            apply_rounding_hack,
            strut_enabled,
            strut_font_size,
        ),
    }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_state_free(state: *mut SkiaRsParagraphState) {
    if !state.is_null() {
        drop(Box::from_raw(state));
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaLayoutCodeUnitScan {
    pub trailing_spaces: usize,
    pub has_line_breaks: bool,
    pub has_whitespaces_inside: bool,
    pub has_default_ignorables: bool,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_state_set_text_and_props(
    state: *mut SkiaRsParagraphState,
    text_ptr: *const u8,
    text_len: usize,
    props_ptr: *const u32,
    props_len: usize,
) -> SkiaRsParaLayoutCodeUnitScan {
    let s = &mut (*state).inner;
    let scan = s.set_text_and_props(
        slice_from_raw(text_ptr, text_len),
        slice_from_raw(props_ptr, props_len),
    );
    SkiaRsParaLayoutCodeUnitScan {
        trailing_spaces: scan.trailing_spaces,
        has_line_breaks: scan.has_line_breaks,
        has_whitespaces_inside: scan.has_whitespaces_inside,
        has_default_ignorables: scan.has_default_ignorables,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_state_set_utf16_mapping(
    state: *mut SkiaRsParagraphState,
    utf8_for_utf16_ptr: *const usize,
    utf8_for_utf16_len: usize,
    utf16_for_utf8_ptr: *const usize,
    utf16_for_utf8_len: usize,
) {
    (*state).inner.set_utf16_mapping(
        slice_from_raw(utf8_for_utf16_ptr, utf8_for_utf16_len),
        slice_from_raw(utf16_for_utf8_ptr, utf16_for_utf8_len),
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_state_sync_shaped(
    state: *mut SkiaRsParagraphState,
    text_ptr: *const u8,
    text_len: usize,
    props_ptr: *const u32,
    props_len: usize,
    runs_ptr: *const SkiaRsParaRunSync,
    runs_len: usize,
    clusters_ptr: *const SkiaRsParaClusterSync,
    clusters_len: usize,
    c_from_cu_ptr: *const usize,
    c_from_cu_len: usize,
) {
    let s = &mut (*state).inner;
    s.text.clear();
    s.text.extend_from_slice(slice_from_raw(text_ptr, text_len));
    s.code_unit_props.clear();
    s.code_unit_props
        .extend_from_slice(slice_from_raw(props_ptr, props_len));
    s.runs = slice_from_raw(runs_ptr, runs_len)
        .iter()
        .map(|r| owned_run_from_sync(r))
        .collect();
    let raw_cl = slice_from_raw(clusters_ptr, clusters_len);
    s.clusters.clear();
    s.clusters.reserve(raw_cl.len());
    s.cluster_intra_word.clear();
    s.cluster_intra_word.reserve(raw_cl.len());
    for c in raw_cl {
        s.clusters.push(LineClusterView {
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
        });
        s.cluster_intra_word.push(c.is_intra_word_break);
    }
    s.clusters_from_cu.clear();
    s.clusters_from_cu
        .extend_from_slice(slice_from_raw(c_from_cu_ptr, c_from_cu_len));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_state_clear_shaped(state: *mut SkiaRsParagraphState) {
    (*state).inner.clear_shaped();
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_state_clear_lines(state: *mut SkiaRsParagraphState) {
    (*state).inner.clear_lines();
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_state_reset_shifts(state: *mut SkiaRsParagraphState) {
    (*state).inner.reset_shifts();
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_state_set_para_align(
    state: *mut SkiaRsParagraphState,
    align: u8,
) {
    (*state).inner.para_align = TextAlign::from_u8(align);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_state_set_strut(
    state: *mut SkiaRsParagraphState,
    strut_metrics: SkiaRsParaLayoutLineMetrics,
) {
    (*state).inner.strut_metrics = strut_metrics.into();
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_state_set_max_width_with_trailing_spaces(
    state: *mut SkiaRsParagraphState,
    val: f32,
) {
    (*state).inner.max_width_with_trailing_spaces = val;
}

// ============================================================================
// Build cluster table & spacing directly on `SkiaRsParagraphState`
// ============================================================================

#[repr(C)]
pub struct SkiaRsParaLayoutBuildClustersResult {
    pub clusters_ptr: *mut SkiaRsParaClusterSync,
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

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_state_build_cluster_table(
    state: *mut SkiaRsParagraphState,
    runs_ptr: *const SkiaRsParaRunSync,
    runs_len: usize,
    code_unit_props_out: *mut u32,
    code_unit_props_len: usize,
    is_default_ignorable_cb: extern "C" fn(*mut c_void, i32) -> bool,
    cb_ctx: *mut c_void,
) -> SkiaRsParaLayoutBuildClustersResult {
    let s = &mut (*state).inner;
    let owned_runs: Vec<OwnedRun> = slice_from_raw(runs_ptr, runs_len)
        .iter()
        .map(|r| owned_run_from_sync(r))
        .collect();
    let res = s.build_cluster_table(owned_runs, |u| is_default_ignorable_cb(cb_ctx, u));

    // Mirror updated kGlyphClusterStart bits back into C++ fCodeUnitProperties.
    let props_dst = slice_from_raw_mut(code_unit_props_out, code_unit_props_len);
    let n = props_dst.len().min(s.code_unit_props.len());
    props_dst[..n].copy_from_slice(&s.code_unit_props[..n]);

    let mut clusters: Vec<SkiaRsParaClusterSync> = res
        .clusters
        .into_iter()
        .map(|c| SkiaRsParaClusterSync {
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
    let mut run_ranges: Vec<SkiaRsParaLayoutRange> = res
        .run_cluster_ranges
        .into_iter()
        .map(Into::into)
        .collect();
    let mut c_from_cu = res.clusters_index_from_code_unit;

    let out = SkiaRsParaLayoutBuildClustersResult {
        clusters_ptr: clusters.as_mut_ptr(),
        clusters_len: clusters.len(),
        clusters_cap: clusters.capacity(),
        run_ranges_ptr: run_ranges.as_mut_ptr(),
        run_ranges_len: run_ranges.len(),
        run_ranges_cap: run_ranges.capacity(),
        c_from_cu_ptr: c_from_cu.as_mut_ptr(),
        c_from_cu_len: c_from_cu.len(),
        c_from_cu_cap: c_from_cu.capacity(),
        max_intrinsic_width_delta: res.max_intrinsic_width_delta,
    };
    std::mem::forget(clusters);
    std::mem::forget(run_ranges);
    std::mem::forget(c_from_cu);
    out
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_free_build_clusters(
    res: SkiaRsParaLayoutBuildClustersResult,
) {
    if !res.clusters_ptr.is_null() && res.clusters_cap > 0 {
        drop(Vec::from_raw_parts(
            res.clusters_ptr,
            res.clusters_len,
            res.clusters_cap,
        ));
    }
    if !res.run_ranges_ptr.is_null() && res.run_ranges_cap > 0 {
        drop(Vec::from_raw_parts(
            res.run_ranges_ptr,
            res.run_ranges_len,
            res.run_ranges_cap,
        ));
    }
    if !res.c_from_cu_ptr.is_null() && res.c_from_cu_cap > 0 {
        drop(Vec::from_raw_parts(
            res.c_from_cu_ptr,
            res.c_from_cu_len,
            res.c_from_cu_cap,
        ));
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaLayoutSpacingBlock {
    pub range: SkiaRsParaLayoutRange,
    pub letter_spacing: f32,
    pub word_spacing: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaLayoutSpacingMode {
    pub mode: u8, // 0=NoSpacing, 1=FastSingleRunLetterSpacing, 2=Complex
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
    match paragraph::classify_spacing_mode(
        &blocks,
        text_len,
        runs_len,
        has_whitespaces_inside,
        letter_spacing_by_css_spec,
        has_default_ignorables,
    ) {
        paragraph::SpacingMode::None => SkiaRsParaLayoutSpacingMode {
            mode: 0,
            letter_spacing: 0.0,
        },
        paragraph::SpacingMode::SimpleSingleRun { letter_spacing } => {
            SkiaRsParaLayoutSpacingMode {
                mode: 1,
                letter_spacing,
            }
        }
        paragraph::SpacingMode::Complex => SkiaRsParaLayoutSpacingMode {
            mode: 2,
            letter_spacing: 0.0,
        },
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_state_set_all_half_letter_spacing(
    state: *mut SkiaRsParagraphState,
    half_ls: f32,
) {
    for c in &mut (*state).inner.clusters {
        c.half_letter_spacing = half_ls;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_state_apply_complex_spacing(
    state: *mut SkiaRsParagraphState,
    blocks_ptr: *const SkiaRsParaLayoutSpacingBlock,
    blocks_len: usize,
    letter_spacing_by_css_spec: bool,
    run_writeback_cb: extern "C" fn(*mut c_void, usize, f32, *const SkiaRsParaLayoutPoint, usize),
    cluster_writeback_cb: extern "C" fn(*mut c_void, usize, f32, f32),
    cb_ctx: *mut c_void,
) {
    let s = &mut (*state).inner;
    let blocks: Vec<SpacingBlockInput> = slice_from_raw(blocks_ptr, blocks_len)
        .iter()
        .map(|b| SpacingBlockInput {
            range: b.range.into(),
            letter_spacing: b.letter_spacing,
            word_spacing: b.word_spacing,
        })
        .collect();
    s.apply_complex_spacing(&blocks, letter_spacing_by_css_spec);

    for (i, r) in s.runs.iter().enumerate() {
        let pts: Vec<SkiaRsParaLayoutPoint> = r.positions.iter().copied().map(Into::into).collect();
        run_writeback_cb(cb_ctx, i, r.advance.x, pts.as_ptr(), pts.len());
    }
    for (i, c) in s.clusters.iter().enumerate() {
        cluster_writeback_cb(cb_ctx, i, c.width, c.half_letter_spacing);
    }
}

// ============================================================================
// Line breaking (`TextWrapper` & single-run fast path) on `SkiaRsParagraphState`
// ============================================================================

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

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_state_wrap_lines(
    state: *mut SkiaRsParagraphState,
    config: SkiaRsParaLayoutWrapConfig,
    soft_hyphen_width_cb: extern "C" fn(*mut c_void, usize) -> f32,
    cb_ctx: *mut c_void,
) -> SkiaRsParaLayoutWrapResult {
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
    let res = (*state)
        .inner
        .wrap_lines(cfg, |ci| soft_hyphen_width_cb(cb_ctx, ci));

    let mut lines: Vec<SkiaRsParaLayoutWrappedLine> = res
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
    let mut ph_updates: Vec<SkiaRsParaLayoutPlaceholderUpdate> = res
        .placeholder_updates
        .into_iter()
        .map(|u| SkiaRsParaLayoutPlaceholderUpdate {
            run_index: u.run_index,
            metrics: u.metrics.into(),
        })
        .collect();
    let out = SkiaRsParaLayoutWrapResult {
        lines_ptr: lines.as_mut_ptr(),
        lines_len: lines.len(),
        lines_cap: lines.capacity(),
        placeholder_updates_ptr: ph_updates.as_mut_ptr(),
        placeholder_updates_len: ph_updates.len(),
        placeholder_updates_cap: ph_updates.capacity(),
        height: res.height,
        min_intrinsic_width: res.min_intrinsic_width,
        max_intrinsic_width: res.max_intrinsic_width,
        max_width_with_trailing_spaces: res.max_width_with_trailing_spaces,
        exceeded_max_lines: res.exceeded_max_lines,
        set_first_line_ascent_typographic: res.first_line_ascent_style
            == Some(LineMetricStyle::Typographic),
        set_last_line_descent_typographic: res.last_line_descent_style
            == Some(LineMetricStyle::Typographic),
    };
    std::mem::forget(lines);
    std::mem::forget(ph_updates);
    out
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_free_wrap_result(res: SkiaRsParaLayoutWrapResult) {
    if !res.lines_ptr.is_null() && res.lines_cap > 0 {
        drop(Vec::from_raw_parts(res.lines_ptr, res.lines_len, res.lines_cap));
    }
    if !res.placeholder_updates_ptr.is_null() && res.placeholder_updates_cap > 0 {
        drop(Vec::from_raw_parts(
            res.placeholder_updates_ptr,
            res.placeholder_updates_len,
            res.placeholder_updates_cap,
        ));
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaLayoutSingleRunFastPath {
    pub advance: SkiaRsParaLayoutPoint,
    pub text_excluding_spaces: SkiaRsParaLayoutRange,
    pub text_range: SkiaRsParaLayoutRange,
    pub cluster_range: SkiaRsParaLayoutRange,
    pub cluster_range_with_ghosts: SkiaRsParaLayoutRange,
    pub width_with_spaces: f32,
    pub metrics: SkiaRsParaLayoutLineMetrics,
    pub longest_line: f32,
    pub min_intrinsic_width: f32,
    pub max_intrinsic_width: f32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_state_single_run_fast_path(
    state: *const SkiaRsParagraphState,
    trailing_spaces: usize,
    text_height_behavior: u32,
    strut_enabled: bool,
    strut_force_height: bool,
    strut_metrics: SkiaRsParaLayoutLineMetrics,
) -> SkiaRsParaLayoutSingleRunFastPath {
    let r = (*state).inner.single_run_fast_path_line(
        trailing_spaces,
        text_height_behavior,
        strut_enabled,
        strut_force_height,
        strut_metrics.into(),
    );
    SkiaRsParaLayoutSingleRunFastPath {
        advance: r.advance.into(),
        text_excluding_spaces: r.text_excluding_spaces.into(),
        text_range: r.text_range.into(),
        cluster_range: r.cluster_range.into(),
        cluster_range_with_ghosts: r.cluster_range_with_ghosts.into(),
        width_with_spaces: r.width_with_spaces,
        metrics: r.metrics.into(),
        longest_line: r.longest_line,
        min_intrinsic_width: r.min_intrinsic_width,
        max_intrinsic_width: r.max_intrinsic_width,
    }
}

// ============================================================================
// TextLine lifecycle & mutations on `SkiaRsParagraphState`
// ============================================================================

#[repr(C)]
pub struct SkiaRsParaLayoutLineInitResult {
    pub runs_visual_ptr: *mut usize,
    pub runs_visual_len: usize,
    pub runs_visual_cap: usize,
    pub max_run_metrics: SkiaRsParaLayoutLineMetrics,
    pub shift: f32,
}

#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn skia_rs_para_state_add_line(
    state: *mut SkiaRsParagraphState,
    offset: SkiaRsParaLayoutPoint,
    advance: SkiaRsParaLayoutPoint,
    block_range: SkiaRsParaLayoutRange,
    text_excluding_spaces: SkiaRsParaLayoutRange,
    text: SkiaRsParaLayoutRange,
    text_including_newlines: SkiaRsParaLayoutRange,
    cluster_range: SkiaRsParaLayoutRange,
    ghost_cluster_range: SkiaRsParaLayoutRange,
    width_with_spaces: f32,
    sizes: SkiaRsParaLayoutLineMetrics,
    first_run_index: usize,
    num_runs: usize,
    logical_order_ptr: *const i32,
    logical_order_len: usize,
) -> SkiaRsParaLayoutLineInitResult {
    let init = (*state).inner.add_line(
        offset.into(),
        advance.into(),
        block_range.into(),
        text_excluding_spaces.into(),
        text.into(),
        text_including_newlines.into(),
        cluster_range.into(),
        ghost_cluster_range.into(),
        width_with_spaces,
        sizes.into(),
        first_run_index,
        num_runs,
        slice_from_raw(logical_order_ptr, logical_order_len),
    );
    let mut vis = init.runs_in_visual_order;
    let out = SkiaRsParaLayoutLineInitResult {
        runs_visual_ptr: vis.as_mut_ptr(),
        runs_visual_len: vis.len(),
        runs_visual_cap: vis.capacity(),
        max_run_metrics: init.max_run_metrics.into(),
        shift: init.shift,
    };
    std::mem::forget(vis);
    out
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_free_line_init(res: SkiaRsParaLayoutLineInitResult) {
    if !res.runs_visual_ptr.is_null() && res.runs_visual_cap > 0 {
        drop(Vec::from_raw_parts(
            res.runs_visual_ptr,
            res.runs_visual_len,
            res.runs_visual_cap,
        ));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_state_line_set_shift(
    state: *mut SkiaRsParagraphState,
    line_idx: usize,
    shift: f32,
) {
    if let Some(l) = (&mut (*state).inner.lines).get_mut(line_idx) {
        l.shift = shift;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_state_line_set_max_run_metrics(
    state: *mut SkiaRsParagraphState,
    line_idx: usize,
    metrics: SkiaRsParaLayoutLineMetrics,
) {
    if let Some(l) = (&mut (*state).inner.lines).get_mut(line_idx) {
        l.max_run_metrics = metrics.into();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_state_line_set_styles(
    state: *mut SkiaRsParagraphState,
    line_idx: usize,
    ascent_style: u8,
    descent_style: u8,
) {
    if let Some(l) = (&mut (*state).inner.lines).get_mut(line_idx) {
        l.ascent_style = LineMetricStyle::from_u8(ascent_style);
        l.descent_style = LineMetricStyle::from_u8(descent_style);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_state_line_shift_vertically(
    state: *mut SkiaRsParagraphState,
    line_idx: usize,
    dy: f32,
) {
    if let Some(l) = (&mut (*state).inner.lines).get_mut(line_idx) {
        l.offset.y += dy;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_state_line_set_block_range(
    state: *mut SkiaRsParagraphState,
    line_idx: usize,
    block_range: SkiaRsParaLayoutRange,
) {
    if let Some(l) = (&mut (*state).inner.lines).get_mut(line_idx) {
        l.block_range = block_range.into();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_state_line_set_hyphen(
    state: *mut SkiaRsParagraphState,
    line_idx: usize,
    hyphen: *const SkiaRsParaRunSync,
) {
    if let Some(l) = (&mut (*state).inner.lines).get_mut(line_idx) {
        l.hyphen_run = if hyphen.is_null() {
            None
        } else {
            Some(owned_run_from_sync(&*hyphen))
        };
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaLayoutEllipsisPlan {
    pub found: bool,
    pub shaped_cluster_index: usize,
    pub ellipsis_cluster_start: usize,
    pub new_advance_x: f32,
    pub new_cluster_end: usize,
    pub new_ghost_cluster_end: usize,
    pub new_text_end: usize,
    pub new_text_including_newlines_end: usize,
    pub new_text_excluding_spaces_end: usize,
    pub set_width_with_spaces_to_line_width: bool,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_state_line_plan_ellipsis(
    state: *const SkiaRsParagraphState,
    line_idx: usize,
    max_width: f32,
    ignore_ellipsize_truncated_lines: bool,
    shape_cb: extern "C" fn(*mut c_void, usize) -> f32,
    cb_ctx: *mut c_void,
) -> SkiaRsParaLayoutEllipsisPlan {
    let p = (*state).inner.line_plan_ellipsis(
        line_idx,
        max_width,
        ignore_ellipsize_truncated_lines,
        |ci| shape_cb(cb_ctx, ci),
    );
    SkiaRsParaLayoutEllipsisPlan {
        found: p.found,
        shaped_cluster_index: p.shaped_cluster_index,
        ellipsis_cluster_start: p.ellipsis_cluster_start,
        new_advance_x: p.new_advance_x,
        new_cluster_end: p.new_cluster_end,
        new_ghost_cluster_end: p.new_ghost_cluster_end,
        new_text_end: p.new_text_end,
        new_text_including_newlines_end: p.new_text_including_newlines_end,
        new_text_excluding_spaces_end: p.new_text_excluding_spaces_end,
        set_width_with_spaces_to_line_width: p.set_width_with_spaces_to_line_width,
    }
}

#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn skia_rs_para_state_line_apply_ellipsis(
    state: *mut SkiaRsParagraphState,
    line_idx: usize,
    ellipsis: *const SkiaRsParaRunSync,
    advance_x: f32,
    cluster_range: SkiaRsParaLayoutRange,
    ghost_cluster_range: SkiaRsParaLayoutRange,
    text: SkiaRsParaLayoutRange,
    text_including_newlines: SkiaRsParaLayoutRange,
    text_excluding_spaces: SkiaRsParaLayoutRange,
    width_with_spaces: f32,
) {
    if let Some(l) = (&mut (*state).inner.lines).get_mut(line_idx) {
        l.ellipsis_run = if ellipsis.is_null() {
            None
        } else {
            Some(owned_run_from_sync(&*ellipsis))
        };
        l.advance.x = advance_x;
        l.cluster_range = cluster_range.into();
        l.ghost_cluster_range = ghost_cluster_range.into();
        l.text = text.into();
        l.text_including_newlines = text_including_newlines.into();
        l.text_excluding_spaces = text_excluding_spaces.into();
        l.width_with_spaces = width_with_spaces;
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaLayoutJustifyOp {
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
    pub ops_ptr: *mut SkiaRsParaLayoutJustifyOp,
    pub ops_len: usize,
    pub ops_cap: usize,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_state_line_justify(
    state: *mut SkiaRsParagraphState,
    line_idx: usize,
    max_width: f32,
) -> SkiaRsParaLayoutJustifyResult {
    let res = (*state).inner.line_justify(line_idx, max_width);
    let mut ops: Vec<SkiaRsParaLayoutJustifyOp> = res
        .ops
        .into_iter()
        .map(|op| SkiaRsParaLayoutJustifyOp {
            run_index: op.run_index,
            start_pos: op.start_pos,
            end_pos_inclusive_end: op.end_pos_inclusive_end,
            shift: op.shift,
            prev_shift: op.prev_shift,
        })
        .collect();
    let out = SkiaRsParaLayoutJustifyResult {
        did_justify: res.did_justify,
        has_new_shift: res.new_shift.is_some(),
        new_shift: res.new_shift.unwrap_or(0.0),
        new_advance_x: res.new_advance_x,
        new_width_with_spaces: res.new_width_with_spaces,
        ops_ptr: ops.as_mut_ptr(),
        ops_len: ops.len(),
        ops_cap: ops.capacity(),
    };
    std::mem::forget(ops);
    out
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_free_justify_result(
    res: SkiaRsParaLayoutJustifyResult,
) {
    if !res.ops_ptr.is_null() && res.ops_cap > 0 {
        drop(Vec::from_raw_parts(res.ops_ptr, res.ops_len, res.ops_cap));
    }
}

// ============================================================================
// Zero-repacking TextLine & Paragraph queries on `SkiaRsParagraphState`
// ============================================================================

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

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaLayoutTextBox {
    pub rect: SkiaRsParaLayoutRect,
    pub direction: u8,
}

impl From<TextBoxData> for SkiaRsParaLayoutTextBox {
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

impl SkiaRsParaLayoutTextBoxBuf {
    fn from_boxes(boxes: Vec<TextBoxData>) -> Self {
        let mut out_v: Vec<SkiaRsParaLayoutTextBox> = boxes.into_iter().map(Into::into).collect();
        let out = Self {
            ptr: out_v.as_mut_ptr(),
            len: out_v.len(),
            cap: out_v.capacity(),
        };
        std::mem::forget(out_v);
        out
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_layout_free_text_box_buf(buf: SkiaRsParaLayoutTextBoxBuf) {
    if !buf.ptr.is_null() && buf.cap > 0 {
        drop(Vec::from_raw_parts(buf.ptr, buf.len, buf.cap));
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaLayoutPosAffinity {
    pub position: i32,
    pub affinity: u8,
}

#[repr(C)]
#[derive(Clone, Copy)]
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

impl From<LineMetricsSummary> for SkiaRsParaLayoutLineMetricsSummary {
    fn from(s: LineMetricsSummary) -> Self {
        Self {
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
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_state_line_fast_blob_ctx(
    state: *const SkiaRsParagraphState,
    line_idx: usize,
) -> SkiaRsParaLayoutClipContext {
    (*state).inner.line_fast_blob_ctx(line_idx).into()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_state_line_metrics_summary(
    state: *const SkiaRsParagraphState,
    line_idx: usize,
    hard_break: bool,
) -> SkiaRsParaLayoutLineMetricsSummary {
    (*state).inner.line_metrics_summary(line_idx, hard_break).into()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_state_line_iterate_clusters_order(
    state: *const SkiaRsParagraphState,
    line_idx: usize,
    reversed: bool,
    include_ghosts: bool,
    visitor_cb: extern "C" fn(*mut c_void, usize, usize, bool) -> bool,
    cb_ctx: *mut c_void,
) {
    (*state)
        .inner
        .line_iterate_clusters_order(line_idx, reversed, include_ghosts, |ci, seq, g| {
            visitor_cb(cb_ctx, ci, seq, g)
        });
}

#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn skia_rs_para_state_line_measure_run(
    state: *const SkiaRsParagraphState,
    line_idx: usize,
    text_range: SkiaRsParaLayoutRange,
    run_index: usize,
    affix_kind: u8,
    run_offset_in_line: f32,
    text_offset_in_run_in_line: f32,
    include_ghost_spaces: bool,
    adjustment: u32,
    measure_cb: SkiaRsParaLayoutMeasureUtf8Cb,
    measure_ctx: *mut c_void,
) -> SkiaRsParaLayoutClipContext {
    (*state)
        .inner
        .line_measure_run(
            line_idx,
            text_range.into(),
            run_index,
            affix_kind,
            run_offset_in_line,
            text_offset_in_run_in_line,
            include_ghost_spaces,
            adjustment,
            &|r, s, l| measure_cb(measure_ctx, r, s, l),
        )
        .into()
}

#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn skia_rs_para_state_line_iterate_run_by_styles(
    state: *const SkiaRsParagraphState,
    line_idx: usize,
    adjustment: u32,
    run_index: usize,
    affix_kind: u8,
    run_offset: f32,
    text_range: SkiaRsParaLayoutRange,
    style_type: u32,
    measure_cb: SkiaRsParaLayoutMeasureUtf8Cb,
    measure_ctx: *mut c_void,
    styles_match_cb: extern "C" fn(*mut c_void, usize, usize) -> bool,
    match_ctx: *mut c_void,
    seg_cb: extern "C" fn(*mut c_void, SkiaRsParaLayoutRange, usize, SkiaRsParaLayoutClipContext),
    seg_ctx: *mut c_void,
) -> f32 {
    (*state).inner.line_iterate_run_by_styles(
        line_idx,
        adjustment,
        run_index,
        affix_kind,
        run_offset,
        text_range.into(),
        StyleType::from_u32(style_type),
        &|r, s, l| measure_cb(measure_ctx, r, s, l),
        |a, b| styles_match_cb(match_ctx, a, b),
        |seg| {
            seg_cb(
                seg_ctx,
                seg.text_range.into(),
                seg.block_index,
                seg.context.into(),
            );
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_state_line_iterate_visual_runs(
    state: *const SkiaRsParagraphState,
    line_idx: usize,
    including_ghost_spaces: bool,
    measure_cb: SkiaRsParaLayoutMeasureUtf8Cb,
    measure_ctx: *mut c_void,
    visit_cb: extern "C" fn(*mut c_void, usize, u8, f32, SkiaRsParaLayoutRange, *mut f32) -> bool,
    visit_ctx: *mut c_void,
) {
    (*state).inner.line_iterate_visual_runs(
        line_idx,
        including_ghost_spaces,
        &|r, s, l| measure_cb(measure_ctx, r, s, l),
        |run_idx, affix_kind, run_offset, tr, width| {
            visit_cb(visit_ctx, run_idx, affix_kind, run_offset, tr.into(), width)
        },
    );
}

#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn skia_rs_para_state_line_get_rects_for_range(
    state: *const SkiaRsParagraphState,
    line_idx: usize,
    text_range: SkiaRsParaLayoutRange,
    rect_height_style: u8,
    rect_width_style: u8,
    measure_cb: SkiaRsParaLayoutMeasureUtf8Cb,
    measure_ctx: *mut c_void,
    same_font_cb: extern "C" fn(*mut c_void, usize, bool, usize, bool) -> bool,
    same_font_ctx: *mut c_void,
) -> SkiaRsParaLayoutTextBoxBuf {
    let boxes = (*state).inner.line_get_rects_for_range(
        line_idx,
        text_range.into(),
        RectHeightStyle::from_u8(rect_height_style),
        RectWidthStyle::from_u8(rect_width_style),
        &|r, s, l| measure_cb(measure_ctx, r, s, l),
        |ra, a_aff, rb, b_aff| same_font_cb(same_font_ctx, ra, a_aff, rb, b_aff),
    );
    SkiaRsParaLayoutTextBoxBuf::from_boxes(boxes)
}

#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn skia_rs_para_state_get_rects_for_range(
    state: *const SkiaRsParagraphState,
    start: u32,
    end: u32,
    rect_height_style: u8,
    rect_width_style: u8,
    measure_cb: SkiaRsParaLayoutMeasureUtf8Cb,
    measure_ctx: *mut c_void,
    same_font_cb: extern "C" fn(*mut c_void, usize, usize, bool, usize, bool) -> bool,
    same_font_ctx: *mut c_void,
) -> SkiaRsParaLayoutTextBoxBuf {
    let boxes = (*state).inner.para_get_rects_for_range(
        start,
        end,
        RectHeightStyle::from_u8(rect_height_style),
        RectWidthStyle::from_u8(rect_width_style),
        &|r, s, l| measure_cb(measure_ctx, r, s, l),
        |li, ra, a_aff, rb, b_aff| same_font_cb(same_font_ctx, li, ra, a_aff, rb, b_aff),
    );
    SkiaRsParaLayoutTextBoxBuf::from_boxes(boxes)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_state_line_get_glyph_pos(
    state: *const SkiaRsParagraphState,
    line_idx: usize,
    dx: f32,
    measure_cb: SkiaRsParaLayoutMeasureUtf8Cb,
    measure_ctx: *mut c_void,
) -> SkiaRsParaLayoutPosAffinity {
    let p = (*state)
        .inner
        .line_get_glyph_pos(line_idx, dx, &|r, s, l| measure_cb(measure_ctx, r, s, l));
    SkiaRsParaLayoutPosAffinity {
        position: p.position,
        affinity: p.affinity as u8,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_state_get_glyph_pos_at_coord(
    state: *const SkiaRsParagraphState,
    dx: f32,
    dy: f32,
    measure_cb: SkiaRsParaLayoutMeasureUtf8Cb,
    measure_ctx: *mut c_void,
) -> SkiaRsParaLayoutPosAffinity {
    let p = (*state)
        .inner
        .para_get_glyph_pos_at_coord(dx, dy, &|r, s, l| measure_cb(measure_ctx, r, s, l));
    SkiaRsParaLayoutPosAffinity {
        position: p.position,
        affinity: p.affinity as u8,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_state_line_get_rects_for_placeholders(
    state: *const SkiaRsParagraphState,
    line_idx: usize,
    measure_cb: SkiaRsParaLayoutMeasureUtf8Cb,
    measure_ctx: *mut c_void,
) -> SkiaRsParaLayoutTextBoxBuf {
    let boxes = (*state)
        .inner
        .line_get_rects_for_placeholders(line_idx, &|r, s, l| measure_cb(measure_ctx, r, s, l));
    SkiaRsParaLayoutTextBoxBuf::from_boxes(boxes)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_state_get_rects_for_placeholders(
    state: *const SkiaRsParagraphState,
    measure_cb: SkiaRsParaLayoutMeasureUtf8Cb,
    measure_ctx: *mut c_void,
) -> SkiaRsParaLayoutTextBoxBuf {
    let boxes = (*state)
        .inner
        .para_get_rects_for_placeholders(&|r, s, l| measure_cb(measure_ctx, r, s, l));
    SkiaRsParaLayoutTextBoxBuf::from_boxes(boxes)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_state_find_all_blocks(
    state: *const SkiaRsParagraphState,
    text_range: SkiaRsParaLayoutRange,
) -> SkiaRsParaLayoutRange {
    (*state).inner.find_all_blocks(text_range.into()).into()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_state_affix_block(
    state: *const SkiaRsParagraphState,
    block_range: SkiaRsParaLayoutRange,
    cluster_text_range: SkiaRsParaLayoutRange,
    ltr: bool,
) -> usize {
    (*state)
        .inner
        .affix_block(block_range.into(), cluster_text_range.into(), ltr)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_state_find_line_number_at(
    state: *const SkiaRsParagraphState,
    code_unit_index: usize,
) -> i32 {
    (*state).inner.find_line_number_at(code_unit_index)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_state_find_font_run_at(
    state: *const SkiaRsParagraphState,
    code_unit_index: usize,
) -> usize {
    (*state).inner.find_font_run_at(code_unit_index)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_state_count_surrounding_graphemes(
    state: *const SkiaRsParagraphState,
    text_range: SkiaRsParaLayoutRange,
) -> SkiaRsParaLayoutUsizeBuf {
    let s = &(*state).inner;
    SkiaRsParaLayoutUsizeBuf::from_vec(paragraph::count_surrounding_graphemes(
        &s.code_unit_props,
        s.text.len(),
        text_range.into(),
    ))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_state_find_prev_grapheme(
    state: *const SkiaRsParagraphState,
    utf8: usize,
) -> usize {
    paragraph::find_previous_grapheme_boundary(&(*state).inner.code_unit_props, utf8)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_state_find_next_grapheme(
    state: *const SkiaRsParagraphState,
    utf8: usize,
) -> usize {
    let s = &(*state).inner;
    paragraph::find_next_grapheme_boundary(&s.code_unit_props, s.text.len(), utf8)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_state_find_next_glyph_cluster(
    state: *const SkiaRsParagraphState,
    utf8: usize,
) -> usize {
    let s = &(*state).inner;
    paragraph::find_next_glyph_cluster_boundary(&s.code_unit_props, s.text.len(), utf8)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_state_find_prev_glyph_cluster(
    state: *const SkiaRsParagraphState,
    utf8: usize,
) -> usize {
    paragraph::find_previous_glyph_cluster_boundary(&(*state).inner.code_unit_props, utf8)
}
