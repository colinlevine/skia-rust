#![forbid(unsafe_code)]

//! Safe Rust port of `src/utils/SkPolyUtils.cpp`.

use skia_rs_geometry::{
    cpp_max_f32, cpp_min_f32, float_midpoint, scalar_nearly_zero, scalar_round_to_int, Point,
    Rect, Vector, SK_SCALAR_NEARLY_ZERO,
};

const K_CROSS_TOLERANCE: f32 = SK_SCALAR_NEARLY_ZERO * SK_SCALAR_NEARLY_ZERO;
const K_CLEANUP_TOLERANCE: f32 = 0.01;
const SK_SCALAR_MAX: f32 = f32::MAX;
const SK_SCALAR_MIN: f32 = -f32::MAX;
const NONE: usize = usize::MAX;

#[derive(Copy, Clone, Debug, Default)]
struct OffsetSegment {
    p0: Point,
    v: Vector,
}

#[inline]
fn equals_within_tolerance(p1: Point, p2: Point, tol: f32) -> bool {
    scalar_nearly_zero(p1.x - p2.x, tol) && scalar_nearly_zero(p1.y - p2.y, tol)
}

#[inline]
fn can_normalize(dx: f32, dy: f32) -> bool {
    dx.is_finite() && dy.is_finite() && (dx != 0.0 || dy != 0.0)
}

/// Computes perpDot for point `p` compared to segment defined by origin `p0` and vector `v`.
/// Positive => left of segment, negative => right, 0 => collinear.
#[inline]
fn compute_side(p0: Point, v: Vector, p: Point) -> i32 {
    let w = p - p0;
    let perp_dot = v.cross(w);
    if !scalar_nearly_zero(perp_dot, K_CROSS_TOLERANCE) {
        if perp_dot > 0.0 {
            1
        } else {
            -1
        }
    } else {
        0
    }
}

/// Port of `SkGetPolygonWinding`.
/// Returns 1 for cw (y-down), -1 for ccw, and 0 if zero signed area.
pub fn get_polygon_winding(verts: &[Point]) -> i32 {
    if verts.len() < 3 {
        return 0;
    }

    let mut quad_area = 0.0_f32;
    let mut v0 = verts[1] - verts[0];
    for curr in 2..verts.len() {
        let v1 = verts[curr] - verts[0];
        quad_area += v0.cross(v1);
        v0 = v1;
    }
    if scalar_nearly_zero(quad_area, K_CROSS_TOLERANCE) {
        return 0;
    }
    if quad_area > 0.0 {
        1
    } else {
        -1
    }
}

/// Compute difference vector to offset `p0-p1` by `offset` units in direction `side`.
fn compute_offset_vector(p0: Point, p1: Point, offset: f32, side: i32) -> Option<Vector> {
    debug_assert!(side == -1 || side == 1);
    let mut perp = Vector::new(p0.y - p1.y, p1.x - p0.x);
    if !perp.set_length_in_place(offset * (side as f32)) {
        return None;
    }
    Some(perp)
}

#[inline]
fn outside_interval(numer: f32, denom: f32, denom_positive: bool) -> bool {
    (denom_positive && (numer < 0.0 || numer > denom))
        || (!denom_positive && (numer > 0.0 || numer < denom))
}

#[inline]
fn zero_length(v: Point, vdotv: f32) -> bool {
    !(v.is_finite() && vdotv != 0.0)
}

/// Compute intersection `(p, s, t)` between segments `s0` and `s1`, if any.
fn compute_intersection(s0: &OffsetSegment, s1: &OffsetSegment) -> Option<(Point, f32, f32)> {
    let v0 = s0.v;
    let v1 = s1.v;
    let w = s1.p0 - s0.p0;
    let mut denom = v0.cross(v1);
    let denom_positive = denom > 0.0;
    let mut s_numer: f32;
    let mut t_numer: f32;

    if scalar_nearly_zero(denom, K_CROSS_TOLERANCE) {
        // segments are parallel, check collinearity
        if !scalar_nearly_zero(w.cross(v0), K_CROSS_TOLERANCE)
            || !scalar_nearly_zero(w.cross(v1), K_CROSS_TOLERANCE)
        {
            return None;
        }

        // Check for zero-length segments
        let v0dotv0 = v0.dot(v0);
        if zero_length(v0, v0dotv0) {
            let v1dotv1 = v1.dot(v1);
            if zero_length(v1, v1dotv1) {
                if !can_normalize(w.x, w.y) {
                    return Some((s0.p0, 0.0, 0.0));
                } else {
                    return None;
                }
            }
            // Project segment0's origin onto segment1
            t_numer = v1.dot(-w);
            denom = v1dotv1;
            if outside_interval(t_numer, denom, true) {
                return None;
            }
            s_numer = 0.0;
        } else {
            // Project segment1's endpoints onto segment0
            s_numer = v0.dot(w);
            denom = v0dotv0;
            t_numer = 0.0;
            if outside_interval(s_numer, denom, true) {
                let v1dotv1 = v1.dot(v1);
                if zero_length(v1, v1dotv1) {
                    return None;
                }

                let old_s_numer = s_numer;
                s_numer = v0.dot(w + v1);
                t_numer = denom;
                if outside_interval(s_numer, denom, true) {
                    if s_numer * old_s_numer > 0.0 {
                        return None;
                    }
                    s_numer = 0.0;
                    t_numer = v1.dot(-w);
                    denom = v1dotv1;
                }
            }
        }
    } else {
        s_numer = w.cross(v1);
        if outside_interval(s_numer, denom, denom_positive) {
            return None;
        }
        t_numer = w.cross(v0);
        if outside_interval(t_numer, denom, denom_positive) {
            return None;
        }
    }

    let local_s = s_numer / denom;
    let local_t = t_numer / denom;
    let p = s0.p0 + v0 * local_s;
    Some((p, local_s, local_t))
}

/// Port of `SkIsConvexPolygon`.
pub fn is_convex_polygon(verts: &[Point]) -> bool {
    let n = verts.len();
    if n < 3 {
        return false;
    }

    let mut last_perp_dot = 0.0_f32;
    let mut x_sign_change_count = 0i32;
    let mut y_sign_change_count = 0i32;

    let prev_index = n - 1;
    let mut curr_index = 0usize;
    let mut next_index = 1usize;
    let mut v0 = verts[curr_index] - verts[prev_index];
    let mut last_vx = v0.x;
    let mut last_vy = v0.y;
    let mut v1 = verts[next_index] - verts[curr_index];

    for pt in verts {
        if !pt.is_finite() {
            return false;
        }

        let perp_dot = v0.cross(v1);
        if last_perp_dot * perp_dot < 0.0 {
            return false;
        }
        if 0.0 != perp_dot {
            last_perp_dot = perp_dot;
        }

        if last_vx * v1.x < 0.0 {
            x_sign_change_count += 1;
        }
        if last_vy * v1.y < 0.0 {
            y_sign_change_count += 1;
        }
        if x_sign_change_count > 2 || y_sign_change_count > 2 {
            return false;
        }

        curr_index = next_index;
        next_index = (curr_index + 1) % n;
        if v1.x != 0.0 {
            last_vx = v1.x;
        }
        if v1.y != 0.0 {
            last_vy = v1.y;
        }
        v0 = v1;
        v1 = verts[next_index] - verts[curr_index];
    }

    true
}

#[derive(Copy, Clone, Debug, Default)]
struct OffsetEdge {
    prev: usize,
    next: usize,
    offset: OffsetSegment,
    intersection: Point,
    t_value: f32,
    index: u16,
    end: u16,
}

impl OffsetEdge {
    fn init(&mut self, start: u16, end: u16) {
        self.intersection = self.offset.p0;
        self.t_value = SK_SCALAR_MIN;
        self.index = start;
        self.end = end;
    }

    fn check_intersection(&self, that: &OffsetEdge) -> Option<(Point, f32, f32)> {
        if self.end == that.index {
            let p1 = self.offset.p0 + self.offset.v;
            if equals_within_tolerance(p1, that.offset.p0, SK_SCALAR_NEARLY_ZERO) {
                return Some((p1, 1.0, 0.0));
            }
        }
        compute_intersection(&self.offset, &that.offset)
    }

    fn compute_crossing_distance(&self, that: &OffsetEdge) -> f32 {
        let s0 = &self.offset;
        let s1 = &that.offset;
        let v0 = s0.v;
        let v1 = s1.v;

        let denom = v0.cross(v1);
        if scalar_nearly_zero(denom, K_CROSS_TOLERANCE) {
            return SK_SCALAR_MAX;
        }

        let w = s1.p0 - s0.p0;
        let mut local_s = w.cross(v1) / denom;
        if local_s < 0.0 {
            local_s = -local_s;
        } else {
            local_s -= 1.0;
        }

        local_s *= local_s.abs();
        local_s *= v0.dot(v0);
        local_s
    }
}

fn remove_edge_node(edges: &mut [OffsetEdge], node: usize, head: &mut Option<usize>) {
    let prev = edges[node].prev;
    let next = edges[node].next;
    edges[prev].next = next;
    edges[next].prev = prev;
    if *head == Some(node) {
        *head = if next == node { None } else { Some(next) };
    }
}

/// How the output polygon buffer should be updated, matching C++ `SkInsetConvexPolygon` /
/// `SkOffsetSimplePolygon` exact reset-vs-append-vs-unchanged semantics even on `false` return!
#[derive(Clone, Debug, PartialEq)]
pub enum PolyOutputAction {
    /// Early failure before touching output buffer.
    Unchanged,
    /// Append points to existing output buffer (near-zero inset/offset fast path).
    Append,
    /// Reset output buffer and replace with returned points (used even when final convexity/simplicity fails!).
    Replace,
}

#[derive(Clone, Debug)]
pub struct PolyOffsetResult {
    pub success: bool,
    pub action: PolyOutputAction,
    pub points: Vec<Point>,
    pub indices: Vec<i32>,
}

