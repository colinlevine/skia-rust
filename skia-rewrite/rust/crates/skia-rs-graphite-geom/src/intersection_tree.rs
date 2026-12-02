//! Safe Rust port of `src/gpu/graphite/geom/IntersectionTree.cpp`.

use skia_rs_geometry::pin_f32;

use crate::rect::GraphiteRect;
use crate::skvx_max;

/// Split axis matching `skgpu::graphite::IntersectionTree::SplitType`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SplitType {
    X,
    Y,
}

/// Max number of rects stored in a leaf node before splitting.
pub const MAX_RECTS_IN_LIST: usize = 64;

struct LeafNode {
    num_rects: usize,
    splittable_bounds: [f32; 4], // [maxLeft, maxTop, -minRight, -minBot]
    rect_vals_sum: [f32; 4],     // [sum(left), sum(top), -sum(right), -sum(bot)]
    lefts: [f32; MAX_RECTS_IN_LIST],
    tops: [f32; MAX_RECTS_IN_LIST],
    neg_rights: [f32; MAX_RECTS_IN_LIST],
    neg_bots: [f32; MAX_RECTS_IN_LIST],
}

impl LeafNode {
    fn new() -> Self {
        Self {
            num_rects: 0,
            splittable_bounds: [f32::NEG_INFINITY; 4],
            rect_vals_sum: [0.0; 4],
            lefts: [f32::INFINITY; MAX_RECTS_IN_LIST],
            tops: [f32::INFINITY; MAX_RECTS_IN_LIST],
            neg_rights: [f32::INFINITY; MAX_RECTS_IN_LIST],
            neg_bots: [f32::INFINITY; MAX_RECTS_IN_LIST],
        }
    }

    fn pop_all(&mut self) {
        self.num_rects = 0;
        self.splittable_bounds = [f32::NEG_INFINITY; 4];
        self.rect_vals_sum = [0.0; 4];
    }

    fn intersects(&self, rect: GraphiteRect) -> bool {
        debug_assert!(self.num_rects <= MAX_RECTS_IN_LIST);
        let comp = rect.complement().vals;
        let mut i = 0;
        while i < self.num_rects {
            for lane in 0..4 {
                let idx = i + lane;
                if self.lefts[idx] < comp[0]
                    && self.tops[idx] < comp[1]
                    && self.neg_rights[idx] < comp[2]
                    && self.neg_bots[idx] < comp[3]
                {
                    return true;
                }
            }
            i += 4;
        }
        false
    }

    fn append_to_list(&mut self, rect: GraphiteRect) {
        debug_assert!(self.num_rects < MAX_RECTS_IN_LIST);
        let i = self.num_rects;
        self.num_rects += 1;
        for c in 0..4 {
            self.splittable_bounds[c] = skvx_max(self.splittable_bounds[c], rect.vals[c]);
            self.rect_vals_sum[c] += rect.vals[c];
        }
        self.lefts[i] = rect.vals[0];
        self.tops[i] = rect.vals[1];
        self.neg_rights[i] = rect.vals[2];
        self.neg_bots[i] = rect.vals[3];
    }

    #[inline]
    fn load_rect(&self, i: usize) -> GraphiteRect {
        GraphiteRect::from_vals([
            self.lefts[i],
            self.tops[i],
            self.neg_rights[i],
            self.neg_bots[i],
        ])
    }

    fn split(mut self: Box<Self>) -> Node {
        debug_assert_eq!(self.num_rects, MAX_RECTS_IN_LIST);

        let splittable_size_x = self.splittable_bounds[0] + self.splittable_bounds[2];
        let splittable_size_y = self.splittable_bounds[1] + self.splittable_bounds[3];
        debug_assert!(skvx_max(splittable_size_x, splittable_size_y) >= 0.0);

        let split_type = if splittable_size_x > splittable_size_y {
            SplitType::X
        } else {
            SplitType::Y
        };

        let split_coord = if split_type == SplitType::X {
            let mid = (self.rect_vals_sum[0] - self.rect_vals_sum[2])
                * (0.5 / MAX_RECTS_IN_LIST as f32);
            pin_f32(mid, -self.splittable_bounds[2], self.splittable_bounds[0])
        } else {
            let mid = (self.rect_vals_sum[1] - self.rect_vals_sum[3])
                * (0.5 / MAX_RECTS_IN_LIST as f32);
            pin_f32(mid, -self.splittable_bounds[3], self.splittable_bounds[1])
        };

        let mut hi_node = Box::new(LeafNode::new());
        let num_combined = self.num_rects;
        let neg_split_coord = -split_coord;
        self.pop_all();

        for i in 0..num_combined {
            let rect = self.load_rect(i);
            let (lo_val, neg_hi_val) = if split_type == SplitType::X {
                (rect.vals[0], rect.vals[2])
            } else {
                (rect.vals[1], rect.vals[3])
            };
            if lo_val < split_coord {
                self.append_to_list(rect);
            }
            if neg_hi_val < neg_split_coord {
                hi_node.append_to_list(rect);
            }
        }

        debug_assert!(self.num_rects > 0 && self.num_rects < num_combined);
        debug_assert!(hi_node.num_rects > 0 && hi_node.num_rects < num_combined);

        Node::Tree {
            split_type,
            split_coord,
            lo: Box::new(Node::Leaf(self)),
            hi: Box::new(Node::Leaf(hi_node)),
        }
    }
}

