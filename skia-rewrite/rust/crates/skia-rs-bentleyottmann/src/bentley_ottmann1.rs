//! Bentley-Ottmann 1 plane-sweep intersection finder.
//!
//! Ported from `modules/bentleyottmann/src/BentleyOttmann1.cpp`.

use crate::event_queue::EventQueue;
use crate::segment::{Crossing, Segment};
use crate::sweep_line::SweepLine;

/// Find interior crossings among `segments` using the Bentley-Ottmann sweep-line algorithm.
///
/// Returns `None` if the segment coordinate range overflows `i32` differences (or input is empty).
pub fn bentley_ottmann_1(segments: &[Segment]) -> Option<Vec<Crossing>> {
    let mut event_queue = EventQueue::make(segments)?;
    let mut sweep_line = SweepLine::new();
    while event_queue.has_more_events() {
        event_queue.handle_next_event_point(&mut sweep_line);
    }
    Some(event_queue.crossings())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::point::Point;

    #[test]
    fn bentley_ottmann_1_basic() {
        let s0 = Segment::new(Point::new(-1, 0), Point::new(1, 0));
        let s1 = Segment::new(Point::new(0, 1), Point::new(0, -1));
        let crossings = bentley_ottmann_1(&[s0, s1]).unwrap();
        assert_eq!(crossings.len(), 1);
        assert_eq!(crossings[0].crossing, Point::new(0, 0));
        assert!(
            (crossings[0].s0 == s0 && crossings[0].s1 == s1)
                || (crossings[0].s0 == s1 && crossings[0].s1 == s0)
        );

        // Downward-pointing triangle: no self-intersections
        let p0 = Point::new(-50, -100);
        let p1 = Point::new(50, -100);
        let p2 = Point::new(0, 100);
        let tri1 = [
            Segment::new(p0, p1),
            Segment::new(p1, p2),
            Segment::new(p2, p0),
        ];
        assert!(bentley_ottmann_1(&tri1).unwrap().is_empty());

        // Upward-pointing triangle: no self-intersections
        let q0 = Point::new(-50, 100);
        let q1 = Point::new(50, 100);
        let q2 = Point::new(0, -100);
        let tri2 = [
            Segment::new(q0, q1),
            Segment::new(q1, q2),
            Segment::new(q2, q0),
        ];
        assert!(bentley_ottmann_1(&tri2).unwrap().is_empty());

        // Out-of-range coordinates return None
        let huge = [Segment::new(Point::smallest(), Point::largest())];
        assert!(bentley_ottmann_1(&huge).is_none());
    }
}
