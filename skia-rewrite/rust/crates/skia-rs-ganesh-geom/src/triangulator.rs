//! Safe Rust port of `src/gpu/ganesh/geometry/GrTriangulator.cpp` &
//! `src/gpu/ganesh/geometry/GrAATriangulator.cpp`.
//!
//! All graph structures (`Vertex`, `Edge`, `MonotonePoly`, `Poly`, `SSVertex`, `SSEdge`, `Event`)
//! are stored in typed 2-level paged slabs (`PagedVec`) indexed by compact 4-byte `NonZeroU32`
//! handles (`Option<Id>` is also 4 bytes via niche optimization), guaranteeing
//! `#![forbid(unsafe_code)]` with zero raw pointers and zero flat-`Vec` doubling `realloc` spikes
//! while matching Skia's sweep-line algorithms bit-for-bit.

use crate::path_utils::{cubic_point_count, MAX_POINTS_PER_CURVE};
use crate::sk_float_round;
use skia_rs_geometry::geometry::Conic;
use skia_rs_geometry::{cpp_max_f32, cpp_min_f32, float_midpoint, pin_f32, Point, Rect};
use skia_rs_path::iter::LegacyPathIter;
use skia_rs_path::{FillType, Verb};
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap, VecDeque};
use std::marker::PhantomData;
use std::num::NonZeroU32;
use std::ops::{Index, IndexMut};

const MAX_MERGE_COLLINEAR_CALLS: i32 = 64;
const COS_MITER_ANGLE: f32 = 0.97;
const ONE_OVER_255: f32 = 1.0_f32 / 255.0_f32;

const PAGED_CHUNK_SHIFT: usize = 9;
const PAGED_CHUNK_SIZE: usize = 1 << PAGED_CHUNK_SHIFT;
const PAGED_CHUNK_MASK: usize = PAGED_CHUNK_SIZE - 1;
const PAGED_INITIAL_CHUNK_CAP: usize = 16;

trait ArenaId: Copy {
    fn from_index(idx: usize) -> Self;
    fn index(self) -> usize;
}

macro_rules! define_arena_id {
    ($name:ident) => {
        #[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
        struct $name(NonZeroU32);

        impl ArenaId for $name {
            #[inline]
            fn from_index(idx: usize) -> Self {
                let raw = idx
                    .checked_add(1)
                    .and_then(|v| u32::try_from(v).ok())
                    .and_then(NonZeroU32::new)
                    .expect("triangulator arena index overflow");
                Self(raw)
            }

            #[inline]
            fn index(self) -> usize {
                (self.0.get() - 1) as usize
            }
        }
    };
}

define_arena_id!(VId);
define_arena_id!(EId);
define_arena_id!(MId);
define_arena_id!(PId);
define_arena_id!(SSVId);
define_arena_id!(SSEId);
define_arena_id!(EvId);

/// 2-level fixed-chunk slab that grows chunk 0 lazily up to `PAGED_CHUNK_SIZE` for tiny paths
/// and allocates fixed `PAGED_CHUNK_SIZE` chunks thereafter with zero `realloc` doubling spikes.
struct PagedVec<T, Id> {
    chunks: Vec<Vec<T>>,
    len: usize,
    _marker: PhantomData<fn(Id) -> Id>,
}

impl<T, Id: ArenaId> PagedVec<T, Id> {
    #[inline]
    fn new() -> Self {
        Self {
            chunks: Vec::new(),
            len: 0,
            _marker: PhantomData,
        }
    }

    #[inline]
    fn len(&self) -> usize {
        self.len
    }

    #[inline]
    fn push(&mut self, value: T) -> Id {
        let idx = self.len;
        let chunk_idx = idx >> PAGED_CHUNK_SHIFT;
        if chunk_idx == self.chunks.len() {
            self.grow_chunk(chunk_idx);
        } else if chunk_idx == 0 {
            let chunk = &mut self.chunks[0];
            if chunk.len() == chunk.capacity() {
                Self::grow_initial_chunk(chunk);
            }
        }
        self.chunks[chunk_idx].push(value);
        self.len = idx + 1;
        Id::from_index(idx)
    }

    #[cold]
    #[inline(never)]
    fn grow_chunk(&mut self, chunk_idx: usize) {
        let cap = if chunk_idx == 0 {
            PAGED_INITIAL_CHUNK_CAP
        } else {
            PAGED_CHUNK_SIZE
        };
        self.chunks.push(Vec::with_capacity(cap));
    }

    #[cold]
    #[inline(never)]
    fn grow_initial_chunk(chunk: &mut Vec<T>) {
        let target = chunk
            .capacity()
            .saturating_mul(2)
            .clamp(PAGED_INITIAL_CHUNK_CAP, PAGED_CHUNK_SIZE);
        if target > chunk.len() {
            chunk.reserve_exact(target - chunk.len());
        }
    }

    #[cfg(test)]
    fn chunk_count(&self) -> usize {
        self.chunks.len()
    }

    #[cfg(test)]
    fn chunk_capacities(&self) -> Vec<usize> {
        self.chunks.iter().map(Vec::capacity).collect()
    }
}

impl<T, Id: ArenaId> Index<Id> for PagedVec<T, Id> {
    type Output = T;

    #[inline]
    fn index(&self, id: Id) -> &Self::Output {
        let idx = id.index();
        &self.chunks[idx >> PAGED_CHUNK_SHIFT][idx & PAGED_CHUNK_MASK]
    }
}

