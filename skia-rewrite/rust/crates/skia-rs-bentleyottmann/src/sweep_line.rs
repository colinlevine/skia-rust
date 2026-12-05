//! Active sweep-line status structure for Bentley-Ottmann intersection finding.
//!
//! Ported from `modules/bentleyottmann/src/SweepLine.cpp`.

use crate::event_queue::{
    DeletionSegmentSet, EventQueueSink, InsertionSegmentSet, SweepLineHandler,
};
use crate::point::Point;
use crate::segment::{intersect, less_than_at, point_less_than_segment_in_x, Crossing, Segment};

/// Left sentinel vertical line at `x = -i32::MAX`.
pub const LEFT_SENTINEL: Segment = Segment::new(
    Point::new(-i32::MAX, -i32::MAX),
    Point::new(-i32::MAX, i32::MAX),
);

/// Right sentinel vertical line at `x = i32::MAX`.
pub const RIGHT_SENTINEL: Segment = Segment::new(
    Point::new(i32::MAX, -i32::MAX),
    Point::new(i32::MAX, i32::MAX),
);

/// Verify that all adjacent segments in `sweep_line` are strictly ordered left-to-right at `y`.
pub fn verify_slice(sweep_line: &[Segment], y: i32) -> bool {
    sweep_line
        .windows(2)
        .all(|pair| less_than_at(&pair[0], &pair[1], y))
}

/// Compact `sweep_line` in place, removing segments whose lower endpoint equals `event_point`
/// or that appear in `removing`. Returns the new length.
pub fn filter_deletions_slice(
    sweep_line: &mut [Segment],
    event_point: Point,
    removing: &[Segment],
) -> usize {
    let mut write = 0usize;
    if removing.is_empty() {
        for read in 0..sweep_line.len() {
            let s = sweep_line[read];
            if s.lower() != event_point {
                sweep_line[write] = s;
                write += 1;
            }
        }
    } else {
        for read in 0..sweep_line.len() {
            let s = sweep_line[read];
            if s.lower() != event_point && !removing.contains(&s) {
                sweep_line[write] = s;
                write += 1;
            }
        }
    }
    write
}

/// Locate the insertion index for `event_point` in `sweep_line` and compute up to 2 newly
/// adjacent crossings (without mutating `sweep_line`).
pub fn find_insertion_and_crossings(
    sweep_line: &[Segment],
    event_point: Point,
    inserting: &[Segment],
) -> (usize, [Option<Crossing>; 2]) {
    let right_of_insertion =
        sweep_line.partition_point(|s| !point_less_than_segment_in_x(event_point, s));
    debug_assert!(right_of_insertion > 0 && right_of_insertion < sweep_line.len());

    let left_seg = sweep_line[right_of_insertion - 1];
    let right_seg = sweep_line[right_of_insertion];

    let mut crossings = [None, None];
    if inserting.is_empty() {
        if let Some(cp) = intersect(&left_seg, &right_seg) {
            crossings[0] = Some(Crossing {
                s0: left_seg,
                s1: right_seg,
                crossing: cp,
            });
        }
    } else {
        let first = inserting[0];
        let last = inserting[inserting.len() - 1];
        if let Some(cp) = intersect(&left_seg, &first) {
            crossings[0] = Some(Crossing {
                s0: left_seg,
                s1: first,
                crossing: cp,
            });
        }
        if let Some(cp) = intersect(&last, &right_seg) {
            crossings[1] = Some(Crossing {
                s0: last,
                s1: right_seg,
                crossing: cp,
            });
        }
    }

    (right_of_insertion, crossings)
}

/// Sweep-line status vector bounded by `LEFT_SENTINEL` and `RIGHT_SENTINEL`.
#[derive(Debug, Clone)]
pub struct SweepLine {
    sweep_line: Vec<Segment>,
}

impl Default for SweepLine {
    fn default() -> Self {
        Self::new()
    }
}

impl SweepLine {
    pub fn new() -> Self {
        let mut sweep_line = Vec::with_capacity(8);
        sweep_line.push(LEFT_SENTINEL);
        sweep_line.push(RIGHT_SENTINEL);
        Self { sweep_line }
    }

    #[inline]
    pub fn segments(&self) -> &[Segment] {
        &self.sweep_line
    }

    #[inline]
    pub fn verify(&self, y: i32) -> bool {
        verify_slice(&self.sweep_line, y)
    }

    pub fn insert_segment_at(&mut self, idx: usize, s: Segment) {
        self.sweep_line.insert(idx, s);
    }
}

impl SweepLineHandler for SweepLine {
    fn handle_deletions(&mut self, event_point: Point, removing: &DeletionSegmentSet) {
        if removing.is_empty() {
            self.sweep_line.retain(|s| s.lower() != event_point);
        } else {
            self.sweep_line
                .retain(|s| s.lower() != event_point && !removing.contains(s));
        }
    }

