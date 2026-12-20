//! FFI exports for Layer 2.2 (`skia-rs-path`):
//!   SkPath, SkPathBuilder, SkPathData, SkPathDump, SkPathIter, SkPathRaw, SkPathRawShapes,
//!   SkPathPriv, SkPath_interpolate, SkPath_serial, SkContourMeasure, SkPathMeasure,
//!   SkStroke, SkStrokeRec, SkStrokerPriv, SkPathUtils, SkDashPath, SkParsePath.

use skia_rs_geometry::{Matrix, Point, RRect, Rect, SkiaRsPoint};
#[cfg(target_arch = "x86_64")]
use skia_rs_path::simd_avx2;
use skia_rs_path::{
    analysis,
    builder::{self, PathBuilder},
    dash,
    iter::{self, PathIterRec},
    measure::{self, ContourMeasure, ContourMeasureIter, ContourSegment},
    parse::{self, PathEncoding},
    serial_dump::{self, RRectSerialInfo, ReadPathResult},
    shapes,
    stroke::{self, Stroke, StrokeRec},
    types::{
        self, AddPathMode, ArcSize, ArcType, Cap, Convexity, Direction, FillType, FirstDirection,
        Join, PathDataBuf, PathIsAType, PathRaw, Verb,
    },
};

#[cfg(target_arch = "x86_64")]
#[inline]
fn has_avx2() -> bool {
    std::is_x86_feature_detected!("avx2")
}

#[inline]
unsafe fn slice_from_raw<'a, T>(ptr: *const T, len: usize) -> &'a [T] {
    if len == 0 || ptr.is_null() { &[] } else { core::slice::from_raw_parts(ptr, len) }
}

#[inline]
unsafe fn slice_from_raw_mut<'a, T>(ptr: *mut T, len: usize) -> &'a mut [T] {
    if len == 0 || ptr.is_null() { &mut [] } else { core::slice::from_raw_parts_mut(ptr, len) }
}

#[inline]
unsafe fn pts_from_raw<'a>(ptr: *const SkiaRsPoint, len: usize) -> &'a [Point] {
    slice_from_raw(ptr as *const Point, len)
}

#[inline]
unsafe fn verbs_from_raw<'a>(ptr: *const u8, len: usize) -> Option<&'a [Verb]> {
    let raw = slice_from_raw(ptr, len);
    #[cfg(target_arch = "x86_64")]
    let all_ok = if len >= 32 && has_avx2() {
        simd_avx2::all_verbs_valid_avx2(raw)
    } else {
        raw.iter().all(|&b| b <= 5)
    };
    #[cfg(not(target_arch = "x86_64"))]
    let all_ok = raw.iter().all(|&b| b <= 5);
    if all_ok {
        Some(if raw.is_empty() { &[] } else { core::slice::from_raw_parts(ptr as *const Verb, len) })
    } else {
        None
    }
}

#[repr(C)]
pub struct FfiPathRaw {
    pub pts: *const SkiaRsPoint,
    pub pt_count: usize,
    pub vbs: *const u8,
    pub vb_count: usize,
    pub conics: *const f32,
    pub conic_count: usize,
    pub bounds: Rect,
    pub fill_type: u8,
    pub convexity: u8,
    pub segment_mask: u8,
    pub _pad: u8,
}

#[repr(C)]
pub struct FfiPathBuilder {
    pub pts: *const SkiaRsPoint,
    pub pt_count: usize,
    pub vbs: *const u8,
    pub vb_count: usize,
    pub conics: *const f32,
    pub conic_count: usize,
    pub fill_type: u8,
    pub convexity: u8,
    pub segment_mask: u8,
    pub is_a_type: u8,
    pub is_a_dir: u8,
    pub is_a_start_index: u8,
    pub is_volatile: bool,
    pub _pad: u8,
    pub last_move_index: i32,
}

#[repr(C)]
pub struct FfiRRect {
    pub rect: Rect,
    pub radii: [SkiaRsPoint; 4],
    pub rtype: i32,
}

impl From<RRect> for FfiRRect {
    #[inline]
    fn from(r: RRect) -> Self {
        Self {
            rect: r.rect,
            radii: [r.radii[0].into(), r.radii[1].into(), r.radii[2].into(), r.radii[3].into()],
            rtype: r.rtype,
        }
    }
}

#[inline]
unsafe fn raw_from_ffi<'a>(r: &FfiPathRaw) -> Option<PathRaw<'a>> {
    Some(PathRaw {
        points: pts_from_raw(r.pts, r.pt_count),
        verbs: verbs_from_raw(r.vbs, r.vb_count)?,
        conics: slice_from_raw(r.conics, r.conic_count),
        bounds: r.bounds,
        fill_type: FillType::from_u8(r.fill_type).unwrap_or(FillType::Winding),
        convexity: Convexity::from_u8(r.convexity).unwrap_or(Convexity::Unknown),
        segment_mask: r.segment_mask,
    })
}

#[inline]
unsafe fn builder_from_ffi(b: &FfiPathBuilder) -> PathBuilder {
    PathBuilder::from_buf(PathDataBuf {
        points: pts_from_raw(b.pts, b.pt_count).to_vec(),
        verbs: verbs_from_raw(b.vbs, b.vb_count).unwrap_or(&[]).to_vec(),
        conics: slice_from_raw(b.conics, b.conic_count).to_vec(),
        fill_type: FillType::from_u8(b.fill_type).unwrap_or(FillType::Winding),
        convexity: Convexity::from_u8(b.convexity).unwrap_or(Convexity::Unknown),
        segment_mask: b.segment_mask,
        last_move_index: b.last_move_index,
        is_a_type: PathIsAType::from_u8(b.is_a_type).unwrap_or(PathIsAType::General),
        is_a_dir: Direction::from_u8(b.is_a_dir).unwrap_or(Direction::Cw),
        is_a_start_index: b.is_a_start_index,
        is_volatile: b.is_volatile,
    })
}