/// Port of `SkInsetConvexPolygon`.
pub fn inset_convex_polygon(verts: &[Point], inset: f32) -> PolyOffsetResult {
    let n = verts.len();
    if n < 3 || n > (u16::MAX as usize) {
        return PolyOffsetResult {
            success: false,
            action: PolyOutputAction::Unchanged,
            points: Vec::new(),
            indices: Vec::new(),
        };
    }

    if inset < -SK_SCALAR_NEARLY_ZERO || !inset.is_finite() {
        return PolyOffsetResult {
            success: false,
            action: PolyOutputAction::Unchanged,
            points: Vec::new(),
            indices: Vec::new(),
        };
    }

    if inset <= SK_SCALAR_NEARLY_ZERO {
        return PolyOffsetResult {
            success: true,
            action: PolyOutputAction::Append,
            points: verts.to_vec(),
            indices: Vec::new(),
        };
    }

    let winding = get_polygon_winding(verts);
    if winding == 0 {
        return PolyOffsetResult {
            success: false,
            action: PolyOutputAction::Unchanged,
            points: Vec::new(),
            indices: Vec::new(),
        };
    }

    let mut edge_data = vec![OffsetEdge::default(); n];
    let mut prev = n - 1;
    for curr in 0..n {
        let next = (curr + 1) % n;
        if !verts[curr].is_finite() {
            return PolyOffsetResult {
                success: false,
                action: PolyOutputAction::Unchanged,
                points: Vec::new(),
                indices: Vec::new(),
            };
        }
        if compute_side(verts[prev], verts[curr] - verts[prev], verts[next]) * winding < 0 {
            return PolyOffsetResult {
                success: false,
                action: PolyOutputAction::Unchanged,
                points: Vec::new(),
                indices: Vec::new(),
            };
        }
        let v = verts[next] - verts[curr];
        let mut perp = Vector::new(-v.y, v.x);
        let _ = perp.set_length_in_place(inset * (winding as f32));
        edge_data[curr].prev = prev;
        edge_data[curr].next = next;
        edge_data[curr].offset.p0 = verts[curr] + perp;
        edge_data[curr].offset.v = v;
        edge_data[curr].init(0, 0);
        prev = curr;
    }

    let mut head: Option<usize> = Some(0);
    let mut curr_edge = 0usize;
    let mut prev_edge = edge_data[curr_edge].prev;
    let mut inset_vertex_count = n as i32;
    let mut iterations = 0u32;
    let max_iterations = (n as u32).wrapping_mul(n as u32);

    while head.is_some() && prev_edge != curr_edge {
        iterations += 1;
        if iterations > max_iterations {
            return PolyOffsetResult {
                success: false,
                action: PolyOutputAction::Unchanged,
                points: Vec::new(),
                indices: Vec::new(),
            };
        }

        if let Some((intersection, s, t)) =
            compute_intersection(&edge_data[prev_edge].offset, &edge_data[curr_edge].offset)
        {
            if s < edge_data[prev_edge].t_value {
                remove_edge_node(&mut edge_data, prev_edge, &mut head);
                inset_vertex_count -= 1;
                prev_edge = edge_data[prev_edge].prev;
            } else if edge_data[curr_edge].t_value > SK_SCALAR_MIN
                && equals_within_tolerance(
                    intersection,
                    edge_data[curr_edge].intersection,
                    1.0e-6_f32,
                )
            {
                break;
            } else {
                edge_data[curr_edge].intersection = intersection;
                edge_data[curr_edge].t_value = t;
                prev_edge = curr_edge;
                curr_edge = edge_data[curr_edge].next;
            }
        } else {
            let curr_p0 = edge_data[curr_edge].offset.p0;
            let curr_v = edge_data[curr_edge].offset.v;
            let prev_p0 = edge_data[prev_edge].offset.p0;
            let prev_v = edge_data[prev_edge].offset.v;
            let side = winding * compute_side(curr_p0, curr_v, prev_p0);
            if side < 0 && side == winding * compute_side(curr_p0, curr_v, prev_p0 + prev_v) {
                remove_edge_node(&mut edge_data, prev_edge, &mut head);
                inset_vertex_count -= 1;
                prev_edge = edge_data[prev_edge].prev;
            } else {
                remove_edge_node(&mut edge_data, curr_edge, &mut head);
                inset_vertex_count -= 1;
                curr_edge = edge_data[curr_edge].next;
            }
        }
    }

    let Some(head_idx) = head else {
        return PolyOffsetResult {
            success: false,
            action: PolyOutputAction::Replace,
            points: Vec::new(),
            indices: Vec::new(),
        };
    };

    let mut out = Vec::with_capacity(inset_vertex_count.max(0) as usize);
    out.push(edge_data[head_idx].intersection);
    let mut curr_index = 0usize;
    let mut e = edge_data[head_idx].next;
    while e != head_idx {
        if !equals_within_tolerance(
            edge_data[e].intersection,
            out[curr_index],
            K_CLEANUP_TOLERANCE,
        ) {
            out.push(edge_data[e].intersection);
            curr_index += 1;
        }
        e = edge_data[e].next;
    }
    if curr_index >= 1 && equals_within_tolerance(out[0], out[curr_index], K_CLEANUP_TOLERANCE) {
        out.pop();
    }

    let success = is_convex_polygon(&out);
    PolyOffsetResult {
        success,
        action: PolyOutputAction::Replace,
        points: out,
        indices: Vec::new(),
    }
}

/// Port of `SkComputeRadialSteps`.
/// Returns `Some((rot_sin, rot_cos, n))`.
pub fn compute_radial_steps(v1: Vector, v2: Vector, offset: f32) -> Option<(f32, f32, i32)> {
    const RECIP_PIXELS_PER_ARC_SEGMENT: f32 = 0.25;

    let r_cos = v1.dot(v2);
    if !r_cos.is_finite() {
        return None;
    }
    let r_sin = v1.cross(v2);
    if !r_sin.is_finite() {
        return None;
    }
    let theta = r_sin.atan2(r_cos);

    let float_steps = (offset * theta * RECIP_PIXELS_PER_ARC_SEGMENT).abs();
    if float_steps >= (u16::MAX as f32) {
        return None;
    }
    let steps = scalar_round_to_int(float_steps);

    let d_theta = if steps > 0 {
        theta / (steps as f32)
    } else {
        0.0
    };
    let rot_sin = d_theta.sin();
    let rot_cos = d_theta.cos();
    if steps > 0 && (rot_sin == 0.0 || rot_cos == 1.0) {
        return None;
    }
    Some((rot_sin, rot_cos, steps))
}

// ============================================================================
// Sweep-line simplicity check (`SkIsSimplePolygon`)
// ============================================================================

#[inline]
fn left(p0: Point, p1: Point) -> bool {
    p0.x < p1.x || (!(p0.x > p1.x) && p0.y > p1.y)
}

#[derive(Copy, Clone, Debug)]
struct SweepVertex {
    position: Point,
    index: u16,
    prev_index: u16,
    next_index: u16,
    flags: u16,
}

const K_PREV_LEFT_FLAG: u16 = 0x1;
const K_NEXT_LEFT_FLAG: u16 = 0x2;

/// Exact binary min-heap matching `SkTDPQueue<Vertex, Vertex::Left>` tie-breaking & order.
struct VertexQueue {
    arr: Vec<SweepVertex>,
}

impl VertexQueue {
    fn with_capacity(cap: usize) -> Self {
        Self {
            arr: Vec::with_capacity(cap),
        }
    }

    #[inline]
    fn count(&self) -> usize {
        self.arr.len()
    }

    #[inline]
    fn peek(&self) -> SweepVertex {
        self.arr[0]
    }

    #[inline]
    fn less(a: &SweepVertex, b: &SweepVertex) -> bool {
        left(a.position, b.position)
    }

    fn insert(&mut self, entry: SweepVertex) {
        let mut index = self.arr.len();
        self.arr.push(entry);
        while index > 0 {
            let p = (index - 1) >> 1;
            if Self::less(&self.arr[index], &self.arr[p]) {
                self.arr.swap(index, p);
                index = p;
            } else {
                break;
            }
        }
    }

    fn pop(&mut self) {
        if self.arr.len() <= 1 {
            self.arr.pop();
            return;
        }
        let last = self.arr.pop().unwrap();
        self.arr[0] = last;
        let mut index = 0usize;
        loop {
            let mut child = 2 * index + 1;
            if child >= self.arr.len() {
                break;
            }
            if child + 1 >= self.arr.len() {
                if Self::less(&self.arr[child], &self.arr[index]) {
                    self.arr.swap(child, index);
                }
                break;
            } else if Self::less(&self.arr[child + 1], &self.arr[child]) {
                child += 1;
            }
            if Self::less(&self.arr[child], &self.arr[index]) {
                self.arr.swap(child, index);
                index = child;
            } else {
                break;
            }
        }
    }
}

#[derive(Copy, Clone, Debug)]
struct ActiveEdge {
    segment: OffsetSegment,
    index0: u16,
    index1: u16,
    child: [usize; 2],
    above: usize,
    below: usize,
    red: bool,
}

impl ActiveEdge {
    fn sentinel() -> Self {
        Self {
            segment: OffsetSegment::default(),
            index0: 0,
            index1: 0,
            child: [NONE, NONE],
            above: NONE,
            below: NONE,
            red: false,
        }
    }

    fn new(p0: Point, v: Vector, index0: u16, index1: u16) -> Self {
        Self {
            segment: OffsetSegment { p0, v },
            index0,
            index1,
            child: [NONE, NONE],
            above: NONE,
            below: NONE,
            red: true,
        }
    }

