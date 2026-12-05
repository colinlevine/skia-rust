//! FFI exports for `skia-rs-bentleyottmann` (Phase 5.2).
//!
//! `unsafe` is strictly restricted to this FFI boundary; all 96-bit arithmetic,
//! segment geometry, contour quantization, Bentley-Ottmann sweep-line, brute-force,
//! and Myers algorithms run in `#![forbid(unsafe_code)]` Rust inside
//! `skia-rs-bentleyottmann`.

use skia_rs_bentleyottmann::{
    bentley_ottmann1, brute_force,
    contour::{self, CompactContour, ContourBounds, ContourPoint, Contours},
    event_queue::{self, Event, EventPointBatch, EventType},
    int96::{self, Int96},
    myers::{self, MyersCrossing, MyersPoint, MyersSegment},
    point::Point,
    segment::{self, Crossing, Segment},
    sweep_line,
};

// ===========================================================================
// Opaque heap wrappers returned to C++
// ===========================================================================

pub struct BoCrossingVec(Vec<Crossing>);
pub struct BoMyersCrossingVec(Vec<MyersCrossing>);

/// Tagged C representation of `bentleyottmann::Event` for `EventQueue::handleNextEventPoint`.
///
/// `kind`: `0` = `Lower`, `1` = `Cross`, `2` = `Upper`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct FfiBoEvent {
    pub where_pt: Point,
    pub kind: u32,
    pub s0: Segment,
    pub s1: Segment,
}

// ===========================================================================
// 1. Int96
// ===========================================================================

#[no_mangle]
pub extern "C" fn skia_rs_bo_int96_make_i32(a: i32) -> Int96 {
    Int96::from_i32(a)
}

#[no_mangle]
pub extern "C" fn skia_rs_bo_int96_make_i64(a: i64) -> Int96 {
    Int96::from_i64(a)
}

#[no_mangle]
pub extern "C" fn skia_rs_bo_int96_eq(a: Int96, b: Int96) -> bool {
    a == b
}

#[no_mangle]
pub extern "C" fn skia_rs_bo_int96_lt(a: Int96, b: Int96) -> bool {
    a < b
}

#[no_mangle]
pub extern "C" fn skia_rs_bo_int96_add(a: Int96, b: Int96) -> Int96 {
    a + b
}

#[no_mangle]
pub extern "C" fn skia_rs_bo_int96_mul_i64_i32(a: i64, b: i32) -> Int96 {
    int96::multiply_i64_i32(a, b)
}

#[no_mangle]
pub extern "C" fn skia_rs_bo_int96_mul_i32_i64(a: i32, b: i64) -> Int96 {
    int96::multiply_i32_i64(a, b)
}

// ===========================================================================
// 2. Point
// ===========================================================================

#[no_mangle]
pub extern "C" fn skia_rs_bo_point_lt(p0: Point, p1: Point) -> bool {
    p0 < p1
}

#[no_mangle]
pub extern "C" fn skia_rs_bo_point_gt(p0: Point, p1: Point) -> bool {
    p0 > p1
}

#[no_mangle]
pub extern "C" fn skia_rs_bo_point_ge(p0: Point, p1: Point) -> bool {
    p0 >= p1
}

#[no_mangle]
pub extern "C" fn skia_rs_bo_point_le(p0: Point, p1: Point) -> bool {
    p0 <= p1
}

#[no_mangle]
pub extern "C" fn skia_rs_bo_point_eq(p0: Point, p1: Point) -> bool {
    p0 == p1
}

#[no_mangle]
pub extern "C" fn skia_rs_bo_point_ne(p0: Point, p1: Point) -> bool {
    p0 != p1
}

#[no_mangle]
pub extern "C" fn skia_rs_bo_point_smallest() -> Point {
    Point::smallest()
}

#[no_mangle]
pub extern "C" fn skia_rs_bo_point_largest() -> Point {
    Point::largest()
}

#[no_mangle]
pub extern "C" fn skia_rs_bo_point_difference_too_big(p0: Point, p1: Point) -> bool {
    Point::difference_too_big(p0, p1)
}

// ===========================================================================
// 3. Segment
// ===========================================================================

#[no_mangle]
pub extern "C" fn skia_rs_bo_segment_upper(s: Segment) -> Point {
    s.upper()
}

