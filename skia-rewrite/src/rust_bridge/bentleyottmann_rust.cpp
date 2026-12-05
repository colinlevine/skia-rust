/*
 * Safe Rust bridge for modules/bentleyottmann/src/{Int96,Point,Segment,Contour,
 * EventQueue,SweepLine,BentleyOttmann1,BruteForceCrossings,Myers}.cpp
 * (Phase 5.2 skia-rs-bentleyottmann).
 */

#include "include/core/SkPath.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRect.h"
#include "include/core/SkSpan.h"
#include "include/private/SkAssert.h"
#include "include/private/SkTo.h"
#include "modules/bentleyottmann/include/BentleyOttmann1.h"
#include "modules/bentleyottmann/include/BruteForceCrossings.h"
#include "modules/bentleyottmann/include/Contour.h"
#include "modules/bentleyottmann/include/EventQueue.h"
#include "modules/bentleyottmann/include/EventQueueInterface.h"
#include "modules/bentleyottmann/include/Int96.h"
#include "modules/bentleyottmann/include/Myers.h"
#include "modules/bentleyottmann/include/Point.h"
#include "modules/bentleyottmann/include/Segment.h"
#include "modules/bentleyottmann/include/SweepLine.h"

#include <cstddef>
#include <cstdint>
#include <optional>
#include <tuple>
#include <utility>
#include <variant>
#include <vector>

namespace {

struct SkiaRsBoInt96 {
    int64_t hi;
    uint32_t lo;
};
static_assert(sizeof(SkiaRsBoInt96) == sizeof(bentleyottmann::Int96));

struct SkiaRsBoPoint {
    int32_t x;
    int32_t y;
};
static_assert(sizeof(SkiaRsBoPoint) == sizeof(bentleyottmann::Point));
static_assert(sizeof(SkiaRsBoPoint) == sizeof(contour::Point));
static_assert(sizeof(SkiaRsBoPoint) == sizeof(myers::Point));

struct SkiaRsBoSegment {
    SkiaRsBoPoint p0;
    SkiaRsBoPoint p1;
};
static_assert(sizeof(SkiaRsBoSegment) == sizeof(bentleyottmann::Segment));

struct SkiaRsBoCrossing {
    SkiaRsBoSegment s0;
    SkiaRsBoSegment s1;
    SkiaRsBoPoint crossing;
};
static_assert(sizeof(SkiaRsBoCrossing) == sizeof(bentleyottmann::Crossing));

struct SkiaRsBoContourBounds {
    int32_t left;
    int32_t top;
    int32_t right;
    int32_t bottom;
};
static_assert(sizeof(SkiaRsBoContourBounds) == sizeof(SkIRect));

struct SkiaRsBoCompactContour {
    SkiaRsBoContourBounds bounds;
    int32_t end;
};

struct SkiaRsBoEvent {
    SkiaRsBoPoint where_pt;
    uint32_t kind;  // 0 = Lower, 1 = Cross, 2 = Upper
    SkiaRsBoSegment s0;
    SkiaRsBoSegment s1;
};

struct SkiaRsMyersSegment {
    SkiaRsBoPoint upper;
    SkiaRsBoPoint lower;
};
static_assert(sizeof(SkiaRsMyersSegment) == sizeof(myers::Segment));

struct SkiaRsMyersCrossing {
    SkiaRsMyersSegment higher;
    SkiaRsMyersSegment lower;
};
static_assert(sizeof(SkiaRsMyersCrossing) == sizeof(myers::Crossing));

struct SkiaRsBoContours;
struct SkiaRsBoEventBatch;
struct SkiaRsBoCrossingVec;
struct SkiaRsBoMyersCrossingVec;

inline SkiaRsBoInt96 to_ffi(const bentleyottmann::Int96& v) { return {v.hi, v.lo}; }
inline bentleyottmann::Int96 from_ffi(SkiaRsBoInt96 v) { return {v.hi, v.lo}; }

inline SkiaRsBoPoint to_ffi(bentleyottmann::Point p) { return {p.x, p.y}; }
inline bentleyottmann::Point from_ffi_bo_pt(SkiaRsBoPoint p) { return {p.x, p.y}; }

inline SkiaRsBoSegment to_ffi(const bentleyottmann::Segment& s) {
    return {to_ffi(s.p0), to_ffi(s.p1)};
}
inline bentleyottmann::Segment from_ffi(SkiaRsBoSegment s) {
    return {from_ffi_bo_pt(s.p0), from_ffi_bo_pt(s.p1)};
}

inline SkiaRsBoPoint to_ffi(myers::Point p) { return {p.x, p.y}; }
inline myers::Point from_ffi_myers_pt(SkiaRsBoPoint p) { return {p.x, p.y}; }

inline SkiaRsMyersSegment to_ffi(const myers::Segment& s) {
    return {to_ffi(s.upper()), to_ffi(s.lower())};
}
inline myers::Segment from_ffi(SkiaRsMyersSegment s) {
    return myers::Segment{from_ffi_myers_pt(s.upper), from_ffi_myers_pt(s.lower)};
}

inline SkiaRsBoPoint to_ffi(contour::Point p) { return {p.x, p.y}; }
inline contour::Point from_ffi_contour_pt(SkiaRsBoPoint p) { return {p.x, p.y}; }

inline SkiaRsBoContourBounds to_ffi(SkIRect r) {
    return {r.fLeft, r.fTop, r.fRight, r.fBottom};
}
inline SkIRect from_ffi(SkiaRsBoContourBounds b) {
    return SkIRect::MakeLTRB(b.left, b.top, b.right, b.bottom);
}

}  // namespace

