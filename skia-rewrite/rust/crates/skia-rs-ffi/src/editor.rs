//! C++/Rust FFI bindings for `skia-rs-editor` (`P5.12`: `modules/skplaintexteditor/`).
//!
//! Bridges all 3 GN targets in `modules/skplaintexteditor/BUILD.gn`:
//! - `editor_lib` (`editor_lib_rust.cpp` replacing `editor.cpp` + `stringslice.cpp`)
//! - `shape` (`editor_shape_rust.cpp` replacing `shape.cpp`)
//! - `word_boundaries` (`editor_word_boundaries_rust.cpp` replacing `word_boundaries.cpp`)

use std::ptr;
use std::slice;

use skia_rs_editor::editor::{
    compute_line_origins, copy_range, get_location, get_position, move_position, plan_remove,
    selection_rects, LineView, Movement, RemovePlan, TextPosition,
};
use skia_rs_editor::geometry::{IPoint, IRect, Point, Rect, UNSET_RECT};
use skia_rs_editor::shape::{
    set_character_bounds, validate_shape_input, FontMetrics, RunHandlerState,
};
use skia_rs_editor::string_slice::{
    compute_insert_plan, insert_in_place, remove_in_place, round_capacity,
};
use skia_rs_editor::utf8::{count_byte, split_lines_with_trailing_empty, valid_utf8};
use skia_rs_editor::word_boundaries::fill_word_boundary_mask;

// ============================================================================
// C-ABI POD types
// ============================================================================

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsEditorPoint {
    pub x: f32,
    pub y: f32,
}

impl From<SkiaRsEditorPoint> for Point {
    #[inline]
    fn from(p: SkiaRsEditorPoint) -> Self {
        Self::new(p.x, p.y)
    }
}