enum Node {
    Leaf(Box<LeafNode>),
    Tree {
        split_type: SplitType,
        split_coord: f32,
        lo: Box<Node>,
        hi: Box<Node>,
    },
}

impl Node {
    fn intersects(&self, rect: GraphiteRect) -> bool {
        match self {
            Node::Leaf(leaf) => leaf.intersects(rect),
            Node::Tree {
                split_type,
                split_coord,
                lo,
                hi,
            } => {
                let (lo_val, hi_val) = match split_type {
                    SplitType::X => (rect.left(), rect.right()),
                    SplitType::Y => (rect.top(), rect.bot()),
                };
                if lo_val < *split_coord && lo.intersects(rect) {
                    return true;
                }
                if hi_val > *split_coord && hi.intersects(rect) {
                    return true;
                }
                false
            }
        }
    }

    fn add_non_intersecting(self, rect: GraphiteRect) -> Self {
        match self {
            Node::Leaf(mut leaf) => {
                if leaf.num_rects == MAX_RECTS_IN_LIST {
                    return leaf.split().add_non_intersecting(rect);
                }
                leaf.append_to_list(rect);
                Node::Leaf(leaf)
            }
            Node::Tree {
                split_type,
                split_coord,
                mut lo,
                mut hi,
            } => {
                let (lo_val, hi_val) = match split_type {
                    SplitType::X => (rect.left(), rect.right()),
                    SplitType::Y => (rect.top(), rect.bot()),
                };
                if lo_val < split_coord {
                    *lo = lo.add_non_intersecting(rect);
                }
                if hi_val > split_coord {
                    *hi = hi.add_non_intersecting(rect);
                }
                Node::Tree {
                    split_type,
                    split_coord,
                    lo,
                    hi,
                }
            }
        }
    }
}

/// Maintains a collection of non-overlapping rectangles using a BSP tree.
pub struct IntersectionTree {
    root: Option<Node>,
}

impl Default for IntersectionTree {
    fn default() -> Self {
        Self::new()
    }
}

impl IntersectionTree {
    pub fn new() -> Self {
        Self {
            root: Some(Node::Leaf(Box::new(LeafNode::new()))),
        }
    }

    pub fn intersects(&self, rect: GraphiteRect) -> bool {
        self.root.as_ref().is_some_and(|r| r.intersects(rect))
    }

    pub fn add_non_intersecting(&mut self, rect: GraphiteRect) {
        if let Some(root) = self.root.take() {
            self.root = Some(root.add_non_intersecting(rect));
        }
    }

    pub fn add(&mut self, rect: GraphiteRect) -> bool {
        if rect.is_empty_negative_or_nan() {
            return true;
        }
        if !self.intersects(rect) {
            self.add_non_intersecting(rect);
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct SimpleTree {
        rects: Vec<[f32; 4]>,
    }

    impl SimpleTree {
        fn new() -> Self {
            Self { rects: Vec::new() }
        }
        fn add(&mut self, r: GraphiteRect) -> bool {
            if r.is_empty_negative_or_nan() {
                return true;
            }
            let [l, t, ri, b] = r.ltrb();
            for &[ol, ot, ori, ob] in &self.rects {
                if ol < ri && l < ori && ot < b && t < ob {
                    return false;
                }
            }
            self.rects.push([l, t, ri, b]);
            true
        }
    }

    #[test]
    fn random_rects_match_brute_force() {
        let mut state: u32 = 0x1234_5678;
        let mut next_f = |lo: f32, hi: f32| -> f32 {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            let frac = (state as f32) / (u32::MAX as f32);
            lo + frac * (hi - lo)
        };

        let mut tree = IntersectionTree::new();
        let mut simple = SimpleTree::new();
        for _ in 0..1000 {
            let r = GraphiteRect::xywh(
                next_f(0.0, 500.0),
                next_f(0.0, 500.0),
                next_f(0.0, 70.0),
                next_f(0.0, 70.0),
            );
            assert_eq!(tree.add(r), simple.add(r));
        }
    }

    #[test]
    fn infinite_empty_and_nan() {
        let mut tree = IntersectionTree::new();
        assert!(tree.add(GraphiteRect::infinite()));
        assert!(!tree.add(GraphiteRect::wh(1.0, 1.0)));
        assert!(!tree.add(GraphiteRect::wh(1.0, f32::INFINITY)));
        assert!(tree.add(GraphiteRect::wh(0.0, 0.0)));
        assert!(tree.add(GraphiteRect::wh(-1.0, 1.0)));
        assert!(tree.add(GraphiteRect::wh(1.0, f32::NAN)));
    }
}