    fn intersect_seg(&self, q0: Point, w: Vector, index0: u16, index1: u16) -> bool {
        if self.index0 == index0
            || self.index1 == index0
            || self.index0 == index1
            || self.index1 == index1
        {
            return false;
        }

        let p0 = self.segment.p0;
        let v = self.segment.v;
        let p1 = p0 + v;
        let q1 = q0 + w;

        if p0.x < q0.x {
            if q1.x < p1.x {
                compute_side(p0, v, q0) * compute_side(p0, v, q1) < 0
            } else {
                compute_side(p0, v, q0) * compute_side(q0, w, p1) > 0
            }
        } else if p1.x < q1.x {
            compute_side(q0, w, p0) * compute_side(q0, w, p1) < 0
        } else {
            compute_side(q0, w, p0) * compute_side(p0, v, q1) > 0
        }
    }

    fn intersect_edge(&self, other: &ActiveEdge) -> bool {
        self.intersect_seg(other.segment.p0, other.segment.v, other.index0, other.index1)
    }

    #[inline]
    fn equals(&self, index0: u16, index1: u16) -> bool {
        self.index0 == index0 && self.index1 == index1
    }
}

/// Top-down Red-Black tree matching `ActiveEdgeList` in `SkPolyUtils.cpp`.
/// `nodes[0]` is `fTreeHead` (sentinel whose `child[1]` is the tree root).
struct ActiveEdgeList {
    nodes: Vec<ActiveEdge>,
    max_edges: usize,
}

impl ActiveEdgeList {
    fn new(max_edges: usize) -> Self {
        let mut nodes = Vec::with_capacity(max_edges + 1);
        nodes.push(ActiveEdge::sentinel());
        Self { nodes, max_edges }
    }

    #[inline]
    fn is_red(&self, idx: usize) -> bool {
        idx != NONE && self.nodes[idx].red
    }

    fn allocate(&mut self, p0: Point, v: Vector, index0: u16, index1: u16) -> usize {
        if self.nodes.len() - 1 >= self.max_edges {
            return NONE;
        }
        let idx = self.nodes.len();
        self.nodes.push(ActiveEdge::new(p0, v, index0, index1));
        idx
    }

    fn single_rotation(&mut self, node: usize, dir: usize) -> usize {
        let opp = 1 - dir;
        let tmp = self.nodes[node].child[opp];
        self.nodes[node].child[opp] = self.nodes[tmp].child[dir];
        self.nodes[tmp].child[dir] = node;
        self.nodes[node].red = true;
        self.nodes[tmp].red = false;
        tmp
    }

    fn double_rotation(&mut self, node: usize, dir: usize) -> usize {
        let opp = 1 - dir;
        let child = self.nodes[node].child[opp];
        self.nodes[node].child[opp] = self.single_rotation(child, opp);
        self.single_rotation(node, dir)
    }

    fn insert(&mut self, p0: Point, p1: Point, index0: u16, index1: u16) -> bool {
        let v = p1 - p0;
        if !v.is_finite() {
            return false;
        }
        if self.nodes[0].child[1] == NONE {
            let root = self.allocate(p0, v, index0, index1);
            if root == NONE {
                return false;
            }
            self.nodes[0].child[1] = root;
            self.nodes[root].red = false;
            return true;
        }

        let mut top = 0usize;
        let mut grandparent = NONE;
        let mut parent = NONE;
        let mut curr = self.nodes[0].child[1];
        let mut dir = 0usize;
        let mut last = 0usize;
        let mut pred = NONE;
        let mut succ = NONE;

        loop {
            if curr == NONE {
                if (pred != NONE && self.nodes[pred].intersect_seg(p0, v, index0, index1))
                    || (succ != NONE && self.nodes[succ].intersect_seg(p0, v, index0, index1))
                {
                    return false;
                }
                curr = self.allocate(p0, v, index0, index1);
                if curr == NONE {
                    return false;
                }
                self.nodes[parent].child[dir] = curr;
                self.nodes[curr].above = pred;
                self.nodes[curr].below = succ;
                if pred != NONE {
                    if self.nodes[pred].segment.p0 == self.nodes[curr].segment.p0
                        && self.nodes[pred].segment.v == self.nodes[curr].segment.v
                    {
                        return false;
                    }
                    self.nodes[pred].below = curr;
                }
                if succ != NONE {
                    if self.nodes[succ].segment.p0 == self.nodes[curr].segment.p0
                        && self.nodes[succ].segment.v == self.nodes[curr].segment.v
                    {
                        return false;
                    }
                    self.nodes[succ].above = curr;
                }
                if self.is_red(parent) {
                    let dir2 = usize::from(self.nodes[top].child[1] == grandparent);
                    if curr == self.nodes[parent].child[last] {
                        self.nodes[top].child[dir2] = self.single_rotation(grandparent, 1 - last);
                    } else {
                        self.nodes[top].child[dir2] = self.double_rotation(grandparent, 1 - last);
                    }
                }
                break;
            } else if self.is_red(self.nodes[curr].child[0])
                && self.is_red(self.nodes[curr].child[1])
            {
                self.nodes[curr].red = true;
                let c0 = self.nodes[curr].child[0];
                let c1 = self.nodes[curr].child[1];
                self.nodes[c0].red = false;
                self.nodes[c1].red = false;
                if self.is_red(parent) {
                    let dir2 = usize::from(self.nodes[top].child[1] == grandparent);
                    if curr == self.nodes[parent].child[last] {
                        self.nodes[top].child[dir2] = self.single_rotation(grandparent, 1 - last);
                    } else {
                        self.nodes[top].child[dir2] = self.double_rotation(grandparent, 1 - last);
                    }
                }
            }

            last = dir;
            let side = if self.nodes[curr].index0 == index0 {
                compute_side(self.nodes[curr].segment.p0, self.nodes[curr].segment.v, p1)
            } else {
                compute_side(self.nodes[curr].segment.p0, self.nodes[curr].segment.v, p0)
            };
            if side == 0 {
                return false;
            }
            dir = usize::from(side < 0);

            if dir == 0 {
                succ = curr;
            } else {
                pred = curr;
            }

            if grandparent != NONE {
                top = grandparent;
            }
            grandparent = parent;
            parent = curr;
            curr = self.nodes[curr].child[dir];
        }

        let root = self.nodes[0].child[1];
        self.nodes[root].red = false;
        true
    }

    fn replace(
        &mut self,
        p0: Point,
        p1: Point,
        p2: Point,
        index0: u16,
        index1: u16,
        index2: u16,
    ) -> bool {
        if self.nodes[0].child[1] == NONE {
            return false;
        }

        let v = p2 - p1;
        let mut curr = 0usize;
        let mut found = NONE;
        let mut dir = 1usize;

        while self.nodes[curr].child[dir] != NONE {
            curr = self.nodes[curr].child[dir];
            if self.nodes[curr].equals(index0, index1) {
                found = curr;
                break;
            } else {
                let side = if self.nodes[curr].index1 == index1 {
                    compute_side(self.nodes[curr].segment.p0, self.nodes[curr].segment.v, p0)
                } else {
                    compute_side(self.nodes[curr].segment.p0, self.nodes[curr].segment.v, p1)
                };
                if side == 0 {
                    return false;
                }
                dir = usize::from(side < 0);
            }
        }

        if found == NONE {
            return false;
        }

        let pred = self.nodes[found].above;
        let succ = self.nodes[found].below;
        let found_copy = self.nodes[found];
        if pred != NONE
            && (self.nodes[pred].intersect_edge(&found_copy)
                || self.nodes[pred].intersect_seg(p1, v, index1, index2))
        {
            return false;
        }
        if succ != NONE
            && (self.nodes[succ].intersect_edge(&found_copy)
                || self.nodes[succ].intersect_seg(p1, v, index1, index2))
        {
            return false;
        }

        self.nodes[found].segment.p0 = p1;
        self.nodes[found].segment.v = v;
        self.nodes[found].index0 = index1;
        self.nodes[found].index1 = index2;
        true
    }

    fn remove(&mut self, p0: Point, p1: Point, index0: u16, index1: u16) -> bool {
        if self.nodes[0].child[1] == NONE {
            return false;
        }

        let mut curr = 0usize;
        let mut parent = NONE;
        let mut grandparent;
        let mut found = NONE;
        let mut dir = 1usize;

        while self.nodes[curr].child[dir] != NONE {
            let last = dir;
            grandparent = parent;
            parent = curr;
            curr = self.nodes[curr].child[dir];

            if self.nodes[curr].equals(index0, index1) {
                found = curr;
                dir = 0;
            } else {
                let side = if self.nodes[curr].index1 == index1 {
                    compute_side(self.nodes[curr].segment.p0, self.nodes[curr].segment.v, p0)
                } else {
                    compute_side(self.nodes[curr].segment.p0, self.nodes[curr].segment.v, p1)
                };
                if side == 0 {
                    return false;
                }
                dir = usize::from(side < 0);
            }

            if !self.is_red(curr) && !self.is_red(self.nodes[curr].child[dir]) {
                if self.is_red(self.nodes[curr].child[1 - dir]) {
                    let rot = self.single_rotation(curr, dir);
                    self.nodes[parent].child[last] = rot;
                    parent = rot;
                } else {
                    let s = self.nodes[parent].child[1 - last];
                    if s != NONE {
                        if !self.is_red(self.nodes[s].child[1 - last])
                            && !self.is_red(self.nodes[s].child[last])
                        {
                            self.nodes[parent].red = false;
                            self.nodes[s].red = true;
                            self.nodes[curr].red = true;
                        } else {
                            let dir2 = usize::from(self.nodes[grandparent].child[1] == parent);
                            if self.is_red(self.nodes[s].child[last]) {
                                self.nodes[grandparent].child[dir2] =
                                    self.double_rotation(parent, last);
                            } else if self.is_red(self.nodes[s].child[1 - last]) {
                                self.nodes[grandparent].child[dir2] =
                                    self.single_rotation(parent, last);
                            }
                            let new_sub = self.nodes[grandparent].child[dir2];
                            self.nodes[curr].red = true;
                            self.nodes[new_sub].red = true;
                            let c0 = self.nodes[new_sub].child[0];
                            let c1 = self.nodes[new_sub].child[1];
                            self.nodes[c0].red = false;
                            self.nodes[c1].red = false;
                        }
                    }
                }
            }
        }

        if found != NONE {
            let mut pred = self.nodes[found].above;
            let succ = self.nodes[found].below;
            let found_copy = self.nodes[found];
            if (pred != NONE && self.nodes[pred].intersect_edge(&found_copy))
                || (succ != NONE && self.nodes[succ].intersect_edge(&found_copy))
            {
                return false;
            }
            if found != curr {
                self.nodes[found].segment = self.nodes[curr].segment;
                self.nodes[found].index0 = self.nodes[curr].index0;
                self.nodes[found].index1 = self.nodes[curr].index1;
                self.nodes[found].above = self.nodes[curr].above;
                pred = self.nodes[found].above;
            } else if succ != NONE {
                self.nodes[succ].above = pred;
            }
            if pred != NONE {
                self.nodes[pred].below = self.nodes[curr].below;
            }
            let p_dir = usize::from(self.nodes[parent].child[1] == curr);
            let c_dir = usize::from(self.nodes[curr].child[0] == NONE);
            self.nodes[parent].child[p_dir] = self.nodes[curr].child[c_dir];

            self.nodes[curr].above = NONE;
            self.nodes[curr].below = NONE;
            let root = self.nodes[0].child[1];
            if root != NONE {
                self.nodes[root].red = false;
            }
        }

        let root = self.nodes[0].child[1];
        if root != NONE {
            self.nodes[root].red = false;
        }
        true
    }
}