    fn handle_insertions_and_check_for_new_crossings(
        &mut self,
        event_point: Point,
        inserting: &InsertionSegmentSet,
        queue: &mut dyn EventQueueSink,
    ) {
        let ordered: Vec<Segment> = inserting.iter().map(|w| w.0).collect();
        let (right_of_insertion, crossings) =
            find_insertion_and_crossings(&self.sweep_line, event_point, &ordered);

        for c in crossings.into_iter().flatten() {
            queue.add_crossing(c.crossing, c.s0, c.s1);
        }

        if !ordered.is_empty() {
            self.sweep_line
                .splice(right_of_insertion..right_of_insertion, ordered);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event_queue::SlopeOrderedSegment;
    use crate::segment::{
        rounded_point_less_than_segment_in_x_lower, rounded_point_less_than_segment_in_x_upper,
    };

    struct CollectCrossings(Vec<Crossing>);
    impl EventQueueSink for CollectCrossings {
        fn add_crossing(&mut self, crossing_point: Point, s0: Segment, s1: Segment) {
            self.0.push(Crossing {
                s0,
                s1,
                crossing: crossing_point,
            });
        }
    }

    #[test]
    fn sweep_line_rounded_search() {
        let mut sl = SweepLine::new();
        let s0 = Segment::new(Point::new(-100, -100), Point::new(100, 100));
        let s1 = Segment::new(Point::new(100, -100), Point::new(-100, 100));
        sl.insert_segment_at(1, s0);
        sl.insert_segment_at(2, s1);

        let crossing = Point::new(0, 0);
        let segs = sl.segments();
        let l = segs.partition_point(|s| rounded_point_less_than_segment_in_x_lower(s, crossing));
        let r = l
            + segs[l..]
                .partition_point(|s| rounded_point_less_than_segment_in_x_upper(s, crossing));
        assert_eq!(l, 1);
        assert_eq!(r, 3);
    }

    #[test]
    fn sweep_line_three_segments_introduces_crossing() {
        let mut sl = SweepLine::new();
        assert!(sl.verify(0));

        let p0 = Point::new(-100, -100);
        let p1 = Point::new(100, 100);
        let p2 = Point::new(100, -100);
        let p3 = Point::new(-100, 100);
        let p4 = Point::new(0, -100);
        let p5 = Point::new(0, -50);
        let s0 = Segment::new(p0, p1);
        let s1 = Segment::new(p2, p3);
        let s2 = Segment::new(p4, p5);

        let mut eq = CollectCrossings(Vec::new());

        let mut ins = InsertionSegmentSet::new();
        ins.insert(SlopeOrderedSegment(s0));
        sl.handle_insertions_and_check_for_new_crossings(p0, &ins, &mut eq);
        assert_eq!(sl.segments().len(), 3);
        assert!(sl.verify(-99));

        ins.clear();
        ins.insert(SlopeOrderedSegment(s2));
        sl.handle_insertions_and_check_for_new_crossings(p4, &ins, &mut eq);
        assert_eq!(sl.segments().len(), 4);
        assert!(sl.verify(-99));

        ins.clear();
        ins.insert(SlopeOrderedSegment(s1));
        sl.handle_insertions_and_check_for_new_crossings(p2, &ins, &mut eq);
        assert_eq!(sl.segments().len(), 5);
        assert_eq!(eq.0.len(), 0);
        assert!(sl.verify(-99));

        // Lower s2 introduces crossing between s0 and s1
        let del = DeletionSegmentSet::new();
        ins.clear();
        sl.handle_deletions(p5, &del);
        assert_eq!(sl.segments().len(), 4);
        sl.handle_insertions_and_check_for_new_crossings(p5, &ins, &mut eq);
        assert_eq!(eq.0.len(), 1);
        assert_eq!(eq.0[0].crossing, Point::new(0, 0));
        assert!(sl.verify(-51));

        // Handle crossing at (0, 0)
        let mut del = DeletionSegmentSet::new();
        del.insert(s0);
        del.insert(s1);
        ins.insert(SlopeOrderedSegment(s0));
        ins.insert(SlopeOrderedSegment(s1));
        assert!(sl.verify(-1));
        sl.handle_deletions(Point::new(0, 0), &del);
        sl.handle_insertions_and_check_for_new_crossings(Point::new(0, 0), &ins, &mut eq);
        assert_eq!(sl.segments().len(), 4);
        assert!(sl.verify(1));

        // End s1 and s0
        sl.handle_deletions(p3, &DeletionSegmentSet::new());
        sl.handle_insertions_and_check_for_new_crossings(p3, &InsertionSegmentSet::new(), &mut eq);
        assert_eq!(sl.segments().len(), 3);
        sl.handle_deletions(p1, &DeletionSegmentSet::new());
        sl.handle_insertions_and_check_for_new_crossings(p1, &InsertionSegmentSet::new(), &mut eq);
        assert_eq!(sl.segments().len(), 2);
        assert!(sl.verify(99));
    }
}