impl From<Point> for SkiaRsEditorPoint {
    #[inline]
    fn from(p: Point) -> Self {
        Self { x: p.x, y: p.y }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsEditorIPoint {
    pub x: i32,
    pub y: i32,
}

impl From<SkiaRsEditorIPoint> for IPoint {
    #[inline]
    fn from(p: SkiaRsEditorIPoint) -> Self {
        Self::new(p.x, p.y)
    }
}

impl From<IPoint> for SkiaRsEditorIPoint {
    #[inline]
    fn from(p: IPoint) -> Self {
        Self { x: p.x, y: p.y }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsEditorRect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl From<SkiaRsEditorRect> for Rect {
    #[inline]
    fn from(r: SkiaRsEditorRect) -> Self {
        Self::new(r.left, r.top, r.right, r.bottom)
    }
}

impl From<Rect> for SkiaRsEditorRect {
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
pub struct SkiaRsEditorIRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl From<SkiaRsEditorIRect> for IRect {
    #[inline]
    fn from(r: SkiaRsEditorIRect) -> Self {
        Self::new(r.left, r.top, r.right, r.bottom)
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsEditorTextPosition {
    pub text_byte_index: usize,
    pub paragraph_index: usize,
}

impl From<SkiaRsEditorTextPosition> for TextPosition {
    #[inline]
    fn from(p: SkiaRsEditorTextPosition) -> Self {
        Self::new(p.text_byte_index, p.paragraph_index)
    }
}

impl From<TextPosition> for SkiaRsEditorTextPosition {
    #[inline]
    fn from(p: TextPosition) -> Self {
        Self {
            text_byte_index: p.text_byte_index,
            paragraph_index: p.paragraph_index,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsEditorFontMetrics {
    pub ascent: f32,
    pub descent: f32,
    pub leading: f32,
}

impl From<SkiaRsEditorFontMetrics> for FontMetrics {
    #[inline]
    fn from(m: SkiaRsEditorFontMetrics) -> Self {
        Self {
            ascent: m.ascent,
            descent: m.descent,
            leading: m.leading,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsEditorRunBufferPrep {
    pub glyph_count: i32,
    pub utf8_range_size: i32,
    pub position: SkiaRsEditorPoint,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsEditorLineView {
    pub text_ptr: *const u8,
    pub text_len: usize,
    pub cursor_pos_ptr: *const SkiaRsEditorRect,
    pub cursor_pos_len: usize,
    pub line_end_offsets_ptr: *const usize,
    pub line_end_offsets_len: usize,
    pub word_boundaries_ptr: *const u8,
    pub word_boundaries_len: usize,
    pub origin: SkiaRsEditorIPoint,
    pub has_blob_bounds: bool,
    pub blob_bounds_round_out: SkiaRsEditorIRect,
    pub height: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsEditorRemovePlan {
    /// 0 = NoOp, 1 = SingleLine, 2 = MultiLine
    pub kind: i32,
    pub start_paragraph: usize,
    pub start_byte: usize,
    pub end_paragraph: usize,
    pub end_byte_or_len: usize,
    pub result_pos: SkiaRsEditorTextPosition,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsEditorLineRange {
    pub start: usize,
    pub len: usize,
}

#[repr(C)]
pub struct SkiaRsEditorSizes {
    pub ptr: *mut usize,
    pub len: usize,
    pub cap: usize,
}

#[repr(C)]
pub struct SkiaRsEditorRects {
    pub ptr: *mut SkiaRsEditorRect,
    pub len: usize,
    pub cap: usize,
}

#[repr(C)]
pub struct SkiaRsEditorLineRanges {
    pub ptr: *mut SkiaRsEditorLineRange,
    pub len: usize,
    pub cap: usize,
}

// ============================================================================
// Internal helpers
// ============================================================================

#[inline]
unsafe fn raw_slice<'a, T>(ptr: *const T, len: usize) -> &'a [T] {
    if len == 0 || ptr.is_null() {
        &[]
    } else {
        slice::from_raw_parts(ptr, len)
    }
}

#[inline]
unsafe fn raw_slice_mut<'a, T>(ptr: *mut T, len: usize) -> &'a mut [T] {
    if len == 0 || ptr.is_null() {
        &mut []
    } else {
        slice::from_raw_parts_mut(ptr, len)
    }
}

/// Converts C line views into Rust `LineView` slices.
///
/// Safety: caller must ensure all pointers inside `raw_lines` are valid for the duration
/// of the returned `Vec<LineView>`.
unsafe fn build_line_views<'a>(
    raw_lines: &'a [SkiaRsEditorLineView],
    rect_storage: &'a mut Vec<Vec<Rect>>,
) -> Vec<LineView<'a>> {
    rect_storage.clear();
    rect_storage.reserve(raw_lines.len());
    for l in raw_lines {
        let raw_rects = raw_slice(l.cursor_pos_ptr, l.cursor_pos_len);
        let rects: Vec<Rect> = raw_rects.iter().copied().map(Rect::from).collect();
        rect_storage.push(rects);
    }

    raw_lines
        .iter()
        .zip(rect_storage.iter())
        .map(|(l, rects)| LineView {
            text: raw_slice(l.text_ptr, l.text_len),
            cursor_pos: rects.as_slice(),
            line_end_offsets: raw_slice(l.line_end_offsets_ptr, l.line_end_offsets_len),
            word_boundaries: raw_slice(l.word_boundaries_ptr, l.word_boundaries_len),
            origin: l.origin.into(),
            blob_bounds_round_out: if l.has_blob_bounds {
                Some(l.blob_bounds_round_out.into())
            } else {
                None
            },
            height: l.height,
        })
        .collect()
}

// ============================================================================
// 1. StringSlice FFI (`stringslice.cpp`)
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_editor_stringslice_round_capacity(size: usize) -> usize {
    round_capacity(size)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_editor_stringslice_compute_insert(
    cur_len: usize,
    offset: usize,
    insert_len: usize,
    out_clamped_offset: *mut usize,
    out_new_len: *mut usize,
) {
    let (clamped, new_len) = compute_insert_plan(cur_len, offset, insert_len);
    if !out_clamped_offset.is_null() {
        *out_clamped_offset = clamped;
    }
    if !out_new_len.is_null() {
        *out_new_len = new_len;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_editor_stringslice_insert_in_place(
    buf_ptr: *mut u8,
    buf_cap: usize,
    cur_len_ptr: *mut usize,
    offset: usize,
    text_ptr: *const u8,
    length: usize,
) {
    if cur_len_ptr.is_null() || length == 0 {
        return;
    }
    let cur_len = &mut *cur_len_ptr;
    if buf_ptr.is_null() || buf_cap < *cur_len + length {
        return;
    }
    let buf = slice::from_raw_parts_mut(buf_ptr, buf_cap);
    let text = if text_ptr.is_null() {
        None
    } else {
        Some(slice::from_raw_parts(text_ptr, length))
    };
    insert_in_place(buf, cur_len, offset, text, length);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_editor_stringslice_remove_in_place(
    buf_ptr: *mut u8,
    buf_cap: usize,
    cur_len_ptr: *mut usize,
    offset: usize,
    length: usize,
) {
    if cur_len_ptr.is_null() || length == 0 {
        return;
    }
    let cur_len = &mut *cur_len_ptr;
    if offset >= *cur_len {
        return;
    }
    let buf = raw_slice_mut(buf_ptr, buf_cap.max(*cur_len));
    if buf.len() < *cur_len {
        return;
    }
    remove_in_place(buf, cur_len, offset, length);
}

// ============================================================================
// 2. Word Boundaries FFI (`word_boundaries.cpp`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_editor_word_boundaries_fill_mask(
    positions_ptr: *const usize,
    positions_len: usize,
    out_mask_ptr: *mut u8,
    byte_count: usize,
) {
    if byte_count == 0 || out_mask_ptr.is_null() {
        return;
    }
    let positions = raw_slice(positions_ptr, positions_len);
    let out = slice::from_raw_parts_mut(out_mask_ptr, byte_count);
    fill_word_boundary_mask(positions, out);
}

// ============================================================================
// 3. Shape FFI (`shape.cpp`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_editor_shape_validate_utf8(
    utf8_ptr: *const u8,
    utf8_len: usize,
) -> bool {
    if utf8_len == 0 {
        return true;
    }
    if utf8_ptr.is_null() {
        return false;
    }
    validate_shape_input(Some(slice::from_raw_parts(utf8_ptr, utf8_len)))
}

#[no_mangle]
pub extern "C" fn skia_rs_editor_shape_run_handler_new() -> *mut RunHandlerState {
    Box::into_raw(Box::new(RunHandlerState::new()))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_editor_shape_run_handler_free(ptr: *mut RunHandlerState) {
    if !ptr.is_null() {
        drop(Box::from_raw(ptr));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_editor_shape_run_handler_begin_line(ptr: *mut RunHandlerState) {
    if let Some(state) = ptr.as_mut() {
        state.begin_line();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_editor_shape_run_handler_run_info(
    ptr: *mut RunHandlerState,
    metrics: SkiaRsEditorFontMetrics,
) {
    if let Some(state) = ptr.as_mut() {
        state.run_info(metrics.into());
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_editor_shape_run_handler_commit_run_info(
    ptr: *mut RunHandlerState,
) {
    if let Some(state) = ptr.as_mut() {
        state.commit_run_info();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_editor_shape_run_handler_prepare_run_buffer(
    ptr: *mut RunHandlerState,
    glyph_count: usize,
    utf8_range_begin: usize,
    utf8_range_size: usize,
) -> SkiaRsEditorRunBufferPrep {
    if let Some(state) = ptr.as_mut() {
        let prep = state.prepare_run_buffer(glyph_count, utf8_range_begin, utf8_range_size);
        SkiaRsEditorRunBufferPrep {
            glyph_count: prep.glyph_count,
            utf8_range_size: prep.utf8_range_size,
            position: prep.position.into(),
        }
    } else {
        SkiaRsEditorRunBufferPrep {
            glyph_count: 0,
            utf8_range_size: 0,
            position: SkiaRsEditorPoint { x: 0.0, y: 0.0 },
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_editor_shape_run_handler_commit_run_buffer(
    ptr: *mut RunHandlerState,
    utf8_range_end: usize,
    advance: SkiaRsEditorPoint,
    clusters_ptr: *mut u32,
    clusters_len: usize,
) {
    if let Some(state) = ptr.as_mut() {
        let clusters = raw_slice_mut(clusters_ptr, clusters_len);
        state.commit_run_buffer(utf8_range_end, advance.into(), clusters);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_editor_shape_run_handler_commit_line(ptr: *mut RunHandlerState) {
    if let Some(state) = ptr.as_mut() {
        state.commit_line();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_editor_shape_run_handler_end_point(
    ptr: *const RunHandlerState,
) -> SkiaRsEditorPoint {
    if let Some(state) = ptr.as_ref() {
        state.end_point().into()
    } else {
        SkiaRsEditorPoint { x: 0.0, y: 0.0 }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_editor_shape_run_handler_final_rect(
    ptr: *const RunHandlerState,
    font_size: f32,
    fallback_metrics: SkiaRsEditorFontMetrics,
) -> SkiaRsEditorRect {
    if let Some(state) = ptr.as_ref() {
        state.final_rect(font_size, fallback_metrics.into()).into()
    } else {
        Rect::ZERO.into()
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_editor_shape_run_handler_finish_line_breaks(
    ptr: *const RunHandlerState,
) -> SkiaRsEditorSizes {
    let mut vec = match ptr.as_ref() {
        Some(state) => state.finish_line_break_offsets(),
        None => Vec::new(),
    };
    if vec.is_empty() {
        return SkiaRsEditorSizes {
            ptr: ptr::null_mut(),
            len: 0,
            cap: 0,
        };
    }
    let out = SkiaRsEditorSizes {
        ptr: vec.as_mut_ptr(),
        len: vec.len(),
        cap: vec.capacity(),
    };
    std::mem::forget(vec);
    out
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_editor_shape_run_handler_vertical_advance(
    ptr: *const RunHandlerState,
    font_spacing: f32,
    has_text: bool,
) -> i32 {
    if let Some(state) = ptr.as_ref() {
        state.vertical_advance(font_spacing, has_text)
    } else {
        font_spacing.ceil() as i32
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_editor_free_sizes(buf: SkiaRsEditorSizes) {
    if !buf.ptr.is_null() && buf.cap > 0 {
        drop(Vec::from_raw_parts(buf.ptr, buf.len, buf.cap));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_editor_shape_init_unset_bounds(
    out_rects: *mut SkiaRsEditorRect,
    len: usize,
) {
    if out_rects.is_null() || len == 0 {
        return;
    }
    let dst = slice::from_raw_parts_mut(out_rects, len);
    let unset: SkiaRsEditorRect = UNSET_RECT.into();
    dst.fill(unset);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_editor_shape_set_character_bounds(
    utf8_ptr: *const u8,
    utf8_len: usize,
    utf8_text_bytes: usize,
    positions_ptr: *const SkiaRsEditorPoint,
    advances_ptr: *const f32,
    clusters_ptr: *const u32,
    glyph_count: usize,
    ascent: f32,
    descent: f32,
    cursors_ptr: *mut SkiaRsEditorRect,
    cursors_len: usize,
) {
    if glyph_count == 0
        || positions_ptr.is_null()
        || advances_ptr.is_null()
        || clusters_ptr.is_null()
        || cursors_ptr.is_null()
        || cursors_len == 0
    {
        return;
    }
    let utf8_text = raw_slice(utf8_ptr, utf8_len);
    let raw_positions = slice::from_raw_parts(positions_ptr, glyph_count);
    let positions: Vec<Point> = raw_positions.iter().copied().map(Point::from).collect();
    let advances = slice::from_raw_parts(advances_ptr, glyph_count);
    let clusters = slice::from_raw_parts(clusters_ptr, glyph_count);

    let raw_cursors = slice::from_raw_parts_mut(cursors_ptr, cursors_len);
    let mut cursors: Vec<Rect> = raw_cursors.iter().copied().map(Rect::from).collect();

    set_character_bounds(
        utf8_text,
        utf8_text_bytes,
        &positions,
        advances,
        clusters,
        ascent,
        descent,
        &mut cursors,
    );

    for (dst, src) in raw_cursors.iter_mut().zip(cursors.into_iter()) {
        *dst = src.into();
    }
}

// ============================================================================
// 4. Editor FFI (`editor.cpp`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_editor_valid_utf8(
    utf8_ptr: *const u8,
    utf8_len: usize,
) -> bool {
    if utf8_len == 0 {
        return true;
    }
    if utf8_ptr.is_null() {
        return false;
    }
    valid_utf8(slice::from_raw_parts(utf8_ptr, utf8_len))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_editor_count_newlines(
    utf8_ptr: *const u8,
    utf8_len: usize,
) -> usize {
    count_byte(raw_slice(utf8_ptr, utf8_len), b'\n')
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_editor_split_lines(
    utf8_ptr: *const u8,
    utf8_len: usize,
) -> SkiaRsEditorLineRanges {
    let bytes = raw_slice(utf8_ptr, utf8_len);
    let mut ranges: Vec<SkiaRsEditorLineRange> = split_lines_with_trailing_empty(bytes)
        .into_iter()
        .map(|(start, len)| SkiaRsEditorLineRange { start, len })
        .collect();
    if ranges.is_empty() {
        return SkiaRsEditorLineRanges {
            ptr: ptr::null_mut(),
            len: 0,
            cap: 0,
        };
    }
    let out = SkiaRsEditorLineRanges {
        ptr: ranges.as_mut_ptr(),
        len: ranges.len(),
        cap: ranges.capacity(),
    };
    std::mem::forget(ranges);
    out
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_editor_free_line_ranges(buf: SkiaRsEditorLineRanges) {
    if !buf.ptr.is_null() && buf.cap > 0 {
        drop(Vec::from_raw_parts(buf.ptr, buf.len, buf.cap));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_editor_move(
    lines_ptr: *const SkiaRsEditorLineView,
    lines_len: usize,
    movement: i32,
    pos: SkiaRsEditorTextPosition,
) -> SkiaRsEditorTextPosition {
    let raw_lines = raw_slice(lines_ptr, lines_len);
    let mut rect_storage = Vec::new();
    let views = build_line_views(raw_lines, &mut rect_storage);
    let mv = Movement::from_i32(movement).unwrap_or(Movement::Nowhere);
    move_position(&views, mv, pos.into()).into()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_editor_get_position(
    lines_ptr: *const SkiaRsEditorLineView,
    lines_len: usize,
    width: i32,
    xy: SkiaRsEditorIPoint,
) -> SkiaRsEditorTextPosition {
    let raw_lines = raw_slice(lines_ptr, lines_len);
    let mut rect_storage = Vec::new();
    let views = build_line_views(raw_lines, &mut rect_storage);
    get_position(&views, width, xy.into()).into()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_editor_get_location(
    lines_ptr: *const SkiaRsEditorLineView,
    lines_len: usize,
    cursor: SkiaRsEditorTextPosition,
) -> SkiaRsEditorRect {
    let raw_lines = raw_slice(lines_ptr, lines_len);
    let mut rect_storage = Vec::new();
    let views = build_line_views(raw_lines, &mut rect_storage);
    get_location(&views, cursor.into()).into()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_editor_copy(
    lines_ptr: *const SkiaRsEditorLineView,
    lines_len: usize,
    pos1: SkiaRsEditorTextPosition,
    pos2: SkiaRsEditorTextPosition,
    dst_ptr: *mut u8,
) -> usize {
    let raw_lines = raw_slice(lines_ptr, lines_len);
    let mut rect_storage = Vec::new();
    let views = build_line_views(raw_lines, &mut rect_storage);
    let p1: TextPosition = pos1.into();
    let p2: TextPosition = pos2.into();
    let needed = copy_range(&views, p1, p2, None);
    if !dst_ptr.is_null() && needed > 0 {
        let dst = slice::from_raw_parts_mut(dst_ptr, needed);
        copy_range(&views, p1, p2, Some(dst))
    } else {
        needed
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_editor_plan_remove(
    lines_ptr: *const SkiaRsEditorLineView,
    lines_len: usize,
    pos1: SkiaRsEditorTextPosition,
    pos2: SkiaRsEditorTextPosition,
) -> SkiaRsEditorRemovePlan {
    let raw_lines = raw_slice(lines_ptr, lines_len);
    let mut rect_storage = Vec::new();
    let views = build_line_views(raw_lines, &mut rect_storage);
    match plan_remove(&views, pos1.into(), pos2.into()) {
        RemovePlan::NoOp { result_pos } => SkiaRsEditorRemovePlan {
            kind: 0,
            start_paragraph: 0,
            start_byte: 0,
            end_paragraph: 0,
            end_byte_or_len: 0,
            result_pos: result_pos.into(),
        },
        RemovePlan::SingleLine {
            paragraph_index,
            offset,
            length,
            result_pos,
        } => SkiaRsEditorRemovePlan {
            kind: 1,
            start_paragraph: paragraph_index,
            start_byte: offset,
            end_paragraph: paragraph_index,
            end_byte_or_len: length,
            result_pos: result_pos.into(),
        },
        RemovePlan::MultiLine {
            start_paragraph,
            start_byte,
            end_paragraph,
            end_byte,
            result_pos,
        } => SkiaRsEditorRemovePlan {
            kind: 2,
            start_paragraph,
            start_byte,
            end_paragraph,
            end_byte_or_len: end_byte,
            result_pos: result_pos.into(),
        },
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_editor_selection_rects(
    lines_ptr: *const SkiaRsEditorLineView,
    lines_len: usize,
    sel_begin: SkiaRsEditorTextPosition,
    sel_end: SkiaRsEditorTextPosition,
) -> SkiaRsEditorRects {
    let raw_lines = raw_slice(lines_ptr, lines_len);
    let mut rect_storage = Vec::new();
    let views = build_line_views(raw_lines, &mut rect_storage);
    let mut rects: Vec<SkiaRsEditorRect> = selection_rects(&views, sel_begin.into(), sel_end.into())
        .into_iter()
        .map(SkiaRsEditorRect::from)
        .collect();
    if rects.is_empty() {
        return SkiaRsEditorRects {
            ptr: ptr::null_mut(),
            len: 0,
            cap: 0,
        };
    }
    let out = SkiaRsEditorRects {
        ptr: rects.as_mut_ptr(),
        len: rects.len(),
        cap: rects.capacity(),
    };
    std::mem::forget(rects);
    out
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_editor_free_rects(buf: SkiaRsEditorRects) {
    if !buf.ptr.is_null() && buf.cap > 0 {
        drop(Vec::from_raw_parts(buf.ptr, buf.len, buf.cap));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_editor_compute_line_origins(
    heights_ptr: *const i32,
    heights_len: usize,
    out_origins_ptr: *mut SkiaRsEditorIPoint,
) -> i32 {
    let heights = raw_slice(heights_ptr, heights_len);
    let (origins, total_height) = compute_line_origins(heights);
    if !out_origins_ptr.is_null() && !origins.is_empty() {
        let out = slice::from_raw_parts_mut(out_origins_ptr, origins.len());
        for (dst, src) in out.iter_mut().zip(origins.into_iter()) {
            *dst = src.into();
        }
    }
    total_height
}