/// Port of `SkIsSimplePolygon`.
pub fn is_simple_polygon(polygon: &[Point]) -> bool {
    let n = polygon.len();
    if n < 3 {
        return false;
    }

    if is_convex_polygon(polygon) {
        return true;
    }

    if n > 2048 {
        return false;
    }

    let mut vertex_queue = VertexQueue::with_capacity(n);
    for i in 0..n {
        if !polygon[i].is_finite() {
            return false;
        }
        let prev_index = (i + n - 1) % n;
        let next_index = (i + 1) % n;
        if polygon[prev_index] == polygon[next_index] {
            return false;
        }
        let mut flags = 0u16;
        if left(polygon[prev_index], polygon[i]) {
            flags |= K_PREV_LEFT_FLAG;
        }
        if left(polygon[next_index], polygon[i]) {
            flags |= K_NEXT_LEFT_FLAG;
        }
        vertex_queue.insert(SweepVertex {
            position: polygon[i],
            index: i as u16,
            prev_index: prev_index as u16,
            next_index: next_index as u16,
            flags,
        });
    }

    let mut sweep_line = ActiveEdgeList::new(n);
    while vertex_queue.count() > 0 {
        let v = vertex_queue.peek();
        let prev = v.prev_index as usize;
        let next = v.next_index as usize;

        if v.flags == 0 {
            if !sweep_line.insert(v.position, polygon[prev], v.index, v.prev_index) {
                break;
            }
            if !sweep_line.insert(v.position, polygon[next], v.index, v.next_index) {
                break;
            }
        } else if v.flags == (K_PREV_LEFT_FLAG | K_NEXT_LEFT_FLAG) {
            if !sweep_line.remove(polygon[prev], v.position, v.prev_index, v.index) {
                break;
            }
            if !sweep_line.remove(polygon[next], v.position, v.next_index, v.index) {
                break;
            }
        } else if (v.flags & K_PREV_LEFT_FLAG) != 0 {
            if !sweep_line.replace(
                polygon[prev],
                v.position,
                polygon[next],
                v.prev_index,
                v.index,
                v.next_index,
            ) {
                break;
            }
        } else {
            debug_assert!((v.flags & K_NEXT_LEFT_FLAG) != 0);
            if !sweep_line.replace(
                polygon[next],
                v.position,
                polygon[prev],
                v.next_index,
                v.index,
                v.prev_index,
            ) {
                break;
            }
        }

        vertex_queue.pop();
    }

    vertex_queue.count() == 0
}

// ============================================================================
// Offset simple polygon (`SkOffsetSimplePolygon`)
// ============================================================================

#[inline]
fn setup_offset_edge(
    edge: &mut OffsetEdge,
    endpoint0: Point,
    endpoint1: Point,
    start_index: u16,
    end_index: u16,
) {
    edge.offset.p0 = endpoint0;
    edge.offset.v = endpoint1 - endpoint0;
    edge.init(start_index, end_index);
}

#[inline]
fn is_reflex_vertex(
    verts: &[Point],
    winding: i32,
    offset: f32,
    prev_index: usize,
    curr_index: usize,
    next_index: usize,
) -> bool {
    let side = compute_side(
        verts[prev_index],
        verts[curr_index] - verts[prev_index],
        verts[next_index],
    );
    (side * winding) as f32 * offset < 0.0
}

#[inline]
fn half_width(r: Rect) -> f32 {
    float_midpoint(-r.left, r.right)
}

#[inline]
fn half_height(r: Rect) -> f32 {
    float_midpoint(-r.top, r.bottom)
}

