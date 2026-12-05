//! Myers plane-sweep segment intersection algorithm.
//!
//! Ported from `modules/bentleyottmann/src/Myers.cpp`.

use core::cmp::Ordering;

use crate::int96::multiply_i32_i64;

/// Integer 2D point ordered by `(y, x)` for `myers::Segment`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct MyersPoint {
    pub x: i32,
    pub y: i32,
}

impl MyersPoint {
    #[inline]
    pub const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }
}

impl Ord for MyersPoint {
    #[inline]
    fn cmp(&self, other: &Self) -> Ordering {
        (self.y, self.x).cmp(&(other.y, other.x))
    }
}

impl PartialOrd for MyersPoint {
    #[inline]
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Undirected segment storing canonical endpoints `(upper, lower)` with `upper <= lower`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct MyersSegment {
    pub upper: MyersPoint,
    pub lower: MyersPoint,
}

impl MyersSegment {
    #[inline]
    pub fn new(p0: MyersPoint, p1: MyersPoint) -> Self {
        if p0 <= p1 {
            Self {
                upper: p0,
                lower: p1,
            }
        } else {
            Self {
                upper: p1,
                lower: p0,
            }
        }
    }

    #[inline]
    pub const fn from_ordered(upper: MyersPoint, lower: MyersPoint) -> Self {
        Self { upper, lower }
    }

    #[inline]
    pub const fn upper(&self) -> MyersPoint {
        self.upper
    }

    #[inline]
    pub const fn lower(&self) -> MyersPoint {
        self.lower
    }

    /// Bounding box `(left, top, right, bottom)`.
    #[inline]
    pub fn bounds(&self) -> (i32, i32, i32, i32) {
        let (left, right) = if self.upper.x <= self.lower.x {
            (self.upper.x, self.lower.x)
        } else {
            (self.lower.x, self.upper.x)
        };
        (left, self.upper.y, right, self.lower.y)
    }

    #[inline]
    pub const fn is_horizontal(&self) -> bool {
        self.upper.y == self.lower.y
    }