extern "C" {

// 1. Int96
SkiaRsBoInt96 skia_rs_bo_int96_make_i32(int32_t a);
SkiaRsBoInt96 skia_rs_bo_int96_make_i64(int64_t a);
bool skia_rs_bo_int96_eq(SkiaRsBoInt96 a, SkiaRsBoInt96 b);
bool skia_rs_bo_int96_lt(SkiaRsBoInt96 a, SkiaRsBoInt96 b);
SkiaRsBoInt96 skia_rs_bo_int96_add(SkiaRsBoInt96 a, SkiaRsBoInt96 b);
SkiaRsBoInt96 skia_rs_bo_int96_mul_i64_i32(int64_t a, int32_t b);
SkiaRsBoInt96 skia_rs_bo_int96_mul_i32_i64(int32_t a, int64_t b);

// 2. Point
bool skia_rs_bo_point_lt(SkiaRsBoPoint p0, SkiaRsBoPoint p1);
bool skia_rs_bo_point_gt(SkiaRsBoPoint p0, SkiaRsBoPoint p1);
bool skia_rs_bo_point_ge(SkiaRsBoPoint p0, SkiaRsBoPoint p1);
bool skia_rs_bo_point_le(SkiaRsBoPoint p0, SkiaRsBoPoint p1);
bool skia_rs_bo_point_eq(SkiaRsBoPoint p0, SkiaRsBoPoint p1);
bool skia_rs_bo_point_ne(SkiaRsBoPoint p0, SkiaRsBoPoint p1);
SkiaRsBoPoint skia_rs_bo_point_smallest();
SkiaRsBoPoint skia_rs_bo_point_largest();
bool skia_rs_bo_point_difference_too_big(SkiaRsBoPoint p0, SkiaRsBoPoint p1);

// 3. Segment
SkiaRsBoPoint skia_rs_bo_segment_upper(SkiaRsBoSegment s);
SkiaRsBoPoint skia_rs_bo_segment_lower(SkiaRsBoSegment s);
void skia_rs_bo_segment_bounds(
        SkiaRsBoSegment s, int32_t* out_l, int32_t* out_t, int32_t* out_r, int32_t* out_b);
bool skia_rs_bo_segment_eq(SkiaRsBoSegment s0, SkiaRsBoSegment s1);
bool skia_rs_bo_segment_lt(SkiaRsBoSegment s0, SkiaRsBoSegment s1);
bool skia_rs_bo_no_intersection_by_bounding_box(SkiaRsBoSegment s0, SkiaRsBoSegment s1);
bool skia_rs_bo_intersect(SkiaRsBoSegment s0, SkiaRsBoSegment s1, SkiaRsBoPoint* out_pt);
bool skia_rs_bo_less_than_at(SkiaRsBoSegment s0, SkiaRsBoSegment s1, int32_t y);
bool skia_rs_bo_point_less_than_segment_in_x(SkiaRsBoPoint p, SkiaRsBoSegment s);
bool skia_rs_bo_rounded_point_less_than_segment_in_x_lower(SkiaRsBoSegment s, SkiaRsBoPoint p);
bool skia_rs_bo_rounded_point_less_than_segment_in_x_upper(SkiaRsBoSegment s, SkiaRsBoPoint p);
int32_t skia_rs_bo_compare_slopes(SkiaRsBoSegment s0, SkiaRsBoSegment s1);

// 4. Contour
SkiaRsBoPoint skia_rs_bo_contour_round_point(float x, float y);
SkiaRsBoContourBounds skia_rs_bo_contour_extend_rect(
        SkiaRsBoContourBounds bounds, SkiaRsBoPoint p);
SkiaRsBoContours* skia_rs_bo_contours_new();
void skia_rs_bo_contours_verb_move(SkiaRsBoContours* c, float x, float y);
void skia_rs_bo_contours_verb_line(SkiaRsBoContours* c, float x, float y);
void skia_rs_bo_contours_verb_close(SkiaRsBoContours* c);
void skia_rs_bo_contours_finish(SkiaRsBoContours* c);
void skia_rs_bo_contours_data(const SkiaRsBoContours* c,
                              const SkiaRsBoPoint** out_pts,
                              size_t* out_pts_len,
                              const SkiaRsBoCompactContour** out_contours,
                              size_t* out_contours_len);
void skia_rs_bo_contours_free(SkiaRsBoContours* c);

// 5. EventQueue
bool skia_rs_bo_event_queue_validate_bounds(const SkiaRsBoSegment* segments, size_t len);
SkiaRsBoEventBatch* skia_rs_bo_event_queue_process_batch(SkiaRsBoPoint last_event_point,
                                                         SkiaRsBoPoint event_point,
                                                         const SkiaRsBoEvent* events,
                                                         size_t len);
void skia_rs_bo_event_batch_data(const SkiaRsBoEventBatch* batch,
                                 bool* out_has_lower,
                                 const SkiaRsBoSegment** out_del,
                                 size_t* out_del_len,
                                 const SkiaRsBoSegment** out_ins,
                                 size_t* out_ins_len,
                                 const SkiaRsBoPoint** out_lowers,
                                 size_t* out_lowers_len);
void skia_rs_bo_event_batch_free(SkiaRsBoEventBatch* batch);

// 6. SweepLine
void skia_rs_bo_sweep_line_sentinels(SkiaRsBoSegment* out_left, SkiaRsBoSegment* out_right);
bool skia_rs_bo_sweep_line_verify(const SkiaRsBoSegment* segments, size_t len, int32_t y);
size_t skia_rs_bo_sweep_line_handle_deletions(SkiaRsBoSegment* segments,
                                              size_t len,
                                              SkiaRsBoPoint event_point,
                                              const SkiaRsBoSegment* removing,
                                              size_t removing_len);
void skia_rs_bo_sweep_line_find_insertion_and_crossings(const SkiaRsBoSegment* segments,
                                                        size_t len,
                                                        SkiaRsBoPoint event_point,
                                                        const SkiaRsBoSegment* inserting,
                                                        size_t inserting_len,
                                                        size_t* out_insert_pos,
                                                        SkiaRsBoCrossing* out_crossings,
                                                        size_t* out_crossings_len);

// 7 & 8. BentleyOttmann1 & BruteForceCrossings
SkiaRsBoCrossingVec* skia_rs_bo_bentley_ottmann_1(const SkiaRsBoSegment* segments,
                                                  size_t len,
                                                  bool* out_ok);
SkiaRsBoCrossingVec* skia_rs_bo_brute_force_crossings(const SkiaRsBoSegment* segments, size_t len);
void skia_rs_bo_crossing_vec_data(const SkiaRsBoCrossingVec* v,
                                  const SkiaRsBoCrossing** out_ptr,
                                  size_t* out_len);
void skia_rs_bo_crossing_vec_free(SkiaRsBoCrossingVec* v);

// 9. Myers
void skia_rs_bo_myers_segment_bounds(
        SkiaRsMyersSegment s, int32_t* out_l, int32_t* out_t, int32_t* out_r, int32_t* out_b);
bool skia_rs_bo_myers_segment_is_horizontal(SkiaRsMyersSegment s);
bool skia_rs_bo_myers_segment_is_vertical(SkiaRsMyersSegment s);
int64_t skia_rs_bo_myers_compare_slopes(SkiaRsMyersSegment s0, SkiaRsMyersSegment s1);
bool skia_rs_bo_myers_slope_less_than(SkiaRsMyersSegment s0, SkiaRsMyersSegment s1);
int64_t skia_rs_bo_myers_compare_point_to_segment(SkiaRsBoPoint p, SkiaRsMyersSegment s);
bool skia_rs_bo_myers_segment_less_than_upper_to_insert(SkiaRsMyersSegment segment,
                                                        SkiaRsMyersSegment to_insert);
bool skia_rs_bo_myers_s0_less_than_s1_at_y(SkiaRsMyersSegment s0,
                                           SkiaRsMyersSegment s1,
                                           int32_t y);
bool skia_rs_bo_myers_s0_intersects_s1(SkiaRsMyersSegment s0, SkiaRsMyersSegment s1);
SkiaRsBoMyersCrossingVec* skia_rs_bo_myers_find_crossings(const SkiaRsMyersSegment* segments,
                                                          size_t len);
SkiaRsBoMyersCrossingVec* skia_rs_bo_myers_brute_force_crossings(
        const SkiaRsMyersSegment* segments, size_t len);
void skia_rs_bo_myers_crossing_vec_data(const SkiaRsBoMyersCrossingVec* v,
                                        const SkiaRsMyersCrossing** out_ptr,
                                        size_t* out_len);
void skia_rs_bo_myers_crossing_vec_free(SkiaRsBoMyersCrossingVec* v);

}  // extern "C"