/// Port of `SkOffsetSimplePolygon`.
pub fn offset_simple_polygon(
    verts: &[Point],
    bounds: Rect,
    offset: f32,
    want_indices: bool,
) -> PolyOffsetResult {
    let n = verts.len();
    if n < 3 || n >= (u16::MAX as usize) || !offset.is_finite() {
        return PolyOffsetResult {
            success: false,
            action: PolyOutputAction::Unchanged,
            points: Vec::new(),
            indices: Vec::new(),
        };
    }

    if offset > cpp_min_f32(half_width(bounds).abs(), half_height(bounds).abs()) {
        return PolyOffsetResult {
            success: false,
            action: PolyOutputAction::Unchanged,
            points: Vec::new(),
            indices: Vec::new(),
        };
    }

    if scalar_nearly_zero(offset, SK_SCALAR_NEARLY_ZERO) {
        let indices = if want_indices {
            (0..n as i32).collect()
        } else {
            Vec::new()
        };
        return PolyOffsetResult {
            success: true,
            action: PolyOutputAction::Append,
            points: verts.to_vec(),
            indices,
        };
    }

    let winding = get_polygon_winding(verts);
    if winding == 0 {
        return PolyOffsetResult {
            success: false,
            action: PolyOutputAction::Unchanged,
            points: Vec::new(),
            indices: Vec::new(),
        };
    }

    // Build normals and count total edges
    let mut normals = vec![Vector::ZERO; n];
    let mut num_edges: u64 = 0;
    let mut prev_index = n - 1;
    for curr_index in 0..n {
        if !verts[curr_index].is_finite() {
            return PolyOffsetResult {
                success: false,
                action: PolyOutputAction::Unchanged,
                points: Vec::new(),
                indices: Vec::new(),
            };
        }
        let next_index = (curr_index + 1) % n;
        let Some(norm) = compute_offset_vector(verts[curr_index], verts[next_index], offset, winding)
        else {
            return PolyOffsetResult {
                success: false,
                action: PolyOutputAction::Unchanged,
                points: Vec::new(),
                indices: Vec::new(),
            };
        };
        normals[curr_index] = norm;
        if curr_index > 0
            && is_reflex_vertex(verts, winding, offset, prev_index, curr_index, next_index)
        {
            let Some((_, _, num_steps)) =
                compute_radial_steps(normals[prev_index], normals[curr_index], offset)
            else {
                return PolyOffsetResult {
                    success: false,
                    action: PolyOutputAction::Unchanged,
                    points: Vec::new(),
                    indices: Vec::new(),
                };
            };
            num_edges += num_steps.max(1) as u64;
        }
        num_edges += 1;
        prev_index = curr_index;
    }

    if is_reflex_vertex(verts, winding, offset, n - 1, 0, 1) {
        let Some((_, _, num_steps)) = compute_radial_steps(normals[n - 1], normals[0], offset)
        else {
            return PolyOffsetResult {
                success: false,
                action: PolyOutputAction::Unchanged,
                points: Vec::new(),
                indices: Vec::new(),
            };
        };
        num_edges += num_steps.max(1) as u64;
    }

    if num_edges > (i32::MAX as u64) {
        return PolyOffsetResult {
            success: false,
            action: PolyOutputAction::Unchanged,
            points: Vec::new(),
            indices: Vec::new(),
        };
    }

    let num_edges = num_edges as usize;
    let mut edge_data: Vec<OffsetEdge> = Vec::with_capacity(num_edges);
    let mut prev_edge: Option<usize> = None;

    let mut prev_index = n - 1;
    for curr_index in 0..n {
        let next_index = (curr_index + 1) % n;
        if is_reflex_vertex(verts, winding, offset, prev_index, curr_index, next_index) {
            let mut prev_normal = normals[prev_index];
            let Some((rot_sin, rot_cos, num_steps)) =
                compute_radial_steps(prev_normal, normals[curr_index], offset)
            else {
                return PolyOffsetResult {
                    success: false,
                    action: PolyOutputAction::Unchanged,
                    points: Vec::new(),
                    indices: Vec::new(),
                };
            };
            for _ in 0..(num_steps - 1) {
                let curr_normal = Vector::new(
                    prev_normal.x * rot_cos - prev_normal.y * rot_sin,
                    prev_normal.y * rot_cos + prev_normal.x * rot_sin,
                );
                let idx = edge_data.len();
                let mut e = OffsetEdge::default();
                setup_offset_edge(
                    &mut e,
                    verts[curr_index] + prev_normal,
                    verts[curr_index] + curr_normal,
                    curr_index as u16,
                    curr_index as u16,
                );
                prev_normal = curr_normal;
                e.prev = prev_edge.unwrap_or(NONE);
                edge_data.push(e);
                if let Some(pe) = prev_edge {
                    edge_data[pe].next = idx;
                }
                prev_edge = Some(idx);
            }
            let idx = edge_data.len();
            let mut e = OffsetEdge::default();
            setup_offset_edge(
                &mut e,
                verts[curr_index] + prev_normal,
                verts[curr_index] + normals[curr_index],
                curr_index as u16,
                curr_index as u16,
            );
            e.prev = prev_edge.unwrap_or(NONE);
            edge_data.push(e);
            if let Some(pe) = prev_edge {
                edge_data[pe].next = idx;
            }
            prev_edge = Some(idx);
        }

        // Add the edge
        let idx = edge_data.len();
        let mut e = OffsetEdge::default();
        setup_offset_edge(
            &mut e,
            verts[curr_index] + normals[curr_index],
            verts[next_index] + normals[curr_index],
            curr_index as u16,
            next_index as u16,
        );
        e.prev = prev_edge.unwrap_or(NONE);
        edge_data.push(e);
        if let Some(pe) = prev_edge {
            edge_data[pe].next = idx;
        }
        prev_edge = Some(idx);
        prev_index = curr_index;
    }

    // Close linked list
    let mut prev_edge_idx = prev_edge.expect("num_edges >= 3");
    edge_data[prev_edge_idx].next = 0;
    edge_data[0].prev = prev_edge_idx;
    debug_assert_eq!(edge_data.len(), num_edges);

    // Clip edges
    let mut head: Option<usize> = Some(0);
    let mut curr_edge_idx = 0usize;
    let mut offset_vertex_count = num_edges;
    let mut iterations = 0u64;
    let max_iterations = (num_edges as u64) * (num_edges as u64);

    while head.is_some() && prev_edge_idx != curr_edge_idx && offset_vertex_count > 0 {
        iterations += 1;
        if iterations > max_iterations {
            return PolyOffsetResult {
                success: false,
                action: PolyOutputAction::Unchanged,
                points: Vec::new(),
                indices: Vec::new(),
            };
        }

        if let Some((intersection, s, t)) =
            edge_data[prev_edge_idx].check_intersection(&edge_data[curr_edge_idx])
        {
            if s < edge_data[prev_edge_idx].t_value {
                remove_edge_node(&mut edge_data, prev_edge_idx, &mut head);
                offset_vertex_count -= 1;
                prev_edge_idx = edge_data[prev_edge_idx].prev;
            } else if edge_data[curr_edge_idx].t_value > SK_SCALAR_MIN
                && equals_within_tolerance(
                    intersection,
                    edge_data[curr_edge_idx].intersection,
                    1.0e-6_f32,
                )
            {
                break;
            } else {
                edge_data[curr_edge_idx].intersection = intersection;
                edge_data[curr_edge_idx].t_value = t;
                edge_data[curr_edge_idx].index = edge_data[prev_edge_idx].end;
                prev_edge_idx = curr_edge_idx;
                curr_edge_idx = edge_data[curr_edge_idx].next;
            }
        } else {
            let prev_prev = edge_data[prev_edge_idx].prev;
            let curr_next = edge_data[curr_edge_idx].next;
            let dist0 = edge_data[curr_edge_idx].compute_crossing_distance(&edge_data[prev_prev]);
            let dist1 = edge_data[prev_edge_idx].compute_crossing_distance(&edge_data[curr_next]);
            if dist0 < 0.0 && dist1 < 0.0 {
                let p1 = edge_data[prev_prev].offset.p0 + edge_data[prev_prev].offset.v;
                let prev_same = equals_within_tolerance(
                    p1,
                    edge_data[prev_edge_idx].offset.p0,
                    SK_SCALAR_NEARLY_ZERO,
                );
                let p1 = edge_data[curr_edge_idx].offset.p0 + edge_data[curr_edge_idx].offset.v;
                let curr_same = equals_within_tolerance(
                    p1,
                    edge_data[curr_next].offset.p0,
                    SK_SCALAR_NEARLY_ZERO,
                );
                if curr_same && !prev_same {
                    remove_edge_node(&mut edge_data, curr_edge_idx, &mut head);
                    curr_edge_idx = curr_next;
                    offset_vertex_count -= 1;
                    continue;
                } else if prev_same && !curr_same {
                    remove_edge_node(&mut edge_data, prev_edge_idx, &mut head);
                    prev_edge_idx = prev_prev;
                    offset_vertex_count -= 1;
                    continue;
                }
            }

            if dist0 < dist1 {
                remove_edge_node(&mut edge_data, prev_edge_idx, &mut head);
                prev_edge_idx = prev_prev;
            } else {
                remove_edge_node(&mut edge_data, curr_edge_idx, &mut head);
                curr_edge_idx = curr_next;
            }
            offset_vertex_count -= 1;
        }
    }

    let Some(head_idx) = head else {
        return PolyOffsetResult {
            success: false,
            action: PolyOutputAction::Replace,
            points: Vec::new(),
            indices: Vec::new(),
        };
    };
    if offset_vertex_count == 0 || offset_vertex_count >= (u16::MAX as usize) {
        return PolyOffsetResult {
            success: false,
            action: PolyOutputAction::Replace,
            points: Vec::new(),
            indices: Vec::new(),
        };
    }

    let mut out = Vec::with_capacity(offset_vertex_count);
    let mut out_indices = if want_indices {
        Vec::with_capacity(offset_vertex_count)
    } else {
        Vec::new()
    };

    out.push(edge_data[head_idx].intersection);
    if want_indices {
        out_indices.push(edge_data[head_idx].index as i32);
    }
    let mut curr_index = 0usize;
    let mut e = edge_data[head_idx].next;
    while e != head_idx {
        if !equals_within_tolerance(
            edge_data[e].intersection,
            out[curr_index],
            K_CLEANUP_TOLERANCE,
        ) {
            out.push(edge_data[e].intersection);
            if want_indices {
                out_indices.push(edge_data[e].index as i32);
            }
            curr_index += 1;
        }
        e = edge_data[e].next;
    }

    if curr_index >= 1 && equals_within_tolerance(out[0], out[curr_index], K_CLEANUP_TOLERANCE) {
        out.pop();
        if want_indices {
            out_indices.pop();
        }
    }

    let offset_winding = get_polygon_winding(&out);
    let success = winding * offset_winding > 0 && is_simple_polygon(&out);
    PolyOffsetResult {
        success,
        action: PolyOutputAction::Replace,
        points: out,
        indices: out_indices,
    }
}

// ============================================================================
// Triangulation (`SkTriangulateSimplePolygon`)
// ============================================================================

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum VertexType {
    Convex,
    Reflex,
}

#[derive(Copy, Clone, Debug)]
struct TriangulationVertex {
    position: Point,
    vertex_type: VertexType,
    index: u16,
    prev_index: u16,
    next_index: u16,
    // Intrusive doubly-linked list links (used either in convex_list OR in one reflex_hash bucket)
    list_prev: usize,
    list_next: usize,
}

#[derive(Copy, Clone, Debug)]
struct IndexList {
    head: usize,
    tail: usize,
}

impl IndexList {
    const fn new() -> Self {
        Self {
            head: NONE,
            tail: NONE,
        }
    }

    fn add_to_head(&mut self, verts: &mut [TriangulationVertex], idx: usize) {
        verts[idx].list_prev = NONE;
        verts[idx].list_next = self.head;
        if self.head != NONE {
            verts[self.head].list_prev = idx;
        } else {
            self.tail = idx;
        }
        self.head = idx;
    }

    fn add_to_tail(&mut self, verts: &mut [TriangulationVertex], idx: usize) {
        verts[idx].list_prev = self.tail;
        verts[idx].list_next = NONE;
        if self.tail != NONE {
            verts[self.tail].list_next = idx;
        } else {
            self.head = idx;
        }
        self.tail = idx;
    }

    fn remove(&mut self, verts: &mut [TriangulationVertex], idx: usize) {
        let prev = verts[idx].list_prev;
        let next = verts[idx].list_next;
        if prev != NONE {
            verts[prev].list_next = next;
        } else {
            self.head = next;
        }
        if next != NONE {
            verts[next].list_prev = prev;
        } else {
            self.tail = prev;
        }
        verts[idx].list_prev = NONE;
        verts[idx].list_next = NONE;
    }
}

fn compute_triangle_bounds(p0: Point, p1: Point, p2: Point) -> Rect {
    let left = cpp_min_f32(cpp_min_f32(p0.x, p1.x), p2.x);
    let top = cpp_min_f32(cpp_min_f32(p0.y, p1.y), p2.y);
    let right = cpp_max_f32(cpp_max_f32(p0.x, p1.x), p2.x);
    let bottom = cpp_max_f32(cpp_max_f32(p0.y, p1.y), p2.y);
    Rect::make_ltrb(left, top, right, bottom)
}

fn point_in_triangle(p0: Point, p1: Point, p2: Point, p: Point) -> bool {
    let v0 = p1 - p0;
    let v1 = p2 - p1;
    let n = v0.cross(v1);

    let w0 = p - p0;
    if n * v0.cross(w0) < SK_SCALAR_NEARLY_ZERO {
        return false;
    }

    let w1 = p - p1;
    if n * v1.cross(w1) < SK_SCALAR_NEARLY_ZERO {
        return false;
    }

    let v2 = p0 - p2;
    let w2 = p - p2;
    if n * v2.cross(w2) < SK_SCALAR_NEARLY_ZERO {
        return false;
    }

    true
}

struct ReflexHash {
    bounds: Rect,
    h_count: i32,
    v_count: i32,
    num_verts: i32,
    grid_conversion: Vector,
    grid: Vec<IndexList>,
}