impl<T, Id: ArenaId> IndexMut<Id> for PagedVec<T, Id> {
    #[inline]
    fn index_mut(&mut self, id: Id) -> &mut Self::Output {
        let idx = id.index();
        &mut self.chunks[idx >> PAGED_CHUNK_SHIFT][idx & PAGED_CHUNK_MASK]
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum EdgeType {
    Inner,
    Outer,
    Connector,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SweepDirection {
    Vertical,
    Horizontal,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Comparator {
    pub direction: SweepDirection,
}

impl Comparator {
    #[inline]
    pub fn sweep_lt(&self, a: Point, b: Point) -> bool {
        match self.direction {
            SweepDirection::Horizontal => a.x < b.x || (a.x == b.x && a.y > b.y),
            SweepDirection::Vertical => a.y < b.y || (a.y == b.y && a.x < b.x),
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum SimplifyResult {
    Failed,
    AlreadySimple,
    FoundSelfIntersection,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum BoolFail {
    False,
    True,
    Fail,
}

#[inline]
fn round_quarter_pixel(p: &mut Point) {
    p.x = sk_float_round(p.x * 4.0) * 0.25;
    p.y = sk_float_round(p.y * 4.0) * 0.25;
}

#[inline]
fn double_to_clamped_scalar(mut d: f64) -> f32 {
    const MAX_LIMIT: f64 = f32::MAX as f64;
    const NEAR_ZERO_LIMIT: f64 = 16.0 * (f32::MIN_POSITIVE as f64);
    if d.abs() < NEAR_ZERO_LIMIT {
        d = 0.0;
    }
    let clamped = if d < -MAX_LIMIT {
        -MAX_LIMIT
    } else if d > MAX_LIMIT {
        MAX_LIMIT
    } else {
        d
    };
    clamped as f32
}

/// Implicit line equation `a * x + b * y + c = 0` in `f64` precision.
#[derive(Copy, Clone, Debug, Default)]
pub struct Line {
    pub a: f64,
    pub b: f64,
    pub c: f64,
}

impl Line {
    #[inline]
    pub fn from_coeffs(a: f64, b: f64, c: f64) -> Self {
        Self { a, b, c }
    }

    #[inline]
    pub fn from_points(p: Point, q: Point) -> Self {
        Self {
            a: (q.y as f64) - (p.y as f64),
            b: (p.x as f64) - (q.x as f64),
            c: (p.y as f64) * (q.x as f64) - (p.x as f64) * (q.y as f64),
        }
    }

    #[inline]
    pub fn dist(&self, p: Point) -> f64 {
        self.a * (p.x as f64) + self.b * (p.y as f64) + self.c
    }

    #[inline]
    pub fn scale(&self, v: f64) -> Self {
        Self {
            a: self.a * v,
            b: self.b * v,
            c: self.c * v,
        }
    }

    #[inline]
    pub fn mag_sq(&self) -> f64 {
        self.a * self.a + self.b * self.b
    }

    #[inline]
    pub fn normalize(&mut self) {
        let len = self.mag_sq().sqrt();
        if len == 0.0 {
            return;
        }
        let scale = 1.0_f64 / len;
        self.a *= scale;
        self.b *= scale;
        self.c *= scale;
    }

    #[inline]
    pub fn near_parallel(&self, o: &Line) -> bool {
        (o.a - self.a).abs() < 0.00001 && (o.b - self.b).abs() < 0.00001
    }

    /// Exact port of `GrTriangulator::Line::intersect`.
    pub fn intersect(&self, other: &Line) -> Option<Point> {
        let denom = self.a * other.b - self.b * other.a;
        if denom == 0.0 {
            return None;
        }
        let scale = 1.0_f64 / denom;
        let mut p = Point::new(
            double_to_clamped_scalar((self.b * other.c - other.b * self.c) * scale),
            double_to_clamped_scalar((other.a * self.c - self.a * other.c) * scale),
        );
        round_quarter_pixel(&mut p);
        if p.is_finite() { Some(p) } else { None }
    }
}

#[inline]
fn ilogbf_sat(x: f32) -> i32 {
    let ax = x.abs();
    if ax < 1.0 {
        0
    } else if ax.is_infinite() {
        i32::MAX
    } else if ax.is_nan() {
        0
    } else {
        let bits = ax.to_bits();
        (((bits >> 23) & 0xFF) as i32) - 127
    }
}

#[inline]
fn edge_line_needs_recursion(p0: Point, p1: Point) -> bool {
    let exp_diff_x = (ilogbf_sat(p0.x).saturating_sub(ilogbf_sat(p1.x))).saturating_abs();
    let exp_diff_y = (ilogbf_sat(p0.y).saturating_sub(ilogbf_sat(p1.y))).saturating_abs();
    exp_diff_x > 20 || exp_diff_y > 20
}

#[allow(clippy::too_many_arguments)]
fn recursive_edge_intersect(
    u: &Line,
    mut u0: Point,
    mut u1: Point,
    v: &Line,
    mut v0: Point,
    mut v1: Point,
) -> Option<(Point, f64, f64)> {
    if cpp_min_f32(u0.x, u1.x) > cpp_max_f32(v0.x, v1.x)
        || cpp_max_f32(u0.x, u1.x) < cpp_min_f32(v0.x, v1.x)
        || cpp_min_f32(u0.y, u1.y) > cpp_max_f32(v0.y, v1.y)
        || cpp_max_f32(u0.y, u1.y) < cpp_min_f32(v0.y, v1.y)
    {
        return None;
    }

    let denom = u.a * v.b - u.b * v.a;
    if denom == 0.0 {
        return None;
    }
    let dx = (v0.x as f64) - (u0.x as f64);
    let dy = (v0.y as f64) - (u0.y as f64);
    let s_numer = dy * v.b + dx * v.a;
    let t_numer = dy * u.b + dx * u.a;

    if denom > 0.0 {
        if s_numer < 0.0 || s_numer > denom || t_numer < 0.0 || t_numer > denom {
            return None;
        }
    } else if s_numer > 0.0 || s_numer < denom || t_numer > 0.0 || t_numer < denom {
        return None;
    }

    let s = s_numer / denom;
    let t = t_numer / denom;

    let u_needs_split = edge_line_needs_recursion(u0, u1);
    let v_needs_split = edge_line_needs_recursion(v0, v1);
    if !u_needs_split && !v_needs_split {
        let p = Point::new(
            double_to_clamped_scalar((u0.x as f64) - s * u.b),
            double_to_clamped_scalar((u0.y as f64) + s * u.a),
        );
        Some((p, s, t))
    } else {
        let mut s_scale = 1.0_f64;
        let mut s_shift = 0.0_f64;
        let mut t_scale = 1.0_f64;
        let mut t_shift = 0.0_f64;

        if u_needs_split {
            let um = Point::new(
                (0.5 * (u0.x as f64) + 0.5 * (u1.x as f64)) as f32,
                (0.5 * (u0.y as f64) + 0.5 * (u1.y as f64)) as f32,
            );
            s_scale = 0.5;
            if s >= 0.5 {
                u0 = um;
                s_shift = 0.5;
            } else {
                u1 = um;
            }
        }
        if v_needs_split {
            let vm = Point::new(
                (0.5 * (v0.x as f64) + 0.5 * (v1.x as f64)) as f32,
                (0.5 * (v0.y as f64) + 0.5 * (v1.y as f64)) as f32,
            );
            t_scale = 0.5;
            if t >= 0.5 {
                v0 = vm;
                t_shift = 0.5;
            } else {
                v1 = vm;
            }
        }

        let lu = Line::from_points(u0, u1);
        let lv = Line::from_points(v0, v1);
        recursive_edge_intersect(&lu, u0, u1, &lv, v0, v1)
            .map(|(p, rs, rt)| (p, s_scale * rs + s_shift, t_scale * rt + t_shift))
    }
}

/// Public helper for FFI `GrTriangulator::Edge::intersect`.
#[allow(clippy::too_many_arguments)]
pub fn intersect_edges_raw(
    u_line: &Line,
    u_top: Point,
    u_bottom: Point,
    u_type: EdgeType,
    u_top_alpha: u8,
    u_bottom_alpha: u8,
    v_line: &Line,
    v_top: Point,
    v_bottom: Point,
    v_type: EdgeType,
    v_top_alpha: u8,
    v_bottom_alpha: u8,
) -> Option<(Point, u8)> {
    let (p, s, t) = recursive_edge_intersect(u_line, u_top, u_bottom, v_line, v_top, v_bottom)?;
    let alpha = if u_type == EdgeType::Inner || v_type == EdgeType::Inner {
        255u8
    } else if u_type == EdgeType::Outer && v_type == EdgeType::Outer {
        0u8
    } else {
        let a1 = (1.0 - s) * (u_top_alpha as f64) + s * (u_bottom_alpha as f64);
        let a2 = (1.0 - t) * (v_top_alpha as f64) + t * (v_bottom_alpha as f64);
        (if a1 < a2 { a2 } else { a1 }) as u8
    };
    Some((p, alpha))
}

#[derive(Copy, Clone, Debug)]
struct Vertex {
    point: Point,
    prev: Option<VId>,
    next: Option<VId>,
    first_edge_above: Option<EId>,
    last_edge_above: Option<EId>,
    first_edge_below: Option<EId>,
    last_edge_below: Option<EId>,
    left_enclosing_edge: Option<EId>,
    right_enclosing_edge: Option<EId>,
    partner: Option<VId>,
    alpha: u8,
    synthetic: bool,
}

impl Vertex {
    fn new(point: Point, alpha: u8) -> Self {
        Self {
            point,
            prev: None,
            next: None,
            first_edge_above: None,
            last_edge_above: None,
            first_edge_below: None,
            last_edge_below: None,
            left_enclosing_edge: None,
            right_enclosing_edge: None,
            partner: None,
            alpha,
            synthetic: false,
        }
    }

    #[inline]
    fn is_connected(&self) -> bool {
        self.first_edge_above.is_some() || self.first_edge_below.is_some()
    }
}

#[derive(Copy, Clone, Debug, Default)]
struct VertexList {
    head: Option<VId>,
    tail: Option<VId>,
}

#[derive(Copy, Clone, Debug)]
struct Edge {
    winding: i32,
    top: Option<VId>,
    bottom: Option<VId>,
    edge_type: EdgeType,
    left: Option<EId>,
    right: Option<EId>,
    prev_edge_above: Option<EId>,
    next_edge_above: Option<EId>,
    prev_edge_below: Option<EId>,
    next_edge_below: Option<EId>,
    left_poly: Option<PId>,
    right_poly: Option<PId>,
    left_poly_prev: Option<EId>,
    left_poly_next: Option<EId>,
    right_poly_prev: Option<EId>,
    right_poly_next: Option<EId>,
    used_in_left_poly: bool,
    used_in_right_poly: bool,
    line: Line,
}

impl Edge {
    #[inline]
    fn has_top_and_bottom(&self) -> bool {
        self.top.is_some() && self.bottom.is_some()
    }
}

#[derive(Copy, Clone, Debug, Default)]
struct EdgeList {
    head: Option<EId>,
    tail: Option<EId>,
}

#[derive(Copy, Clone, Debug)]
struct MonotonePoly {
    side: Side,
    first_edge: Option<EId>,
    last_edge: Option<EId>,
    prev: Option<MId>,
    next: Option<MId>,
    winding: i32,
}

#[derive(Copy, Clone, Debug)]
struct Poly {
    first_vertex: VId,
    winding: i32,
    head: Option<MId>,
    tail: Option<MId>,
    next: Option<PId>,
    partner: Option<PId>,
    count: i32,
}

// Straight-skeleton structs for GrAATriangulator::collapseOverlapRegions
#[derive(Copy, Clone, Debug)]
struct SSVertex {
    vertex: VId,
    prev: Option<SSEId>,
    next: Option<SSEId>,
}

#[derive(Copy, Clone, Debug)]
struct SSEdge {
    edge: Option<EId>,
    event: Option<EvId>,
    prev: SSVId,
    next: SSVId,
}

#[derive(Copy, Clone, Debug)]
struct Event {
    edge: Option<SSEId>,
    point: Point,
    alpha: u8,
}

const _: () = {
    assert!(core::mem::size_of::<VId>() == 4);
    assert!(core::mem::size_of::<Option<VId>>() == 4);
    assert!(core::mem::size_of::<EId>() == 4);
    assert!(core::mem::size_of::<Option<EId>>() == 4);
    assert!(core::mem::size_of::<MId>() == 4);
    assert!(core::mem::size_of::<Option<MId>>() == 4);
    assert!(core::mem::size_of::<PId>() == 4);
    assert!(core::mem::size_of::<Option<PId>>() == 4);
    assert!(core::mem::size_of::<SSVId>() == 4);
    assert!(core::mem::size_of::<Option<SSVId>>() == 4);
    assert!(core::mem::size_of::<SSEId>() == 4);
    assert!(core::mem::size_of::<Option<SSEId>>() == 4);
    assert!(core::mem::size_of::<EvId>() == 4);
    assert!(core::mem::size_of::<Option<EvId>>() == 4);
    assert!(core::mem::size_of::<Edge>() <= 96);
    assert!(core::mem::size_of::<Vertex>() <= 56);
    assert!(core::mem::size_of::<MonotonePoly>() <= 24);
    assert!(core::mem::size_of::<Poly>() <= 28);
};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum EventOp {
    LessThan,
    GreaterThan,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
struct HeapEvent {
    id: EvId,
    alpha: u8,
    op: EventOp,
}

impl Ord for HeapEvent {
    fn cmp(&self, other: &Self) -> Ordering {
        match self.op {
            // C++ priority_queue with EventComparator(kLessThan) pops largest alpha first
            EventOp::LessThan => self.alpha.cmp(&other.alpha),
            // C++ priority_queue with EventComparator(kGreaterThan) pops smallest alpha first
            EventOp::GreaterThan => other.alpha.cmp(&self.alpha),
        }
    }
}

impl PartialOrd for HeapEvent {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[inline]
fn apply_fill_type(fill_type: FillType, winding: i32) -> bool {
    match fill_type {
        FillType::Winding => winding != 0,
        FillType::EvenOdd => (winding & 1) != 0,
        FillType::InverseWinding => winding == 1,
        FillType::InverseEvenOdd => (winding & 1) == 1,
    }
}

#[inline]
fn fill_type_is_inverse(fill_type: FillType) -> bool {
    matches!(fill_type, FillType::InverseWinding | FillType::InverseEvenOdd)
}

#[inline]
fn clamp_point(p: Point, min: Point, max: Point, c: &Comparator) -> Point {
    match c.direction {
        SweepDirection::Horizontal => Point::new(
            pin_f32(p.x, min.x, max.x),
            if min.y < max.y {
                pin_f32(p.y, min.y, max.y)
            } else {
                pin_f32(p.y, max.y, min.y)
            },
        ),
        SweepDirection::Vertical => Point::new(
            if min.x < max.x {
                pin_f32(p.x, min.x, max.x)
            } else {
                pin_f32(p.x, max.x, min.x)
            },
            pin_f32(p.y, min.y, max.y),
        ),
    }
}

#[inline]
fn quad_coeff_eval(pts: &[Point; 3], t: f32) -> Point {
    let c = pts[0];
    let p1 = pts[1];
    let p2 = pts[2];
    let b = (p1 - c) + (p1 - c);
    let a = p2 - (p1 + p1) + c;
    Point::new((a.x * t + b.x) * t + c.x, (a.y * t + b.y) * t + c.y)
}

#[inline]
fn quad_error_at(pts: &[Point; 3], t: f32, u: f32) -> f32 {
    let p0 = quad_coeff_eval(pts, t - 0.5 * u);
    let mid = quad_coeff_eval(pts, t);
    let p1 = quad_coeff_eval(pts, t + 0.5 * u);
    if !p0.is_finite() || !mid.is_finite() || !p1.is_finite() {
        return 0.0;
    }
    Point::distance_to_line_segment_between_sqd(mid, p0, p1)
}

/// Configuration for running the triangulator.
#[derive(Copy, Clone, Debug)]
pub struct TriangulateConfig {
    pub fill_type: FillType,
    pub path_bounds: Rect,
    pub tolerance: f32,
    pub clip_bounds: Rect,
    pub round_vertices_to_quarter_pixel: bool,
    pub emit_coverage: bool,
    pub preserve_collinear_vertices: bool,
    pub collect_breadcrumb_triangles: bool,
    pub is_aa: bool,
}

/// Complete output from `triangulate_path`.
#[derive(Debug, Default)]
pub struct TriangulateOutput {
    pub success: bool,
    pub is_linear: bool,
    pub has_polys: bool,
    pub count_points: i64,
    /// Interleaved floats: `[x, y, ...]` when `!emit_coverage`, `[x, y, alpha, ...]` when `emit_coverage`.
    pub vertex_floats: Vec<f32>,
    /// Breadcrumb triangles produced during Stage 4 (`pathToPolys`).
    pub stage4_breadcrumbs: Vec<[Point; 3]>,
    /// Breadcrumb triangles produced during Stage 6 (`polysToTriangles`).
    pub stage6_breadcrumbs: Vec<[Point; 3]>,
}

struct Arena {
    verts: PagedVec<Vertex, VId>,
    edges: PagedVec<Edge, EId>,
    monotones: PagedVec<MonotonePoly, MId>,
    polys: PagedVec<Poly, PId>,
    ss_verts: PagedVec<SSVertex, SSVId>,
    ss_edges: PagedVec<SSEdge, SSEId>,
    events: PagedVec<Event, EvId>,
    fill_type: FillType,
    round_vertices_to_quarter_pixel: bool,
    emit_coverage: bool,
    preserve_collinear_vertices: bool,
    collect_breadcrumb_triangles: bool,
    merge_collinear_stack_count: i32,
    stage4_breadcrumbs: Vec<[Point; 3]>,
    stage6_breadcrumbs: Vec<[Point; 3]>,
    outer_mesh: VertexList,
}

impl Arena {
    fn new(cfg: &TriangulateConfig) -> Self {
        Self {
            verts: PagedVec::new(),
            edges: PagedVec::new(),
            monotones: PagedVec::new(),
            polys: PagedVec::new(),
            ss_verts: PagedVec::new(),
            ss_edges: PagedVec::new(),
            events: PagedVec::new(),
            fill_type: cfg.fill_type,
            round_vertices_to_quarter_pixel: cfg.round_vertices_to_quarter_pixel,
            emit_coverage: cfg.emit_coverage,
            preserve_collinear_vertices: cfg.preserve_collinear_vertices,
            collect_breadcrumb_triangles: cfg.collect_breadcrumb_triangles,
            merge_collinear_stack_count: 0,
            stage4_breadcrumbs: Vec::new(),
            stage6_breadcrumbs: Vec::new(),
            outer_mesh: VertexList::default(),
        }
    }

    #[inline]
    fn alloc_vertex(&mut self, point: Point, alpha: u8) -> VId {
        self.verts.push(Vertex::new(point, alpha))
    }

    #[inline]
    fn alloc_edge(&mut self, top: VId, bottom: VId, winding: i32, edge_type: EdgeType) -> EId {
        let line = Line::from_points(self.verts[top].point, self.verts[bottom].point);
        self.edges.push(Edge {
            winding,
            top: Some(top),
            bottom: Some(bottom),
            edge_type,
            left: None,
            right: None,
            prev_edge_above: None,
            next_edge_above: None,
            prev_edge_below: None,
            next_edge_below: None,
            left_poly: None,
            right_poly: None,
            left_poly_prev: None,
            left_poly_next: None,
            right_poly_prev: None,
            right_poly_next: None,
            used_in_left_poly: false,
            used_in_right_poly: false,
            line,
        })
    }

    #[inline]
    fn alloc_monotone_poly(&mut self, edge: EId, side: Side, winding: i32) -> MId {
        let id = self.monotones.push(MonotonePoly {
            side,
            first_edge: None,
            last_edge: None,
            prev: None,
            next: None,
            winding,
        });
        self.monotone_add_edge(id, edge);
        id
    }

    #[inline]
    fn make_poly(&mut self, head: &mut Option<PId>, v: VId, winding: i32) -> PId {
        let id = self.polys.push(Poly {
            first_vertex: v,
            winding,
            head: None,
            tail: None,
            next: *head,
            partner: None,
            count: 0,
        });
        *head = Some(id);
        id
    }

    fn append_breadcrumb(list: &mut Vec<[Point; 3]>, mut a: Point, mut b: Point, c: Point, mut winding: i32) {
        if a == b || a == c || b == c || winding == 0 {
            return;
        }
        if winding < 0 {
            std::mem::swap(&mut a, &mut b);
            winding = -winding;
        }
        for _ in 0..winding {
            list.push([a, b, c]);
        }
    }

    // ---- VertexList ops ----

    fn vlist_insert(&mut self, list: &mut VertexList, v: VId, prev: Option<VId>, next: Option<VId>) {
        self.verts[v].prev = prev;
        self.verts[v].next = next;
        if let Some(p) = prev {
            self.verts[p].next = Some(v);
        } else {
            list.head = Some(v);
        }
        if let Some(n) = next {
            self.verts[n].prev = Some(v);
        } else {
            list.tail = Some(v);
        }
    }

    #[inline]
    fn vlist_append(&mut self, list: &mut VertexList, v: VId) {
        let tail = list.tail;
        self.vlist_insert(list, v, tail, None);
    }

    fn vlist_append_list(&mut self, dst: &mut VertexList, src: VertexList) {
        let Some(src_head) = src.head else {
            return;
        };
        if let Some(dst_tail) = dst.tail {
            self.verts[dst_tail].next = Some(src_head);
            self.verts[src_head].prev = Some(dst_tail);
        } else {
            dst.head = Some(src_head);
        }
        dst.tail = src.tail;
    }

    fn vlist_remove(&mut self, list: &mut VertexList, v: VId) {
        let prev = self.verts[v].prev;
        let next = self.verts[v].next;
        if let Some(p) = prev {
            self.verts[p].next = next;
        } else {
            list.head = next;
        }
        if let Some(n) = next {
            self.verts[n].prev = prev;
        } else {
            list.tail = prev;
        }
        self.verts[v].prev = None;
        self.verts[v].next = None;
    }

    // ---- EdgeList ops ----

    #[inline]
    fn elist_contains(&self, list: &EdgeList, e: EId) -> bool {
        self.edges[e].left.is_some() || self.edges[e].right.is_some() || list.head == Some(e)
    }

    fn elist_insert_between(&mut self, list: &mut EdgeList, e: EId, prev: Option<EId>, next: Option<EId>) {
        self.edges[e].left = prev;
        self.edges[e].right = next;
        if let Some(p) = prev {
            self.edges[p].right = Some(e);
        } else {
            list.head = Some(e);
        }
        if let Some(n) = next {
            self.edges[n].left = Some(e);
        } else {
            list.tail = Some(e);
        }
    }

    fn elist_insert(&mut self, list: &mut EdgeList, e: EId, prev: Option<EId>) -> bool {
        if self.elist_contains(list, e) {
            return false;
        }
        let next = if let Some(p) = prev {
            self.edges[p].right
        } else {
            list.head
        };
        self.elist_insert_between(list, e, prev, next);
        true
    }

    #[inline]
    fn elist_append(&mut self, list: &mut EdgeList, e: EId) {
        let tail = list.tail;
        self.elist_insert_between(list, e, tail, None);
    }

    fn elist_remove(&mut self, list: &mut EdgeList, e: EId) -> bool {
        if !self.elist_contains(list, e) {
            return false;
        }
        let left = self.edges[e].left;
        let right = self.edges[e].right;
        if let Some(l) = left {
            self.edges[l].right = right;
        } else {
            list.head = right;
        }
        if let Some(r) = right {
            self.edges[r].left = left;
        } else {
            list.tail = left;
        }
        self.edges[e].left = None;
        self.edges[e].right = None;
        true
    }

    // ---- Edge geometry & adjacency ops ----

    #[inline]
    fn edge_dist(&self, e: EId, p: Point) -> f64 {
        let edge = &self.edges[e];
        if let Some(t) = edge.top {
            if p == self.verts[t].point {
                return 0.0;
            }
        }
        if let Some(b) = edge.bottom {
            if p == self.verts[b].point {
                return 0.0;
            }
        }
        edge.line.dist(p)
    }

    #[inline]
    fn edge_is_right_of(&self, e: EId, v: VId) -> bool {
        self.edge_dist(e, self.verts[v].point) < 0.0
    }

    #[inline]
    fn edge_is_left_of(&self, e: EId, v: VId) -> bool {
        self.edge_dist(e, self.verts[v].point) > 0.0
    }

    #[inline]
    fn edge_recompute(&mut self, e: EId) {
        let t = self.edges[e].top.unwrap();
        let b = self.edges[e].bottom.unwrap();
        self.edges[e].line = Line::from_points(self.verts[t].point, self.verts[b].point);
    }

    fn edge_insert_above(&mut self, e: EId, v: VId, c: &Comparator) {
        let (Some(top), Some(bottom)) = (self.edges[e].top, self.edges[e].bottom) else {
            return;
        };
        if self.verts[top].point == self.verts[bottom].point
            || c.sweep_lt(self.verts[bottom].point, self.verts[top].point)
        {
            return;
        }
        let mut prev: Option<EId> = None;
        let mut next = self.verts[v].first_edge_above;
        while let Some(ne) = next {
            if self.edge_is_right_of(ne, top) {
                break;
            }
            prev = Some(ne);
            next = self.edges[ne].next_edge_above;
        }
        self.edges[e].prev_edge_above = prev;
        self.edges[e].next_edge_above = next;
        if let Some(p) = prev {
            self.edges[p].next_edge_above = Some(e);
        } else {
            self.verts[v].first_edge_above = Some(e);
        }
        if let Some(n) = next {
            self.edges[n].prev_edge_above = Some(e);
        } else {
            self.verts[v].last_edge_above = Some(e);
        }
    }

    fn edge_insert_below(&mut self, e: EId, v: VId, c: &Comparator) {
        let (Some(top), Some(bottom)) = (self.edges[e].top, self.edges[e].bottom) else {
            return;
        };
        if self.verts[top].point == self.verts[bottom].point
            || c.sweep_lt(self.verts[bottom].point, self.verts[top].point)
        {
            return;
        }
        let mut prev: Option<EId> = None;
        let mut next = self.verts[v].first_edge_below;
        while let Some(ne) = next {
            if self.edge_is_right_of(ne, bottom) {
                break;
            }
            prev = Some(ne);
            next = self.edges[ne].next_edge_below;
        }
        self.edges[e].prev_edge_below = prev;
        self.edges[e].next_edge_below = next;
        if let Some(p) = prev {
            self.edges[p].next_edge_below = Some(e);
        } else {
            self.verts[v].first_edge_below = Some(e);
        }
        if let Some(n) = next {
            self.edges[n].prev_edge_below = Some(e);
        } else {
            self.verts[v].last_edge_below = Some(e);
        }
    }

    fn remove_edge_above(&mut self, e: EId) {
        let Some(bottom) = self.edges[e].bottom else {
            return;
        };
        let prev = self.edges[e].prev_edge_above;
        let next = self.edges[e].next_edge_above;
        if let Some(p) = prev {
            self.edges[p].next_edge_above = next;
        } else {
            self.verts[bottom].first_edge_above = next;
        }
        if let Some(n) = next {
            self.edges[n].prev_edge_above = prev;
        } else {
            self.verts[bottom].last_edge_above = prev;
        }
        self.edges[e].prev_edge_above = None;
        self.edges[e].next_edge_above = None;
    }

    fn remove_edge_below(&mut self, e: EId) {
        let Some(top) = self.edges[e].top else {
            return;
        };
        let prev = self.edges[e].prev_edge_below;
        let next = self.edges[e].next_edge_below;
        if let Some(p) = prev {
            self.edges[p].next_edge_below = next;
        } else {
            self.verts[top].first_edge_below = next;
        }
        if let Some(n) = next {
            self.edges[n].prev_edge_below = prev;
        } else {
            self.verts[top].last_edge_below = prev;
        }
        self.edges[e].prev_edge_below = None;
        self.edges[e].next_edge_below = None;
    }

    fn edge_disconnect(&mut self, e: EId) {
        self.remove_edge_above(e);
        self.remove_edge_below(e);
    }

    fn edge_intersect(&self, e1: EId, e2: EId) -> Option<(Point, u8)> {
        let a = &self.edges[e1];
        let b = &self.edges[e2];
        let (Some(a_top), Some(a_bot), Some(b_top), Some(b_bot)) = (a.top, a.bottom, b.top, b.bottom) else {
            return None;
        };
        if a_top == b_top || a_bot == b_bot || a_top == b_bot || a_bot == b_top {
            return None;
        }
        intersect_edges_raw(
            &a.line,
            self.verts[a_top].point,
            self.verts[a_bot].point,
            a.edge_type,
            self.verts[a_top].alpha,
            self.verts[a_bot].alpha,
            &b.line,
            self.verts[b_top].point,
            self.verts[b_bot].point,
            b.edge_type,
            self.verts[b_top].alpha,
            self.verts[b_bot].alpha,
        )
    }

    fn make_edge(&mut self, prev: VId, next: VId, edge_type: EdgeType, c: &Comparator) -> EId {
        let winding = if c.sweep_lt(self.verts[prev].point, self.verts[next].point) {
            1
        } else {
            -1
        };
        let (top, bottom) = if winding < 0 {
            (next, prev)
        } else {
            (prev, next)
        };
        self.alloc_edge(top, bottom, winding, edge_type)
    }

    // ---- Stage 1: pathToContours ----

    fn append_point_to_contour(&mut self, p: Point, contour: &mut VertexList) {
        let v = self.alloc_vertex(p, 255);
        self.vlist_append(contour, v);
    }

    fn append_quadratic_to_contour(&mut self, pts: &[Point; 3], tol_sqd: f32, contour: &mut VertexList) {
        let c = pts[0];
        let p1 = pts[1];
        let p2 = pts[2];
        let b = (p1 - c) + (p1 - c);
        let a = p2 - (p1 + p1) + c;
        let denom = 2.0 * (a.x * a.x + a.y * a.y);
        let t = if denom != 0.0 {
            (-a.x * b.x - a.y * b.y) / denom
        } else {
            0.0
        };
        let mut n_points = 1u32;
        let mut u = 1.0_f32;
        while n_points < MAX_POINTS_PER_CURVE {
            u = 1.0_f32 / (n_points as f32);
            if quad_error_at(pts, t, u) < tol_sqd {
                break;
            }
            n_points += 1;
        }
        for j in 1..=n_points {
            let pt = quad_coeff_eval(pts, (j as f32) * u);
            self.append_point_to_contour(pt, contour);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn generate_cubic_points(
        &mut self,
        p0: Point,
        p1: Point,
        p2: Point,
        p3: Point,
        tol_sqd: f32,
        contour: &mut VertexList,
        points_left: u32,
    ) {
        let d1 = Point::distance_to_line_segment_between_sqd(p1, p0, p3);
        let d2 = Point::distance_to_line_segment_between_sqd(p2, p0, p3);
        if points_left < 2 || (d1 < tol_sqd && d2 < tol_sqd) || !d1.is_finite() || !d2.is_finite() {
            self.append_point_to_contour(p3, contour);
            return;
        }
        let q0 = Point::new(float_midpoint(p0.x, p1.x), float_midpoint(p0.y, p1.y));
        let q1 = Point::new(float_midpoint(p1.x, p2.x), float_midpoint(p1.y, p2.y));
        let q2 = Point::new(float_midpoint(p2.x, p3.x), float_midpoint(p2.y, p3.y));
        let r0 = Point::new(float_midpoint(q0.x, q1.x), float_midpoint(q0.y, q1.y));
        let r1 = Point::new(float_midpoint(q1.x, q2.x), float_midpoint(q1.y, q2.y));
        let s = Point::new(float_midpoint(r0.x, r1.x), float_midpoint(r0.y, r1.y));
        let next_left = points_left >> 1;
        self.generate_cubic_points(p0, q0, r0, s, tol_sqd, contour, next_left);
        self.generate_cubic_points(s, r1, q2, p3, tol_sqd, contour, next_left);
    }

    fn path_to_contours(
        &mut self,
        tolerance: f32,
        clip_bounds: &Rect,
        verbs: &[Verb],
        points: &[Point],
        conics: &[f32],
        contours: &mut [VertexList],
    ) -> bool {
        let tolerance_sqd = tolerance * tolerance;
        let mut is_linear = true;
        let mut c_idx = 0usize;

        if fill_type_is_inverse(self.fill_type) {
            let quad = [
                Point::new(clip_bounds.left, clip_bounds.top),
                Point::new(clip_bounds.right, clip_bounds.top),
                Point::new(clip_bounds.right, clip_bounds.bottom),
                Point::new(clip_bounds.left, clip_bounds.bottom),
            ];
            for i in (0..4).rev() {
                self.append_point_to_contour(quad[i], &mut contours[0]);
            }
            c_idx += 1;
        }

        let mut iter = LegacyPathIter::new(points, verbs, conics, false);
        while let Some(rec) = iter.next_rec() {
            match rec.verb {
                Verb::Conic => {
                    is_linear = false;
                    if tolerance_sqd == 0.0 {
                        self.append_point_to_contour(rec.points[2], &mut contours[c_idx]);
                    } else {
                        let conic = Conic {
                            pts: [rec.points[0], rec.points[1], rec.points[2]],
                            w: rec.conic_weight,
                        };
                        let pow2 = conic.compute_quad_pow2(tolerance_sqd);
                        let quad_count = 1usize << (pow2 as u32);
                        let mut qbuf = vec![Point::ZERO; 2 * quad_count + 1];
                        let nq = conic.chop_into_quads_pow2(&mut qbuf, pow2) as usize;
                        for i in 0..nq {
                            let qpts = [qbuf[2 * i], qbuf[2 * i + 1], qbuf[2 * i + 2]];
                            self.append_quadratic_to_contour(&qpts, tolerance_sqd, &mut contours[c_idx]);
                        }
                    }
                }
                Verb::Move => {
                    if contours[c_idx].head.is_some() {
                        c_idx += 1;
                    }
                    self.append_point_to_contour(rec.points[0], &mut contours[c_idx]);
                }
                Verb::Line => {
                    self.append_point_to_contour(rec.points[1], &mut contours[c_idx]);
                }
                Verb::Quad => {
                    is_linear = false;
                    if tolerance_sqd == 0.0 {
                        self.append_point_to_contour(rec.points[2], &mut contours[c_idx]);
                    } else {
                        let qpts = [rec.points[0], rec.points[1], rec.points[2]];
                        self.append_quadratic_to_contour(&qpts, tolerance_sqd, &mut contours[c_idx]);
                    }
                }
                Verb::Cubic => {
                    is_linear = false;
                    if tolerance_sqd == 0.0 {
                        self.append_point_to_contour(rec.points[3], &mut contours[c_idx]);
                    } else {
                        let cpts = [rec.points[0], rec.points[1], rec.points[2], rec.points[3]];
                        let points_left = cubic_point_count(&cpts, tolerance);
                        self.generate_cubic_points(
                            cpts[0],
                            cpts[1],
                            cpts[2],
                            cpts[3],
                            tolerance_sqd,
                            &mut contours[c_idx],
                            points_left,
                        );
                    }
                }
                Verb::Close => {}
            }
        }
        is_linear
    }

    // ---- Stage 2: sanitizeContours + buildEdges ----

    fn sanitize_contours(&mut self, contours: &mut [VertexList]) {
        for contour in contours.iter_mut() {
            let Some(mut prev) = contour.tail else {
                continue;
            };
            self.verts[prev].point.x = double_to_clamped_scalar(self.verts[prev].point.x as f64);
            self.verts[prev].point.y = double_to_clamped_scalar(self.verts[prev].point.y as f64);
            if self.round_vertices_to_quarter_pixel {
                round_quarter_pixel(&mut self.verts[prev].point);
            }
            let mut cur = contour.head;
            while let Some(v) = cur {
                self.verts[v].point.x = double_to_clamped_scalar(self.verts[v].point.x as f64);
                self.verts[v].point.y = double_to_clamped_scalar(self.verts[v].point.y as f64);
                if self.round_vertices_to_quarter_pixel {
                    round_quarter_pixel(&mut self.verts[v].point);
                }
                let next = self.verts[v].next;
                let next_wrap = next.or(contour.head).unwrap();
                let vp = self.verts[v].point;
                let pp = self.verts[prev].point;
                let np = self.verts[next_wrap].point;
                if pp == vp {
                    self.vlist_remove(contour, v);
                } else if !vp.is_finite() {
                    self.vlist_remove(contour, v);
                } else if !self.preserve_collinear_vertices && Line::from_points(pp, np).dist(vp) == 0.0 {
                    self.vlist_remove(contour, v);
                } else {
                    prev = v;
                }
                cur = next;
            }
        }
    }

    fn build_edges(&mut self, contours: &[VertexList], mesh: &mut VertexList, c: &Comparator) {
        for contour in contours {
            let Some(mut prev) = contour.tail else {
                continue;
            };
            let mut cur = contour.head;
            while let Some(v) = cur {
                let next = self.verts[v].next;
                self.make_connecting_edge(prev, v, EdgeType::Inner, c, 1);
                self.vlist_append(mesh, v);
                prev = v;
                cur = next;
            }
        }
    }

    // ---- Stage 3: SortMesh + mergeCoincidentVertices ----

    fn sorted_merge(
        &mut self,
        front: &mut VertexList,
        back: &mut VertexList,
        result: &mut VertexList,
        c: &Comparator,
    ) {
        let mut a = front.head;
        let mut b = back.head;
        while let (Some(va), Some(vb)) = (a, b) {
            if c.sweep_lt(self.verts[va].point, self.verts[vb].point) {
                self.vlist_remove(front, va);
                self.vlist_append(result, va);
                a = front.head;
            } else {
                self.vlist_remove(back, vb);
                self.vlist_append(result, vb);
                b = back.head;
            }
        }
        self.vlist_append_list(result, *front);
        self.vlist_append_list(result, *back);
    }

    fn merge_sort(&mut self, vertices: &mut VertexList, c: &Comparator) {
        let Some(head) = vertices.head else {
            return;
        };
        if self.verts[head].next.is_none() {
            return;
        }
        let mut s = head;
        let mut f = self.verts[s].next;
        while let Some(f1) = f {
            f = self.verts[f1].next;
            if let Some(f2) = f {
                f = self.verts[f2].next;
                s = self.verts[s].next.unwrap();
            }
        }
        let mut front = VertexList {
            head: vertices.head,
            tail: Some(s),
        };
        let back_head = self.verts[s].next.unwrap();
        let mut back = VertexList {
            head: Some(back_head),
            tail: vertices.tail,
        };
        self.verts[s].next = None;
        self.verts[back_head].prev = None;

        self.merge_sort(&mut front, c);
        self.merge_sort(&mut back, c);

        vertices.head = None;
        vertices.tail = None;
        self.sorted_merge(&mut front, &mut back, vertices, c);
    }

    fn sort_mesh(&mut self, vertices: &mut VertexList, c: &Comparator) {
        if vertices.head.is_none() {
            return;
        }
        self.merge_sort(vertices, c);
    }

    fn merge_vertices(&mut self, src: VId, dst: VId, mesh: &mut VertexList, c: &Comparator) {
        self.verts[dst].alpha = self.verts[src].alpha.max(self.verts[dst].alpha);
        if let Some(partner) = self.verts[src].partner {
            self.verts[partner].partner = Some(dst);
        }
        while let Some(edge) = self.verts[src].first_edge_above {
            self.merge_collinear_stack_count = 0;
            if !self.edges[edge].has_top_and_bottom() {
                let prev = self.edges[edge].prev_edge_above;
                let next = self.edges[edge].next_edge_above;
                if let Some(p) = prev {
                    self.edges[p].next_edge_above = next;
                } else {
                    self.verts[src].first_edge_above = next;
                }
                if let Some(n) = next {
                    self.edges[n].prev_edge_above = prev;
                } else {
                    self.verts[src].last_edge_above = prev;
                }
                self.edges[edge].prev_edge_above = None;
                self.edges[edge].next_edge_above = None;
                self.remove_edge_below(edge);
                continue;
            }
            let _ = self.set_bottom(edge, dst, None, None, c);
        }
        while let Some(edge) = self.verts[src].first_edge_below {
            self.merge_collinear_stack_count = 0;
            if !self.edges[edge].has_top_and_bottom() {
                let prev = self.edges[edge].prev_edge_below;
                let next = self.edges[edge].next_edge_below;
                if let Some(p) = prev {
                    self.edges[p].next_edge_below = next;
                } else {
                    self.verts[src].first_edge_below = next;
                }
                if let Some(n) = next {
                    self.edges[n].prev_edge_below = prev;
                } else {
                    self.verts[src].last_edge_below = prev;
                }
                self.edges[edge].prev_edge_below = None;
                self.edges[edge].next_edge_below = None;
                self.remove_edge_above(edge);
                continue;
            }
            let _ = self.set_top(edge, dst, None, None, c);
        }
        self.vlist_remove(mesh, src);
        self.verts[dst].synthetic = true;
    }

    fn merge_coincident_vertices(&mut self, mesh: &mut VertexList, c: &Comparator) -> bool {
        let Some(head) = mesh.head else {
            return false;
        };
        let mut merged = false;
        let mut cur = self.verts[head].next;
        while let Some(v) = cur {
            let next = self.verts[v].next;
            let prev = self.verts[v].prev.unwrap();
            if c.sweep_lt(self.verts[v].point, self.verts[prev].point) {
                self.verts[v].point = self.verts[prev].point;
            }
            if self.verts[prev].point == self.verts[v].point {
                self.merge_vertices(v, prev, mesh, c);
                merged = true;
            }
            cur = next;
        }
        merged
    }

    // ---- Stage 4 helpers: rewind, setTop/Bottom, mergeCollinear, splitEdge, intersect ----

    fn find_enclosing_edges(&self, v: VId, edges: &EdgeList) -> (Option<EId>, Option<EId>) {
        if let (Some(fa), Some(la)) = (self.verts[v].first_edge_above, self.verts[v].last_edge_above) {
            if self.edges[fa].has_top_and_bottom() && self.edges[la].has_top_and_bottom() {
                return (self.edges[fa].left, self.edges[la].right);
            }
        }
        let mut next: Option<EId> = None;
        let mut prev = edges.tail;
        while let Some(pe) = prev {
            if !self.edges[pe].has_top_and_bottom() {
                prev = self.edges[pe].left;
                continue;
            }
            if self.edge_is_left_of(pe, v) {
                break;
            }
            next = Some(pe);
            prev = self.edges[pe].left;
        }
        (prev, next)
    }

    fn rewind(
        &mut self,
        active_edges: Option<&mut EdgeList>,
        current: Option<&mut VId>,
        mut dst: VId,
        c: &Comparator,
    ) -> bool {
        let (Some(active), Some(cur_ref)) = (active_edges, current) else {
            return true;
        };
        if *cur_ref == dst || c.sweep_lt(self.verts[*cur_ref].point, self.verts[dst].point) {
            return true;
        }
        let mut v = *cur_ref;
        while v != dst {
            let Some(pv) = self.verts[v].prev else {
                return false;
            };
            v = pv;
            let mut e_opt = self.verts[v].first_edge_below;
            while let Some(e) = e_opt {
                let next_e = self.edges[e].next_edge_below;
                if !self.elist_remove(active, e) {
                    return false;
                }
                e_opt = next_e;
            }
            let mut left_edge = self.verts[v].left_enclosing_edge;
            let mut ea_opt = self.verts[v].first_edge_above;
            while let Some(e) = ea_opt {
                let next_ea = self.edges[e].next_edge_above;
                if !self.edges[e].has_top_and_bottom() {
                    return false;
                }
                if !self.elist_insert(active, e, left_edge) {
                    return false;
                }
                left_edge = Some(e);
                let Some(top) = self.edges[e].top else {
                    return false;
                };
                if let Some(le) = self.verts[top].left_enclosing_edge {
                    if !self.edges[le].has_top_and_bottom() {
                        return false;
                    }
                }
                if let Some(re) = self.verts[top].right_enclosing_edge {
                    if !self.edges[re].has_top_and_bottom() {
                        return false;
                    }
                }
                if c.sweep_lt(self.verts[top].point, self.verts[dst].point) {
                    let left_violated = self.verts[top]
                        .left_enclosing_edge
                        .is_some_and(|le| !self.edge_is_left_of(le, top));
                    let right_violated = self.verts[top]
                        .right_enclosing_edge
                        .is_some_and(|re| !self.edge_is_right_of(re, top));
                    if left_violated || right_violated {
                        dst = top;
                    }
                }
                ea_opt = next_ea;
            }
        }
        *cur_ref = v;
        true
    }

    fn rewind_if_necessary(
        &mut self,
        edge: EId,
        mut active_edges: Option<&mut EdgeList>,
        mut current: Option<&mut VId>,
        c: &Comparator,
    ) -> bool {
        if active_edges.is_none() || current.is_none() {
            return true;
        }
        if !self.edges[edge].has_top_and_bottom() {
            return false;
        }
        let top = self.edges[edge].top.unwrap();
        let bottom = self.edges[edge].bottom.unwrap();

        if let Some(left_e) = self.edges[edge].left {
            if let (Some(lt), Some(lb)) = (self.edges[left_e].top, self.edges[left_e].bottom) {
                if c.sweep_lt(self.verts[lt].point, self.verts[top].point)
                    && !self.edge_is_left_of(left_e, top)
                {
                    if !self.rewind(active_edges.as_deref_mut(), current.as_deref_mut(), lt, c) {
                        return false;
                    }
                } else if c.sweep_lt(self.verts[top].point, self.verts[lt].point)
                    && !self.edge_is_right_of(edge, lt)
                {
                    if !self.rewind(active_edges.as_deref_mut(), current.as_deref_mut(), top, c) {
                        return false;
                    }
                } else if c.sweep_lt(self.verts[bottom].point, self.verts[lb].point)
                    && !self.edge_is_left_of(left_e, bottom)
                {
                    if !self.rewind(active_edges.as_deref_mut(), current.as_deref_mut(), lt, c) {
                        return false;
                    }
                } else if c.sweep_lt(self.verts[lb].point, self.verts[bottom].point)
                    && !self.edge_is_right_of(edge, lb)
                {
                    if !self.rewind(active_edges.as_deref_mut(), current.as_deref_mut(), top, c) {
                        return false;
                    }
                }
            }
        }

        if let Some(right_e) = self.edges[edge].right {
            if let (Some(rt), Some(rb)) = (self.edges[right_e].top, self.edges[right_e].bottom) {
                if c.sweep_lt(self.verts[rt].point, self.verts[top].point)
                    && !self.edge_is_right_of(right_e, top)
                {
                    if !self.rewind(active_edges.as_deref_mut(), current.as_deref_mut(), rt, c) {
                        return false;
                    }
                } else if c.sweep_lt(self.verts[top].point, self.verts[rt].point)
                    && !self.edge_is_left_of(edge, rt)
                {
                    if !self.rewind(active_edges.as_deref_mut(), current.as_deref_mut(), top, c) {
                        return false;
                    }
                } else if c.sweep_lt(self.verts[bottom].point, self.verts[rb].point)
                    && !self.edge_is_right_of(right_e, bottom)
                {
                    if !self.rewind(active_edges.as_deref_mut(), current.as_deref_mut(), rt, c) {
                        return false;
                    }
                } else if c.sweep_lt(self.verts[rb].point, self.verts[bottom].point)
                    && !self.edge_is_left_of(edge, rb)
                {
                    if !self.rewind(active_edges.as_deref_mut(), current.as_deref_mut(), top, c) {
                        return false;
                    }
                }
            }
        }
        true
    }

    fn set_top(
        &mut self,
        edge: EId,
        v: VId,
        mut active_edges: Option<&mut EdgeList>,
        mut current: Option<&mut VId>,
        c: &Comparator,
    ) -> bool {
        if !self.edges[edge].has_top_and_bottom() {
            if let Some(ae) = active_edges {
                self.elist_remove(ae, edge);
            }
            return false;
        }
        self.remove_edge_below(edge);
        if self.collect_breadcrumb_triangles {
            let tp = self.verts[self.edges[edge].top.unwrap()].point;
            let bp = self.verts[self.edges[edge].bottom.unwrap()].point;
            let vp = self.verts[v].point;
            let w = self.edges[edge].winding;
            Self::append_breadcrumb(&mut self.stage4_breadcrumbs, tp, bp, vp, w);
        }
        self.edges[edge].top = Some(v);
        self.edge_recompute(edge);
        self.edge_insert_below(edge, v, c);
        if !self.rewind_if_necessary(edge, active_edges.as_deref_mut(), current.as_deref_mut(), c) {
            return false;
        }
        self.merge_collinear_edges(edge, active_edges, current, c)
    }

    fn set_bottom(
        &mut self,
        edge: EId,
        v: VId,
        mut active_edges: Option<&mut EdgeList>,
        mut current: Option<&mut VId>,
        c: &Comparator,
    ) -> bool {
        if !self.edges[edge].has_top_and_bottom() {
            if let Some(ae) = active_edges {
                self.elist_remove(ae, edge);
            }
            return false;
        }
        self.remove_edge_above(edge);
        if self.collect_breadcrumb_triangles {
            let tp = self.verts[self.edges[edge].top.unwrap()].point;
            let bp = self.verts[self.edges[edge].bottom.unwrap()].point;
            let vp = self.verts[v].point;
            let w = self.edges[edge].winding;
            Self::append_breadcrumb(&mut self.stage4_breadcrumbs, tp, bp, vp, w);
        }
        self.edges[edge].bottom = Some(v);
        self.edge_recompute(edge);
        self.edge_insert_above(edge, v, c);
        if !self.rewind_if_necessary(edge, active_edges.as_deref_mut(), current.as_deref_mut(), c) {
            return false;
        }
        self.merge_collinear_edges(edge, active_edges, current, c)
    }

    fn merge_edges_above(
        &mut self,
        edge: EId,
        other: EId,
        mut active_edges: Option<&mut EdgeList>,
        mut current: Option<&mut VId>,
        c: &Comparator,
    ) -> bool {
        if !self.edges[edge].has_top_and_bottom() {
            if let Some(ae) = active_edges {
                self.elist_remove(ae, edge);
            }
            return false;
        }
        if !self.edges[other].has_top_and_bottom() {
            if let Some(ae) = active_edges {
                self.elist_remove(ae, other);
            }
            return false;
        }
        let e_top = self.edges[edge].top.unwrap();
        let o_top = self.edges[other].top.unwrap();
        if self.verts[e_top].point == self.verts[o_top].point {
            if !self.rewind(active_edges.as_deref_mut(), current.as_deref_mut(), e_top, c) {
                return false;
            }
            self.edges[other].winding += self.edges[edge].winding;
            self.edge_disconnect(edge);
            if let Some(ae) = active_edges {
                self.elist_remove(ae, edge);
            }
            self.edges[edge].top = None;
            self.edges[edge].bottom = None;
        } else if c.sweep_lt(self.verts[e_top].point, self.verts[o_top].point) {
            if !self.rewind(active_edges.as_deref_mut(), current.as_deref_mut(), e_top, c) {
                return false;
            }
            self.edges[other].winding += self.edges[edge].winding;
            if !self.set_bottom(edge, o_top, active_edges, current, c) {
                return false;
            }
        } else {
            if !self.rewind(active_edges.as_deref_mut(), current.as_deref_mut(), o_top, c) {
                return false;
            }
            self.edges[edge].winding += self.edges[other].winding;
            if !self.set_bottom(other, e_top, active_edges, current, c) {
                return false;
            }
        }
        true
    }

    fn merge_edges_below(
        &mut self,
        edge: EId,
        other: EId,
        mut active_edges: Option<&mut EdgeList>,
        mut current: Option<&mut VId>,
        c: &Comparator,
    ) -> bool {
        if !self.edges[edge].has_top_and_bottom() {
            if let Some(ae) = active_edges {
                self.elist_remove(ae, edge);
            }
            return false;
        }
        if !self.edges[other].has_top_and_bottom() {
            if let Some(ae) = active_edges {
                self.elist_remove(ae, other);
            }
            return false;
        }
        let e_top = self.edges[edge].top.unwrap();
        let o_top = self.edges[other].top.unwrap();
        let e_bot = self.edges[edge].bottom.unwrap();
        let o_bot = self.edges[other].bottom.unwrap();
        if self.verts[e_bot].point == self.verts[o_bot].point {
            if !self.rewind(active_edges.as_deref_mut(), current.as_deref_mut(), e_top, c) {
                return false;
            }
            self.edges[other].winding += self.edges[edge].winding;
            self.edge_disconnect(edge);
            if let Some(ae) = active_edges {
                self.elist_remove(ae, edge);
            }
            self.edges[edge].top = None;
            self.edges[edge].bottom = None;
        } else if c.sweep_lt(self.verts[e_bot].point, self.verts[o_bot].point) {
            if !self.rewind(active_edges.as_deref_mut(), current.as_deref_mut(), o_top, c) {
                return false;
            }
            self.edges[edge].winding += self.edges[other].winding;
            if !self.set_top(other, e_bot, active_edges, current, c) {
                return false;
            }
        } else {
            if !self.rewind(active_edges.as_deref_mut(), current.as_deref_mut(), e_top, c) {
                return false;
            }
            self.edges[other].winding += self.edges[edge].winding;
            if !self.set_top(edge, o_bot, active_edges, current, c) {
                return false;
            }
        }
        true
    }

    fn top_collinear(&self, left: Option<EId>, right: Option<EId>) -> bool {
        let (Some(l), Some(r)) = (left, right) else {
            return false;
        };
        if !self.edges[l].has_top_and_bottom() || !self.edges[r].has_top_and_bottom() {
            return false;
        }
        let lt = self.edges[l].top.unwrap();
        let rt = self.edges[r].top.unwrap();
        self.verts[lt].point == self.verts[rt].point
            || !self.edge_is_left_of(l, rt)
            || !self.edge_is_right_of(r, lt)
    }

    fn bottom_collinear(&self, left: Option<EId>, right: Option<EId>) -> bool {
        let (Some(l), Some(r)) = (left, right) else {
            return false;
        };
        if !self.edges[l].has_top_and_bottom() || !self.edges[r].has_top_and_bottom() {
            return false;
        }
        let lb = self.edges[l].bottom.unwrap();
        let rb = self.edges[r].bottom.unwrap();
        self.verts[lb].point == self.verts[rb].point
            || !self.edge_is_left_of(l, rb)
            || !self.edge_is_right_of(r, lb)
    }

    fn merge_collinear_edges(
        &mut self,
        edge: EId,
        mut active_edges: Option<&mut EdgeList>,
        mut current: Option<&mut VId>,
        c: &Comparator,
    ) -> bool {
        if !self.edges[edge].has_top_and_bottom() {
            if let Some(ae) = active_edges {
                self.elist_remove(ae, edge);
            }
            return false;
        }
        self.merge_collinear_stack_count += 1;
        if self.merge_collinear_stack_count > MAX_MERGE_COLLINEAR_CALLS {
            return false;
        }
        loop {
            if !self.edges[edge].has_top_and_bottom() {
                if let Some(ae) = active_edges {
                    self.elist_remove(ae, edge);
                }
                return false;
            }
            let prev_above = self.edges[edge].prev_edge_above;
            let next_above = self.edges[edge].next_edge_above;
            let prev_below = self.edges[edge].prev_edge_below;
            let next_below = self.edges[edge].next_edge_below;
            if self.top_collinear(prev_above, Some(edge)) {
                if !self.merge_edges_above(
                    prev_above.unwrap(),
                    edge,
                    active_edges.as_deref_mut(),
                    current.as_deref_mut(),
                    c,
                ) {
                    return false;
                }
            } else if self.top_collinear(Some(edge), next_above) {
                if !self.merge_edges_above(
                    next_above.unwrap(),
                    edge,
                    active_edges.as_deref_mut(),
                    current.as_deref_mut(),
                    c,
                ) {
                    return false;
                }
            } else if self.bottom_collinear(prev_below, Some(edge)) {
                if !self.merge_edges_below(
                    prev_below.unwrap(),
                    edge,
                    active_edges.as_deref_mut(),
                    current.as_deref_mut(),
                    c,
                ) {
                    return false;
                }
            } else if self.bottom_collinear(Some(edge), next_below) {
                if !self.merge_edges_below(
                    next_below.unwrap(),
                    edge,
                    active_edges.as_deref_mut(),
                    current.as_deref_mut(),
                    c,
                ) {
                    return false;
                }
            } else {
                break;
            }
        }
        true
    }

    fn split_edge(
        &mut self,
        edge: EId,
        v: VId,
        mut active_edges: Option<&mut EdgeList>,
        mut current: Option<&mut VId>,
        c: &Comparator,
    ) -> BoolFail {
        if !self.edges[edge].has_top_and_bottom() {
            return BoolFail::False;
        }
        let e_top = self.edges[edge].top.unwrap();
        let e_bot = self.edges[edge].bottom.unwrap();
        if v == e_top || v == e_bot {
            return BoolFail::False;
        }
        let mut winding = self.edges[edge].winding;
        let edge_type = self.edges[edge].edge_type;
        let (top, bottom) = if c.sweep_lt(self.verts[v].point, self.verts[e_top].point) {
            winding *= -1;
            if !self.set_top(edge, v, active_edges.as_deref_mut(), current.as_deref_mut(), c) {
                return BoolFail::Fail;
            }
            (v, e_top)
        } else if c.sweep_lt(self.verts[e_bot].point, self.verts[v].point) {
            winding *= -1;
            if !self.set_bottom(edge, v, active_edges.as_deref_mut(), current.as_deref_mut(), c) {
                return BoolFail::Fail;
            }
            (e_bot, v)
        } else {
            if !self.set_bottom(edge, v, active_edges.as_deref_mut(), current.as_deref_mut(), c) {
                return BoolFail::Fail;
            }
            (v, e_bot)
        };
        let new_edge = self.alloc_edge(top, bottom, winding, edge_type);
        self.edge_insert_below(new_edge, top, c);
        self.edge_insert_above(new_edge, bottom, c);
        self.merge_collinear_stack_count = 0;
        if !self.merge_collinear_edges(new_edge, active_edges, current, c) {
            return BoolFail::Fail;
        }
        BoolFail::True
    }

    fn intersect_edge_pair(
        &mut self,
        left: EId,
        right: EId,
        mut active_edges: Option<&mut EdgeList>,
        mut current: Option<&mut VId>,
        c: &Comparator,
    ) -> BoolFail {
        if !self.edges[left].has_top_and_bottom() || !self.edges[right].has_top_and_bottom() {
            return BoolFail::False;
        }
        let lt = self.edges[left].top.unwrap();
        let lb = self.edges[left].bottom.unwrap();
        let rt = self.edges[right].top.unwrap();
        let rb = self.edges[right].bottom.unwrap();
        if lt == rt || lb == rb {
            return BoolFail::False;
        }

        let mut split: Option<EId> = None;
        let mut split_at: Option<VId> = None;

        if c.sweep_lt(self.verts[lt].point, self.verts[rt].point) {
            if !self.edge_is_left_of(left, rt) {
                split = Some(left);
                split_at = Some(rt);
            }
        } else if !self.edge_is_right_of(right, lt) {
            split = Some(right);
            split_at = Some(lt);
        }

        if c.sweep_lt(self.verts[rb].point, self.verts[lb].point) {
            if !self.edge_is_left_of(left, rb) {
                split = Some(left);
                split_at = Some(rb);
            }
        } else if !self.edge_is_right_of(right, lb) {
            split = Some(right);
            split_at = Some(lb);
        }

        let (Some(sp), Some(sa)) = (split, split_at) else {
            return BoolFail::False;
        };
        let sp_top = self.edges[sp].top.unwrap();
        if !self.rewind(active_edges.as_deref_mut(), current.as_deref_mut(), sp_top, c) {
            return BoolFail::Fail;
        }
        self.split_edge(sp, sa, active_edges, current, c)
    }

    fn make_connecting_edge(
        &mut self,
        prev: VId,
        next: VId,
        edge_type: EdgeType,
        c: &Comparator,
        winding_scale: i32,
    ) -> Option<EId> {
        if self.verts[prev].point == self.verts[next].point {
            return None;
        }
        let edge = self.make_edge(prev, next, edge_type, c);
        let top = self.edges[edge].top.unwrap();
        let bot = self.edges[edge].bottom.unwrap();
        self.edge_insert_below(edge, top, c);
        self.edge_insert_above(edge, bot, c);
        self.edges[edge].winding *= winding_scale;
        self.merge_collinear_stack_count = 0;
        if !self.merge_collinear_edges(edge, None, None, c) || !self.edges[edge].has_top_and_bottom() {
            self.edge_disconnect(edge);
            return None;
        }
        Some(edge)
    }

    fn make_sorted_vertex(
        &mut self,
        p: Point,
        alpha: u8,
        mesh: &mut VertexList,
        reference: Option<VId>,
        c: &Comparator,
    ) -> VId {
        let mut prev_v = reference;
        while let Some(pv) = prev_v {
            if !c.sweep_lt(p, self.verts[pv].point) {
                break;
            }
            prev_v = self.verts[pv].prev;
        }
        let mut next_v = if let Some(pv) = prev_v {
            self.verts[pv].next
        } else {
            mesh.head
        };
        while let Some(nv) = next_v {
            if !c.sweep_lt(self.verts[nv].point, p) {
                break;
            }
            prev_v = Some(nv);
            next_v = self.verts[nv].next;
        }
        if let Some(pv) = prev_v {
            if self.verts[pv].point == p {
                return pv;
            }
        }
        if let Some(nv) = next_v {
            if self.verts[nv].point == p {
                return nv;
            }
        }
        let v = self.alloc_vertex(p, alpha);
        self.vlist_insert(mesh, v, prev_v, next_v);
        v
    }

    fn compute_bisector(&mut self, edge1: EId, edge2: EId, v: VId) {
        if !self.edges[edge1].has_top_and_bottom() || !self.edges[edge2].has_top_and_bottom() {
            return;
        }
        let mut line1 = self.edges[edge1].line;
        let mut line2 = self.edges[edge2].line;
        line1.normalize();
        line2.normalize();
        let cos_angle = line1.a * line2.a + line1.b * line2.b;
        if cos_angle > 0.999 {
            return;
        }
        line1.c += if self.edges[edge1].winding > 0 { -1.0 } else { 1.0 };
        line2.c += if self.edges[edge2].winding > 0 { -1.0 } else { 1.0 };
        if let Some(p) = line1.intersect(&line2) {
            let alpha = if self.edges[edge1].edge_type == EdgeType::Outer {
                255
            } else {
                0
            };
            let partner = self.alloc_vertex(p, alpha);
            self.verts[v].partner = Some(partner);
        }
    }

    fn check_for_intersection(
        &mut self,
        left_opt: Option<EId>,
        right_opt: Option<EId>,
        active_edges: &mut EdgeList,
        current: &mut VId,
        mesh: &mut VertexList,
        c: &Comparator,
    ) -> BoolFail {
        let (Some(left), Some(right)) = (left_opt, right_opt) else {
            return BoolFail::False;
        };
        if !self.edges[left].has_top_and_bottom() || !self.edges[right].has_top_and_bottom() {
            return BoolFail::Fail;
        }
        if let Some((mut p, alpha)) = self.edge_intersect(left, right) {
            if p.is_finite() {
                let mut top = Some(*current);
                while let Some(tv) = top {
                    if !c.sweep_lt(p, self.verts[tv].point) {
                        break;
                    }
                    top = self.verts[tv].prev;
                }

                let lt = self.edges[left].top.unwrap();
                let lb = self.edges[left].bottom.unwrap();
                let rt = self.edges[right].top.unwrap();
                let rb = self.edges[right].bottom.unwrap();

                p = clamp_point(p, self.verts[lt].point, self.verts[lb].point, c);
                p = clamp_point(p, self.verts[rt].point, self.verts[rb].point, c);

                let v = if p == self.verts[lt].point {
                    lt
                } else if p == self.verts[lb].point {
                    lb
                } else if p == self.verts[rt].point {
                    rt
                } else if p == self.verts[rb].point {
                    rb
                } else {
                    let nv = self.make_sorted_vertex(p, alpha, mesh, top, c);
                    if self.verts[lt].partner.is_some() {
                        self.verts[nv].synthetic = true;
                        self.compute_bisector(left, right, nv);
                    }
                    nv
                };

                if !self.rewind(Some(active_edges), Some(current), top.unwrap_or(v), c) {
                    return BoolFail::Fail;
                }
                if self.split_edge(left, v, Some(active_edges), Some(current), c) == BoolFail::Fail {
                    return BoolFail::Fail;
                }
                if self.split_edge(right, v, Some(active_edges), Some(current), c) == BoolFail::Fail {
                    return BoolFail::Fail;
                }
                self.verts[v].alpha = self.verts[v].alpha.max(alpha);
                return BoolFail::True;
            }
        }
        self.intersect_edge_pair(left, right, Some(active_edges), Some(current), c)
    }

    // ---- Stage 4: simplify ----

    fn simplify(&mut self, mesh: &mut VertexList, c: &Comparator) -> SimplifyResult {
        let initial_num_edges = self.edges.len();
        let mut initial_num_vertices = 0usize;
        let mut vc = mesh.head;
        while let Some(v) = vc {
            initial_num_vertices += 1;
            vc = self.verts[v].next;
        }
        let mut num_self_intersections = 0usize;
        let mut active_edges = EdgeList::default();
        let mut result = SimplifyResult::AlreadySimple;
        let mut num_visited_vertices = 0usize;

        let mut v_opt = mesh.head;
        while let Some(mut v) = v_opt {
            num_visited_vertices += 1;
            if !self.verts[v].is_connected() {
                v_opt = self.verts[v].next;
                continue;
            }
            if self.edges.len() > 170 * initial_num_edges {
                return SimplifyResult::Failed;
            }
            if num_visited_vertices > 170 * initial_num_vertices {
                return SimplifyResult::Failed;
            }

            let mut left_enclosing_edge;
            let mut right_enclosing_edge;
            loop {
                let mut restart_checks = false;
                let (le, re) = self.find_enclosing_edges(v, &active_edges);
                left_enclosing_edge = le;
                right_enclosing_edge = re;
                self.verts[v].left_enclosing_edge = left_enclosing_edge;
                self.verts[v].right_enclosing_edge = right_enclosing_edge;

                if self.verts[v].first_edge_below.is_some() {
                    let mut edge_opt = self.verts[v].first_edge_below;
                    while let Some(edge) = edge_opt {
                        let next_edge = self.edges[edge].next_edge_below;
                        let l = self.check_for_intersection(
                            left_enclosing_edge,
                            Some(edge),
                            &mut active_edges,
                            &mut v,
                            mesh,
                            c,
                        );
                        if l == BoolFail::Fail {
                            return SimplifyResult::Failed;
                        }
                        if l == BoolFail::False {
                            let r = self.check_for_intersection(
                                Some(edge),
                                right_enclosing_edge,
                                &mut active_edges,
                                &mut v,
                                mesh,
                                c,
                            );
                            if r == BoolFail::Fail {
                                return SimplifyResult::Failed;
                            }
                            if r == BoolFail::False {
                                edge_opt = next_edge;
                                continue;
                            }
                        }
                        result = SimplifyResult::FoundSelfIntersection;
                        restart_checks = true;
                        num_self_intersections += 1;
                        break;
                    }
                } else {
                    let bf = self.check_for_intersection(
                        left_enclosing_edge,
                        right_enclosing_edge,
                        &mut active_edges,
                        &mut v,
                        mesh,
                        c,
                    );
                    if bf == BoolFail::Fail {
                        return SimplifyResult::Failed;
                    }
                    if bf == BoolFail::True {
                        result = SimplifyResult::FoundSelfIntersection;
                        restart_checks = true;
                        num_self_intersections += 1;
                    }
                }

                if num_self_intersections > 500_000 {
                    return SimplifyResult::Failed;
                }
                if !restart_checks {
                    break;
                }
            }

            let mut ea = self.verts[v].first_edge_above;
            while let Some(e) = ea {
                let next_ea = self.edges[e].next_edge_above;
                if !self.elist_remove(&mut active_edges, e) {
                    return SimplifyResult::Failed;
                }
                ea = next_ea;
            }
            let mut left_edge = left_enclosing_edge;
            let mut eb = self.verts[v].first_edge_below;
            while let Some(e) = eb {
                let next_eb = self.edges[e].next_edge_below;
                if !self.edges[e].has_top_and_bottom() {
                    return SimplifyResult::Failed;
                }
                self.elist_insert(&mut active_edges, e, left_edge);
                left_edge = Some(e);
                eb = next_eb;
            }

            v_opt = self.verts[v].next;
        }
        result
    }

    // ---- Stage 5: tessellate (Fournier & Montuno monotone decomposition) ----

    fn monotone_add_edge(&mut self, m: MId, edge: EId) {
        let side = self.monotones[m].side;
        let last = self.monotones[m].last_edge;
        if side == Side::Right {
            self.edges[edge].right_poly_prev = last;
            self.edges[edge].right_poly_next = None;
            if let Some(l) = last {
                self.edges[l].right_poly_next = Some(edge);
            } else {
                self.monotones[m].first_edge = Some(edge);
            }
            self.monotones[m].last_edge = Some(edge);
            self.edges[edge].used_in_right_poly = true;
        } else {
            self.edges[edge].left_poly_prev = last;
            self.edges[edge].left_poly_next = None;
            if let Some(l) = last {
                self.edges[l].left_poly_next = Some(edge);
            } else {
                self.monotones[m].first_edge = Some(edge);
            }
            self.monotones[m].last_edge = Some(edge);
            self.edges[edge].used_in_left_poly = true;
        }
    }

    #[inline]
    fn poly_last_vertex(&self, p: PId) -> VId {
        if let Some(tail) = self.polys[p].tail {
            let last_e = self.monotones[tail].last_edge.unwrap();
            self.edges[last_e].bottom.unwrap()
        } else {
            self.polys[p].first_vertex
        }
    }

    fn poly_add_edge(&mut self, p: PId, mut e: EId, side: Side) -> PId {
        let partner = self.polys[p].partner;
        let mut poly = p;
        if side == Side::Right {
            if self.edges[e].used_in_right_poly {
                return p;
            }
        } else if self.edges[e].used_in_left_poly {
            return p;
        }
        if let Some(part) = partner {
            self.polys[p].partner = None;
            self.polys[part].partner = None;
        }
        if let Some(tail) = self.polys[p].tail {
            let tail_last_e = self.monotones[tail].last_edge.unwrap();
            let tail_last_bot = self.edges[tail_last_e].bottom.unwrap();
            let e_bot = self.edges[e].bottom.unwrap();
            if e_bot == tail_last_bot {
                return poly;
            } else if side == self.monotones[tail].side {
                self.monotone_add_edge(tail, e);
                self.polys[p].count += 1;
            } else {
                e = self.alloc_edge(tail_last_bot, e_bot, 1, EdgeType::Inner);
                self.monotone_add_edge(tail, e);
                self.polys[p].count += 1;
                if let Some(part) = partner {
                    self.poly_add_edge(part, e, side);
                    poly = part;
                } else {
                    let winding = self.polys[p].winding;
                    let m = self.alloc_monotone_poly(e, side, winding);
                    self.monotones[m].prev = Some(tail);
                    self.monotones[tail].next = Some(m);
                    self.polys[p].tail = Some(m);
                }
            }
        } else {
            let winding = self.polys[p].winding;
            let m = self.alloc_monotone_poly(e, side, winding);
            self.polys[p].head = Some(m);
            self.polys[p].tail = Some(m);
            self.polys[p].count += 2;
        }
        poly
    }

    fn tessellate(&mut self, vertices: &VertexList) -> (Option<PId>, bool) {
        let mut active_edges = EdgeList::default();
        let mut polys: Option<PId> = None;

        let mut v_opt = vertices.head;
        while let Some(v) = v_opt {
            if !self.verts[v].is_connected() {
                v_opt = self.verts[v].next;
                continue;
            }
            let (left_enclosing_edge, right_enclosing_edge) =
                self.find_enclosing_edges(v, &active_edges);
            let mut left_poly;
            let mut right_poly;
            if let (Some(fa), Some(la)) = (self.verts[v].first_edge_above, self.verts[v].last_edge_above) {
                left_poly = self.edges[fa].left_poly;
                right_poly = self.edges[la].right_poly;
            } else {
                left_poly = left_enclosing_edge.and_then(|e| self.edges[e].right_poly);
                right_poly = right_enclosing_edge.and_then(|e| self.edges[e].left_poly);
            }

            if let (Some(fa), Some(la)) = (self.verts[v].first_edge_above, self.verts[v].last_edge_above) {
                if let Some(lp) = left_poly {
                    left_poly = Some(self.poly_add_edge(lp, fa, Side::Right));
                }
                if let Some(rp) = right_poly {
                    right_poly = Some(self.poly_add_edge(rp, la, Side::Left));
                }
                let mut e = fa;
                while e != la {
                    let right_edge = self.edges[e].next_edge_above.unwrap();
                    self.elist_remove(&mut active_edges, e);
                    if let Some(erp) = self.edges[e].right_poly {
                        self.poly_add_edge(erp, e, Side::Left);
                    }
                    if let Some(relp) = self.edges[right_edge].left_poly {
                        if Some(relp) != self.edges[e].right_poly {
                            self.poly_add_edge(relp, e, Side::Right);
                        }
                    }
                    e = right_edge;
                }
                self.elist_remove(&mut active_edges, la);
                if self.verts[v].first_edge_below.is_none() {
                    if let (Some(lp), Some(rp)) = (left_poly, right_poly) {
                        if lp != rp {
                            self.polys[rp].partner = Some(lp);
                            self.polys[lp].partner = Some(rp);
                        }
                    }
                }
            }

            if let Some(fb) = self.verts[v].first_edge_below {
                if self.verts[v].first_edge_above.is_none() {
                    if let (Some(mut lp), Some(mut rp)) = (left_poly, right_poly) {
                        if lp == rp {
                            let is_left = self.polys[lp]
                                .tail
                                .is_some_and(|t| self.monotones[t].side == Side::Left);
                            if is_left {
                                let lv = self.poly_last_vertex(lp);
                                let w = self.polys[lp].winding;
                                lp = self.make_poly(&mut polys, lv, w);
                                if let Some(lee) = left_enclosing_edge {
                                    self.edges[lee].right_poly = Some(lp);
                                }
                            } else {
                                let lv = self.poly_last_vertex(rp);
                                let w = self.polys[rp].winding;
                                rp = self.make_poly(&mut polys, lv, w);
                                if let Some(ree) = right_enclosing_edge {
                                    self.edges[ree].left_poly = Some(rp);
                                }
                            }
                        }
                        let lv = self.poly_last_vertex(lp);
                        let join = self.alloc_edge(lv, v, 1, EdgeType::Inner);
                        left_poly = Some(self.poly_add_edge(lp, join, Side::Right));
                        right_poly = Some(self.poly_add_edge(rp, join, Side::Left));
                    }
                }
                let mut left_edge = fb;
                self.edges[left_edge].left_poly = left_poly;
                self.elist_insert(&mut active_edges, left_edge, left_enclosing_edge);
                let mut right_edge_opt = self.edges[left_edge].next_edge_below;
                while let Some(right_edge) = right_edge_opt {
                    self.elist_insert(&mut active_edges, right_edge, Some(left_edge));
                    let mut winding = self.edges[left_edge]
                        .left_poly
                        .map_or(0, |lp| self.polys[lp].winding);
                    winding += self.edges[left_edge].winding;
                    if winding != 0 {
                        let poly = self.make_poly(&mut polys, v, winding);
                        self.edges[left_edge].right_poly = Some(poly);
                        self.edges[right_edge].left_poly = Some(poly);
                    }
                    left_edge = right_edge;
                    right_edge_opt = self.edges[left_edge].next_edge_below;
                }
                let lb = self.verts[v].last_edge_below.unwrap();
                self.edges[lb].right_poly = right_poly;
            }

            v_opt = self.verts[v].next;
        }
        (polys, true)
    }

    // ---- Stage 5b-5d: GrAATriangulator ----

    fn remove_non_boundary_edges(&mut self, mesh: &VertexList) {
        let mut active_edges = EdgeList::default();
        let mut v_opt = mesh.head;
        while let Some(v) = v_opt {
            if !self.verts[v].is_connected() {
                v_opt = self.verts[v].next;
                continue;
            }
            let (left_enclosing_edge, _) = self.find_enclosing_edges(v, &active_edges);
            let mut prev_filled = left_enclosing_edge
                .is_some_and(|le| apply_fill_type(self.fill_type, self.edges[le].winding));
            let mut e_opt = self.verts[v].first_edge_above;
            while let Some(e) = e_opt {
                let next = self.edges[e].next_edge_above;
                self.elist_remove(&mut active_edges, e);
                let filled = apply_fill_type(self.fill_type, self.edges[e].winding);
                if filled == prev_filled {
                    self.edge_disconnect(e);
                }
                prev_filled = filled;
                e_opt = next;
            }
            let mut prev = left_enclosing_edge;
            let mut eb_opt = self.verts[v].first_edge_below;
            while let Some(e) = eb_opt {
                let next = self.edges[e].next_edge_below;
                if let Some(pe) = prev {
                    self.edges[e].winding += self.edges[pe].winding;
                }
                self.elist_insert(&mut active_edges, e, prev);
                prev = Some(e);
                eb_opt = next;
            }
            v_opt = self.verts[v].next;
        }
    }

    fn extract_boundary(&mut self, boundary: &mut EdgeList, start_edge: EId) {
        if !self.edges[start_edge].has_top_and_bottom() {
            return;
        }
        let mut down = apply_fill_type(self.fill_type, self.edges[start_edge].winding);
        let start = if down {
            self.edges[start_edge].top.unwrap()
        } else {
            self.edges[start_edge].bottom.unwrap()
        };
        let mut e_opt = Some(start_edge);
        while let Some(e) = e_opt {
            self.edges[e].winding = if down { 1 } else { -1 };
            self.edges[e].line.normalize();
            let w = self.edges[e].winding as f64;
            self.edges[e].line = self.edges[e].line.scale(w);
            self.elist_append(boundary, e);

            let mut next: Option<EId> = None;
            if down {
                if let Some(ne) = self.edges[e].next_edge_above {
                    next = Some(ne);
                    down = false;
                } else if let Some(ne) = self.verts[self.edges[e].bottom.unwrap()].last_edge_below {
                    next = Some(ne);
                    down = true;
                } else if let Some(ne) = self.edges[e].prev_edge_above {
                    next = Some(ne);
                    down = false;
                }
            } else if let Some(ne) = self.edges[e].prev_edge_below {
                next = Some(ne);
                down = true;
            } else if let Some(ne) = self.verts[self.edges[e].top.unwrap()].first_edge_above {
                next = Some(ne);
                down = false;
            } else if let Some(ne) = self.edges[e].next_edge_below {
                next = Some(ne);
                down = true;
            }

            self.edge_disconnect(e);
            e_opt = next;
            if let Some(ne) = e_opt {
                if !self.edges[ne].has_top_and_bottom() {
                    break;
                }
                let next_v = if down {
                    self.edges[ne].top.unwrap()
                } else {
                    self.edges[ne].bottom.unwrap()
                };
                if next_v == start {
                    break;
                }
            }
        }
    }

    #[inline]
    fn get_edge_normal(&self, e: EId) -> Point {
        Point::new(self.edges[e].line.a as f32, self.edges[e].line.b as f32)
    }

    fn simplify_boundary(&mut self, boundary: &mut EdgeList, c: &Comparator) {
        let Some(mut prev_edge) = boundary.tail else {
            return;
        };
        let mut prev_normal = self.get_edge_normal(prev_edge);
        let mut e_opt = boundary.head;
        const QUARTER_PIXEL_SQ: f64 = 0.25 * 0.25;
        while let Some(e) = e_opt {
            let prev = if self.edges[prev_edge].winding == 1 {
                self.edges[prev_edge].top.unwrap()
            } else {
                self.edges[prev_edge].bottom.unwrap()
            };
            let next = if self.edges[e].winding == 1 {
                self.edges[e].bottom.unwrap()
            } else {
                self.edges[e].top.unwrap()
            };
            let dist_prev = self.edge_dist(e, self.verts[prev].point);
            let dist_next = self.edge_dist(prev_edge, self.verts[next].point);
            let normal = self.get_edge_normal(e);

            if prev == next {
                self.elist_remove(boundary, prev_edge);
                self.elist_remove(boundary, e);
                if let Some(t) = boundary.tail {
                    prev_edge = t;
                    prev_normal = self.get_edge_normal(prev_edge);
                    e_opt = boundary.head;
                } else {
                    break;
                }
            } else if prev_normal.dot(normal) < 0.0
                && (dist_prev * dist_prev <= QUARTER_PIXEL_SQ
                    || dist_next * dist_next <= QUARTER_PIXEL_SQ)
            {
                let join = self.make_edge(prev, next, EdgeType::Inner, c);
                if self.verts[prev].point != self.verts[next].point {
                    self.edges[join].line.normalize();
                    let w = self.edges[join].winding as f64;
                    self.edges[join].line = self.edges[join].line.scale(w);
                }
                self.elist_insert(boundary, join, Some(e));
                self.elist_remove(boundary, prev_edge);
                self.elist_remove(boundary, e);
                if let (Some(jl), Some(_)) = (self.edges[join].left, self.edges[join].right) {
                    prev_edge = jl;
                    e_opt = Some(join);
                } else {
                    prev_edge = boundary.tail.unwrap();
                    e_opt = boundary.head;
                }
                prev_normal = self.get_edge_normal(prev_edge);
            } else {
                prev_edge = e;
                prev_normal = normal;
                e_opt = self.edges[e].right;
            }
        }
    }

    fn inversion(&self, prev: Option<VId>, next: Option<VId>, orig_edge: EId, c: &Comparator) -> bool {
        let (Some(p), Some(n)) = (prev, next) else {
            return true;
        };
        let winding = if c.sweep_lt(self.verts[p].point, self.verts[n].point) {
            1
        } else {
            -1
        };
        winding != self.edges[orig_edge].winding
    }

    fn stroke_boundary(&mut self, boundary: &EdgeList, inner_mesh: &mut VertexList, c: &Comparator) {
        let Some(h0) = boundary.head else { return };
        let Some(h1) = self.edges[h0].right else { return };
        if self.edges[h1].right.is_none() {
            return;
        }

        let mut prev_edge = boundary.tail.unwrap();
        let mut prev_v = if self.edges[prev_edge].winding > 0 {
            self.edges[prev_edge].top.unwrap()
        } else {
            self.edges[prev_edge].bottom.unwrap()
        };
        let mut prev_normal = self.get_edge_normal(prev_edge);
        let radius = 0.5_f64;
        let mut prev_inner = self.edges[prev_edge].line;
        prev_inner.c -= radius;
        let mut prev_outer = self.edges[prev_edge].line;
        prev_outer.c += radius;

        let mut inner_vertices = VertexList::default();
        let mut outer_vertices = VertexList::default();
        let mut inner_inversion = true;
        let mut outer_inversion = true;

        let mut e_opt = boundary.head;
        while let Some(e) = e_opt {
            let v = if self.edges[e].winding > 0 {
                self.edges[e].top.unwrap()
            } else {
                self.edges[e].bottom.unwrap()
            };
            let normal = self.get_edge_normal(e);
            let mut inner = self.edges[e].line;
            inner.c -= radius;
            let mut outer = self.edges[e].line;
            outer.c += radius;

            let e_line = self.edges[e].line;
            let pe_line = self.edges[prev_edge].line;
            if !pe_line.near_parallel(&e_line) {
                if let (Some(mut inner_point), Some(mut outer_point)) =
                    (prev_inner.intersect(&inner), prev_outer.intersect(&outer))
                {
                    let cos_angle = normal.dot(prev_normal);
                    if cos_angle < -COS_MITER_ANGLE {
                        let next_v = if self.edges[e].winding > 0 {
                            self.edges[e].bottom.unwrap()
                        } else {
                            self.edges[e].top.unwrap()
                        };
                        let bisector = Line::from_points(inner_point, outer_point);
                        let vp = self.verts[v].point;
                        let mut tangent = Line::from_points(
                            vp,
                            vp + Point::new(bisector.a as f32, bisector.b as f32),
                        );
                        if tangent.a == 0.0 && tangent.b == 0.0 {
                            e_opt = self.edges[e].right;
                            continue;
                        }
                        tangent.normalize();
                        let mut inner_tangent = tangent;
                        let mut outer_tangent = tangent;
                        inner_tangent.c -= 0.5;
                        outer_tangent.c += 0.5;

                        let (ip1, ip2, op1, op2) = if prev_normal.cross(normal) > 0.0 {
                            let (Some(i1), Some(i2), Some(op)) = (
                                inner_tangent.intersect(&prev_inner),
                                inner_tangent.intersect(&inner),
                                outer_tangent.intersect(&bisector),
                            ) else {
                                e_opt = self.edges[e].right;
                                continue;
                            };
                            outer_point = op;
                            let pvp = self.verts[prev_v].point;
                            let nvp = self.verts[next_v].point;
                            let prev_t = Line::from_points(
                                pvp,
                                pvp + Point::new(prev_outer.a as f32, prev_outer.b as f32),
                            );
                            let next_t = Line::from_points(
                                nvp,
                                nvp + Point::new(outer.a as f32, outer.b as f32),
                            );
                            if prev_t.dist(outer_point) > 0.0 {
                                if let Some(p) = bisector.intersect(&prev_t) {
                                    outer_point = p;
                                }
                            }
                            if next_t.dist(outer_point) < 0.0 {
                                if let Some(p) = bisector.intersect(&next_t) {
                                    outer_point = p;
                                }
                            }
                            (i1, i2, outer_point, outer_point)
                        } else {
                            let (Some(o1), Some(o2)) = (
                                outer_tangent.intersect(&prev_outer),
                                outer_tangent.intersect(&outer),
                            ) else {
                                e_opt = self.edges[e].right;
                                continue;
                            };
                            let pvp = self.verts[prev_v].point;
                            let nvp = self.verts[next_v].point;
                            let prev_t = Line::from_points(
                                pvp,
                                pvp + Point::new(prev_inner.a as f32, prev_inner.b as f32),
                            );
                            let next_t = Line::from_points(
                                nvp,
                                nvp + Point::new(inner.a as f32, inner.b as f32),
                            );
                            if prev_t.dist(inner_point) > 0.0 {
                                if let Some(p) = bisector.intersect(&prev_t) {
                                    inner_point = p;
                                }
                            }
                            if next_t.dist(inner_point) < 0.0 {
                                if let Some(p) = bisector.intersect(&next_t) {
                                    inner_point = p;
                                }
                            }
                            (inner_point, inner_point, o1, o2)
                        };

                        if !ip1.is_finite() || !ip2.is_finite() || !op1.is_finite() || !op2.is_finite() {
                            e_opt = self.edges[e].right;
                            continue;
                        }
                        let iv1 = self.alloc_vertex(ip1, 255);
                        let iv2 = self.alloc_vertex(ip2, 255);
                        let ov1 = self.alloc_vertex(op1, 0);
                        let ov2 = self.alloc_vertex(op2, 0);
                        self.verts[iv1].partner = Some(ov1);
                        self.verts[iv2].partner = Some(ov2);
                        self.verts[ov1].partner = Some(iv1);
                        self.verts[ov2].partner = Some(iv2);

                        if !self.inversion(inner_vertices.tail, Some(iv1), prev_edge, c) {
                            inner_inversion = false;
                        }
                        if !self.inversion(outer_vertices.tail, Some(ov1), prev_edge, c) {
                            outer_inversion = false;
                        }
                        self.vlist_append(&mut inner_vertices, iv1);
                        self.vlist_append(&mut inner_vertices, iv2);
                        self.vlist_append(&mut outer_vertices, ov1);
                        self.vlist_append(&mut outer_vertices, ov2);
                    } else {
                        let iv = self.alloc_vertex(inner_point, 255);
                        let ov = self.alloc_vertex(outer_point, 0);
                        self.verts[iv].partner = Some(ov);
                        self.verts[ov].partner = Some(iv);
                        if !self.inversion(inner_vertices.tail, Some(iv), prev_edge, c) {
                            inner_inversion = false;
                        }
                        if !self.inversion(outer_vertices.tail, Some(ov), prev_edge, c) {
                            outer_inversion = false;
                        }
                        self.vlist_append(&mut inner_vertices, iv);
                        self.vlist_append(&mut outer_vertices, ov);
                    }
                }
            }

            prev_inner = inner;
            prev_outer = outer;
            prev_v = v;
            prev_edge = e;
            prev_normal = normal;
            e_opt = self.edges[e].right;
        }

        if !self.inversion(inner_vertices.tail, inner_vertices.head, prev_edge, c) {
            inner_inversion = false;
        }
        if !self.inversion(outer_vertices.tail, outer_vertices.head, prev_edge, c) {
            outer_inversion = false;
        }

        let inner_winding = if inner_inversion { 2 } else { -2 };
        let outer_winding = if outer_inversion { -1 } else { 1 };

        let mut v_opt = inner_vertices.head;
        while let Some(v) = v_opt {
            if let Some(vn) = self.verts[v].next {
                self.make_connecting_edge(v, vn, EdgeType::Inner, c, inner_winding);
                v_opt = Some(vn);
            } else {
                break;
            }
        }
        if let (Some(t), Some(h)) = (inner_vertices.tail, inner_vertices.head) {
            self.make_connecting_edge(t, h, EdgeType::Inner, c, inner_winding);
        }

        let mut v_opt = outer_vertices.head;
        while let Some(v) = v_opt {
            if let Some(vn) = self.verts[v].next {
                self.make_connecting_edge(v, vn, EdgeType::Outer, c, outer_winding);
                v_opt = Some(vn);
            } else {
                break;
            }
        }
        if let (Some(t), Some(h)) = (outer_vertices.tail, outer_vertices.head) {
            self.make_connecting_edge(t, h, EdgeType::Outer, c, outer_winding);
        }

        self.vlist_append_list(inner_mesh, inner_vertices);
        let mut om = self.outer_mesh;
        self.vlist_append_list(&mut om, outer_vertices);
        self.outer_mesh = om;
    }

    fn extract_boundaries(&mut self, in_mesh: &VertexList, inner_vertices: &mut VertexList, c: &Comparator) {
        self.remove_non_boundary_edges(in_mesh);
        let mut v_opt = in_mesh.head;
        while let Some(v) = v_opt {
            while let Some(eb) = self.verts[v].first_edge_below {
                let mut boundary = EdgeList::default();
                self.extract_boundary(&mut boundary, eb);
                self.simplify_boundary(&mut boundary, c);
                self.stroke_boundary(&boundary, inner_vertices, c);
            }
            v_opt = self.verts[v].next;
        }
    }

    fn make_event_edge(&mut self, ss_edge: SSEId, heap: &mut BinaryHeap<HeapEvent>, op: EventOp) {
        let prev = self.ss_verts[self.ss_edges[ss_edge].prev].vertex;
        let next = self.ss_verts[self.ss_edges[ss_edge].next].vertex;
        let (Some(prev_partner), Some(next_partner)) =
            (self.verts[prev].partner, self.verts[next].partner)
        else {
            return;
        };
        if prev == next {
            return;
        }
        if prev == next || prev_partner == next_partner || prev == next_partner || prev_partner == next {
            return;
        }
        let l1 = Line::from_points(self.verts[prev].point, self.verts[prev_partner].point);
        let l2 = Line::from_points(self.verts[next].point, self.verts[next_partner].point);
        if let Some((p, alpha)) = intersect_edges_raw(
            &l1,
            self.verts[prev].point,
            self.verts[prev_partner].point,
            EdgeType::Connector,
            self.verts[prev].alpha,
            self.verts[prev_partner].alpha,
            &l2,
            self.verts[next].point,
            self.verts[next_partner].point,
            EdgeType::Connector,
            self.verts[next].alpha,
            self.verts[next_partner].alpha,
        ) {
            let ev_id = self.events.push(Event {
                edge: Some(ss_edge),
                point: p,
                alpha,
            });
            self.ss_edges[ss_edge].event = Some(ev_id);
            heap.push(HeapEvent {
                id: ev_id,
                alpha,
                op,
            });
        }
    }

    fn make_event_dest(
        &mut self,
        ss_edge: SSEId,
        v: VId,
        dest: VId,
        heap: &mut BinaryHeap<HeapEvent>,
        op: EventOp,
        c: &Comparator,
    ) {
        let Some(v_partner) = self.verts[v].partner else {
            return;
        };
        let Some(e) = self.ss_edges[ss_edge].edge else {
            return;
        };
        let (Some(top), Some(bottom)) = (self.edges[e].top, self.edges[e].bottom) else {
            return;
        };
        let mut line = self.edges[e].line;
        let dp = self.verts[dest].point;
        line.c = -((dp.x as f64) * line.a + (dp.y as f64) * line.b);
        let bisector_line = Line::from_points(self.verts[v].point, self.verts[v_partner].point);
        let alpha = self.verts[dest].alpha;
        if let Some(p) = line.intersect(&bisector_line) {
            if !c.sweep_lt(p, self.verts[top].point) && c.sweep_lt(p, self.verts[bottom].point) {
                let ev_id = self.events.push(Event {
                    edge: Some(ss_edge),
                    point: p,
                    alpha,
                });
                self.ss_edges[ss_edge].event = Some(ev_id);
                heap.push(HeapEvent {
                    id: ev_id,
                    alpha,
                    op,
                });
            }
        }
    }

    fn connect_ss_edge(&mut self, v: VId, dest: VId, c: &Comparator) {
        if v == dest {
            return;
        }
        if self.verts[v].synthetic {
            self.make_connecting_edge(v, dest, EdgeType::Connector, c, 0);
        } else if let Some(partner) = self.verts[v].partner {
            self.verts[partner].partner = Some(dest);
            self.verts[v].partner = None;
        }
    }

    fn apply_event(
        &mut self,
        ev_id: EvId,
        mesh: &mut VertexList,
        c: &Comparator,
        heap: &mut BinaryHeap<HeapEvent>,
        op: EventOp,
    ) {
        let Some(f_edge) = self.events[ev_id].edge else {
            return;
        };
        let f_point = self.events[ev_id].point;
        let f_alpha = self.events[ev_id].alpha;

        let ssv_prev = self.ss_edges[f_edge].prev;
        let ssv_next = self.ss_edges[f_edge].next;
        let prev = self.ss_verts[ssv_prev].vertex;
        let next = self.ss_verts[ssv_next].vertex;
        let (Some(prev_edge), Some(next_edge)) = (self.ss_verts[ssv_prev].prev, self.ss_verts[ssv_next].next) else {
            return;
        };
        if self.ss_edges[prev_edge].edge.is_none() || self.ss_edges[next_edge].edge.is_none() {
            return;
        }

        let dest = self.make_sorted_vertex(f_point, f_alpha, mesh, Some(prev), c);
        self.verts[dest].synthetic = true;
        let ssv = self.ss_verts.push(SSVertex {
            vertex: dest,
            prev: Some(prev_edge),
            next: Some(next_edge),
        });
        self.ss_edges[f_edge].edge = None;

        self.connect_ss_edge(prev, dest, c);
        self.connect_ss_edge(next, dest, c);

        self.ss_edges[prev_edge].next = ssv;
        self.ss_edges[next_edge].prev = ssv;

        if self.ss_edges[prev_edge].edge.is_none() || self.ss_edges[next_edge].edge.is_none() {
            return;
        }
        if let Some(pe_ev) = self.ss_edges[prev_edge].event {
            self.events[pe_ev].edge = None;
        }
        if let Some(ne_ev) = self.ss_edges[next_edge].event {
            self.events[ne_ev].edge = None;
        }

        if self.ss_edges[prev_edge].prev == self.ss_edges[next_edge].next {
            let v_last = self.ss_verts[self.ss_edges[prev_edge].prev].vertex;
            self.connect_ss_edge(v_last, dest, c);
            self.ss_edges[prev_edge].edge = None;
            self.ss_edges[next_edge].edge = None;
        } else {
            let pe = self.ss_edges[prev_edge].edge.unwrap();
            let ne = self.ss_edges[next_edge].edge.unwrap();
            self.compute_bisector(pe, ne, dest);
            if self.verts[dest].partner.is_some() {
                self.make_event_edge(prev_edge, heap, op);
                self.make_event_edge(next_edge, heap, op);
            } else {
                let pv = self.ss_verts[self.ss_edges[prev_edge].prev].vertex;
                let nv = self.ss_verts[self.ss_edges[next_edge].next].vertex;
                self.make_event_dest(prev_edge, pv, dest, heap, op, c);
                self.make_event_dest(next_edge, nv, dest, heap, op, c);
            }
        }
    }

    #[inline]
    fn is_overlap_edge(&self, e: EId) -> bool {
        match self.edges[e].edge_type {
            EdgeType::Outer => self.edges[e].winding != 0 && self.edges[e].winding != 1,
            EdgeType::Inner => self.edges[e].winding != 0 && self.edges[e].winding != -2,
            EdgeType::Connector => false,
        }
    }

    fn collapse_overlap_regions(&mut self, mesh: &mut VertexList, c: &Comparator, op: EventOp) -> bool {
        let mut active_edges = EdgeList::default();
        let mut heap: BinaryHeap<HeapEvent> = BinaryHeap::new();
        let mut ss_vertices_map: HashMap<VId, SSVId> = HashMap::new();
        let mut ss_edge_list: Vec<SSEId> = Vec::new();

        let mut v_opt = mesh.head;
        while let Some(v) = v_opt {
            if !self.verts[v].is_connected() {
                v_opt = self.verts[v].next;
                continue;
            }
            let (left_enclosing_edge, _) = self.find_enclosing_edges(v, &active_edges);
            let mut e_opt = self.verts[v].last_edge_above;
            while let Some(e) = e_opt {
                if Some(e) == left_enclosing_edge {
                    break;
                }
                let prev = self.edges[e].prev_edge_above.or(left_enclosing_edge);
                self.elist_remove(&mut active_edges, e);

                let left_overlap = prev.is_some_and(|p| self.is_overlap_edge(p));
                let right_overlap = self.is_overlap_edge(e);
                let is_outer_boundary = self.edges[e].edge_type == EdgeType::Outer
                    && (prev.is_none()
                        || self.edges[prev.unwrap()].winding == 0
                        || self.edges[e].winding == 0);
                if let Some(p) = prev {
                    self.edges[e].winding -= self.edges[p].winding;
                }

                if left_overlap && right_overlap {
                    self.edge_disconnect(e);
                } else if left_overlap || right_overlap {
                    let prev_vertex = if self.edges[e].winding < 0 {
                        self.edges[e].bottom.unwrap()
                    } else {
                        self.edges[e].top.unwrap()
                    };
                    let next_vertex = if self.edges[e].winding < 0 {
                        self.edges[e].top.unwrap()
                    } else {
                        self.edges[e].bottom.unwrap()
                    };
                    let ss_prev = *ss_vertices_map.entry(prev_vertex).or_insert_with(|| {
                        self.ss_verts.push(SSVertex {
                            vertex: prev_vertex,
                            prev: None,
                            next: None,
                        })
                    });
                    let ss_next = *ss_vertices_map.entry(next_vertex).or_insert_with(|| {
                        self.ss_verts.push(SSVertex {
                            vertex: next_vertex,
                            prev: None,
                            next: None,
                        })
                    });
                    let ss_edge = self.ss_edges.push(SSEdge {
                        edge: Some(e),
                        event: None,
                        prev: ss_prev,
                        next: ss_next,
                    });
                    ss_edge_list.push(ss_edge);
                    self.ss_verts[ss_prev].next = Some(ss_edge);
                    self.ss_verts[ss_next].prev = Some(ss_edge);
                    self.make_event_edge(ss_edge, &mut heap, op);

                    if !is_outer_boundary {
                        self.edge_disconnect(e);
                    } else {
                        let mag = if self.edges[e].edge_type == EdgeType::Inner { 2 } else { 1 };
                        self.edges[e].winding = if self.edges[e].winding < 0 { -mag } else { mag };
                    }
                }
                e_opt = prev;
            }

            let mut prev = left_enclosing_edge;
            let mut eb_opt = self.verts[v].first_edge_below;
            while let Some(e) = eb_opt {
                let next = self.edges[e].next_edge_below;
                if let Some(pe) = prev {
                    self.edges[e].winding += self.edges[pe].winding;
                }
                self.elist_insert(&mut active_edges, e, prev);
                prev = Some(e);
                eb_opt = next;
            }
            v_opt = self.verts[v].next;
        }

        let complex = !heap.is_empty();
        while let Some(he) = heap.pop() {
            self.apply_event(he.id, mesh, c, &mut heap, op);
        }
        for ss_edge in ss_edge_list {
            if let Some(e) = self.ss_edges[ss_edge].edge {
                let pv = self.ss_verts[self.ss_edges[ss_edge].prev].vertex;
                let nv = self.ss_verts[self.ss_edges[ss_edge].next].vertex;
                let et = self.edges[e].edge_type;
                self.make_connecting_edge(pv, nv, et, c, 0);
            }
        }
        complex
    }

    fn connect_partners(&mut self, mesh: &VertexList, c: &Comparator) {
        let mut v_opt = mesh.head;
        while let Some(outer) = v_opt {
            if let Some(inner) = self.verts[outer].partner {
                let inner_in = self.verts[inner].prev.is_some() || self.verts[inner].next.is_some();
                let outer_in = self.verts[outer].prev.is_some() || self.verts[outer].next.is_some();
                if inner_in && outer_in {
                    self.make_connecting_edge(outer, inner, EdgeType::Connector, c, 0);
                    self.verts[inner].partner = None;
                    self.verts[outer].partner = None;
                }
            }
            v_opt = self.verts[outer].next;
        }
    }

    fn aa_tessellate(&mut self, mesh: &VertexList, c: &Comparator) -> (Option<PId>, bool) {
        let mut inner_mesh = VertexList::default();
        self.extract_boundaries(mesh, &mut inner_mesh, c);
        self.sort_mesh(&mut inner_mesh, c);
        let mut outer_mesh = self.outer_mesh;
        self.sort_mesh(&mut outer_mesh, c);
        self.merge_coincident_vertices(&mut inner_mesh, c);
        let mut was_complex = self.merge_coincident_vertices(&mut outer_mesh, c);

        let res1 = self.simplify(&mut inner_mesh, c);
        if res1 == SimplifyResult::Failed {
            self.outer_mesh = outer_mesh;
            return (None, false);
        }
        was_complex = (res1 == SimplifyResult::FoundSelfIntersection) || was_complex;

        let res2 = self.simplify(&mut outer_mesh, c);
        if res2 == SimplifyResult::Failed {
            self.outer_mesh = outer_mesh;
            return (None, false);
        }
        was_complex = (res2 == SimplifyResult::FoundSelfIntersection) || was_complex;

        was_complex =
            self.collapse_overlap_regions(&mut inner_mesh, c, EventOp::LessThan) || was_complex;
        was_complex =
            self.collapse_overlap_regions(&mut outer_mesh, c, EventOp::GreaterThan) || was_complex;

        if was_complex {
            let mut aa_mesh = VertexList::default();
            self.connect_partners(&outer_mesh, c);
            self.connect_partners(&inner_mesh, c);
            self.sorted_merge(&mut inner_mesh, &mut outer_mesh, &mut aa_mesh, c);
            self.merge_coincident_vertices(&mut aa_mesh, c);
            let res3 = self.simplify(&mut aa_mesh, c);
            if res3 == SimplifyResult::Failed {
                self.outer_mesh = VertexList::default();
                return (None, false);
            }
            self.outer_mesh = VertexList::default();
            self.tessellate(&aa_mesh)
        } else {
            self.outer_mesh = outer_mesh;
            self.tessellate(&inner_mesh)
        }
    }

    // ---- Stage 6: emit triangles ----

    fn count_points(&self, polys: Option<PId>, override_fill_type: FillType) -> i64 {
        let mut count = 0i64;
        let mut p_opt = polys;
        while let Some(p) = p_opt {
            if apply_fill_type(override_fill_type, self.polys[p].winding) && self.polys[p].count >= 3 {
                count += ((self.polys[p].count - 2) as i64) * 3;
            }
            p_opt = self.polys[p].next;
        }
        count
    }

    fn emit_vertex(&self, v: VId, out: &mut Vec<f32>) {
        let pt = self.verts[v].point;
        out.push(pt.x);
        out.push(pt.y);
        if self.emit_coverage {
            out.push((self.verts[v].alpha as f32) * ONE_OVER_255);
        }
    }

    fn emit_triangle(
        &mut self,
        mut prev: VId,
        curr: VId,
        mut next: VId,
        winding: i32,
        out: &mut Vec<f32>,
    ) {
        if winding > 0 {
            std::mem::swap(&mut prev, &mut next);
        }
        if self.collect_breadcrumb_triangles
            && winding.abs() > 1
            && self.fill_type == FillType::Winding
        {
            Self::append_breadcrumb(
                &mut self.stage6_breadcrumbs,
                self.verts[prev].point,
                self.verts[curr].point,
                self.verts[next].point,
                winding.abs() - 1,
            );
        }
        self.emit_vertex(prev, out);
        self.emit_vertex(curr, out);
        self.emit_vertex(next, out);
    }

    fn emit_monotone_poly(&mut self, m_id: MId, out: &mut Vec<f32>) {
        let side = self.monotones[m_id].side;
        let winding = self.monotones[m_id].winding;
        let mut e_opt = self.monotones[m_id].first_edge;
        let Some(first_e) = e_opt else { return };

        let mut deq: VecDeque<VId> = VecDeque::new();
        deq.push_back(self.edges[first_e].top.unwrap());
        while let Some(e) = e_opt {
            let bot = self.edges[e].bottom.unwrap();
            if side == Side::Right {
                deq.push_back(bot);
                e_opt = self.edges[e].right_poly_next;
            } else {
                deq.push_front(bot);
                e_opt = self.edges[e].left_poly_next;
            }
        }

        let n = deq.len();
        if n < 3 {
            return;
        }
        let ids: Vec<VId> = deq.into_iter().collect();
        let mut prev_idx: Vec<usize> = (0..n).map(|i| i.saturating_sub(1)).collect();
        let mut next_idx: Vec<usize> = (0..n).map(|i| i + 1).collect();

        let first = 0usize;
        let tail = n - 1;
        let mut v = 1usize;
        let mut count = n;
        while v != tail {
            let p = prev_idx[v];
            let c = v;
            let nx = next_idx[v];
            if count == 3 {
                self.emit_triangle(ids[p], ids[c], ids[nx], winding, out);
                return;
            }
            let pp = self.verts[ids[p]].point;
            let cp = self.verts[ids[c]].point;
            let np = self.verts[ids[nx]].point;
            let ax = (cp.x as f64) - (pp.x as f64);
            let ay = (cp.y as f64) - (pp.y as f64);
            let bx = (np.x as f64) - (cp.x as f64);
            let by = (np.y as f64) - (cp.y as f64);
            if ax * by - ay * bx >= 0.0 {
                self.emit_triangle(ids[p], ids[c], ids[nx], winding, out);
                next_idx[p] = nx;
                prev_idx[nx] = p;
                count -= 1;
                if p == first {
                    v = nx;
                } else {
                    v = p;
                }
            } else {
                v = nx;
            }
        }
    }

    fn emit_poly(&mut self, p_id: PId, out: &mut Vec<f32>) {
        if self.polys[p_id].count < 3 {
            return;
        }
        let mut m_opt = self.polys[p_id].head;
        while let Some(m) = m_opt {
            self.emit_monotone_poly(m, out);
            m_opt = self.monotones[m].next;
        }
    }

    fn polys_to_triangles(
        &mut self,
        polys: Option<PId>,
        override_fill_type: FillType,
        out: &mut Vec<f32>,
    ) {
        let mut p_opt = polys;
        while let Some(p) = p_opt {
            if apply_fill_type(override_fill_type, self.polys[p].winding) {
                self.emit_poly(p, out);
            }
            p_opt = self.polys[p].next;
        }
    }
}

fn get_contour_count(verbs: &[Verb], points: &[Point], conics: &[f32]) -> usize {
    let mut contour_cnt = 1usize;
    let mut has_points = false;
    let mut iter = LegacyPathIter::new(points, verbs, conics, false);
    let mut first = true;
    while let Some(rec) = iter.next_rec() {
        match rec.verb {
            Verb::Move => {
                if !first {
                    contour_cnt += 1;
                }
                has_points = true;
            }
            Verb::Line | Verb::Conic | Verb::Quad | Verb::Cubic => {
                has_points = true;
            }
            Verb::Close => {}
        }
        first = false;
    }
    if !has_points { 0 } else { contour_cnt }
}

/// Complete entry point for both `GrTriangulator` and `GrAATriangulator`.
pub fn triangulate_path(
    raw_verbs: &[u8],
    points: &[Point],
    conics: &[f32],
    cfg: &TriangulateConfig,
) -> TriangulateOutput {
    let mut verbs = Vec::with_capacity(raw_verbs.len());
    for &b in raw_verbs {
        match Verb::from_u8(b) {
            Some(v) => verbs.push(v),
            None => return TriangulateOutput::default(),
        }
    }

    let mut contour_cnt = get_contour_count(&verbs, points, conics);
    if contour_cnt == 0 {
        return TriangulateOutput {
            success: true,
            is_linear: true,
            has_polys: false,
            count_points: 0,
            vertex_floats: Vec::new(),
            stage4_breadcrumbs: Vec::new(),
            stage6_breadcrumbs: Vec::new(),
        };
    }

    if fill_type_is_inverse(cfg.fill_type) {
        contour_cnt += 1;
    }

    let mut arena = Arena::new(cfg);
    let mut contours = vec![VertexList::default(); contour_cnt];
    let is_linear = arena.path_to_contours(
        cfg.tolerance,
        &cfg.clip_bounds,
        &verbs,
        points,
        conics,
        &mut contours,
    );

    let comp = Comparator {
        direction: if cfg.path_bounds.width() > cfg.path_bounds.height() {
            SweepDirection::Horizontal
        } else {
            SweepDirection::Vertical
        },
    };

    let mut mesh = VertexList::default();
    arena.sanitize_contours(&mut contours);
    arena.build_edges(&contours, &mut mesh, &comp);
    arena.sort_mesh(&mut mesh, &comp);
    arena.merge_coincident_vertices(&mut mesh, &comp);

    let simp = arena.simplify(&mut mesh, &comp);
    if simp == SimplifyResult::Failed {
        return TriangulateOutput {
            success: false,
            is_linear,
            ..Default::default()
        };
    }

    let (polys, ok) = if cfg.is_aa {
        arena.aa_tessellate(&mesh, &comp)
    } else {
        arena.tessellate(&mesh)
    };

    if !ok {
        return TriangulateOutput {
            success: false,
            is_linear,
            ..Default::default()
        };
    }

    let has_polys = polys.is_some();
    let mut count64 = if cfg.is_aa {
        let mut c = arena.count_points(polys, FillType::Winding);
        let mut v_opt = arena.outer_mesh.head;
        while let Some(v) = v_opt {
            let mut e_opt = arena.verts[v].first_edge_below;
            while let Some(e) = e_opt {
                c += 6;
                e_opt = arena.edges[e].next_edge_below;
            }
            v_opt = arena.verts[v].next;
        }
        c
    } else {
        arena.count_points(polys, cfg.fill_type)
    };

    let mut vertex_floats = Vec::new();
    if count64 > 0 && count64 <= (i32::MAX as i64) {
        let floats_per_vert = if cfg.emit_coverage { 3 } else { 2 };
        vertex_floats.reserve((count64 as usize) * floats_per_vert);
        if cfg.is_aa {
            arena.polys_to_triangles(polys, FillType::Winding, &mut vertex_floats);
            let mut v_opt = arena.outer_mesh.head;
            while let Some(v) = v_opt {
                let mut e_opt = arena.verts[v].first_edge_below;
                while let Some(e) = e_opt {
                    let v0 = arena.edges[e].top.unwrap();
                    let v1 = arena.edges[e].bottom.unwrap();
                    if let (Some(v2), Some(v3)) = (arena.verts[v1].partner, arena.verts[v0].partner) {
                        arena.emit_triangle(v0, v1, v2, 0, &mut vertex_floats);
                        arena.emit_triangle(v0, v2, v3, 0, &mut vertex_floats);
                    }
                    e_opt = arena.edges[e].next_edge_below;
                }
                v_opt = arena.verts[v].next;
            }
        } else {
            arena.polys_to_triangles(polys, cfg.fill_type, &mut vertex_floats);
        }
    } else if count64 < 0 {
        count64 = 0;
    }

    TriangulateOutput {
        success: true,
        is_linear,
        has_polys,
        count_points: count64,
        vertex_floats,
        stage4_breadcrumbs: arena.stage4_breadcrumbs,
        stage6_breadcrumbs: arena.stage6_breadcrumbs,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_triangulate_square() {
        let verbs = [0u8, 1, 1, 1, 5];
        let pts = [
            Point::new(0.0, 0.0),
            Point::new(10.0, 0.0),
            Point::new(10.0, 10.0),
            Point::new(0.0, 10.0),
        ];
        let cfg = TriangulateConfig {
            fill_type: FillType::Winding,
            path_bounds: Rect::new(0.0, 0.0, 10.0, 10.0),
            tolerance: 0.25,
            clip_bounds: Rect::new(0.0, 0.0, 10.0, 10.0),
            round_vertices_to_quarter_pixel: false,
            emit_coverage: false,
            preserve_collinear_vertices: false,
            collect_breadcrumb_triangles: false,
            is_aa: false,
        };
        let out = triangulate_path(&verbs, &pts, &[], &cfg);
        assert!(out.success);
        assert!(out.is_linear);
        assert!(out.has_polys);
        // Square -> 2 triangles = 6 vertices = 12 floats
        assert_eq!(out.vertex_floats.len(), 12);
    }

    #[test]
    fn test_triangulate_self_intersecting_bowtie_with_breadcrumbs() {
        // Bowtie: (0,0) -> (10,10) -> (10,0) -> (0,10) -> close
        let verbs = [0u8, 1, 1, 1, 5];
        let pts = [
            Point::new(0.0, 0.0),
            Point::new(10.0, 10.0),
            Point::new(10.0, 0.0),
            Point::new(0.0, 10.0),
        ];
        let cfg = TriangulateConfig {
            fill_type: FillType::Winding,
            path_bounds: Rect::new(0.0, 0.0, 10.0, 10.0),
            tolerance: 0.0,
            clip_bounds: Rect::new(0.0, 0.0, 10.0, 10.0),
            round_vertices_to_quarter_pixel: false,
            emit_coverage: false,
            preserve_collinear_vertices: true,
            collect_breadcrumb_triangles: true,
            is_aa: false,
        };
        let out = triangulate_path(&verbs, &pts, &[], &cfg);
        assert!(out.success);
        assert!(out.has_polys);
        // Two triangles (left & right halves of bowtie) -> 6 vertices = 12 floats
        assert_eq!(out.vertex_floats.len(), 12);
    }

    #[test]
    fn test_aa_triangulate_square() {
        let verbs = [0u8, 1, 1, 1, 5];
        let pts = [
            Point::new(10.0, 10.0),
            Point::new(50.0, 10.0),
            Point::new(50.0, 50.0),
            Point::new(10.0, 50.0),
        ];
        let cfg = TriangulateConfig {
            fill_type: FillType::Winding,
            path_bounds: Rect::new(10.0, 10.0, 50.0, 50.0),
            tolerance: 0.25,
            clip_bounds: Rect::new(0.0, 0.0, 100.0, 100.0),
            round_vertices_to_quarter_pixel: true,
            emit_coverage: true,
            preserve_collinear_vertices: false,
            collect_breadcrumb_triangles: false,
            is_aa: true,
        };
        let out = triangulate_path(&verbs, &pts, &[], &cfg);
        assert!(out.success);
        assert!(out.has_polys);
        // Emits (x, y, alpha) triples: inner 2 tris + 4 outer quads (8 tris) = 10 tris = 30 verts = 90 floats
        assert_eq!(out.vertex_floats.len() % 9, 0);
        assert!(out.vertex_floats.len() >= 90);
        // Check that both 0.0 (outer) and 1.0 (inner) coverage values exist
        let alphas: Vec<f32> = out.vertex_floats.iter().skip(2).step_by(3).copied().collect();
        assert!(alphas.iter().any(|&a| a == 0.0));
        assert!(alphas.iter().any(|&a| (a - 1.0).abs() < 1e-6));
    }

    #[test]
    fn test_aa_triangulate_thin_overlap() {
        // Very thin 0.5px tall bar triggers overlap collapse (complex path)
        let verbs = [0u8, 1, 1, 1, 5];
        let pts = [
            Point::new(10.0, 10.0),
            Point::new(50.0, 10.0),
            Point::new(50.0, 10.5),
            Point::new(10.0, 10.5),
        ];
        let cfg = TriangulateConfig {
            fill_type: FillType::Winding,
            path_bounds: Rect::new(10.0, 10.0, 50.0, 10.5),
            tolerance: 0.25,
            clip_bounds: Rect::new(0.0, 0.0, 100.0, 100.0),
            round_vertices_to_quarter_pixel: true,
            emit_coverage: true,
            preserve_collinear_vertices: false,
            collect_breadcrumb_triangles: false,
            is_aa: true,
        };
        let out = triangulate_path(&verbs, &pts, &[], &cfg);
        assert!(out.success);
        assert_eq!(out.vertex_floats.len() % 9, 0);
    }

    #[test]
    fn test_triangulate_curved_path_conic_quad_cubic() {
        let verbs = [0u8, 2, 3, 4, 5];
        let pts = [
            Point::new(0.0, 50.0),
            Point::new(0.0, 0.0),
            Point::new(50.0, 0.0),
            Point::new(100.0, 0.0),
            Point::new(100.0, 50.0),
            Point::new(100.0, 100.0),
            Point::new(0.0, 100.0),
            Point::new(0.0, 50.0),
        ];
        let conics = [0.70710678_f32];
        let cfg = TriangulateConfig {
            fill_type: FillType::EvenOdd,
            path_bounds: Rect::new(0.0, 0.0, 100.0, 100.0),
            tolerance: 0.25,
            clip_bounds: Rect::new(0.0, 0.0, 100.0, 100.0),
            round_vertices_to_quarter_pixel: false,
            emit_coverage: false,
            preserve_collinear_vertices: false,
            collect_breadcrumb_triangles: false,
            is_aa: false,
        };
        let out = triangulate_path(&verbs, &pts, &conics, &cfg);
        assert!(out.success);
        assert!(!out.is_linear);
        assert!(out.vertex_floats.len() >= 18 && out.vertex_floats.len() % 6 == 0);
    }

    #[test]
    fn test_compact_handle_and_struct_sizes() {
        use core::mem::size_of;
        assert_eq!(size_of::<VId>(), 4);
        assert_eq!(size_of::<Option<VId>>(), 4);
        assert_eq!(size_of::<EId>(), 4);
        assert_eq!(size_of::<Option<EId>>(), 4);
        assert_eq!(size_of::<MId>(), 4);
        assert_eq!(size_of::<Option<MId>>(), 4);
        assert_eq!(size_of::<PId>(), 4);
        assert_eq!(size_of::<Option<PId>>(), 4);
        assert_eq!(size_of::<SSVId>(), 4);
        assert_eq!(size_of::<Option<SSVId>>(), 4);
        assert_eq!(size_of::<SSEId>(), 4);
        assert_eq!(size_of::<Option<SSEId>>(), 4);
        assert_eq!(size_of::<EvId>(), 4);
        assert_eq!(size_of::<Option<EvId>>(), 4);

        assert_eq!(size_of::<Vertex>(), 48);
        assert_eq!(size_of::<Edge>(), 88);
        assert_eq!(size_of::<MonotonePoly>(), 24);
        assert_eq!(size_of::<Poly>(), 28);
        assert_eq!(size_of::<SSVertex>(), 12);
        assert_eq!(size_of::<SSEdge>(), 16);
        assert_eq!(size_of::<Event>(), 16);
        assert_eq!(size_of::<VertexList>(), 8);
        assert_eq!(size_of::<EdgeList>(), 8);
        assert_eq!(size_of::<HeapEvent>(), 8);
    }

    #[test]
    fn test_paged_vec_multi_chunk_and_lazy_initial_growth() {
        let mut slab: PagedVec<u64, VId> = PagedVec::new();
        assert_eq!(slab.len(), 0);
        assert_eq!(slab.chunk_count(), 0);

        // Small path stays small (lazy chunk 0).
        let mut ids = Vec::new();
        for i in 0..10u64 {
            ids.push(slab.push(i * 3 + 7));
        }
        assert_eq!(slab.len(), 10);
        assert_eq!(slab.chunk_count(), 1);
        assert_eq!(slab.chunk_capacities()[0], PAGED_INITIAL_CHUNK_CAP);

        // Grow past multiple chunks (> 10,000 elements).
        const TOTAL: usize = 12_345;
        for i in 10..TOTAL {
            ids.push(slab.push((i as u64) * 3 + 7));
        }
        assert_eq!(slab.len(), TOTAL);
        let expected_chunks = (TOTAL + PAGED_CHUNK_SIZE - 1) / PAGED_CHUNK_SIZE;
        assert_eq!(slab.chunk_count(), expected_chunks);

        // Every chunk must have capacity == PAGED_CHUNK_SIZE (never over-grown or doubled).
        for cap in slab.chunk_capacities() {
            assert_eq!(cap, PAGED_CHUNK_SIZE);
        }

        // Verify read & mutable write across all chunk boundaries.
        for (i, &id) in ids.iter().enumerate() {
            assert_eq!(slab[id], (i as u64) * 3 + 7);
            slab[id] ^= 0x55AA_55AA;
        }
        for (i, &id) in ids.iter().enumerate() {
            assert_eq!(slab[id], ((i as u64) * 3 + 7) ^ 0x55AA_55AA);
        }
    }

    #[test]
    fn test_triangulate_multi_chunk_polygon() {
        // 1,500-vertex convex polygon spans multiple PagedVec chunks for both vertices and edges.
        const N: usize = 1_500;
        let mut verbs = Vec::with_capacity(N + 1);
        let mut pts = Vec::with_capacity(N);
        verbs.push(0u8); // Move
        for i in 0..N {
            let angle = (i as f32) * (core::f32::consts::TAU / (N as f32));
            pts.push(Point::new(500.0 + 400.0 * angle.cos(), 500.0 + 400.0 * angle.sin()));
            if i > 0 {
                verbs.push(1u8); // Line
            }
        }
        verbs.push(5u8); // Close
        let cfg = TriangulateConfig {
            fill_type: FillType::Winding,
            path_bounds: Rect::new(100.0, 100.0, 900.0, 900.0),
            tolerance: 0.25,
            clip_bounds: Rect::new(0.0, 0.0, 1000.0, 1000.0),
            round_vertices_to_quarter_pixel: false,
            emit_coverage: false,
            preserve_collinear_vertices: false,
            collect_breadcrumb_triangles: false,
            is_aa: false,
        };
        let out = triangulate_path(&verbs, &pts, &[], &cfg);
        assert!(out.success);
        assert!(out.is_linear);
        assert!(out.has_polys);
        // N-gon -> (N - 2) triangles = 3 * (N - 2) vertices = 6 * (N - 2) floats
        assert_eq!(out.vertex_floats.len(), 6 * (N - 2));
    }
}