// ===========================================================================
// 1. Int96, 2. Point, 3. Segment, 5. EventQueue, 6. SweepLine,
// 7. BentleyOttmann1, 8. BruteForceCrossings (namespace bentleyottmann)
// ===========================================================================

namespace bentleyottmann {

// -- Int96 ------------------------------------------------------------------

Int96 Int96::Make(int32_t a) { return from_ffi(skia_rs_bo_int96_make_i32(a)); }

Int96 Int96::Make(int64_t a) { return from_ffi(skia_rs_bo_int96_make_i64(a)); }

bool operator==(const Int96& a, const Int96& b) {
    return skia_rs_bo_int96_eq(to_ffi(a), to_ffi(b));
}

bool operator<(const Int96& a, const Int96& b) {
    return skia_rs_bo_int96_lt(to_ffi(a), to_ffi(b));
}

Int96 operator+(const Int96& a, const Int96& b) {
    return from_ffi(skia_rs_bo_int96_add(to_ffi(a), to_ffi(b)));
}

Int96 multiply(int64_t a, int32_t b) {
    return from_ffi(skia_rs_bo_int96_mul_i64_i32(a, b));
}

Int96 multiply(int32_t a, int64_t b) {
    return from_ffi(skia_rs_bo_int96_mul_i32_i64(a, b));
}

// -- Point ------------------------------------------------------------------

bool operator<(const Point& p0, const Point& p1) {
    return skia_rs_bo_point_lt(to_ffi(p0), to_ffi(p1));
}

bool operator>(const Point& p0, const Point& p1) {
    return skia_rs_bo_point_gt(to_ffi(p0), to_ffi(p1));
}

bool operator>=(const Point& p0, const Point& p1) {
    return skia_rs_bo_point_ge(to_ffi(p0), to_ffi(p1));
}

bool operator<=(const Point& p0, const Point& p1) {
    return skia_rs_bo_point_le(to_ffi(p0), to_ffi(p1));
}

bool operator==(const Point& p0, const Point& p1) {
    return skia_rs_bo_point_eq(to_ffi(p0), to_ffi(p1));
}

bool operator!=(const Point& p0, const Point& p1) {
    return skia_rs_bo_point_ne(to_ffi(p0), to_ffi(p1));
}

Point Point::Smallest() { return from_ffi_bo_pt(skia_rs_bo_point_smallest()); }

Point Point::Largest() { return from_ffi_bo_pt(skia_rs_bo_point_largest()); }

bool Point::DifferenceTooBig(Point p0, Point p1) {
    return skia_rs_bo_point_difference_too_big(to_ffi(p0), to_ffi(p1));
}

// -- Segment ----------------------------------------------------------------

Point Segment::upper() const { return from_ffi_bo_pt(skia_rs_bo_segment_upper(to_ffi(*this))); }

Point Segment::lower() const { return from_ffi_bo_pt(skia_rs_bo_segment_lower(to_ffi(*this))); }

std::tuple<int32_t, int32_t, int32_t, int32_t> Segment::bounds() const {
    int32_t l = 0, t = 0, r = 0, b = 0;
    skia_rs_bo_segment_bounds(to_ffi(*this), &l, &t, &r, &b);
    return std::make_tuple(l, t, r, b);
}

bool operator==(const Segment& s0, const Segment& s1) {
    return skia_rs_bo_segment_eq(to_ffi(s0), to_ffi(s1));
}

bool operator<(const Segment& s0, const Segment& s1) {
    return skia_rs_bo_segment_lt(to_ffi(s0), to_ffi(s1));
}

bool no_intersection_by_bounding_box(const Segment& s0, const Segment& s1) {
    return skia_rs_bo_no_intersection_by_bounding_box(to_ffi(s0), to_ffi(s1));
}

std::optional<Point> intersect(const Segment& s0, const Segment& s1) {
    SkiaRsBoPoint pt{0, 0};
    if (skia_rs_bo_intersect(to_ffi(s0), to_ffi(s1), &pt)) {
        return from_ffi_bo_pt(pt);
    }
    return std::nullopt;
}

bool less_than_at(const Segment& s0, const Segment& s1, int32_t y) {
    return skia_rs_bo_less_than_at(to_ffi(s0), to_ffi(s1), y);
}

bool point_less_than_segment_in_x(Point p, const Segment& segment) {
    return skia_rs_bo_point_less_than_segment_in_x(to_ffi(p), to_ffi(segment));
}

bool rounded_point_less_than_segment_in_x_lower(const Segment& s, Point p) {
    return skia_rs_bo_rounded_point_less_than_segment_in_x_lower(to_ffi(s), to_ffi(p));
}

bool rounded_point_less_than_segment_in_x_upper(const Segment& s, Point p) {
    return skia_rs_bo_rounded_point_less_than_segment_in_x_upper(to_ffi(s), to_ffi(p));
}

int compare_slopes(const Segment& s0, const Segment& s1) {
    return static_cast<int>(skia_rs_bo_compare_slopes(to_ffi(s0), to_ffi(s1)));
}

// -- EventQueue -------------------------------------------------------------

std::optional<EventQueue> EventQueue::Make(SkSpan<const Segment> segments) {
    std::vector<SkiaRsBoSegment> ffiSegs;
    ffiSegs.reserve(segments.size());
    for (const Segment& s : segments) {
        ffiSegs.push_back(to_ffi(s));
    }

    if (!skia_rs_bo_event_queue_validate_bounds(ffiSegs.data(), ffiSegs.size())) {
        return std::nullopt;
    }

    Queue queue;
    for (const Segment& s : segments) {
        queue.insert(Event{s.upper(), Upper{s}});
    }
    return EventQueue{std::move(queue)};
}

EventQueue::EventQueue(EventQueue::Queue&& queue) : fQueue{std::move(queue)} {}

void EventQueue::add(const Event& event) {
    SkASSERT(fLastEventPoint < event.where);
    fQueue.insert(event);
}

void EventQueue::addCrossing(Point crossingPoint, const Segment& s0, const Segment& s1) {
    this->add({crossingPoint, Cross{s0, s1}});
    fCrossings.push_back({s0, s1, crossingPoint});
}

bool EventQueue::hasMoreEvents() const { return !fQueue.empty(); }

void EventQueue::handleNextEventPoint(SweepLineInterface* handler) {
    SkASSERT(!fQueue.empty());

    fDeletionSet.clear();
    fInsertionSet.clear();

    const Point eventPoint = fQueue.begin()->where;
    SkASSERT(fLastEventPoint < eventPoint);

    std::vector<SkiaRsBoEvent> batchEvents;
    auto cursor = fQueue.begin();
    const auto queueEnd = fQueue.end();
    for (; cursor != queueEnd && cursor->where == eventPoint; ++cursor) {
        const Event& ev = *cursor;
        SkiaRsBoEvent raw{};
        raw.where_pt = to_ffi(ev.where);
        if (std::holds_alternative<Lower>(ev.type)) {
            raw.kind = 0;
        } else if (const auto* c = std::get_if<Cross>(&ev.type)) {
            raw.kind = 1;
            raw.s0 = to_ffi(c->s0);
            raw.s1 = to_ffi(c->s1);
        } else if (const auto* u = std::get_if<Upper>(&ev.type)) {
            raw.kind = 2;
            raw.s0 = to_ffi(u->s);
        }
        batchEvents.push_back(raw);
    }

    const Point prevEventPoint = fLastEventPoint;
    fLastEventPoint = eventPoint;
    fQueue.erase(fQueue.begin(), cursor);

    SkiaRsBoEventBatch* batch = skia_rs_bo_event_queue_process_batch(
            to_ffi(prevEventPoint), to_ffi(eventPoint), batchEvents.data(), batchEvents.size());

    bool hasLower = false;
    const SkiaRsBoSegment* delPtr = nullptr;
    size_t delLen = 0;
    const SkiaRsBoSegment* insPtr = nullptr;
    size_t insLen = 0;
    const SkiaRsBoPoint* lowersPtr = nullptr;
    size_t lowersLen = 0;
    skia_rs_bo_event_batch_data(batch,
                                &hasLower,
                                &delPtr,
                                &delLen,
                                &insPtr,
                                &insLen,
                                &lowersPtr,
                                &lowersLen);

    for (size_t i = 0; i < delLen; ++i) {
        fDeletionSet.insert(from_ffi(delPtr[i]));
    }
    for (size_t i = 0; i < insLen; ++i) {
        fInsertionSet.insert(from_ffi(insPtr[i]));
    }
    for (size_t i = 0; i < lowersLen; ++i) {
        this->add(Event{from_ffi_bo_pt(lowersPtr[i]), Lower{}});
    }

    skia_rs_bo_event_batch_free(batch);

    if (hasLower || !fDeletionSet.empty()) {
        handler->handleDeletions(eventPoint, fDeletionSet);
    }

    if (hasLower || !fDeletionSet.empty() || !fInsertionSet.empty()) {
        handler->handleInsertionsAndCheckForNewCrossings(eventPoint, fInsertionSet, this);
    }
}

std::vector<Crossing> EventQueue::crossings() {
    return std::vector<Crossing>{fCrossings.begin(), fCrossings.end()};
}

bool OrderBySlope::operator()(const Segment& s0, const Segment& s1) const {
    return compare_slopes(s0, s1) < 0;
}

// -- SweepLine --------------------------------------------------------------

SweepLine::SweepLine() {
    SkiaRsBoSegment left{}, right{};
    skia_rs_bo_sweep_line_sentinels(&left, &right);
    fSweepLine.reserve(8);
    fSweepLine.push_back(from_ffi(left));
    fSweepLine.push_back(from_ffi(right));
}

void SweepLine::verify(int32_t y) const {
    std::vector<SkiaRsBoSegment> segs;
    segs.reserve(fSweepLine.size());
    for (const Segment& s : fSweepLine) {
        segs.push_back(to_ffi(s));
    }
    [[maybe_unused]] bool ok = skia_rs_bo_sweep_line_verify(segs.data(), segs.size(), y);
    SkASSERT(ok);
}

void SweepLine::handleDeletions(Point eventPoint, const DeletionSegmentSet& removing) {
    std::vector<SkiaRsBoSegment> segs;
    segs.reserve(fSweepLine.size());
    for (const Segment& s : fSweepLine) {
        segs.push_back(to_ffi(s));
    }
    std::vector<SkiaRsBoSegment> rem;
    rem.reserve(removing.size());
    for (const Segment& s : removing) {
        rem.push_back(to_ffi(s));
    }

    const size_t newLen = skia_rs_bo_sweep_line_handle_deletions(
            segs.data(), segs.size(), to_ffi(eventPoint), rem.data(), rem.size());

    fSweepLine.clear();
    fSweepLine.reserve(newLen);
    for (size_t i = 0; i < newLen; ++i) {
        fSweepLine.push_back(from_ffi(segs[i]));
    }
}

void SweepLine::handleInsertionsAndCheckForNewCrossings(Point eventPoint,
                                                        const InsertionSegmentSet& inserting,
                                                        EventQueueInterface* queue) {
    std::vector<SkiaRsBoSegment> segs;
    segs.reserve(fSweepLine.size());
    for (const Segment& s : fSweepLine) {
        segs.push_back(to_ffi(s));
    }
    std::vector<SkiaRsBoSegment> ins;
    ins.reserve(inserting.size());
    for (const Segment& s : inserting) {
        ins.push_back(to_ffi(s));
    }

    size_t insertPos = 0;
    SkiaRsBoCrossing crossings[2]{};
    size_t crossingsLen = 0;
    skia_rs_bo_sweep_line_find_insertion_and_crossings(segs.data(),
                                                       segs.size(),
                                                       to_ffi(eventPoint),
                                                       ins.data(),
                                                       ins.size(),
                                                       &insertPos,
                                                       crossings,
                                                       &crossingsLen);

    for (size_t i = 0; i < crossingsLen; ++i) {
        queue->addCrossing(from_ffi_bo_pt(crossings[i].crossing),
                           from_ffi(crossings[i].s0),
                           from_ffi(crossings[i].s1));
    }

    if (!inserting.empty()) {
        fSweepLine.insert(fSweepLine.begin() + static_cast<ptrdiff_t>(insertPos),
                          inserting.begin(),
                          inserting.end());
    }
}

// -- BentleyOttmann1 & BruteForceCrossings ----------------------------------

static std::vector<Crossing> copy_and_free_crossings(SkiaRsBoCrossingVec* vec) {
    const SkiaRsBoCrossing* ptr = nullptr;
    size_t len = 0;
    skia_rs_bo_crossing_vec_data(vec, &ptr, &len);
    std::vector<Crossing> out;
    out.reserve(len);
    for (size_t i = 0; i < len; ++i) {
        out.push_back(Crossing{
                from_ffi(ptr[i].s0), from_ffi(ptr[i].s1), from_ffi_bo_pt(ptr[i].crossing)});
    }
    skia_rs_bo_crossing_vec_free(vec);
    return out;
}

std::optional<std::vector<Crossing>> bentley_ottmann_1(SkSpan<const Segment> segments) {
    std::vector<SkiaRsBoSegment> ffiSegs;
    ffiSegs.reserve(segments.size());
    for (const Segment& s : segments) {
        ffiSegs.push_back(to_ffi(s));
    }

    bool ok = false;
    SkiaRsBoCrossingVec* vec =
            skia_rs_bo_bentley_ottmann_1(ffiSegs.data(), ffiSegs.size(), &ok);
    if (!ok) {
        return std::nullopt;
    }
    return copy_and_free_crossings(vec);
}

std::optional<std::vector<Crossing>> brute_force_crossings(SkSpan<const Segment> segments) {
    std::vector<SkiaRsBoSegment> ffiSegs;
    ffiSegs.reserve(segments.size());
    for (const Segment& s : segments) {
        ffiSegs.push_back(to_ffi(s));
    }

    SkiaRsBoCrossingVec* vec = skia_rs_bo_brute_force_crossings(ffiSegs.data(), ffiSegs.size());
    return copy_and_free_crossings(vec);
}

}  // namespace bentleyottmann