impl ReflexHash {
    fn init(bounds: Rect, vertex_count: i32) -> Option<Self> {
        let width = bounds.right - bounds.left;
        let height = bounds.bottom - bounds.top;
        if !width.is_finite() || !height.is_finite() {
            return None;
        }

        let h_count_f = ((vertex_count as f32) * width / height).sqrt();
        if !h_count_f.is_finite() {
            return None;
        }
        let h_count = scalar_round_to_int(h_count_f).min(vertex_count).max(1);
        let v_count = vertex_count / h_count;
        let gx = ((h_count as f32) - 0.001_f32) / width;
        let gy = ((v_count as f32) - 0.001_f32) / height;
        let grid_conversion = Vector::new(gx, gy);
        if !grid_conversion.is_finite() {
            return None;
        }

        let grid = vec![IndexList::new(); (h_count * v_count) as usize];
        Some(Self {
            bounds,
            h_count,
            v_count,
            num_verts: 0,
            grid_conversion,
            grid,
        })
    }

    #[inline]
    fn hash(&self, pos: Point) -> usize {
        let h = (((pos.x - self.bounds.left) * self.grid_conversion.x) as i32)
            .clamp(0, self.h_count - 1);
        let v = (((pos.y - self.bounds.top) * self.grid_conversion.y) as i32)
            .clamp(0, self.v_count - 1);
        (v * self.h_count + h) as usize
    }

    fn add(&mut self, verts: &mut [TriangulationVertex], idx: usize) {
        let bucket = self.hash(verts[idx].position);
        self.grid[bucket].add_to_tail(verts, idx);
        self.num_verts += 1;
    }

    fn remove(&mut self, verts: &mut [TriangulationVertex], idx: usize) {
        let bucket = self.hash(verts[idx].position);
        self.grid[bucket].remove(verts, idx);
        self.num_verts -= 1;
    }

    fn check_triangle(
        &self,
        verts: &[TriangulationVertex],
        p0: Point,
        p1: Point,
        p2: Point,
        ignore_index0: u16,
        ignore_index1: u16,
    ) -> bool {
        if self.num_verts == 0 {
            return false;
        }

        let tri_bounds = compute_triangle_bounds(p0, p1, p2);
        let h0 = (((tri_bounds.left - self.bounds.left) * self.grid_conversion.x) as i32)
            .clamp(0, self.h_count - 1);
        let h1 = (((tri_bounds.right - self.bounds.left) * self.grid_conversion.x) as i32)
            .clamp(0, self.h_count - 1);
        let v0 = (((tri_bounds.top - self.bounds.top) * self.grid_conversion.y) as i32)
            .clamp(0, self.v_count - 1);
        let v1 = (((tri_bounds.bottom - self.bounds.top) * self.grid_conversion.y) as i32)
            .clamp(0, self.v_count - 1);

        for v in v0..=v1 {
            for h in h0..=h1 {
                let bucket = (v * self.h_count + h) as usize;
                let mut cur = self.grid[bucket].head;
                while cur != NONE {
                    let rv = &verts[cur];
                    if rv.index != ignore_index0
                        && rv.index != ignore_index1
                        && point_in_triangle(p0, p1, p2, rv.position)
                    {
                        return true;
                    }
                    cur = rv.list_next;
                }
            }
        }
        false
    }
}

fn reclassify_vertex(
    verts: &mut [TriangulationVertex],
    idx: usize,
    polygon_verts: &[Point],
    winding: i32,
    reflex_hash: &mut ReflexHash,
    convex_list: &mut IndexList,
) {
    if verts[idx].vertex_type == VertexType::Reflex {
        let pos = verts[idx].position;
        let prev_pos = polygon_verts[verts[idx].prev_index as usize];
        let next_pos = polygon_verts[verts[idx].next_index as usize];
        let v0 = pos - prev_pos;
        let v1 = next_pos - pos;
        if (winding as f32) * v0.cross(v1) > K_CROSS_TOLERANCE {
            verts[idx].vertex_type = VertexType::Convex;
            reflex_hash.remove(verts, idx);
            convex_list.add_to_tail(verts, idx);
        }
    }
}

fn compute_bounds_check(verts: &[Point]) -> Option<Rect> {
    if verts.is_empty() {
        return None;
    }
    let mut min_x = verts[0].x;
    let mut min_y = verts[0].y;
    let mut max_x = verts[0].x;
    let mut max_y = verts[0].y;
    for p in verts {
        if !p.is_finite() {
            return None;
        }
        if p.x < min_x {
            min_x = p.x;
        }
        if p.y < min_y {
            min_y = p.y;
        }
        if p.x > max_x {
            max_x = p.x;
        }
        if p.y > max_y {
            max_y = p.y;
        }
    }
    Some(Rect::make_ltrb(min_x, min_y, max_x, max_y))
}

/// Port of `SkTriangulateSimplePolygon`.
/// Returns `(success, appended_indices)` matching exact C++ append behavior.
pub fn triangulate_simple_polygon(verts: &[Point], index_map: &[u16]) -> (bool, Vec<u16>) {
    let n = verts.len();
    if n < 3 || n >= (u16::MAX as usize) || index_map.len() < n {
        return (false, Vec::new());
    }

    let Some(bounds) = compute_bounds_check(verts) else {
        return (false, Vec::new());
    };

    let winding = get_polygon_winding(verts);
    if winding == 0 {
        return (false, Vec::new());
    }

    let mut tri_verts = Vec::with_capacity(n);
    let mut prev_index = n - 1;
    let mut v0 = verts[0] - verts[prev_index];
    for curr_index in 0..n {
        let next_index = (curr_index + 1) % n;
        let v1 = verts[next_index] - verts[curr_index];
        let vtype = if (winding as f32) * v0.cross(v1) > K_CROSS_TOLERANCE {
            VertexType::Convex
        } else {
            VertexType::Reflex
        };
        tri_verts.push(TriangulationVertex {
            position: verts[curr_index],
            vertex_type: vtype,
            index: curr_index as u16,
            prev_index: prev_index as u16,
            next_index: next_index as u16,
            list_prev: NONE,
            list_next: NONE,
        });
        prev_index = curr_index;
        v0 = v1;
    }

    let mut convex_list = IndexList::new();
    let Some(mut reflex_hash) = ReflexHash::init(bounds, n as i32) else {
        return (false, Vec::new());
    };

    let mut prev_index = n - 1;
    for curr_index in 0..n {
        let curr_type = tri_verts[curr_index].vertex_type;
        if curr_type == VertexType::Convex {
            let next_index = (curr_index + 1) % n;
            let prev_type = tri_verts[prev_index].vertex_type;
            let next_type = tri_verts[next_index].vertex_type;
            if prev_type == VertexType::Reflex || next_type == VertexType::Reflex {
                convex_list.add_to_head(&mut tri_verts, curr_index);
            } else {
                convex_list.add_to_tail(&mut tri_verts, curr_index);
            }
        } else {
            reflex_hash.add(&mut tri_verts, curr_index);
        }
        prev_index = curr_index;
    }

    let mut out_indices = Vec::with_capacity(3 * (n - 2));
    let mut vertex_count = n;
    while vertex_count > 3 {
        let mut ear_idx = NONE;
        let mut p0_idx = NONE;
        let mut p2_idx = NONE;

        let mut cur = convex_list.head;
        while cur != NONE {
            debug_assert!(tri_verts[cur].vertex_type != VertexType::Reflex);
            let p0 = tri_verts[cur].prev_index as usize;
            let p2 = tri_verts[cur].next_index as usize;

            let failed = reflex_hash.check_triangle(
                &tri_verts,
                tri_verts[p0].position,
                tri_verts[cur].position,
                tri_verts[p2].position,
                tri_verts[p0].index,
                tri_verts[p2].index,
            );
            if !failed {
                ear_idx = cur;
                p0_idx = p0;
                p2_idx = p2;
                break;
            }
            cur = tri_verts[cur].list_next;
        }

        if ear_idx == NONE {
            return (false, out_indices);
        }

        out_indices.push(index_map[tri_verts[p0_idx].index as usize]);
        out_indices.push(index_map[tri_verts[ear_idx].index as usize]);
        out_indices.push(index_map[tri_verts[p2_idx].index as usize]);

        convex_list.remove(&mut tri_verts, ear_idx);
        vertex_count -= 1;

        let ear_next = tri_verts[ear_idx].next_index;
        let ear_prev = tri_verts[ear_idx].prev_index;

        tri_verts[p0_idx].next_index = ear_next;
        reclassify_vertex(
            &mut tri_verts,
            p0_idx,
            verts,
            winding,
            &mut reflex_hash,
            &mut convex_list,
        );

        tri_verts[p2_idx].prev_index = ear_prev;
        reclassify_vertex(
            &mut tri_verts,
            p2_idx,
            verts,
            winding,
            &mut reflex_hash,
            &mut convex_list,
        );
    }

    let mut cur = convex_list.head;
    while cur != NONE {
        out_indices.push(index_map[tri_verts[cur].index as usize]);
        cur = tri_verts[cur].list_next;
    }

    (true, out_indices)
}

#[cfg(test)]
mod tests {
    use super::*;
    use skia_rs_geometry::SK_SCALAR_PI;

    fn make_rrect_poly() -> Vec<Point> {
        vec![
            Point::new(-100.0, 55.0),
            Point::new(100.0, 55.0),
            Point::new(100.0 + 2.5, 50.0 + 4.330127),
            Point::new(100.0 + 3.535534, 50.0 + 3.535534),
            Point::new(100.0 + 4.330127, 50.0 + 2.5),
            Point::new(105.0, 50.0),
            Point::new(105.0, -50.0),
            Point::new(100.0 + 4.330127, -50.0 - 2.5),
            Point::new(100.0 + 3.535534, -50.0 - 3.535534),
            Point::new(100.0 + 2.5, -50.0 - 4.330127),
            Point::new(100.0, -55.0),
            Point::new(-100.0, -55.0),
            Point::new(-100.0 - 2.5, -50.0 - 4.330127),
            Point::new(-100.0 - 3.535534, -50.0 - 3.535534),
            Point::new(-100.0 - 4.330127, -50.0 - 2.5),
            Point::new(-105.0, -50.0),
            Point::new(-105.0, 50.0),
            Point::new(-100.0 - 4.330127, 50.0 + 2.5),
            Point::new(-100.0 - 3.535534, 50.0 + 3.535534),
            Point::new(-100.0 - 2.5, 50.0 + 4.330127),
        ]
    }