#[inline]
fn box_buf(buf: PathDataBuf) -> *mut PathDataBuf {
    Box::into_raw(Box::new(buf))
}

// ============================================================================
// Owned Buffer / String Handles
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_path_buf_points(
    buf: *const PathDataBuf,
    out_len: *mut usize,
) -> *const SkiaRsPoint {
    let b = &*buf;
    *out_len = b.points.len();
    b.points.as_ptr() as *const SkiaRsPoint
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_path_buf_verbs(
    buf: *const PathDataBuf,
    out_len: *mut usize,
) -> *const u8 {
    let b = &*buf;
    *out_len = b.verbs.len();
    b.verbs.as_ptr() as *const u8
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_path_buf_conics(
    buf: *const PathDataBuf,
    out_len: *mut usize,
) -> *const f32 {
    let b = &*buf;
    *out_len = b.conics.len();
    b.conics.as_ptr()
}

#[repr(C)]
pub struct PathBufMeta {
    pub fill_type: u8,
    pub convexity: u8,
    pub segment_mask: u8,
    pub is_a_type: u8,
    pub is_a_dir: u8,
    pub is_a_start_index: u8,
    pub is_volatile: bool,
    pub _pad: u8,
    pub last_move_index: i32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_path_buf_meta(buf: *const PathDataBuf) -> PathBufMeta {
    let b = &*buf;
    PathBufMeta {
        fill_type: b.fill_type as u8,
        convexity: b.convexity as u8,
        segment_mask: b.segment_mask,
        is_a_type: b.is_a_type as u8,
        is_a_dir: b.is_a_dir as u8,
        is_a_start_index: b.is_a_start_index,
        is_volatile: b.is_volatile,
        _pad: 0,
        last_move_index: b.last_move_index,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_path_buf_free(buf: *mut PathDataBuf) {
    if !buf.is_null() { drop(Box::from_raw(buf)); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_string_data(s: *const String, out_len: *mut usize) -> *const u8 {
    let st = &*s;
    *out_len = st.len();
    st.as_ptr()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_string_free(s: *mut String) {
    if !s.is_null() { drop(Box::from_raw(s)); }
}

// ============================================================================
// Types, Validation, Bounds, Segment Mask, Helpers
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_path_valid_data(
    pts: *const SkiaRsPoint, pt_count: usize,
    vbs: *const u8, vb_count: usize,
    conics: *const f32, conic_count: usize,
) -> bool {
    let Some(verbs) = verbs_from_raw(vbs, vb_count) else { return false; };
    types::valid_path_data(pts_from_raw(pts, pt_count), verbs, slice_from_raw(conics, conic_count))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_path_compute_segment_mask(vbs: *const u8, vb_count: usize) -> u8 {
    let Some(verbs) = verbs_from_raw(vbs, vb_count) else { return 0; };
    #[cfg(target_arch = "x86_64")]
    if vb_count >= 32 && has_avx2() {
        return simd_avx2::compute_segment_mask_avx2(verbs);
    }
    types::compute_segment_mask(verbs)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_path_trimmed_bounds(
    pts: *const SkiaRsPoint, pt_count: usize,
    vbs: *const u8, vb_count: usize,
    out_rect: *mut Rect,
) -> bool {
    let last_verb = if vb_count > 0 && !vbs.is_null() {
        let Some(v) = Verb::from_u8(*vbs.add(vb_count - 1)) else { return false; };
        Some(v)
    } else {
        None
    };
    let pts_slice = pts_from_raw(pts, pt_count);
    #[cfg(target_arch = "x86_64")]
    let bounds = if pt_count >= 4 && has_avx2() {
        simd_avx2::trimmed_bounds_last_verb_avx2(pts_slice, vb_count, last_verb)
    } else {
        let slice = if vb_count > 1 && last_verb == Some(Verb::Close) {
            pts_slice
        } else if vb_count > 1 && last_verb == Some(Verb::Move) {
            if pts_slice.is_empty() || !pts_slice.last().unwrap().is_finite() {
                return false;
            }
            &pts_slice[..pts_slice.len() - 1]
        } else {
            pts_slice
        };
        Rect::bounds(slice)
    };
    #[cfg(not(target_arch = "x86_64"))]
    let bounds = {
        let slice = if vb_count > 1 && last_verb == Some(Verb::Close) {
            pts_slice
        } else if vb_count > 1 && last_verb == Some(Verb::Move) {
            if pts_slice.is_empty() || !pts_slice.last().unwrap().is_finite() {
                return false;
            }
            &pts_slice[..pts_slice.len() - 1]
        } else {
            pts_slice
        };
        Rect::bounds(slice)
    };
    match bounds {
        Some(r) => { *out_rect = r; true }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_path_points_is_finite(
    pts: *const SkiaRsPoint, pt_count: usize,
) -> bool {
    let slice = pts_from_raw(pts, pt_count);
    #[cfg(target_arch = "x86_64")]
    if pt_count >= 4 && has_avx2() {
        return simd_avx2::points_is_finite_avx2(slice);
    }
    slice.iter().all(|p| p.is_finite())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_path_find_last_move_to_index(
    vbs: *const u8, vb_count: usize, pt_count: usize,
) -> i32 {
    verbs_from_raw(vbs, vb_count).map_or(-1, |v| types::find_last_move_to_index(v, pt_count))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_path_is_axis_aligned(pts: *const SkiaRsPoint, pt_count: usize) -> bool {
    let slice = pts_from_raw(pts, pt_count);
    #[cfg(target_arch = "x86_64")]
    if pt_count > 4 && has_avx2() {
        return simd_avx2::is_axis_aligned_avx2(slice);
    }
    types::is_axis_aligned(slice)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_path_is_line_degenerate(p1: SkiaRsPoint, p2: SkiaRsPoint, exact: bool) -> bool {
    types::is_line_degenerate(p1.into(), p2.into(), exact)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_path_is_quad_degenerate(
    p1: SkiaRsPoint, p2: SkiaRsPoint, p3: SkiaRsPoint, exact: bool,
) -> bool {
    types::is_quad_degenerate(p1.into(), p2.into(), p3.into(), exact)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_path_is_cubic_degenerate(
    p1: SkiaRsPoint, p2: SkiaRsPoint, p3: SkiaRsPoint, p4: SkiaRsPoint, exact: bool,
) -> bool {
    types::is_cubic_degenerate(p1.into(), p2.into(), p3.into(), p4.into(), exact)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_path_is_zero_length_since_point(
    pts: *const SkiaRsPoint, pt_count: usize, start_pt_index: usize,
) -> bool {
    let slice = pts_from_raw(pts, pt_count);
    if start_pt_index >= slice.len() {
        return true;
    }
    let tail = &slice[start_pt_index..];
    #[cfg(target_arch = "x86_64")]
    if tail.len() > 4 && has_avx2() {
        return simd_avx2::all_points_eq_avx2(tail);
    }
    types::all_points_eq(tail)
}

// ============================================================================
// Iterators
// ============================================================================

#[repr(C)]
pub struct FfiPathIterStep {
    pub has_rec: bool,
    pub verb: u8,
    pub is_close_storage: bool,
    pub pt_len: u8,
    pub pt_offset: usize,
    pub conic_weight: f32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_path_iter_step(
    pts: *const SkiaRsPoint, pt_count: usize,
    vbs: *const u8, vb_count: usize,
    conics: *const f32, conic_count: usize,
    p_index: *mut usize, v_index: *mut usize, c_index: *mut usize,
    close_storage: *mut SkiaRsPoint,
) -> FfiPathIterStep {
    if *v_index >= vb_count || vbs.is_null() {
        return FfiPathIterStep {
            has_rec: false,
            verb: 0,
            is_close_storage: false,
            pt_len: 0,
            pt_offset: 0,
            conic_weight: -1.0,
        };
    }
    match iter::path_iter_step_u8(
        pts_from_raw(pts, pt_count),
        core::slice::from_raw_parts(vbs, vb_count),
        slice_from_raw(conics, conic_count),
        &mut *p_index,
        &mut *v_index,
        &mut *c_index,
        &mut *(close_storage as *mut [Point; 2]),
    ) {
        Some((verb, start, pt_len, w)) => {
            let is_close_storage = start == usize::MAX;
            let pt_offset = if is_close_storage { usize::from(verb == Verb::Move) } else { start };
            FfiPathIterStep { has_rec: true, verb: verb as u8, is_close_storage, pt_len: pt_len as u8, pt_offset, conic_weight: w }
        }
        None => FfiPathIterStep { has_rec: false, verb: 0, is_close_storage: false, pt_len: 0, pt_offset: 0, conic_weight: -1.0 },
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_contour_iter_next_counts(
    vbs: *const u8, vb_count: usize,
    out_npts: *mut usize, out_nvbs: *mut usize, out_nws: *mut usize,
) -> bool {
    match iter::next_contour_counts_u8(slice_from_raw(vbs, vb_count)) {
        Some((p, v, w)) => { *out_npts = p; *out_nvbs = v; *out_nws = w; true }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_legacy_iter_is_closed_contour(
    vbs: *const u8, vb_count: usize, force_close: bool,
) -> bool {
    iter::legacy_iter_is_closed_contour_u8(slice_from_raw(vbs, vb_count), force_close)
}

// ============================================================================
// Shapes
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_shape_fill_rect_points(
    r: Rect, dir: u8, index: u32, out_pts: *mut SkiaRsPoint,
) {
    *(out_pts as *mut [Point; 4]) = shapes::fill_rect_points(r, Direction::from_u8(dir).unwrap_or(Direction::Cw), index);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_shape_fill_oval_points(
    r: Rect, dir: u8, index: u32, out_pts: *mut SkiaRsPoint,
) {
    *(out_pts as *mut [Point; 9]) = shapes::fill_oval_points(r, Direction::from_u8(dir).unwrap_or(Direction::Cw), index);
}

#[repr(C)]
pub struct FfiRRectShapeResult {
    pub kind: u8,
    pub point_count: u8,
    pub convexity: u8,
    pub segment_mask: u8,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_shape_build_rrect(
    rrect: *const RRect, dir: u8, index: u32, out_pts: *mut SkiaRsPoint,
) -> FfiRRectShapeResult {
    let data = shapes::build_rrect_shape(&*rrect, Direction::from_u8(dir).unwrap_or(Direction::Cw), index);
    slice_from_raw_mut(out_pts as *mut Point, data.point_count)
        .copy_from_slice(&data.storage[..data.point_count]);
    let kind = match data.kind {
        shapes::RRectShapeKind::Rect => 0,
        shapes::RRectShapeKind::Oval => 1,
        shapes::RRectShapeKind::RRectLineStart => 2,
        shapes::RRectShapeKind::RRectConicStart => 3,
    };
    FfiRRectShapeResult {
        kind,
        point_count: data.point_count as u8,
        convexity: data.convexity as u8,
        segment_mask: data.segment_mask,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_shape_tri_to_convexity(pts: *const SkiaRsPoint) -> u8 {
    shapes::tri_to_convexity(&*(pts as *const [Point; 3])) as u8
}

#[repr(C)]
pub struct FfiRectContour {
    pub found: bool,
    pub is_closed: bool,
    pub direction: u8,
    pub _pad: u8,
    pub rect: Rect,
    pub points_consumed: usize,
    pub verbs_consumed: usize,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_path_is_rect_contour(
    pts: *const SkiaRsPoint, pt_count: usize,
    vbs: *const u8, vb_count: usize,
    segment_mask: u32, allow_partial: bool,
) -> FfiRectContour {
    let empty = FfiRectContour { found: false, is_closed: false, direction: 0, _pad: 0, rect: Rect::EMPTY, points_consumed: 0, verbs_consumed: 0 };
    let Some(verbs) = verbs_from_raw(vbs, vb_count) else { return empty; };
    match shapes::is_rect_contour(pts_from_raw(pts, pt_count), verbs, segment_mask, allow_partial) {
        Some(rc) => FfiRectContour {
            found: true, is_closed: rc.is_closed, direction: rc.direction as u8, _pad: 0,
            rect: rc.rect, points_consumed: rc.points_consumed, verbs_consumed: rc.verbs_consumed,
        },
        None => empty,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_path_is_nested_fill_rects(
    raw_in: *const FfiPathRaw, out_rects: *mut Rect, out_dirs: *mut u8,
) -> bool {
    let Some(raw) = raw_from_ffi(&*raw_in) else { return false; };
    match shapes::is_nested_fill_rects(&raw) {
        Some((rects, dirs)) => {
            if !out_rects.is_null() {
                let r = slice_from_raw_mut(out_rects, 2);
                r[0] = rects[0];
                r[1] = rects[1];
            }
            if !out_dirs.is_null() {
                let d = slice_from_raw_mut(out_dirs, 2);
                d[0] = dirs[0] as u8;
                d[1] = dirs[1] as u8;
            }
            true
        }
        None => false,
    }
}

#[repr(C)]
pub struct FfiPathRectInfo {
    pub found: bool,
    pub direction: u8,
    pub start_index: u8,
    pub _pad: u8,
    pub rect: Rect,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_path_is_simple_rect(
    pts: *const SkiaRsPoint, pt_count: usize,
    vbs: *const u8, vb_count: usize,
    conics: *const f32, conic_count: usize,
    segment_mask: u32, is_finite: bool, is_simple_fill: bool,
) -> FfiPathRectInfo {
    let empty = FfiPathRectInfo { found: false, direction: 0, start_index: 0, _pad: 0, rect: Rect::EMPTY };
    let Some(verbs) = verbs_from_raw(vbs, vb_count) else { return empty; };
    match shapes::is_simple_rect(pts_from_raw(pts, pt_count), verbs, slice_from_raw(conics, conic_count), segment_mask, is_finite, is_simple_fill) {
        Some(info) => FfiPathRectInfo { found: true, direction: info.direction as u8, start_index: info.start_index, _pad: 0, rect: info.rect },
        None => empty,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_path_transform_dir_and_start(
    matrix: *const Matrix, is_rrect: bool, dir: u8, start: u32,
    out_dir: *mut u8, out_start: *mut u32,
) {
    let (d, s) = shapes::transform_dir_and_start(&*matrix, is_rrect, Direction::from_u8(dir).unwrap_or(Direction::Cw), start);
    *out_dir = d as u8;
    *out_start = s;
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_path_deduce_rrect_from_contour(
    bounds: Rect, pts: *const SkiaRsPoint, pt_count: usize,
    vbs: *const u8, vb_count: usize, out_rrect: *mut RRect,
) {
    *out_rrect = shapes::deduce_rrect_from_contour(bounds, pts_from_raw(pts, pt_count), verbs_from_raw(vbs, vb_count).unwrap_or(&[]));
}

// ============================================================================
// Analysis
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_path_compute_convexity(
    pts: *const SkiaRsPoint, pt_count: usize,
    vbs: *const u8, vb_count: usize,
    conics: *const f32, conic_count: usize,
) -> u8 {
    let Some(verbs) = verbs_from_raw(vbs, vb_count) else { return Convexity::Concave as u8; };
    let pts_s = pts_from_raw(pts, pt_count);
    let conics_s = slice_from_raw(conics, conic_count);
    #[cfg(target_arch = "x86_64")]
    if pt_count >= 8 && has_avx2() {
        return simd_avx2::compute_convexity_avx2(pts_s, verbs, conics_s) as u8;
    }
    analysis::compute_convexity(pts_s, verbs, conics_s) as u8
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_path_transform_convexity(
    matrix: *const Matrix, pts: *const SkiaRsPoint, pt_count: usize, convexity: u8,
) -> u8 {
    analysis::transform_convexity(&*matrix, pts_from_raw(pts, pt_count), Convexity::from_u8(convexity).unwrap_or(Convexity::Unknown)) as u8
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_path_compute_first_direction(raw_in: *const FfiPathRaw) -> u8 {
    let Some(raw) = raw_from_ffi(&*raw_in) else { return FirstDirection::Unknown as u8; };
    #[cfg(target_arch = "x86_64")]
    if raw.points.len() >= 8 && has_avx2() {
        return simd_avx2::compute_first_direction_avx2(&raw) as u8;
    }
    analysis::compute_first_direction(&raw) as u8
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_path_compute_tight_bounds(
    pts: *const SkiaRsPoint, pt_count: usize,
    vbs: *const u8, vb_count: usize,
    conics: *const f32, conic_count: usize,
) -> Rect {
    let Some(verbs) = verbs_from_raw(vbs, vb_count) else { return Rect::EMPTY; };
    let pts_s = pts_from_raw(pts, pt_count);
    let conics_s = slice_from_raw(conics, conic_count);
    #[cfg(target_arch = "x86_64")]
    if pt_count >= 4 && has_avx2() {
        return simd_avx2::compute_tight_bounds_avx2(pts_s, verbs, conics_s);
    }
    analysis::compute_tight_bounds(pts_s, verbs, conics_s)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_path_contains(raw_in: *const FfiPathRaw, p: SkiaRsPoint) -> bool {
    raw_from_ffi(&*raw_in).is_some_and(|r| analysis::contains(&r, p.into()))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_path_conservatively_contains_rect(
    pts: *const SkiaRsPoint, pt_count: usize,
    vbs: *const u8, vb_count: usize,
    conics: *const f32, conic_count: usize,
    convexity: u8, is_finite: bool, rect: Rect,
) -> bool {
    let Some(verbs) = verbs_from_raw(vbs, vb_count) else { return false; };
    analysis::conservatively_contains_rect(
        pts_from_raw(pts, pt_count), verbs, slice_from_raw(conics, conic_count),
        Convexity::from_u8(convexity).unwrap_or(Convexity::Unknown), is_finite, rect,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_path_perspective_clip(
    raw_in: *const FfiPathRaw, matrix: *const Matrix,
) -> *mut PathDataBuf {
    let Some(raw) = raw_from_ffi(&*raw_in) else { return core::ptr::null_mut(); };
    analysis::perspective_clip(&raw, &*matrix).map_or(core::ptr::null_mut(), box_buf)
}

// ============================================================================
// Builder Operations
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_path_draw_arc_is_convex(
    sweep_angle: f32, arc_type: u8, is_fill_no_path_effect: bool,
) -> bool {
    builder::draw_arc_is_convex(sweep_angle, if arc_type == 1 { ArcType::Wedge } else { ArcType::Arc }, is_fill_no_path_effect)
}

#[no_mangle]
pub extern "C" fn skia_rs_path_create_draw_arc(
    oval: Rect, start_angle: f32, sweep_angle: f32, arc_type: u8, is_fill_no_path_effect: bool,
) -> *mut PathDataBuf {
    box_buf(builder::create_draw_arc_path(
        oval, start_angle, sweep_angle,
        if arc_type == 1 { ArcType::Wedge } else { ArcType::Arc }, is_fill_no_path_effect,
    ))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_path_can_interpolate(
    from_pts_len: usize, from_vbs: *const u8, from_vb_len: usize, from_conics: *const f32, from_conic_len: usize,
    to_pts_len: usize, to_vbs: *const u8, to_vb_len: usize, to_conics: *const f32, to_conic_len: usize,
) -> bool {
    let (Some(fv), Some(tv)) = (verbs_from_raw(from_vbs, from_vb_len), verbs_from_raw(to_vbs, to_vb_len)) else {
        return false;
    };
    builder::can_interpolate(from_pts_len, fv, slice_from_raw(from_conics, from_conic_len), to_pts_len, tv, slice_from_raw(to_conics, to_conic_len))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_path_interpolate_points(
    from_pts: *const SkiaRsPoint, to_pts: *const SkiaRsPoint, count: usize, t: f32, out_pts: *mut SkiaRsPoint,
) {
    let from_s = pts_from_raw(from_pts, count);
    let to_s = pts_from_raw(to_pts, count);
    let out_s = slice_from_raw_mut(out_pts as *mut Point, count);
    #[cfg(target_arch = "x86_64")]
    if count >= 4 && has_avx2() {
        simd_avx2::interpolate_points_into_avx2(from_s, to_s, t, out_s);
        return;
    }
    builder::interpolate_points_into(from_s, to_s, t, out_s);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_path_transform_non_persp(
    matrix: *const Matrix,
    pts: *mut SkiaRsPoint,
    pt_count: usize,
    is_a_type: *mut u8,
    is_a_dir: *mut u8,
    is_a_start_index: *mut u8,
    convexity: *mut u8,
) {
    let pts_s = slice_from_raw_mut(pts as *mut Point, pt_count);
    let mut ty = PathIsAType::from_u8(*is_a_type).unwrap_or(PathIsAType::General);
    let mut dir = Direction::from_u8(*is_a_dir).unwrap_or(Direction::Cw);
    let mut start = *is_a_start_index;
    let mut conv = Convexity::from_u8(*convexity).unwrap_or(Convexity::Unknown);
    #[cfg(target_arch = "x86_64")]
    if pt_count >= 4 && has_avx2() {
        simd_avx2::transform_non_persp_in_place_avx2(
            &*matrix, pts_s, &mut ty, &mut dir, &mut start, &mut conv,
        );
    } else {
        builder::transform_non_persp_in_place(
            &*matrix, pts_s, &mut ty, &mut dir, &mut start, &mut conv,
        );
    }
    #[cfg(not(target_arch = "x86_64"))]
    builder::transform_non_persp_in_place(
        &*matrix, pts_s, &mut ty, &mut dir, &mut start, &mut conv,
    );
    *is_a_type = ty as u8;
    *is_a_dir = dir as u8;
    *is_a_start_index = start;
    *convexity = conv as u8;
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_builder_arc_to_oval(
    b: *const FfiPathBuilder, oval: Rect, start_angle: f32, sweep_angle: f32, force_move_to: bool,
) -> *mut PathDataBuf {
    let mut pb = builder_from_ffi(&*b);
    pb.arc_to_oval(oval, start_angle, sweep_angle, force_move_to);
    box_buf(pb.into_buf())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_builder_add_arc(
    b: *const FfiPathBuilder, oval: Rect, start_angle: f32, sweep_angle: f32,
) -> *mut PathDataBuf {
    let mut pb = builder_from_ffi(&*b);
    pb.add_arc(oval, start_angle, sweep_angle);
    box_buf(pb.into_buf())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_builder_arc_to_tangent(
    b: *const FfiPathBuilder, p1: SkiaRsPoint, p2: SkiaRsPoint, radius: f32,
) -> *mut PathDataBuf {
    let mut pb = builder_from_ffi(&*b);
    pb.arc_to_tangent(p1.into(), p2.into(), radius);
    box_buf(pb.into_buf())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_builder_arc_to_svg(
    b: *const FfiPathBuilder, rad: SkiaRsPoint, angle: f32, arc_large: u8, sweep: u8, end_pt: SkiaRsPoint,
) -> *mut PathDataBuf {
    let mut pb = builder_from_ffi(&*b);
    pb.arc_to_svg(
        rad.into(), angle,
        if arc_large != 0 { ArcSize::Large } else { ArcSize::Small },
        Direction::from_u8(sweep).unwrap_or(Direction::Cw), end_pt.into(),
    );
    box_buf(pb.into_buf())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_builder_transform(
    b: *const FfiPathBuilder, matrix: *const Matrix,
) -> *mut PathDataBuf {
    let mut pb = builder_from_ffi(&*b);
    pb.transform(&*matrix);
    box_buf(pb.into_buf())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_builder_reverse_path_to(
    b: *const FfiPathBuilder,
    src_pts: *const SkiaRsPoint, src_pt_count: usize,
    src_vbs: *const u8, src_vb_count: usize,
    src_conics: *const f32, src_conic_count: usize,
) -> *mut PathDataBuf {
    let mut pb = builder_from_ffi(&*b);
    pb.reverse_path_to(pts_from_raw(src_pts, src_pt_count), verbs_from_raw(src_vbs, src_vb_count).unwrap_or(&[]), slice_from_raw(src_conics, src_conic_count));
    box_buf(pb.into_buf())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_builder_reverse_add_path(
    b: *const FfiPathBuilder,
    src_pts: *const SkiaRsPoint, src_pt_count: usize,
    src_vbs: *const u8, src_vb_count: usize,
    src_conics: *const f32, src_conic_count: usize,
) -> *mut PathDataBuf {
    let mut pb = builder_from_ffi(&*b);
    pb.reverse_add_path(pts_from_raw(src_pts, src_pt_count), verbs_from_raw(src_vbs, src_vb_count).unwrap_or(&[]), slice_from_raw(src_conics, src_conic_count));
    box_buf(pb.into_buf())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_builder_add_path(
    b: *const FfiPathBuilder,
    src_pts: *const SkiaRsPoint, src_pt_count: usize,
    src_vbs: *const u8, src_vb_count: usize,
    src_conics: *const f32, src_conic_count: usize,
    src_seg_mask: u8, src_is_finite: bool,
    src_is_a_type: u8, src_is_a_dir: u8, src_is_a_start: u8,
    src_convexity: u8, src_is_volatile: bool,
    matrix: *const Matrix, mode: u8,
) -> *mut PathDataBuf {
    let mut pb = builder_from_ffi(&*b);
    pb.add_path(
        pts_from_raw(src_pts, src_pt_count),
        verbs_from_raw(src_vbs, src_vb_count).unwrap_or(&[]),
        slice_from_raw(src_conics, src_conic_count),
        src_seg_mask, src_is_finite,
        (
            PathIsAType::from_u8(src_is_a_type).unwrap_or(PathIsAType::General),
            Direction::from_u8(src_is_a_dir).unwrap_or(Direction::Cw),
            src_is_a_start,
        ),
        Convexity::from_u8(src_convexity).unwrap_or(Convexity::Unknown),
        src_is_volatile, &*matrix,
        if mode == 1 { AddPathMode::Extend } else { AddPathMode::Append },
    );
    box_buf(pb.into_buf())
}

// ============================================================================
// Serialization & Dump
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_path_write_to_memory_as_rrect(
    fill_type: u8, has_rrect: bool, rrect: *const RRect, direction: u8, start_index: u32,
    dst: *mut u8, dst_cap: usize,
) -> usize {
    if !has_rrect || rrect.is_null() { return 0; }
    let info = RRectSerialInfo { rrect: *rrect, direction: Direction::from_u8(direction).unwrap_or(Direction::Cw), start_index };
    let ft = FillType::from_u8(fill_type).unwrap_or(FillType::Winding);
    let out = (!dst.is_null()).then(|| slice_from_raw_mut(dst, dst_cap));
    serial_dump::write_to_memory_as_rrect(ft, Some(&info), out)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_path_write_to_memory(
    fill_type: u8,
    pts: *const SkiaRsPoint, pt_count: usize,
    vbs: *const u8, vb_count: usize,
    conics: *const f32, conic_count: usize,
    has_rrect: bool, rrect: *const RRect, rrect_dir: u8, rrect_start: u32,
    dst: *mut u8, dst_cap: usize,
) -> usize {
    let ft = FillType::from_u8(fill_type).unwrap_or(FillType::Winding);
    let rr_info = (has_rrect && !rrect.is_null()).then(|| RRectSerialInfo {
        rrect: *rrect, direction: Direction::from_u8(rrect_dir).unwrap_or(Direction::Cw), start_index: rrect_start,
    });
    let out = (!dst.is_null()).then(|| slice_from_raw_mut(dst, dst_cap));
    serial_dump::write_to_memory(ft, pts_from_raw(pts, pt_count), verbs_from_raw(vbs, vb_count).unwrap_or(&[]), slice_from_raw(conics, conic_count), rr_info.as_ref(), out)
}

#[repr(C)]
pub struct FfiReadPathResult {
    pub kind: u8,
    pub fill_type: u8,
    pub rrect_dir: u8,
    pub _pad: u8,
    pub rrect_start: u32,
    pub bytes_read: usize,
    pub rrect: FfiRRect,
    pub general_buf: *mut PathDataBuf,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_path_read_from_memory(src: *const u8, len: usize) -> FfiReadPathResult {
    let empty_rr = RRect::make_empty().into();
    match serial_dump::read_from_memory(slice_from_raw(src, len)) {
        Some(ReadPathResult::General { buf, bytes_read }) => FfiReadPathResult {
            kind: 1, fill_type: buf.fill_type as u8, rrect_dir: 0, _pad: 0, rrect_start: 0,
            bytes_read, rrect: empty_rr, general_buf: box_buf(buf),
        },
        Some(ReadPathResult::RRect { rrect, direction, start_index, fill_type, bytes_read }) => FfiReadPathResult {
            kind: 2, fill_type: fill_type as u8, rrect_dir: direction as u8, _pad: 0,
            rrect_start: start_index, bytes_read, rrect: rrect.into(), general_buf: core::ptr::null_mut(),
        },
        None => FfiReadPathResult {
            kind: 0, fill_type: 0, rrect_dir: 0, _pad: 0, rrect_start: 0,
            bytes_read: 0, rrect: empty_rr, general_buf: core::ptr::null_mut(),
        },
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_path_dump_to_string(
    fill_type: u8,
    pts: *const SkiaRsPoint, pt_count: usize,
    vbs: *const u8, vb_count: usize,
    conics: *const f32, conic_count: usize,
    dump_as_hex: bool, is_builder: bool,
) -> *mut String {
    let ft = FillType::from_u8(fill_type).unwrap_or(FillType::Winding);
    let (p, v, c) = (pts_from_raw(pts, pt_count), verbs_from_raw(vbs, vb_count).unwrap_or(&[]), slice_from_raw(conics, conic_count));
    let s = if is_builder {
        serial_dump::dump_builder_to_string(ft, p, v, c, dump_as_hex)
    } else {
        serial_dump::dump_path_to_string(ft, p, v, c, dump_as_hex)
    };
    Box::into_raw(Box::new(s))
}

// ============================================================================
// ContourMeasure / PathMeasure
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_contour_t_value_to_scalar(t: u32) -> f32 {
    measure::t_value_to_scalar(t)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_contour_iter_new(
    pts: *const SkiaRsPoint, pt_count: usize,
    vbs: *const u8, vb_count: usize,
    conics: *const f32, conic_count: usize,
    force_closed: bool, res_scale: f32,
) -> *mut ContourMeasureIter {
    let iter = ContourMeasureIter::from_slices(
        pts_from_raw(pts, pt_count), verbs_from_raw(vbs, vb_count).unwrap_or(&[]),
        slice_from_raw(conics, conic_count), force_closed, res_scale,
    );
    Box::into_raw(Box::new(iter))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_contour_iter_free(iter: *mut ContourMeasureIter) {
    if !iter.is_null() { drop(Box::from_raw(iter)); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_contour_iter_has_next(iter: *const ContourMeasureIter) -> bool {
    !iter.is_null() && (*iter).has_next_segments()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_contour_iter_next(iter: *mut ContourMeasureIter) -> *mut ContourMeasure {
    if iter.is_null() { return core::ptr::null_mut(); }
    (*iter).next_contour().map_or(core::ptr::null_mut(), |cm| Box::into_raw(Box::new(cm)))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_contour_measure_segments(
    cm: *const ContourMeasure, out_len: *mut usize,
) -> *const ContourSegment {
    let c = &*cm;
    *out_len = c.segments.len();
    c.segments.as_ptr()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_contour_measure_pts(
    cm: *const ContourMeasure, out_len: *mut usize,
) -> *const SkiaRsPoint {
    let c = &*cm;
    *out_len = c.pts.len();
    c.pts.as_ptr() as *const SkiaRsPoint
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_contour_measure_length(cm: *const ContourMeasure) -> f32 { (*cm).length() }
#[no_mangle]
pub unsafe extern "C" fn skia_rs_contour_measure_is_closed(cm: *const ContourMeasure) -> bool { (*cm).is_closed() }
#[no_mangle]
pub unsafe extern "C" fn skia_rs_contour_measure_free(cm: *mut ContourMeasure) {
    if !cm.is_null() { drop(Box::from_raw(cm)); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_contour_get_pos_tan(
    segs: *const ContourSegment, seg_count: usize,
    pts: *const SkiaRsPoint, pt_count: usize,
    length: f32, distance: f32,
    out_pos: *mut SkiaRsPoint, out_tan: *mut SkiaRsPoint,
) -> bool {
    measure::contour_get_pos_tan(
        slice_from_raw(segs, seg_count), pts_from_raw(pts, pt_count), length, distance,
        (out_pos as *mut Point).as_mut(), (out_tan as *mut Point).as_mut(),
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_contour_get_matrix(
    segs: *const ContourSegment, seg_count: usize,
    pts: *const SkiaRsPoint, pt_count: usize,
    length: f32, distance: f32, flags: u32, out_matrix: *mut Matrix,
) -> bool {
    match measure::contour_get_matrix(slice_from_raw(segs, seg_count), pts_from_raw(pts, pt_count), length, distance, flags) {
        Some(m) => { if !out_matrix.is_null() { *out_matrix = m; } true }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_contour_get_segment(
    segs: *const ContourSegment, seg_count: usize,
    pts: *const SkiaRsPoint, pt_count: usize,
    length: f32, start_d: f32, stop_d: f32, start_with_move_to: bool,
    dst: *const FfiPathBuilder,
) -> *mut PathDataBuf {
    let mut pb = builder_from_ffi(&*dst);
    if measure::contour_get_segment(slice_from_raw(segs, seg_count), pts_from_raw(pts, pt_count), length, start_d, stop_d, &mut pb, start_with_move_to) {
        box_buf(pb.into_buf())
    } else {
        core::ptr::null_mut()
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_contour_seg_to(
    pts: *const SkiaRsPoint, pt_count: usize, seg_type: u8, start_t: f32, stop_t: f32,
    dst: *const FfiPathBuilder,
) -> *mut PathDataBuf {
    let mut pb = builder_from_ffi(&*dst);
    measure::contour_measure_seg_to(pts_from_raw(pts, pt_count), seg_type, start_t, stop_t, &mut pb);
    box_buf(pb.into_buf())
}

// ============================================================================
// Stroke / StrokeRec / StrokerPriv
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_stroke_rec_inflation_radius(join: u8, miter_limit: f32, cap: u8, stroke_width: f32) -> f32 {
    StrokeRec::compute_inflation_radius(
        Join::from_u8(join).unwrap_or(Join::Miter), miter_limit,
        Cap::from_u8(cap).unwrap_or(Cap::Butt), stroke_width,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_stroke_path(
    width: f32, miter_limit: f32, res_scale: f32, cap: u8, join: u8, do_fill: bool,
    raw_in: *const FfiPathRaw,
) -> *mut PathDataBuf {
    let Some(raw) = raw_from_ffi(&*raw_in) else { return core::ptr::null_mut(); };
    let stroker = Stroke {
        width, miter_limit, res_scale,
        cap: Cap::from_u8(cap).unwrap_or(Cap::Butt), join: Join::from_u8(join).unwrap_or(Join::Miter), do_fill,
    };
    let mut dst = PathBuilder::new(FillType::Winding);
    stroker.stroke_path(&raw, &mut dst);
    box_buf(dst.into_buf())
}

#[no_mangle]
pub extern "C" fn skia_rs_stroke_rect(
    width: f32, miter_limit: f32, res_scale: f32, cap: u8, join: u8, do_fill: bool, rect: Rect, dir: u8,
) -> *mut PathDataBuf {
    let stroker = Stroke {
        width, miter_limit, res_scale,
        cap: Cap::from_u8(cap).unwrap_or(Cap::Butt), join: Join::from_u8(join).unwrap_or(Join::Miter), do_fill,
    };
    let mut dst = PathBuilder::new(FillType::Winding);
    stroker.stroke_rect(rect, &mut dst, Direction::from_u8(dir).unwrap_or(Direction::Cw));
    box_buf(dst.into_buf())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_stroker_apply_cap(
    cap: u8, dst: *const FfiPathBuilder,
    pivot: SkiaRsPoint, normal: SkiaRsPoint, stop: SkiaRsPoint, extend_last_pt: bool,
) -> *mut PathDataBuf {
    let mut pb = builder_from_ffi(&*dst);
    stroke::apply_cap(Cap::from_u8(cap).unwrap_or(Cap::Butt), &mut pb, pivot.into(), normal.into(), stop.into(), extend_last_pt);
    box_buf(pb.into_buf())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_stroker_apply_join(
    join: u8, outer_in: *const FfiPathBuilder, inner_in: *const FfiPathBuilder,
    before_unit_normal: SkiaRsPoint, pivot: SkiaRsPoint, after_unit_normal: SkiaRsPoint,
    radius: f32, inv_miter_limit: f32, prev_is_line: bool, curr_is_line: bool,
    out_outer: *mut *mut PathDataBuf, out_inner: *mut *mut PathDataBuf,
) {
    let mut outer = builder_from_ffi(&*outer_in);
    let mut inner = builder_from_ffi(&*inner_in);
    stroke::apply_join(
        Join::from_u8(join).unwrap_or(Join::Miter), &mut outer, &mut inner,
        before_unit_normal.into(), pivot.into(), after_unit_normal.into(),
        radius, inv_miter_limit, prev_is_line, curr_is_line,
    );
    *out_outer = box_buf(outer.into_buf());
    *out_inner = box_buf(inner.into_buf());
}

// ============================================================================
// DashPath & ParsePath
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_dash_valid_path(phase: f32, intervals: *const f32, count: usize) -> bool {
    dash::valid_dash_path(phase, slice_from_raw(intervals, count))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_dash_calc_parameters(
    phase: f32, intervals: *const f32, count: usize,
    out_initial_dash_length: *mut f32, out_initial_dash_index: *mut usize,
    out_interval_length: *mut f32, out_adjusted_phase: *mut f32,
) {
    let adjust = !out_adjusted_phase.is_null();
    let params = dash::calc_dash_parameters(phase, slice_from_raw(intervals, count), adjust);
    *out_initial_dash_length = params.initial_dash_length;
    *out_initial_dash_index = params.initial_dash_index;
    *out_interval_length = params.interval_length;
    if adjust { *out_adjusted_phase = params.adjusted_phase; }
}

#[repr(C)]
pub struct FfiStrokeRec {
    pub res_scale: f32,
    pub width: f32,
    pub miter_limit: f32,
    pub cap: u8,
    pub join: u8,
    pub stroke_and_fill: bool,
    pub _pad: u8,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_dash_internal_filter(
    dst_in: *const FfiPathBuilder, src_in: *const FfiPathRaw,
    io_rec: *mut FfiStrokeRec, cull_rect: *const Rect,
    intervals: *const f32, interval_count: usize,
    initial_dash_length: f32, initial_dash_index: i32,
    interval_length: f32, start_phase: f32, allow_stroke_rec_application: bool,
    out_ok: *mut bool,
) -> *mut PathDataBuf {
    let Some(raw) = raw_from_ffi(&*src_in) else { *out_ok = false; return core::ptr::null_mut(); };
    let mut pb = builder_from_ffi(&*dst_in);
    let r = &mut *io_rec;
    let mut rec = StrokeRec {
        res_scale: r.res_scale, width: r.width, miter_limit: r.miter_limit,
        cap: Cap::from_u8(r.cap).unwrap_or(Cap::Butt), join: Join::from_u8(r.join).unwrap_or(Join::Miter),
        stroke_and_fill: r.stroke_and_fill,
    };
    *out_ok = dash::internal_filter(
        &mut pb, &raw, &mut rec, cull_rect.as_ref().copied(),
        slice_from_raw(intervals, interval_count), initial_dash_length,
        initial_dash_index.max(0) as usize, interval_length, start_phase, allow_stroke_rec_application,
    );
    r.res_scale = rec.res_scale; r.width = rec.width; r.miter_limit = rec.miter_limit;
    r.cap = rec.cap as u8; r.join = rec.join as u8; r.stroke_and_fill = rec.stroke_and_fill;
    box_buf(pb.into_buf())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_parse_path_from_svg(data: *const u8, len: usize) -> *mut PathDataBuf {
    if data.is_null() { return core::ptr::null_mut(); }
    parse::from_svg_string(slice_from_raw(data, len)).map_or(core::ptr::null_mut(), box_buf)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_parse_path_to_svg(
    pts: *const SkiaRsPoint, pt_count: usize,
    vbs: *const u8, vb_count: usize,
    conics: *const f32, conic_count: usize,
    encoding: u8,
) -> *mut String {
    let enc = if encoding == 1 { PathEncoding::Relative } else { PathEncoding::Absolute };
    let s = parse::to_svg_string(
        pts_from_raw(pts, pt_count), verbs_from_raw(vbs, vb_count).unwrap_or(&[]),
        slice_from_raw(conics, conic_count), enc,
    );
    Box::into_raw(Box::new(s))
}

const _: () = { let _ = core::mem::size_of::<PathIterRec>(); };
