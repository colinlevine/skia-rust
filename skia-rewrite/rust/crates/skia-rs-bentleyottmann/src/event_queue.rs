//! Plane-sweep event queue for Bentley-Ottmann intersection finding.
//!
//! Ported from `modules/bentleyottmann/src/EventQueue.cpp`.

use core::cmp::Ordering;
use std::collections::BTreeSet;

use crate::point::Point;
use crate::segment::{compare_slopes, Crossing, Segment};

/// Wrapper around [`Segment`] ordering strictly by [`compare_slopes`], matching
/// `bentleyottmann::OrderBySlope` / `InsertionSegmentSet`.
#[derive(Debug, Clone, Copy)]
pub struct SlopeOrderedSegment(pub Segment);

impl PartialEq for SlopeOrderedSegment {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        compare_slopes(&self.0, &other.0) == 0
    }
}

impl Eq for SlopeOrderedSegment {}

impl Ord for SlopeOrderedSegment {
    #[inline]
    fn cmp(&self, other: &Self) -> Ordering {
        compare_slopes(&self.0, &other.0).cmp(&0)
    }
}

impl PartialOrd for SlopeOrderedSegment {
    #[inline]
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Segment set ordered by `(upper, lower)` for deletions.
pub type DeletionSegmentSet = BTreeSet<Segment>;

/// Segment set ordered by slope for sweep-line insertions.
pub type InsertionSegmentSet = BTreeSet<SlopeOrderedSegment>;

/// Event payload ordered by variant discriminant: `Lower < Cross < Upper`.
#[derive(Debug, Clone, Copy)]
pub enum EventType {
    Lower,
    Cross { s0: Segment, s1: Segment },
    Upper { s: Segment },
}

impl EventType {
    #[inline]
    fn discriminant_order(&self) -> u8 {
        match self {
            EventType::Lower => 0,
            EventType::Cross { .. } => 1,
            EventType::Upper { .. } => 2,
        }
    }
}

impl PartialEq for EventType {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for EventType {}

impl Ord for EventType {
    #[inline]
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (EventType::Lower, EventType::Lower) => Ordering::Equal,
            (
                EventType::Cross { s0: a0, s1: a1 },
                EventType::Cross { s0: b0, s1: b1 },
            ) => (a0.p0, a0.p1, a1.p0, a1.p1).cmp(&(b0.p0, b0.p1, b1.p0, b1.p1)),
            (EventType::Upper { s: a }, EventType::Upper { s: b }) => {
                (a.p0, a.p1).cmp(&(b.p0, b.p1))
            }
            _ => self.discriminant_order().cmp(&other.discriminant_order()),
        }
    }
}