    fn make_clipped_rrect_poly() -> Vec<Point> {
        vec![
            Point::new(335.928101, 428.219055),
            Point::new(330.414459, 423.034912),
            Point::new(325.749084, 417.395508),
            Point::new(321.931946, 411.300842),
            Point::new(318.963074, 404.750977),
            Point::new(316.842468, 397.745850),
            Point::new(315.570068, 390.285522),
            Point::new(315.145966, 382.369965),
            Point::new(315.570068, 374.454346),
            Point::new(316.842468, 366.994019),
            Point::new(318.963074, 359.988892),
            Point::new(321.931946, 353.439056),
            Point::new(325.749084, 347.344421),
            Point::new(330.414459, 341.705017),
            Point::new(335.928101, 336.520813),
            Point::new(342.289948, 331.791901),
            Point::new(377.312134, 331.791901),
            Point::new(381.195313, 332.532593),
            Point::new(384.464935, 334.754700),
            Point::new(386.687042, 338.024292),
            Point::new(387.427765, 341.907532),
            Point::new(387.427765, 422.832367),
            Point::new(386.687042, 426.715576),
            Point::new(384.464935, 429.985168),
            Point::new(381.195313, 432.207275),
            Point::new(377.312134, 432.947998),
            Point::new(342.289948, 432.947998),
        ]
    }

    fn make_star_poly() -> Vec<Point> {
        vec![
            Point::new(0.0, -50.0),
            Point::new(14.43, -25.0),
            Point::new(43.30, -25.0),
            Point::new(28.86, 0.0),
            Point::new(43.30, 25.0),
            Point::new(14.43, 25.0),
            Point::new(0.0, 50.0),
            Point::new(-14.43, 25.0),
            Point::new(-43.30, 25.0),
            Point::new(-28.86, 0.0),
            Point::new(-43.30, -25.0),
            Point::new(-14.43, -25.0),
        ]
    }

    #[test]
    fn test_inset_convex_poly_upstream() {
        let rrect = make_rrect_poly();
        assert!(is_convex_polygon(&rrect));

        let res = inset_convex_polygon(&rrect, 3.0);
        assert!(res.success);
        assert!(is_convex_polygon(&res.points));

        // Inset to rect
        let res = inset_convex_polygon(&rrect, 10.0);
        assert!(res.success);
        assert!(is_convex_polygon(&res.points));
        assert_eq!(res.points.len(), 4);
        assert_eq!(res.points[0], Point::new(-95.0, 45.0));
        assert_eq!(res.points[1], Point::new(95.0, 45.0));
        assert_eq!(res.points[2], Point::new(95.0, -45.0));
        assert_eq!(res.points[3], Point::new(-95.0, -45.0));

        // Full inset -> fails, but outputs a 2-point line segment!
        let res = inset_convex_polygon(&rrect, 55.0);
        assert!(!res.success);
        assert_eq!(res.action, PolyOutputAction::Replace);
        assert_eq!(res.points.len(), 2);
        assert_eq!(res.points[0], Point::new(-50.0, 0.0));
        assert_eq!(res.points[1], Point::new(50.0, 0.0));

        // Past full inset -> 1 point
        let res = inset_convex_polygon(&rrect, 75.0);
        assert!(!res.success);
        assert_eq!(res.points.len(), 1);

        // Troublesome clipped rrect
        let clipped = make_clipped_rrect_poly();
        assert!(is_convex_polygon(&clipped));
        let res = inset_convex_polygon(&clipped, 32.3699417);
        assert!(res.success);
        assert!(is_convex_polygon(&res.points));
    }

    #[test]
    fn test_offset_simple_poly_upstream() {
        let rrect = make_rrect_poly();
        let bounds = compute_bounds_check(&rrect).unwrap();

        let res = offset_simple_polygon(&rrect, bounds, 3.0, false);
        assert!(res.success);
        assert!(is_convex_polygon(&res.points));

        let res = offset_simple_polygon(&rrect, bounds, 10.0, false);
        assert!(res.success);
        assert_eq!(res.points.len(), 4);
        assert_eq!(res.points[0], Point::new(-95.0, 45.0));
        assert_eq!(res.points[1], Point::new(95.0, 45.0));
        assert_eq!(res.points[2], Point::new(95.0, -45.0));
        assert_eq!(res.points[3], Point::new(-95.0, -45.0));

        let res = offset_simple_polygon(&rrect, bounds, 55.0, false);
        assert!(!res.success);
        assert_eq!(res.points.len(), 2);
        assert_eq!(res.points[0], Point::new(-50.0, 0.0));
        assert_eq!(res.points[1], Point::new(50.0, 0.0));

        let res = offset_simple_polygon(&rrect, bounds, 75.0, false);
        assert!(!res.success);

        let clipped = make_clipped_rrect_poly();
        let cbounds = compute_bounds_check(&clipped).unwrap();
        let res = offset_simple_polygon(&clipped, cbounds, 32.3699417, false);
        assert!(res.success);
        assert!(is_convex_polygon(&res.points));

        // Concave star polygon
        let star = make_star_poly();
        let sbounds = compute_bounds_check(&star).unwrap();
        assert!(is_simple_polygon(&star));

        for &d in &[0.1_f32, 5.665, 28.0, -0.1, -5.6665, -50.0, -100.0] {
            let res = offset_simple_polygon(&star, sbounds, d, true);
            assert!(res.success, "expected success for offset {d}");
            assert!(is_simple_polygon(&res.points));
            assert_eq!(res.indices.len(), res.points.len());
        }
        for &d in &[28.866_f32, 50.5] {
            let res = offset_simple_polygon(&star, sbounds, d, false);
            assert!(!res.success, "expected failure for offset {d}");
        }
    }

    #[test]
    fn test_poly_utils_upstream_suite() {
        let index_map: Vec<u16> = (0..1024).collect();

        // Skinny triangle
        let mut poly = vec![
            Point::new(-100.0, 55.0),
            Point::new(100.0, 55.0),
            Point::new(102.5, 54.330127),
        ];
        assert!(get_polygon_winding(&poly) < 0);
        assert!(is_convex_polygon(&poly));
        assert!(is_simple_polygon(&poly));
        assert!(triangulate_simple_polygon(&poly, &index_map).0);

        // Switch winding
        poly[2] = Point::new(102.5, 55.330127);
        assert!(get_polygon_winding(&poly) > 0);
        assert!(is_convex_polygon(&poly));
        assert!(is_simple_polygon(&poly));
        assert!(triangulate_simple_polygon(&poly, &index_map).0);

        // Degenerate
        poly[2] = Point::new(102.5, 55.0);
        assert_eq!(get_polygon_winding(&poly), 0);
        assert!(is_convex_polygon(&poly));
        assert!(is_simple_polygon(&poly));
        assert!(!triangulate_simple_polygon(&poly, &index_map).0);

        // Giant triangle
        poly = vec![
            Point::new(-1.0e+37, 1.0e+37),
            Point::new(1.0e+37, 1.0e+37),
            Point::new(-1.0e+37, -1.0e+37),
        ];
        assert!(get_polygon_winding(&poly) < 0);
        assert!(is_convex_polygon(&poly));
        assert!(is_simple_polygon(&poly));
        assert!(triangulate_simple_polygon(&poly, &index_map).0);

        // Teeny triangle
        poly = vec![
            Point::new(-1.0e-38, 1.0e-38),
            Point::new(-1.0e-38, -1.0e-38),
            Point::new(1.0e-38, 1.0e-38),
        ];
        assert_eq!(get_polygon_winding(&poly), 0);
        assert!(is_convex_polygon(&poly));
        assert!(is_simple_polygon(&poly));
        assert!(!triangulate_simple_polygon(&poly, &index_map).0);

        // Round rect shifted far out
        let mut rrect = make_rrect_poly();
        assert!(get_polygon_winding(&rrect) < 0);
        assert!(is_convex_polygon(&rrect));
        assert!(is_simple_polygon(&rrect));
        assert!(triangulate_simple_polygon(&rrect, &index_map).0);

        for p in &mut rrect {
            p.x += 1.0e+7;
            p.y += 1.0e+7;
        }
        assert!(get_polygon_winding(&rrect) < 0);
        assert!(!is_convex_polygon(&rrect));
        assert!(is_simple_polygon(&rrect));
        assert!(triangulate_simple_polygon(&rrect, &index_map).0);

        for p in &mut rrect {
            p.x += 4.0e+7;
            p.y += 4.0e+7;
        }
        assert!(get_polygon_winding(&rrect) < 0);
        assert!(is_convex_polygon(&rrect));
        assert!(is_simple_polygon(&rrect));
        assert!(!triangulate_simple_polygon(&rrect, &index_map).0);

        // 500-spiked star (1000 vertices)
        let c = 45.0_f32;
        let r1 = 20.0_f32;
        let r2 = 3.0_f32;
        let n = 500usize;
        let mut spiked = Vec::with_capacity(2 * n);
        let mut rad = 0.0_f32;
        let drad = SK_SCALAR_PI / (n as f32);
        for _ in 0..n {
            spiked.push(Point::new(c + rad.cos() * r1, c + rad.sin() * r1));
            rad += drad;
            spiked.push(Point::new(c + rad.cos() * r2, c + rad.sin() * r2));
            rad += drad;
        }
        assert!(get_polygon_winding(&spiked) > 0);
        assert!(!is_convex_polygon(&spiked));
        assert!(is_simple_polygon(&spiked));
        let (ok, tris) = triangulate_simple_polygon(&spiked, &index_map);
        assert!(ok);
        assert_eq!(tris.len(), 3 * (spiked.len() - 2));

        // Self-intersecting star
        let intersecting = vec![
            Point::new(0.0, -50.0),
            Point::new(14.43, -25.0),
            Point::new(43.30, -25.0),
            Point::new(-28.86, 0.0),
            Point::new(43.30, 25.0),
            Point::new(14.43, 25.0),
            Point::new(0.0, 50.0),
            Point::new(-14.43, 25.0),
            Point::new(-43.30, 25.0),
            Point::new(28.86, 0.0),
            Point::new(-43.30, -25.0),
            Point::new(-14.43, -25.0),
        ];
        assert!(get_polygon_winding(&intersecting) > 0);
        assert!(!is_convex_polygon(&intersecting));
        assert!(!is_simple_polygon(&intersecting));
        assert!(triangulate_simple_polygon(&intersecting, &index_map).0);

        // Self-intersecting with equal edges
        let dup_edges = vec![
            Point::new(0.0, 0.0),
            Point::new(10.0, 0.0),
            Point::new(0.0, 10.0),
            Point::new(10.0, 10.0),
            Point::new(10.0, 0.0),
            Point::new(0.0, 10.0),
        ];
        assert_eq!(get_polygon_winding(&dup_edges), 0);
        assert!(!is_convex_polygon(&dup_edges));
        assert!(!is_simple_polygon(&dup_edges));
        assert!(!triangulate_simple_polygon(&dup_edges, &index_map).0);
    }