// ===========================================================================
// 4. Contour (namespace contour)
// ===========================================================================

namespace contour {

Contours Contours::Make(SkPath path) {
    SkPath::Iter iter(path, false);
    SkiaRsBoContours* rs = skia_rs_bo_contours_new();
    while (auto rec = iter.next()) {
        SkSpan<const SkPoint> pts = rec->fPoints;
        switch (rec->fVerb) {
            case SkPathVerb::kConic:
                skia_rs_bo_contours_free(rs);
                SK_ABORT("Not implemented");
                break;
            case SkPathVerb::kMove:
                skia_rs_bo_contours_verb_move(rs, pts[0].x(), pts[0].y());
                break;
            case SkPathVerb::kLine:
                skia_rs_bo_contours_verb_line(rs, pts[1].x(), pts[1].y());
                break;
            case SkPathVerb::kQuad:
                skia_rs_bo_contours_free(rs);
                SK_ABORT("Not implemented");
                break;
            case SkPathVerb::kCubic:
                skia_rs_bo_contours_free(rs);
                SK_ABORT("Not implemented");
                break;
            case SkPathVerb::kClose:
                skia_rs_bo_contours_verb_close(rs);
                break;
        }
    }

    skia_rs_bo_contours_finish(rs);

    const SkiaRsBoPoint* ptsPtr = nullptr;
    size_t ptsLen = 0;
    const SkiaRsBoCompactContour* csPtr = nullptr;
    size_t csLen = 0;
    skia_rs_bo_contours_data(rs, &ptsPtr, &ptsLen, &csPtr, &csLen);

    Contours contours;
    contours.fPoints.reserve(ptsLen);
    for (size_t i = 0; i < ptsLen; ++i) {
        contours.fPoints.push_back(from_ffi_contour_pt(ptsPtr[i]));
    }
    contours.fContours.reserve(csLen);
    for (size_t i = 0; i < csLen; ++i) {
        contours.fContours.push_back({from_ffi(csPtr[i].bounds), csPtr[i].end});
    }

    skia_rs_bo_contours_free(rs);
    return contours;
}

std::vector<myers::Segment> Contours::segments() const { SK_ABORT("Not implemented"); }

Point Contours::RoundSkPoint(SkPoint p) {
    return from_ffi_contour_pt(skia_rs_bo_contour_round_point(p.x(), p.y()));
}

bool Contours::currentContourIsEmpty() const {
    int32_t lastEnd = fContours.empty() ? 0 : fContours.back().end;
    return lastEnd == SkToS32(fPoints.size());
}

void Contours::addPointToCurrentContour(SkPoint p) {
    if (this->currentContourIsEmpty()) {
        fPoints.push_back(fContourStart);
        fContourBounds = from_ffi(
                skia_rs_bo_contour_extend_rect(to_ffi(fContourBounds), to_ffi(fContourStart)));
    }
    Point point = RoundSkPoint(p);
    fPoints.push_back(point);
    fContourBounds =
            from_ffi(skia_rs_bo_contour_extend_rect(to_ffi(fContourBounds), to_ffi(point)));
}

void Contours::moveToStartOfContour(SkPoint p) { fContourStart = RoundSkPoint(p); }

void Contours::closeContourIfNeeded() {
    if (this->currentContourIsEmpty()) {
        return;
    }
    fContours.push_back({fContourBounds, SkToS32(fPoints.size())});
    fContourBounds = kEmptyRect;
}

}  // namespace contour