impl PartialOrd for EventType {
    #[inline]
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Queue event ordered by `(where_pt, event_type)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Event {
    pub where_pt: Point,
    pub event_type: EventType,
}

/// Callback sink used by [`SweepLineHandler`] to enqueue discovered crossings.
pub trait EventQueueSink {
    fn add_crossing(&mut self, crossing_point: Point, s0: Segment, s1: Segment);
}

/// Sweep-line interface driven by [`EventQueue::handle_next_event_point`].
pub trait SweepLineHandler {
    fn handle_deletions(&mut self, event_point: Point, removing: &DeletionSegmentSet);
    fn handle_insertions_and_check_for_new_crossings(
        &mut self,
        event_point: Point,
        inserting: &InsertionSegmentSet,
        queue: &mut dyn EventQueueSink,
    );
}

/// Output of processing all events sharing a single event point (used both internally
/// and across the C++ bridge for `EventQueue::handleNextEventPoint`).
#[derive(Debug, Clone, Default)]
pub struct EventPointBatch {
    pub has_lower: bool,
    pub deletions: Vec<Segment>,
    pub insertions: Vec<Segment>,
    pub new_lower_points: Vec<Point>,
}

/// Validate coordinate bounds for a slice of segments (returns `false` if difference overflows `i32`).
pub fn validate_segment_bounds(segments: &[Segment]) -> bool {
    let mut left = Point::largest().x;
    let mut top = Point::largest().y;
    let mut right = Point::smallest().x;
    let mut bottom = Point::smallest().y;

    for s in segments {
        let (l, t, r, b) = s.bounds();
        left = left.min(l);
        top = top.min(t);
        right = right.max(r);
        bottom = bottom.max(b);
    }

    !Point::difference_too_big(Point::new(left, top), Point::new(right, bottom))
}

/// Classify all events at a single `event_point` into deletions, slope-ordered insertions,
/// and newly generated `Lower` event points.
pub fn process_event_point_events(
    last_event_point: Point,
    event_point: Point,
    events: &[Event],
) -> EventPointBatch {
    debug_assert!(last_event_point < event_point);

    let mut has_lower = false;
    let mut deletion_set = DeletionSegmentSet::new();
    let mut insertion_set = InsertionSegmentSet::new();
    let mut new_lower_points = Vec::new();

    for ev in events {
        debug_assert_eq!(ev.where_pt, event_point);
        match ev.event_type {
            EventType::Lower => {
                has_lower = true;
            }
            EventType::Cross { s0, s1 } => {
                deletion_set.insert(s0);
                deletion_set.insert(s1);
                insertion_set.insert(SlopeOrderedSegment(s0));
                insertion_set.insert(SlopeOrderedSegment(s1));
            }
            EventType::Upper { s } => {
                insertion_set.insert(SlopeOrderedSegment(s));
                let lower = s.lower();
                debug_assert_ne!(lower, s.upper());
                debug_assert!(event_point < lower);
                new_lower_points.push(lower);
            }
        }
    }

    EventPointBatch {
        has_lower,
        deletions: deletion_set.into_iter().collect(),
        insertions: insertion_set.into_iter().map(|w| w.0).collect(),
        new_lower_points,
    }
}

/// Ordered Bentley-Ottmann event queue.
#[derive(Debug, Clone)]
pub struct EventQueue {
    last_event_point: Point,
    deletion_set: DeletionSegmentSet,
    insertion_set: InsertionSegmentSet,
    queue: BTreeSet<Event>,
    crossings: Vec<Crossing>,
}

impl Default for EventQueue {
    fn default() -> Self {
        Self::from_queue(BTreeSet::new())
    }
}

impl EventQueue {
    pub fn from_queue(queue: BTreeSet<Event>) -> Self {
        Self {
            last_event_point: Point::smallest(),
            deletion_set: DeletionSegmentSet::new(),
            insertion_set: InsertionSegmentSet::new(),
            queue,
            crossings: Vec::new(),
        }
    }

    /// Build an event queue from `segments`, returning `None` if their coordinate bounds
    /// exceed `i32` difference range (including empty input, matching `EventQueue::Make`).
    pub fn make(segments: &[Segment]) -> Option<Self> {
        let mut queue = BTreeSet::new();

        let mut left = Point::largest().x;
        let mut top = Point::largest().y;
        let mut right = Point::smallest().x;
        let mut bottom = Point::smallest().y;

        for &s in segments {
            let (l, t, r, b) = s.bounds();
            left = left.min(l);
            top = top.min(t);
            right = right.max(r);
            bottom = bottom.max(b);

            queue.insert(Event {
                where_pt: s.upper(),
                event_type: EventType::Upper { s },
            });
        }

        if Point::difference_too_big(Point::new(left, top), Point::new(right, bottom)) {
            return None;
        }

        Some(Self::from_queue(queue))
    }

    pub fn add(&mut self, event: Event) {
        debug_assert!(self.last_event_point < event.where_pt);
        self.queue.insert(event);
    }

    #[inline]
    pub fn has_more_events(&self) -> bool {
        !self.queue.is_empty()
    }

    pub fn pop_next_event(&mut self) -> Option<Event> {
        let first = *self.queue.iter().next()?;
        self.queue.remove(&first);
        Some(first)
    }

    pub fn handle_next_event_point<H: SweepLineHandler>(&mut self, handler: &mut H) {
        debug_assert!(!self.queue.is_empty());

        self.deletion_set.clear();
        self.insertion_set.clear();

        let event_point = match self.queue.iter().next() {
            Some(e) => e.where_pt,
            None => return,
        };

        debug_assert!(self.last_event_point < event_point);
        self.last_event_point = event_point;

        let mut at_point = Vec::new();
        while let Some(&ev) = self.queue.iter().next() {
            if ev.where_pt != event_point {
                break;
            }
            self.queue.remove(&ev);
            at_point.push(ev);
        }

        let mut has_lower = false;
        for ev in at_point {
            match ev.event_type {
                EventType::Lower => {
                    has_lower = true;
                }
                EventType::Cross { s0, s1 } => {
                    self.deletion_set.insert(s0);
                    self.deletion_set.insert(s1);
                    self.insertion_set.insert(SlopeOrderedSegment(s0));
                    self.insertion_set.insert(SlopeOrderedSegment(s1));
                }
                EventType::Upper { s } => {
                    self.insertion_set.insert(SlopeOrderedSegment(s));
                    debug_assert_ne!(s.lower(), s.upper());
                    self.add(Event {
                        where_pt: s.lower(),
                        event_type: EventType::Lower,
                    });
                }
            }
        }

        if has_lower || !self.deletion_set.is_empty() {
            handler.handle_deletions(event_point, &self.deletion_set);
        }

        if has_lower || !self.deletion_set.is_empty() || !self.insertion_set.is_empty() {
            let inserting = self.insertion_set.clone();
            handler.handle_insertions_and_check_for_new_crossings(event_point, &inserting, self);
        }
    }

    pub fn crossings(&self) -> Vec<Crossing> {
        self.crossings.clone()
    }
}

impl EventQueueSink for EventQueue {
    fn add_crossing(&mut self, crossing_point: Point, s0: Segment, s1: Segment) {
        self.add(Event {
            where_pt: crossing_point,
            event_type: EventType::Cross { s0, s1 },
        });
        self.crossings.push(Crossing {
            s0,
            s1,
            crossing: crossing_point,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_type_ordering() {
        let mut q = BTreeSet::new();
        let pt = Point::new(100, 100);
        let s = Segment::new(Point::new(100, 100), Point::new(200, 200));
        let s0 = Segment::new(Point::new(50, 50), Point::new(150, 150));
        let s1 = Segment::new(Point::new(150, 50), Point::new(50, 150));

        q.insert(Event {
            where_pt: pt,
            event_type: EventType::Upper { s },
        });
        q.insert(Event {
            where_pt: pt,
            event_type: EventType::Cross { s0, s1 },
        });
        q.insert(Event {
            where_pt: pt,
            event_type: EventType::Lower,
        });

        let events: Vec<Event> = q.into_iter().collect();
        assert_eq!(events.len(), 3);
        assert!(matches!(events[0].event_type, EventType::Lower));
        assert!(matches!(events[1].event_type, EventType::Cross { .. }));
        assert!(matches!(events[2].event_type, EventType::Upper { .. }));
    }

    #[test]
    fn lower_dedup_and_upper_separation() {
        let mut q = BTreeSet::new();
        let pt = Point::new(100, 100);
        q.insert(Event {
            where_pt: pt,
            event_type: EventType::Lower,
        });
        q.insert(Event {
            where_pt: pt,
            event_type: EventType::Lower,
        });
        let mut eq = EventQueue::from_queue(q);
        assert!(eq.has_more_events());
        assert_eq!(eq.pop_next_event().unwrap().where_pt, pt);
        assert!(!eq.has_more_events());

        let mut q2 = BTreeSet::new();
        let s0 = Segment::new(Point::new(0, 0), Point::new(100, 100));
        let s1 = Segment::new(Point::new(0, 0), Point::new(-100, 100));
        q2.insert(Event {
            where_pt: Point::new(0, 0),
            event_type: EventType::Upper { s: s0 },
        });
        q2.insert(Event {
            where_pt: Point::new(0, 0),
            event_type: EventType::Upper { s: s1 },
        });
        let mut eq2 = EventQueue::from_queue(q2);
        let e1 = eq2.pop_next_event().unwrap();
        let e2 = eq2.pop_next_event().unwrap();
        assert!(matches!(e1.event_type, EventType::Upper { s } if s == s1));
        assert!(matches!(e2.event_type, EventType::Upper { s } if s == s0));
        assert!(!eq2.has_more_events());
    }

    struct MockHandler {
        expected_point: Point,
        expected_deletions: Vec<Segment>,
        expected_insertions: Vec<Segment>,
        crossings_to_add: Vec<Crossing>,
        allow_deletions: bool,
    }

    impl SweepLineHandler for MockHandler {
        fn handle_deletions(&mut self, event_point: Point, removing: &DeletionSegmentSet) {
            assert!(self.allow_deletions, "Unexpected handle_deletions call");
            assert_eq!(event_point, self.expected_point);
            assert_eq!(removing.len(), self.expected_deletions.len());
            for s in &self.expected_deletions {
                assert!(removing.contains(s));
            }
        }

        fn handle_insertions_and_check_for_new_crossings(
            &mut self,
            event_point: Point,
            inserting: &InsertionSegmentSet,
            queue: &mut dyn EventQueueSink,
        ) {
            assert_eq!(event_point, self.expected_point);
            assert_eq!(inserting.len(), self.expected_insertions.len());
            for s in &self.expected_insertions {
                assert!(inserting.contains(&SlopeOrderedSegment(*s)));
            }
            for c in &self.crossings_to_add {
                queue.add_crossing(c.crossing, c.s0, c.s1);
            }
        }
    }

    #[test]
    fn crossing_lifecycle() {
        let b0 = Point::new(100, 100);
        let e0 = Point::new(200, 200);
        let s0 = Segment::new(b0, e0);
        let b1 = Point::new(200, 100);
        let e1 = Point::new(100, 200);
        let s1 = Segment::new(b1, e1);
        let cp = Point::new(150, 150);

        let mut eq = EventQueue::make(&[s0, s1]).unwrap();
        assert!(eq.has_more_events());

        let mut h1 = MockHandler {
            expected_point: b0,
            expected_deletions: vec![],
            expected_insertions: vec![s0],
            crossings_to_add: vec![],
            allow_deletions: false,
        };
        eq.handle_next_event_point(&mut h1);

        let mut h2 = MockHandler {
            expected_point: b1,
            expected_deletions: vec![],
            expected_insertions: vec![s1],
            crossings_to_add: vec![Crossing {
                s0,
                s1,
                crossing: cp,
            }],
            allow_deletions: false,
        };
        eq.handle_next_event_point(&mut h2);

        let mut h3 = MockHandler {
            expected_point: cp,
            expected_deletions: vec![s0, s1],
            expected_insertions: vec![s0, s1],
            crossings_to_add: vec![],
            allow_deletions: true,
        };
        eq.handle_next_event_point(&mut h3);

        let mut h4 = MockHandler {
            expected_point: e1,
            expected_deletions: vec![],
            expected_insertions: vec![],
            crossings_to_add: vec![],
            allow_deletions: true,
        };
        eq.handle_next_event_point(&mut h4);

        let mut h5 = MockHandler {
            expected_point: e0,
            expected_deletions: vec![],
            expected_insertions: vec![],
            crossings_to_add: vec![],
            allow_deletions: true,
        };
        eq.handle_next_event_point(&mut h5);

        assert!(!eq.has_more_events());
        assert_eq!(eq.crossings().len(), 1);
    }
}