    #[test]
    fn test_compute_radial_steps_and_edge_cases() {
        // 90-degree turn with offset 16 -> arc length ~ 25.13 -> ~6 steps
        let (sin, cos, n) =
            compute_radial_steps(Vector::new(1.0, 0.0), Vector::new(0.0, 1.0), 16.0).unwrap();
        assert!(n > 0);
        assert!((sin * sin + cos * cos - 1.0).abs() < 1e-5);

        // Zero-angle turn -> 0 steps, sin=0, cos=1
        let (sin0, cos0, n0) =
            compute_radial_steps(Vector::new(1.0, 0.0), Vector::new(1.0, 0.0), 10.0).unwrap();
        assert_eq!(n0, 0);
        assert_eq!(sin0, 0.0);
        assert_eq!(cos0, 1.0);

        // Non-finite input fails
        assert!(compute_radial_steps(Vector::new(f32::NAN, 0.0), Vector::new(1.0, 0.0), 10.0).is_none());
        // Huge offset exceeds uint16 max steps
        assert!(compute_radial_steps(Vector::new(1.0, 0.0), Vector::new(0.0, 1.0), 1.0e8).is_none());

        // Near-zero inset / offset fast paths
        let sq = vec![
            Point::new(0.0, 0.0),
            Point::new(10.0, 0.0),
            Point::new(10.0, 10.0),
            Point::new(0.0, 10.0),
        ];
        let r1 = inset_convex_polygon(&sq, 0.0);
        assert!(r1.success);
        assert_eq!(r1.action, PolyOutputAction::Append);
        assert_eq!(r1.points, sq);

        let b = compute_bounds_check(&sq).unwrap();
        let r2 = offset_simple_polygon(&sq, b, 0.0, true);
        assert!(r2.success);
        assert_eq!(r2.action, PolyOutputAction::Append);
        assert_eq!(r2.points, sq);
        assert_eq!(r2.indices, vec![0, 1, 2, 3]);
    }

    #[test]
    fn test_absurd_self_intersecting_polygon_no_crash() {
        let index_map: Vec<u16> = (0..1024).collect();
        let poly = vec![
            Point::new(0.0, 0.0),
            Point::new(-32768.0625, 0.0),
            Point::new(0.0, 138.0),
            Point::new(3284.8125, -10411310938997512334153865557442560.0),
            Point::new(-32768.75, 0.0),
            Point::new(138.0, 3172.8125),
            Point::new(0.0, -2147485952.0),
            Point::new(0.0, 170.0),
            Point::new(3284.8125, 0.0),
            Point::new(-32768.0625, 0.0),
            Point::new(137.0, 4105.6875),
            Point::new(0.0, -32768.0625),
            Point::new(0.0, 138.0),
            Point::new(3283.0, 0.0),
            Point::new(-32768.0625, 0.0),
            Point::new(138.0, 3284.8125),
            Point::new(0.0, -32768.0625),
            Point::new(0.0, 138.0),
            Point::new(3284.8125, 0.0),
            Point::new(-32768.0625, 0.0),
            Point::new(138.0, 821.125),
            Point::new(0.0, -32768.0625),
            Point::new(0.0, 138.0),
            Point::new(3284.8125, 0.0),
            Point::new(-32768.0625, 0.0),
            Point::new(138.0, 3284.8125),
            Point::new(0.0, -30897.0625),
            Point::new(0.0, 138.0),
            Point::new(3284.8125, 0.0),
            Point::new(-32768.0625, 0.0),
            Point::new(138.0, 3284.8125),
            Point::new(0.0, -32768.0625),
            Point::new(0.0, 138.0),
            Point::new(3284.5625, 0.0),
            Point::new(-32768.0625, 0.0),
            Point::new(138.0, 3284.8125),
            Point::new(0.0, -32768.0625),
            Point::new(0.0, 138.0),
            Point::new(3526523879424.0, 0.0),
            Point::new(-32768.9375, 0.0),
            Point::new(138.0, 3284.8125),
            Point::new(0.0, -32768.0625),
            Point::new(0.0, 138.0),
            Point::new(3284.8125, 0.0),
            Point::new(-32768.0625, 0.0),
            Point::new(129.0, 3284.8125),
            Point::new(0.0, -32768.0625),
            Point::new(0.0, 138.0),
            Point::new(3284.8125, 0.0),
            Point::new(-32768.0625, 0.0),
            Point::new(138.0, 3284.8125),
            Point::new(0.0, -32768.0625),
            Point::new(0.0, 859832320.0),
            Point::new(0.0, 0.0),
            Point::new(-32768.0625, 0.0),
            Point::new(138.0, 3284.8125),
            Point::new(0.0, -32768.0625),
            Point::new(0.0, 129.0),
            Point::new(3284.8125, 0.0),
            Point::new(-33554468.0, 0.0),
            Point::new(138.0, 3284.8125),
            Point::new(0.0, -32768.0625),
            Point::new(0.0, 219.0),
            Point::new(3220.8125, 0.0),
            Point::new(-35840.0625, 0.0),
            Point::new(0.0, 3284.8125),
            Point::new(0.0, -41625560509365411790244566154608640.0),
            Point::new(0.0, 215282736.0),
            Point::new(0.0, 0.0),
            Point::new(-41625560509365411790244566154608640.0, 0.0),
            Point::new(215282736.0, 0.0),
            Point::new(0.0, -32768.0625),
            Point::new(0.0, 138.0),
            Point::new(0.0, 0.0),
            Point::new(-32768.0625, 0.0),
            Point::new(138.0, 3156.8125),
            Point::new(0.0, -32768.0625),
            Point::new(0.0, 129.0),
            Point::new(7433.6875, 0.0),
            Point::new(-32768.0625, 0.0),
            Point::new(138.0, 3284.8125),
            Point::new(0.0, -32768.0625),
            Point::new(0.0, 0.0),
            Point::new(59324728941049917997056.0, 0.0),
            Point::new(-35840.0625, 0.0),
            Point::new(0.0, 3284.8125),
            Point::new(0.0, -32768.0625),
            Point::new(0.0, 138.0),
            Point::new(0.0, -32768.0625),
            Point::new(0.0, 0.0),
            Point::new(137.0, 4105.6875),
            Point::new(0.0, -32768.0625),
            Point::new(0.0, 138.0),
            Point::new(3283.0, 0.0),
            Point::new(-32768.0625, 0.0),
            Point::new(138.0, 3284.8125),
            Point::new(0.0, -32768.0625),
            Point::new(0.0, 138.0),
            Point::new(3284.8125, 0.0),
            Point::new(0.0, 0.0),
            Point::new(138.0, 3284.5625),
            Point::new(0.0, 0.0),
            Point::new(-44882437151680690189392273689542656.0, 134217728.0),
            Point::new(0.0, 0.0),
            Point::new(0.0, -32768.0625),
            Point::new(0.0, 217055232.0),
            Point::new(138.3125, 0.0),
            Point::new(-32768.0625, 0.0),
            Point::new(138.0, 3284.5625),
            Point::new(0.0, -32768.0625),
            Point::new(0.0, 138.0),
            Point::new(3284.8125, 0.0),
            Point::new(-32768.0625, 0.0),
            Point::new(138.0, 3284.8125),
            Point::new(0.0, -32768.0625),
            Point::new(0.0, 138.0),
            Point::new(3284.8125, 0.0),
            Point::new(-32768.0625, 0.0),
            Point::new(138.0, 3284.8125),
            Point::new(0.0, -32768.0625),
            Point::new(0.0, 138.0),
            Point::new(2152988672.0, 0.0),
            Point::new(-32768.0625, 0.0),
            Point::new(138.0, 3284.8125),
            Point::new(0.0, -32768.0625),
            Point::new(0.0, 138.0),
            Point::new(3284.8125, 0.0),
            Point::new(-32768.0625, 0.0),
            Point::new(138.0, 3284.8125),
            Point::new(0.0, -32768.0625),
            Point::new(0.0, 138.0),
            Point::new(3284.8125, 0.0),
            Point::new(-32768.0625, 0.0),
        ];
        assert!(get_polygon_winding(&poly) < 0);
        assert!(!is_convex_polygon(&poly));
        assert!(!is_simple_polygon(&poly));
        assert!(triangulate_simple_polygon(&poly, &index_map).0);
    }
}