#[no_mangle]
pub extern "C" fn skia_rs_bo_segment_lower(s: Segment) -> Point {
    s.lower()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_bo_segment_bounds(
    s: Segment,
    out_l: *mut i32,
    out_t: *mut i32,
    out_r: *mut i32,
    out_b: *mut i32,
) {
    let (l, t, r, b) = s.bounds();
    if !out_l.is_null() {
        *out_l = l;
    }
    if !out_t.is_null() {
        *out_t = t;
    }
    if !out_r.is_null() {
        *out_r = r;
    }
    if !out_b.is_null() {
        *out_b = b;
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_bo_segment_eq(s0: Segment, s1: Segment) -> bool {
    s0 == s1
}

#[no_mangle]
pub extern "C" fn skia_rs_bo_segment_lt(s0: Segment, s1: Segment) -> bool {
    s0 < s1
}

#[no_mangle]
pub extern "C" fn skia_rs_bo_no_intersection_by_bounding_box(s0: Segment, s1: Segment) -> bool {
    segment::no_intersection_by_bounding_box(&s0, &s1)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_bo_intersect(
    s0: Segment,
    s1: Segment,
    out_pt: *mut Point,
) -> bool {
    match segment::intersect(&s0, &s1) {
        Some(pt) => {
            if !out_pt.is_null() {
                *out_pt = pt;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_bo_less_than_at(s0: Segment, s1: Segment, y: i32) -> bool {
    segment::less_than_at(&s0, &s1, y)
}

#[no_mangle]
pub extern "C" fn skia_rs_bo_point_less_than_segment_in_x(p: Point, s: Segment) -> bool {
    segment::point_less_than_segment_in_x(p, &s)
}

#[no_mangle]
pub extern "C" fn skia_rs_bo_rounded_point_less_than_segment_in_x_lower(
    s: Segment,
    p: Point,
) -> bool {
    segment::rounded_point_less_than_segment_in_x_lower(&s, p)
}

#[no_mangle]
pub extern "C" fn skia_rs_bo_rounded_point_less_than_segment_in_x_upper(
    s: Segment,
    p: Point,
) -> bool {
    segment::rounded_point_less_than_segment_in_x_upper(&s, p)
}

#[no_mangle]
pub extern "C" fn skia_rs_bo_compare_slopes(s0: Segment, s1: Segment) -> i32 {
    segment::compare_slopes(&s0, &s1)
}

// ===========================================================================
// 4. Contour
// ===========================================================================

#[no_mangle]
pub extern "C" fn skia_rs_bo_contour_round_point(x: f32, y: f32) -> ContourPoint {
    contour::round_sk_point(x, y)
}

#[no_mangle]
pub extern "C" fn skia_rs_bo_contour_extend_rect(
    bounds: ContourBounds,
    p: ContourPoint,
) -> ContourBounds {
    bounds.extend(p)
}

#[no_mangle]
pub extern "C" fn skia_rs_bo_contours_new() -> *mut Contours {
    Box::into_raw(Box::new(Contours::new()))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_bo_contours_verb_move(c: *mut Contours, x: f32, y: f32) {
    if let Some(contours) = c.as_mut() {
        contours.verb_move(x, y);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_bo_contours_verb_line(c: *mut Contours, x: f32, y: f32) {
    if let Some(contours) = c.as_mut() {
        contours.verb_line(x, y);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_bo_contours_verb_close(c: *mut Contours) {
    if let Some(contours) = c.as_mut() {
        contours.verb_close();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_bo_contours_finish(c: *mut Contours) {
    if let Some(contours) = c.as_mut() {
        contours.finish();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_bo_contours_data(
    c: *const Contours,
    out_pts: *mut *const ContourPoint,
    out_pts_len: *mut usize,
    out_contours: *mut *const CompactContour,
    out_contours_len: *mut usize,
) {
    if let Some(contours) = c.as_ref() {
        let pts = contours.points();
        let cs = contours.compact_contours();
        if !out_pts.is_null() {
            *out_pts = pts.as_ptr();
        }
        if !out_pts_len.is_null() {
            *out_pts_len = pts.len();
        }
        if !out_contours.is_null() {
            *out_contours = cs.as_ptr();
        }
        if !out_contours_len.is_null() {
            *out_contours_len = cs.len();
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_bo_contours_free(c: *mut Contours) {
    if !c.is_null() {
        drop(Box::from_raw(c));
    }
}

// ===========================================================================
// 5. EventQueue
// ===========================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_bo_event_queue_validate_bounds(
    segments: *const Segment,
    len: usize,
) -> bool {
    let slice = if segments.is_null() || len == 0 {
        &[]
    } else {
        core::slice::from_raw_parts(segments, len)
    };
    event_queue::validate_segment_bounds(slice)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_bo_event_queue_process_batch(
    last_event_point: Point,
    event_point: Point,
    events: *const FfiBoEvent,
    len: usize,
) -> *mut EventPointBatch {
    let raw = if events.is_null() || len == 0 {
        &[]
    } else {
        core::slice::from_raw_parts(events, len)
    };
    let mut rust_events = Vec::with_capacity(raw.len());
    for ev in raw {
        let event_type = match ev.kind {
            0 => EventType::Lower,
            1 => EventType::Cross {
                s0: ev.s0,
                s1: ev.s1,
            },
            _ => EventType::Upper { s: ev.s0 },
        };
        rust_events.push(Event {
            where_pt: ev.where_pt,
            event_type,
        });
    }
    let batch = event_queue::process_event_point_events(last_event_point, event_point, &rust_events);
    Box::into_raw(Box::new(batch))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_bo_event_batch_data(
    batch: *const EventPointBatch,
    out_has_lower: *mut bool,
    out_del: *mut *const Segment,
    out_del_len: *mut usize,
    out_ins: *mut *const Segment,
    out_ins_len: *mut usize,
    out_lowers: *mut *const Point,
    out_lowers_len: *mut usize,
) {
    if let Some(b) = batch.as_ref() {
        if !out_has_lower.is_null() {
            *out_has_lower = b.has_lower;
        }
        if !out_del.is_null() {
            *out_del = b.deletions.as_ptr();
        }
        if !out_del_len.is_null() {
            *out_del_len = b.deletions.len();
        }
        if !out_ins.is_null() {
            *out_ins = b.insertions.as_ptr();
        }
        if !out_ins_len.is_null() {
            *out_ins_len = b.insertions.len();
        }
        if !out_lowers.is_null() {
            *out_lowers = b.new_lower_points.as_ptr();
        }
        if !out_lowers_len.is_null() {
            *out_lowers_len = b.new_lower_points.len();
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_bo_event_batch_free(batch: *mut EventPointBatch) {
    if !batch.is_null() {
        drop(Box::from_raw(batch));
    }
}

// ===========================================================================
// 6. SweepLine
// ===========================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_bo_sweep_line_sentinels(
    out_left: *mut Segment,
    out_right: *mut Segment,
) {
    if !out_left.is_null() {
        *out_left = sweep_line::LEFT_SENTINEL;
    }
    if !out_right.is_null() {
        *out_right = sweep_line::RIGHT_SENTINEL;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_bo_sweep_line_verify(
    segments: *const Segment,
    len: usize,
    y: i32,
) -> bool {
    let slice = if segments.is_null() || len == 0 {
        &[]
    } else {
        core::slice::from_raw_parts(segments, len)
    };
    sweep_line::verify_slice(slice, y)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_bo_sweep_line_handle_deletions(
    segments: *mut Segment,
    len: usize,
    event_point: Point,
    removing: *const Segment,
    removing_len: usize,
) -> usize {
    if segments.is_null() || len == 0 {
        return 0;
    }
    let slice = core::slice::from_raw_parts_mut(segments, len);
    let rem = if removing.is_null() || removing_len == 0 {
        &[]
    } else {
        core::slice::from_raw_parts(removing, removing_len)
    };
    sweep_line::filter_deletions_slice(slice, event_point, rem)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_bo_sweep_line_find_insertion_and_crossings(
    segments: *const Segment,
    len: usize,
    event_point: Point,
    inserting: *const Segment,
    inserting_len: usize,
    out_insert_pos: *mut usize,
    out_crossings: *mut Crossing,
    out_crossings_len: *mut usize,
) {
    let slice = if segments.is_null() || len == 0 {
        &[]
    } else {
        core::slice::from_raw_parts(segments, len)
    };
    let ins = if inserting.is_null() || inserting_len == 0 {
        &[]
    } else {
        core::slice::from_raw_parts(inserting, inserting_len)
    };
    let (pos, crossings) = sweep_line::find_insertion_and_crossings(slice, event_point, ins);
    if !out_insert_pos.is_null() {
        *out_insert_pos = pos;
    }
    let mut count = 0usize;
    for c in crossings.into_iter().flatten() {
        if !out_crossings.is_null() {
            *out_crossings.add(count) = c;
        }
        count += 1;
    }
    if !out_crossings_len.is_null() {
        *out_crossings_len = count;
    }
}

// ===========================================================================
// 7 & 8. BentleyOttmann1 & BruteForceCrossings
// ===========================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_bo_bentley_ottmann_1(
    segments: *const Segment,
    len: usize,
    out_ok: *mut bool,
) -> *mut BoCrossingVec {
    let slice = if segments.is_null() || len == 0 {
        &[]
    } else {
        core::slice::from_raw_parts(segments, len)
    };
    match bentley_ottmann1::bentley_ottmann_1(slice) {
        Some(v) => {
            if !out_ok.is_null() {
                *out_ok = true;
            }
            Box::into_raw(Box::new(BoCrossingVec(v)))
        }
        None => {
            if !out_ok.is_null() {
                *out_ok = false;
            }
            core::ptr::null_mut()
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_bo_brute_force_crossings(
    segments: *const Segment,
    len: usize,
) -> *mut BoCrossingVec {
    let slice = if segments.is_null() || len == 0 {
        &[]
    } else {
        core::slice::from_raw_parts(segments, len)
    };
    let v = brute_force::brute_force_crossings(slice);
    Box::into_raw(Box::new(BoCrossingVec(v)))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_bo_crossing_vec_data(
    v: *const BoCrossingVec,
    out_ptr: *mut *const Crossing,
    out_len: *mut usize,
) {
    if let Some(vec) = v.as_ref() {
        if !out_ptr.is_null() {
            *out_ptr = vec.0.as_ptr();
        }
        if !out_len.is_null() {
            *out_len = vec.0.len();
        }
    } else {
        if !out_ptr.is_null() {
            *out_ptr = core::ptr::null();
        }
        if !out_len.is_null() {
            *out_len = 0;
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_bo_crossing_vec_free(v: *mut BoCrossingVec) {
    if !v.is_null() {
        drop(Box::from_raw(v));
    }
}

// ===========================================================================
// 9. Myers
// ===========================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_bo_myers_segment_bounds(
    s: MyersSegment,
    out_l: *mut i32,
    out_t: *mut i32,
    out_r: *mut i32,
    out_b: *mut i32,
) {
    let (l, t, r, b) = s.bounds();
    if !out_l.is_null() {
        *out_l = l;
    }
    if !out_t.is_null() {
        *out_t = t;
    }
    if !out_r.is_null() {
        *out_r = r;
    }
    if !out_b.is_null() {
        *out_b = b;
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_bo_myers_segment_is_horizontal(s: MyersSegment) -> bool {
    s.is_horizontal()
}

#[no_mangle]
pub extern "C" fn skia_rs_bo_myers_segment_is_vertical(s: MyersSegment) -> bool {
    s.is_vertical()
}

#[no_mangle]
pub extern "C" fn skia_rs_bo_myers_compare_slopes(s0: MyersSegment, s1: MyersSegment) -> i64 {
    myers::compare_slopes(&s0, &s1)
}

#[no_mangle]
pub extern "C" fn skia_rs_bo_myers_slope_less_than(s0: MyersSegment, s1: MyersSegment) -> bool {
    myers::slope_s0_less_than_slope_s1(&s0, &s1)
}

#[no_mangle]
pub extern "C" fn skia_rs_bo_myers_compare_point_to_segment(
    p: MyersPoint,
    s: MyersSegment,
) -> i64 {
    myers::compare_point_to_segment(p, &s)
}

#[no_mangle]
pub extern "C" fn skia_rs_bo_myers_segment_less_than_upper_to_insert(
    segment: MyersSegment,
    to_insert: MyersSegment,
) -> bool {
    myers::segment_less_than_upper_to_insert(&segment, &to_insert)
}

#[no_mangle]
pub extern "C" fn skia_rs_bo_myers_s0_less_than_s1_at_y(
    s0: MyersSegment,
    s1: MyersSegment,
    y: i32,
) -> bool {
    myers::s0_less_than_s1_at_y(&s0, &s1, y)
}

#[no_mangle]
pub extern "C" fn skia_rs_bo_myers_s0_intersects_s1(s0: MyersSegment, s1: MyersSegment) -> bool {
    myers::s0_intersects_s1(&s0, &s1)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_bo_myers_find_crossings(
    segments: *const MyersSegment,
    len: usize,
) -> *mut BoMyersCrossingVec {
    let slice = if segments.is_null() || len == 0 {
        &[]
    } else {
        core::slice::from_raw_parts(segments, len)
    };
    let v = myers::myers_find_crossings(slice);
    Box::into_raw(Box::new(BoMyersCrossingVec(v)))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_bo_myers_brute_force_crossings(
    segments: *const MyersSegment,
    len: usize,
) -> *mut BoMyersCrossingVec {
    let slice = if segments.is_null() || len == 0 {
        &[]
    } else {
        core::slice::from_raw_parts(segments, len)
    };
    let v = myers::brute_force_crossings(slice);
    Box::into_raw(Box::new(BoMyersCrossingVec(v)))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_bo_myers_crossing_vec_data(
    v: *const BoMyersCrossingVec,
    out_ptr: *mut *const MyersCrossing,
    out_len: *mut usize,
) {
    if let Some(vec) = v.as_ref() {
        if !out_ptr.is_null() {
            *out_ptr = vec.0.as_ptr();
        }
        if !out_len.is_null() {
            *out_len = vec.0.len();
        }
    } else {
        if !out_ptr.is_null() {
            *out_ptr = core::ptr::null();
        }
        if !out_len.is_null() {
            *out_len = 0;
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_bo_myers_crossing_vec_free(v: *mut BoMyersCrossingVec) {
    if !v.is_null() {
        drop(Box::from_raw(v));
    }
}
