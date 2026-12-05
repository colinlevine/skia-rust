//! Quadratic brute-force intersection finder for `bentleyottmann::Segment`.
//!
//! Ported from `modules/bentleyottmann/src/BruteForceCrossings.cpp`.

use crate::segment::{intersect, Crossing, Segment};

/// Find all pairwise interior intersections among `segments` in `O(n^2)` time.
pub fn brute_force_crossings(segments: &[Segment]) -> Vec<Crossing> {
    let mut answer = Vec::new();
    if segments.len() >= 2 {
        for i0 in 0..(segments.len() - 1) {
            for i1 in (i0 + 1)..segments.len() {
                if let Some(pt) = intersect(&segments[i0], &segments[i1]) {
                    answer.push(Crossing {
                        s0: segments[i0],
                        s1: segments[i1],
                        crossing: pt,
                    });
                }
            }
        }
    }
    answer
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::point::Point;

    #[test]
    fn brute_force_basic() {
        let s0 = Segment::new(Point::new(-1, 0), Point::new(1, 0));
        let s1 = Segment::new(Point::new(0, 1), Point::new(0, -1));
        let crossings = brute_force_crossings(&[s0, s1]);
        assert_eq!(crossings.len(), 1);
        assert_eq!(crossings[0].crossing, Point::new(0, 0));
        assert!(
            (crossings[0].s0 == s0 && crossings[0].s1 == s1)
                || (crossings[0].s0 == s1 && crossings[0].s1 == s0)
        );

        let p0 = Point::new(-50, -100);
        let p1 = Point::new(50, -100);
        let p2 = Point::new(0, 100);
        assert!(brute_force_crossings(&[
            Segment::new(p0, p1),
            Segment::new(p1, p2),
            Segment::new(p2, p0),
        ])
        .is_empty());

        assert!(brute_force_crossings(&[]).is_empty());
        assert!(brute_force_crossings(&[s0]).is_empty());
    }
}