    #[inline]
    pub const fn is_vertical(&self) -> bool {
        self.upper.x == self.lower.x
    }
}

impl Ord for MyersSegment {
    #[inline]
    fn cmp(&self, other: &Self) -> Ordering {
        (self.upper, self.lower).cmp(&(other.upper, other.lower))
    }
}

impl PartialOrd for MyersSegment {
    #[inline]
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Canonical pair of crossing segments ordered as `(higher, lower)` where `higher <= lower`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MyersCrossing {
    pub higher: MyersSegment,
    pub lower: MyersSegment,
}

impl MyersCrossing {
    #[inline]
    pub fn new(s0: MyersSegment, s1: MyersSegment) -> Self {
        if s0 <= s1 {
            Self {
                higher: s0,
                lower: s1,
            }
        } else {
            Self {
                higher: s1,
                lower: s0,
            }
        }
    }
}

impl Ord for MyersCrossing {
    #[inline]
    fn cmp(&self, other: &Self) -> Ordering {
        (self.higher, self.lower).cmp(&(other.higher, other.lower))
    }
}

impl PartialOrd for MyersCrossing {
    #[inline]
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// 2D cross product `d0x * d1y - d1x * d0y` in exact `i128`.
#[inline]
fn cross_i128(d0x: i64, d0y: i64, d1x: i64, d1y: i64) -> i128 {
    (d0x as i128) * (d1y as i128) - (d1x as i128) * (d0y as i128)
}

/// Compare inverse slopes `dx / dy` of `s0` and `s1`.
///
/// Horizontal segments have the largest slope (greater than all non-horizontal segments,
/// equal to each other). Returns negative if `slope(s0) < slope(s1)`, zero if equal,
/// positive if greater.
pub fn compare_slopes(s0: &MyersSegment, s1: &MyersSegment) -> i64 {
    if s0.is_horizontal() || s1.is_horizontal() {
        if s0.is_horizontal() && s1.is_horizontal() {
            return 0;
        }
        return if s0.is_horizontal() { 1 } else { -1 };
    }

    let d0x = s0.lower.x as i64 - s0.upper.x as i64;
    let d0y = s0.lower.y as i64 - s0.upper.y as i64;
    let d1x = s1.lower.x as i64 - s1.upper.x as i64;
    let d1y = s1.lower.y as i64 - s1.upper.y as i64;
    debug_assert!(d0y > 0 && d1y > 0);

    let c = cross_i128(d0x, d0y, d1x, d1y);
    if let Ok(v) = i64::try_from(c) {
        v
    } else if c < 0 {
        -1
    } else {
        1
    }
}

/// Returns `true` iff `slope(s0) < slope(s1)`.
#[inline]
pub fn slope_s0_less_than_slope_s1(s0: &MyersSegment, s1: &MyersSegment) -> bool {
    compare_slopes(s0, s1) < 0
}

/// Compare point `p` against segment `s` horizontally at `p.y`.
///
/// Returns negative if `p < s`, zero if `p` lies on `s`, positive if `p > s`.
pub fn compare_point_to_segment(p: MyersPoint, s: &MyersSegment) -> i64 {
    let u = s.upper;
    let l = s.lower;
    debug_assert!(u.y <= p.y && p.y <= l.y);

    let (left, right) = if u.x <= l.x { (u.x, l.x) } else { (l.x, u.x) };
    if p.x < left {
        return -1;
    }
    if right < p.x {
        return 1;
    }

    if s.is_horizontal() {
        return 0;
    }

    let du_to_px = p.x as i64 - u.x as i64;
    let du_to_py = p.y as i64 - u.y as i64;
    let ds_x = l.x as i64 - u.x as i64;
    let ds_y = l.y as i64 - u.y as i64;
    debug_assert!(ds_y > 0);

    let c = cross_i128(du_to_px, du_to_py, ds_x, ds_y);
    if let Ok(v) = i64::try_from(c) {
        v
    } else if c < 0 {
        -1
    } else {
        1
    }
}

/// Predicate for `lower_bound` / `partition_point` to find the insertion position for
/// `to_insert` in the active status line.
#[inline]
pub fn segment_less_than_upper_to_insert(segment: &MyersSegment, to_insert: &MyersSegment) -> bool {
    let cmp = compare_point_to_segment(to_insert.upper, segment);
    (cmp > 0) || ((cmp == 0) && slope_s0_less_than_slope_s1(segment, to_insert))
}

/// Returns `true` if `s0(y) < s1(y)`, breaking ties by `slope(s0) < slope(s1)`.
///
/// Neither `s0` nor `s1` may be horizontal.
pub fn s0_less_than_s1_at_y(s0: &MyersSegment, s1: &MyersSegment, y: i32) -> bool {
    debug_assert!(!s0.is_horizontal() && !s1.is_horizontal());

    let u0 = s0.upper;
    let l0 = s0.lower;
    let u1 = s1.upper;
    let l1 = s1.lower;

    let (left0, right0) = if u0.x <= l0.x {
        (u0.x, l0.x)
    } else {
        (l0.x, u0.x)
    };
    let (left1, right1) = if u1.x <= l1.x {
        (u1.x, l1.x)
    } else {
        (l1.x, u1.x)
    };

    if right0 < left1 {
        return true;
    } else if right1 < left0 {
        return false;
    }

    let d0x = l0.x as i64 - u0.x as i64;
    let d0y = l0.y as i64 - u0.y as i64;
    let d1x = l1.x as i64 - u1.x as i64;
    let d1y = l1.y as i64 - u1.y as i64;
    debug_assert!(d0y > 0 && d1y > 0);

    if let (Ok(d0y32), Ok(d1y32)) = (i32::try_from(d0y), i32::try_from(d1y)) {
        if let (Some(t0), Some(t1)) = (
            (u0.x as i64).checked_mul(d0y).and_then(|a| {
                (y as i64 - u0.y as i64)
                    .checked_mul(d0x)
                    .and_then(|b| a.checked_add(b))
            }),
            (u1.x as i64).checked_mul(d1y).and_then(|a| {
                (y as i64 - u1.y as i64)
                    .checked_mul(d1x)
                    .and_then(|b| a.checked_add(b))
            }),
        ) {
            let lhs = multiply_i32_i64(d1y32, t0);
            let rhs = multiply_i32_i64(d0y32, t1);
            return lhs < rhs || ((lhs == rhs) && slope_s0_less_than_slope_s1(s0, s1));
        }
    }

    let lhs = (d1y as i128)
        * ((u0.x as i128) * (d0y as i128) + (y as i128 - u0.y as i128) * (d0x as i128));
    let rhs = (d0y as i128)
        * ((u1.x as i128) * (d1y as i128) + (y as i128 - u1.y as i128) * (d1x as i128));

    lhs < rhs || ((lhs == rhs) && slope_s0_less_than_slope_s1(s0, s1))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum MyersEventKind {
    Begin = 0,
    Horizontal = 1,
    End = 2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SetupTuple {
    y_ordering: i32,
    kind: MyersEventKind,
    x_tie_breaker: i64,
    original_segment: MyersSegment,
}

#[derive(Debug, Clone, Copy)]
struct CompactEvent {
    y: i32,
    start: usize,
    end_of_begin: usize,
    end_of_horizontal: usize,
    end_of_end: usize,
}

struct MyersEventQueue {
    events: Vec<CompactEvent>,
    segment_storage: Vec<MyersSegment>,
}

impl MyersEventQueue {
    fn make(segments: &[MyersSegment]) -> Self {
        let mut event_ordering = Vec::with_capacity(segments.len() * 2);
        for &s in segments {
            if s.upper == s.lower {
                continue;
            }
            if s.is_horizontal() {
                event_ordering.push(SetupTuple {
                    y_ordering: s.upper.y,
                    kind: MyersEventKind::Horizontal,
                    x_tie_breaker: -(s.upper.x as i64),
                    original_segment: s,
                });
            } else {
                event_ordering.push(SetupTuple {
                    y_ordering: s.upper.y,
                    kind: MyersEventKind::Begin,
                    x_tie_breaker: -(s.upper.x as i64),
                    original_segment: s,
                });
                event_ordering.push(SetupTuple {
                    y_ordering: s.lower.y,
                    kind: MyersEventKind::End,
                    x_tie_breaker: -(s.lower.x as i64),
                    original_segment: s,
                });
            }
        }

        if event_ordering.is_empty() {
            return Self {
                events: Vec::new(),
                segment_storage: Vec::new(),
            };
        }

        event_ordering.sort_by_key(|t| {
            (t.y_ordering, t.kind, t.x_tie_breaker, t.original_segment)
        });
        event_ordering.dedup();

        let mut events = Vec::new();
        let mut segment_storage = Vec::with_capacity(event_ordering.len());

        let mut current_y = event_ordering[0].y_ordering;
        let mut start = 0usize;
        let mut end_of_begin = 0usize;
        let mut end_of_horizontal = 0usize;
        let mut end_of_end = 0usize;

        for tuple in event_ordering {
            if current_y != tuple.y_ordering {
                events.push(CompactEvent {
                    y: current_y,
                    start,
                    end_of_begin,
                    end_of_horizontal,
                    end_of_end,
                });
                let pos = segment_storage.len();
                start = pos;
                end_of_begin = pos;
                end_of_horizontal = pos;
                current_y = tuple.y_ordering;
            }

            segment_storage.push(tuple.original_segment);
            let count = segment_storage.len();
            match tuple.kind {
                MyersEventKind::Begin => {
                    end_of_begin = count;
                    end_of_horizontal = count;
                    end_of_end = count;
                }
                MyersEventKind::Horizontal => {
                    end_of_horizontal = count;
                    end_of_end = count;
                }
                MyersEventKind::End => {
                    end_of_end = count;
                }
            }
        }

        events.push(CompactEvent {
            y: current_y,
            start,
            end_of_begin,
            end_of_horizontal,
            end_of_end,
        });

        Self {
            events,
            segment_storage,
        }
    }
}

struct CrossingAccumulator {
    crossings: Vec<MyersCrossing>,
}

impl CrossingAccumulator {
    fn new() -> Self {
        Self {
            crossings: Vec::new(),
        }
    }

    fn record_crossing(&mut self, s0: MyersSegment, s1: MyersSegment) {
        // Endpoints with no possible interior overlap.
        if s0.upper == s1.lower || s0.lower == s1.upper {
            return;
        }
        // Shared upper or lower endpoints only overlap if collinear.
        if (s0.upper == s1.upper || s0.lower == s1.lower) && compare_slopes(&s0, &s1) != 0 {
            return;
        }
        self.crossings.push(MyersCrossing::new(s0, s1));
    }

    fn finish(self) -> Vec<MyersCrossing> {
        self.crossings
    }
}

const LEFT_STATUS_SENTINEL: MyersSegment = MyersSegment::from_ordered(
    MyersPoint::new(i32::MIN, i32::MIN),
    MyersPoint::new(i32::MIN, i32::MAX),
);

const RIGHT_STATUS_SENTINEL: MyersSegment = MyersSegment::from_ordered(
    MyersPoint::new(i32::MAX, i32::MIN),
    MyersPoint::new(i32::MAX, i32::MAX),
);

struct MyersSweepLine {
    status: Vec<MyersSegment>,
    crossings: CrossingAccumulator,
}

impl MyersSweepLine {
    fn new() -> Self {
        Self {
            status: vec![LEFT_STATUS_SENTINEL, RIGHT_STATUS_SENTINEL],
            crossings: CrossingAccumulator::new(),
        }
    }

    fn handle_event(
        &mut self,
        y: i32,
        beginnings: &[MyersSegment],
        horizontals: &[MyersSegment],
        endings: &[MyersSegment],
    ) {
        self.sort_and_record(y);
        self.handle_beginnings(beginnings);
        self.handle_horizontals(horizontals);
        self.handle_endings(endings);
    }

    fn finish(self) -> Vec<MyersCrossing> {
        debug_assert_eq!(self.status.len(), 2);
        self.crossings.finish()
    }

    fn sort_and_record(&mut self, y: i32) {
        if self.status.len() <= 3 {
            return;
        }
        for i in 2..(self.status.len() - 1) {
            let t = self.status[i];
            let mut j = i;
            while j > 1 && s0_less_than_s1_at_y(&t, &self.status[j - 1], y) {
                self.crossings.record_crossing(t, self.status[j - 1]);
                self.status[j] = self.status[j - 1];
                j -= 1;
            }
            self.status[j] = t;
        }
    }

    fn check_crossings_left_and_right<F>(&mut self, segment: MyersSegment, insertion_point: usize, check: F)
    where
        F: Fn(&MyersSegment) -> bool,
    {
        // Walk left from insertion_point - 1 down to index 1 (excluding left sentinel at 0).
        let mut left = insertion_point;
        while left > 1 {
            left -= 1;
            let cand = self.status[left];
            if check(&cand) {
                self.crossings.record_crossing(segment, cand);
            } else {
                break;
            }
        }

        // Walk right from insertion_point up to len - 2 (excluding right sentinel at len - 1).
        let right_limit = self.status.len() - 1;
        let mut right = insertion_point;
        while right < right_limit {
            let cand = self.status[right];
            if check(&cand) {
                self.crossings.record_crossing(segment, cand);
                right += 1;
            } else {
                break;
            }
        }
    }

    fn handle_beginnings(&mut self, inserting: &[MyersSegment]) {
        for &s in inserting {
            let active_end = self.status.len() - 1;
            let insertion_point = 1 + self.status[1..active_end]
                .partition_point(|seg| segment_less_than_upper_to_insert(seg, &s));

            self.check_crossings_left_and_right(s, insertion_point, |to_check| {
                compare_point_to_segment(s.upper, to_check) == 0
            });

            self.status.insert(insertion_point, s);
        }
    }

    fn handle_horizontals(&mut self, horizontals: &[MyersSegment]) {
        for &s in horizontals {
            let active_end = self.status.len() - 1;
            let insertion_point = 1 + self.status[1..active_end]
                .partition_point(|seg| segment_less_than_upper_to_insert(seg, &s));

            self.check_crossings_left_and_right(s, insertion_point, |to_check| {
                compare_point_to_segment(s.upper, to_check) <= 0
                    && compare_point_to_segment(s.lower, to_check) >= 0
            });

            self.status.insert(insertion_point, s);
        }

        self.handle_endings(horizontals);
    }

    fn handle_endings(&mut self, removing: &[MyersSegment]) {
        for &s in removing {
            let old_len = self.status.len();
            self.status.retain(|seg| *seg != s);
            debug_assert!(self.status.len() < old_len);
        }
    }
}

/// Find all segment crossings using Myers' plane-sweep algorithm.
pub fn myers_find_crossings(segments: &[MyersSegment]) -> Vec<MyersCrossing> {
    let event_queue = MyersEventQueue::make(segments);
    let mut sweep_line = MyersSweepLine::new();

    for ev in &event_queue.events {
        let beginnings = &event_queue.segment_storage[ev.start..ev.end_of_begin];
        let horizontals = &event_queue.segment_storage[ev.end_of_begin..ev.end_of_horizontal];
        let endings = &event_queue.segment_storage[ev.end_of_horizontal..ev.end_of_end];
        sweep_line.handle_event(ev.y, beginnings, horizontals, endings);
    }

    sweep_line.finish()
}

/// Exact segment intersection predicate from "Robust Plane Sweep for Intersecting Segments" p. 10.
pub fn s0_intersects_s1(s0: &MyersSegment, s1: &MyersSegment) -> bool {
    if s1.upper.y < s0.upper.y || (s1.upper.y == s0.upper.y && s1.lower.y > s0.lower.y) {
        return s0_intersects_s1(s1, s0);
    }

    debug_assert!(s0.upper.y <= s1.upper.y);

    let (left0, top0, right0, bottom0) = s0.bounds();
    let (left1, top1, right1, bottom1) = s1.bounds();
    if right1 < left0 || right0 < left1 || bottom1 < top0 || bottom0 < top1 {
        return false;
    }

    let u0 = s0.upper;
    let l0 = s0.lower;
    let u1 = s1.upper;
    let l1 = s1.lower;

    let d0x = l0.x as i64 - u0.x as i64;
    let d0y = l0.y as i64 - u0.y as i64;
    let d1x = l1.x as i64 - u1.x as i64;
    let d1y = l1.y as i64 - u1.y as i64;

    let u0_to_u1_x = u1.x as i64 - u0.x as i64;
    let u0_to_u1_y = u1.y as i64 - u0.y as i64;
    let d0_x_u0_to_u1 = cross_i128(d0x, d0y, u0_to_u1_x, u0_to_u1_y);
    if d0_x_u0_to_u1 == 0 {
        return true;
    }

    if l1.y <= l0.y {
        let u0_to_l1_x = l1.x as i64 - u0.x as i64;
        let u0_to_l1_y = l1.y as i64 - u0.y as i64;
        let d0_x_u0_to_l1 = cross_i128(d0x, d0y, u0_to_l1_x, u0_to_l1_y);
        if d0_x_u0_to_l1 == 0 {
            return true;
        }
        (d0_x_u0_to_u1 ^ d0_x_u0_to_l1) < 0
    } else {
        let u1_to_l0_x = l0.x as i64 - u1.x as i64;
        let u1_to_l0_y = l0.y as i64 - u1.y as i64;
        let d1_x_u1_to_l0 = cross_i128(d1x, d1y, u1_to_l0_x, u1_to_l0_y);
        if d1_x_u1_to_l0 == 0 {
            return true;
        }
        (d0_x_u0_to_u1 ^ d1_x_u1_to_l0) >= 0
    }
}

/// Brute-force reference implementation matching `myers::brute_force_crossings`.
///
/// Filters zero-length segments, sorts and deduplicates segments, then tests every pair
/// with [`s0_intersects_s1`] and records valid crossings through `CrossingAccumulator`.
pub fn brute_force_crossings(segments: &[MyersSegment]) -> Vec<MyersCrossing> {
    let mut clean: Vec<MyersSegment> = segments
        .iter()
        .copied()
        .filter(|s| s.upper != s.lower)
        .collect();
    clean.sort();
    clean.dedup();

    let mut crossings = CrossingAccumulator::new();
    if clean.len() >= 2 {
        for i in 0..(clean.len() - 1) {
            for j in (i + 1)..clean.len() {
                if s0_intersects_s1(&clean[i], &clean[j]) {
                    crossings.record_crossing(clean[i], clean[j]);
                }
            }
        }
    }
    crossings.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seg(x0: i32, y0: i32, x1: i32, y1: i32) -> MyersSegment {
        MyersSegment::new(MyersPoint::new(x0, y0), MyersPoint::new(x1, y1))
    }

    #[test]
    fn segment_ctor_and_predicates() {
        let s = seg(1, 1, 0, 0);
        assert_eq!(s.upper(), MyersPoint::new(0, 0));
        assert_eq!(s.lower(), MyersPoint::new(1, 1));
        assert!(!s.is_horizontal());
        assert!(!s.is_vertical());

        let v = seg(0, 1, 0, 0);
        assert_eq!(v.upper(), MyersPoint::new(0, 0));
        assert_eq!(v.lower(), MyersPoint::new(0, 1));
        assert!(v.is_vertical());
        assert!(!v.is_horizontal());

        let h = seg(5, 2, -3, 2);
        assert_eq!(h.upper(), MyersPoint::new(-3, 2));
        assert_eq!(h.lower(), MyersPoint::new(5, 2));
        assert!(h.is_horizontal());
        assert_eq!(h.bounds(), (-3, 2, 5, 2));
    }

    #[test]
    fn slope_and_insertion_predicates() {
        let s0 = seg(0, 0, 1, 1);
        let s1 = seg(0, 0, -1, 1);
        assert!(!slope_s0_less_than_slope_s1(&s0, &s1));
        assert!(slope_s0_less_than_slope_s1(&s1, &s0));
        assert!(!slope_s0_less_than_slope_s1(&s0, &s0));

        let h0 = seg(-2, 0, 1, 0);
        let h1 = seg(-1, 0, 2, 0);
        assert!(!slope_s0_less_than_slope_s1(&h0, &h1));
        assert!(!slope_s0_less_than_slope_s1(&h1, &h0));
        assert!(slope_s0_less_than_slope_s1(&s0, &h0));
        assert!(!slope_s0_less_than_slope_s1(&h0, &s0));

        // segment_less_than_upper_to_insert
        let a = seg(-10, -10, 10, 10);
        let b = seg(10, -10, -10, 10);
        let to_insert = seg(0, 0, 0, 3);
        let sweep = [b, a];
        let idx = sweep.partition_point(|seg| segment_less_than_upper_to_insert(seg, &to_insert));
        assert_eq!(idx, 1);
        assert_eq!(sweep[idx], a);
        assert_eq!(sweep[idx - 1], b);
    }

    #[test]
    fn less_than_at_y_cases() {
        let s0 = seg(-2, -2, 2, 2);
        let s1 = seg(2, -2, -2, 2);
        assert!(s0_less_than_s1_at_y(&s0, &s1, -1));
        assert!(!s0_less_than_s1_at_y(&s1, &s0, -1));
        assert!(!s0_less_than_s1_at_y(&s0, &s1, 0));
        assert!(s0_less_than_s1_at_y(&s1, &s0, 0));
        assert!(!s0_less_than_s1_at_y(&s0, &s1, 1));
        assert!(s0_less_than_s1_at_y(&s1, &s0, 1));

        let a = seg(-2, -100, -2, 89);
        let b = seg(6, -70, -2, 72);
        assert!(!s0_less_than_s1_at_y(&a, &b, 72));
    }

    #[test]
    fn inner_intersection_exhaustive_grid() {
        for x0 in -10..=10 {
            for x1 in -10..=10 {
                for x2 in -10..=10 {
                    for x3 in -10..=10 {
                        let s0 = seg(x0, 0, x1, 1);
                        let s1 = seg(x2, 0, x3, 1);
                        let actual = s0_intersects_s1(&s0, &s1);
                        let expected = (x0 <= x2 && x3 <= x1) || (x2 <= x0 && x1 <= x3);
                        assert_eq!(actual, expected);
                    }
                }
            }
        }
    }

    #[test]
    fn myers_matches_brute_force_all_regression_cases() {
        let tests: Vec<Vec<MyersSegment>> = vec![
            vec![seg(-58, -100, 75, 105), seg(149, -58, -156, 49), seg(-34, -55, 37, 49), seg(-58, -100, 75, 105), seg(-147, -229, 143, 220)],
            vec![seg(-57, -138, 56, 178), seg(14, -146, -22, 132)],
            vec![seg(-4, -23, -11, 11), seg(6, -2, -11, 11), seg(159, -244, -159, 233)],
            vec![seg(-7, -22, 10, 14), seg(-7, -71, -7, 80), seg(-7, -22, -4, 5)],
            vec![seg(91, -22, -93, 24), seg(31, -18, -25, 7), seg(-25, 7, 33, 12), seg(-26, -24, 18, 20)],
            vec![seg(2, -21, -16, 7), seg(-45, -28, 51, 35), seg(39, -48, -53, 44), seg(-16, 7, 26, 7)],
            vec![seg(142, -82, -128, 64), seg(208, -16, -217, -3), seg(91, -22, -93, 24), seg(31, -18, -25, 7), seg(-25, 7, 33, 12)],
            vec![seg(-159, -101, 167, 91), seg(-96, -117, 99, 117), seg(-16, -21, 12, 35), seg(-48, -55, 33, 63), seg(-16, -21, 26, 41)],
            vec![seg(-51, -18, 34, 1), seg(189, -169, -171, 150), seg(24, -8, -5, 7), seg(24, -8, -26, 16), seg(54, -22, -36, 20)],
            vec![seg(-29, -3, 15, -3), seg(-28, -7, 15, -3)],
            vec![seg(20, -149, -32, 130), seg(-29, -3, 15, -3), seg(-28, -7, 15, -3)],
            vec![seg(-32, -8, 16, -8), seg(-28, -104, 23, 88), seg(-17, -11, 16, -8)],
            vec![seg(-59, -9, 48, 11), seg(-59, -9, 75, -9), seg(173, -20, -178, 13)],
            vec![seg(-11, 1, 12, 1), seg(-42, -35, 54, 29)],
            vec![seg(14, -11, -15, -2), seg(-9, -2, 13, -2)],
            vec![seg(-38, 7, 47, 7), seg(-148, 6, 166, 7)],
            vec![seg(-26, -22, 9, 21), seg(-32, -28, 13, 17)],
            vec![seg(23, -2, -12, 3), seg(22, -13, -5, 2)],
            vec![seg(-2, -100, -2, 89), seg(6, -70, -2, 72)],
            vec![seg(8, -1, -8, 19), seg(-130, -93, 137, 85)],
            vec![seg(-39, -111, 25, 119), seg(-26, -112, 25, 119)],
            vec![seg(-9, -5, 16, -5), seg(90, -134, -71, 144)],
            vec![seg(-1, -1, 1, 1), seg(1, -1, -1, 1)],
            vec![seg(-1, -1, -1, 1), seg(1, -1, 1, 1)],
            vec![seg(-1, -1, 1, -1), seg(-1, 1, 1, 1)],
            vec![seg(-2, 1, 1, 1), seg(-1, 1, 2, 1)],
            vec![seg(0, -100, 0, -50), seg(100, -100, -100, 100)],
            vec![seg(0, 100, 0, 50), seg(100, -100, -100, 100)],
            vec![seg(0, -101, 0, -50), seg(100, -100, -100, 100)],
            vec![seg(0, 0, 0, 50), seg(100, -100, -100, 100)],
            vec![seg(-10, -10, 10, 10), seg(-10, -10, 11, 11), seg(10, -10, -10, 10)],
            vec![seg(10, -10, -10, 10), seg(10, -10, -11, 11), seg(-10, -10, 10, 10)],
            vec![seg(-11, -11, 10, 10), seg(-10, -10, 11, 11), seg(10, -10, -10, 10)],
        ];

        for (idx, segments) in tests.iter().enumerate() {
            let mut myers_res = myers_find_crossings(segments);
            let mut brute_res = brute_force_crossings(segments);
            myers_res.sort();
            brute_res.sort();

            // No duplicate crossings in either result.
            let myers_len = myers_res.len();
            let mut myers_dedup = myers_res.clone();
            myers_dedup.dedup();
            assert_eq!(myers_len, myers_dedup.len(), "duplicate in myers case {idx}");

            let brute_len = brute_res.len();
            let mut brute_dedup = brute_res.clone();
            brute_dedup.dedup();
            assert_eq!(brute_len, brute_dedup.len(), "duplicate in brute case {idx}");

            assert_eq!(myers_res, brute_res, "mismatch on regression case {idx}");
        }
    }

    #[test]
    fn myers_matches_brute_force_pseudo_random() {
        // Deterministic LCG fuzz test covering 100 random segment sets of 40 segments each.
        let mut seed: u64 = 0x1234_5678_9abc_def0;
        let mut next_i32 = |lo: i32, hi: i32| -> i32 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let span = (hi - lo + 1) as u64;
            lo + ((seed >> 32) % span) as i32
        };

        for trial in 0..100 {
            let mut segs = Vec::with_capacity(40);
            for _ in 0..40 {
                let x0 = next_i32(-200, 200);
                let y0 = next_i32(-200, 200);
                let x1 = next_i32(-200, 200);
                let y1 = next_i32(-200, 200);
                if x0 != x1 || y0 != y1 {
                    segs.push(seg(x0, y0, x1, y1));
                }
            }
            let mut m = myers_find_crossings(&segs);
            let mut b = brute_force_crossings(&segs);
            m.sort();
            b.sort();
            assert_eq!(m, b, "mismatch on random trial {trial}");
        }
    }
}