// ===========================================================================
// 9. Myers (namespace myers)
// ===========================================================================

namespace myers {

const Point& Segment::upper() const { return fUpper; }

const Point& Segment::lower() const { return fLower; }

std::tuple<int32_t, int32_t, int32_t, int32_t> Segment::bounds() const {
    int32_t l = 0, t = 0, r = 0, b = 0;
    skia_rs_bo_myers_segment_bounds(to_ffi(*this), &l, &t, &r, &b);
    return std::make_tuple(l, t, r, b);
}

bool Segment::isHorizontal() const {
    return skia_rs_bo_myers_segment_is_horizontal(to_ffi(*this));
}

bool Segment::isVertical() const { return skia_rs_bo_myers_segment_is_vertical(to_ffi(*this)); }

int64_t compare_slopes(const Segment& s0, const Segment& s1) {
    return skia_rs_bo_myers_compare_slopes(to_ffi(s0), to_ffi(s1));
}

bool slope_s0_less_than_slope_s1(const Segment& s0, const Segment& s1) {
    return skia_rs_bo_myers_slope_less_than(to_ffi(s0), to_ffi(s1));
}

int64_t compare_point_to_segment(Point p, const Segment& s) {
    return skia_rs_bo_myers_compare_point_to_segment(to_ffi(p), to_ffi(s));
}

bool segment_less_than_upper_to_insert(const Segment& segment, const Segment& to_insert) {
    return skia_rs_bo_myers_segment_less_than_upper_to_insert(to_ffi(segment), to_ffi(to_insert));
}

bool s0_less_than_s1_at_y(const Segment& s0, const Segment& s1, int32_t y) {
    return skia_rs_bo_myers_s0_less_than_s1_at_y(to_ffi(s0), to_ffi(s1), y);
}

bool s0_intersects_s1(const Segment& s0, const Segment& s1) {
    return skia_rs_bo_myers_s0_intersects_s1(to_ffi(s0), to_ffi(s1));
}

static std::vector<Crossing> copy_and_free_myers_crossings(SkiaRsBoMyersCrossingVec* vec) {
    const SkiaRsMyersCrossing* ptr = nullptr;
    size_t len = 0;
    skia_rs_bo_myers_crossing_vec_data(vec, &ptr, &len);
    std::vector<Crossing> out;
    out.reserve(len);
    for (size_t i = 0; i < len; ++i) {
        out.emplace_back(from_ffi(ptr[i].higher), from_ffi(ptr[i].lower));
    }
    skia_rs_bo_myers_crossing_vec_free(vec);
    return out;
}

std::vector<Crossing> myers_find_crossings(const SkSpan<const Segment> segments) {
    std::vector<SkiaRsMyersSegment> ffiSegs;
    ffiSegs.reserve(segments.size());
    for (const Segment& s : segments) {
        ffiSegs.push_back(to_ffi(s));
    }
    SkiaRsBoMyersCrossingVec* vec =
            skia_rs_bo_myers_find_crossings(ffiSegs.data(), ffiSegs.size());
    return copy_and_free_myers_crossings(vec);
}

std::vector<Crossing> brute_force_crossings(SkSpan<Segment> segments) {
    std::vector<SkiaRsMyersSegment> ffiSegs;
    ffiSegs.reserve(segments.size());
    for (const Segment& s : segments) {
        ffiSegs.push_back(to_ffi(s));
    }
    SkiaRsBoMyersCrossingVec* vec =
            skia_rs_bo_myers_brute_force_crossings(ffiSegs.data(), ffiSegs.size());
    return copy_and_free_myers_crossings(vec);
}

}  // namespace myers
