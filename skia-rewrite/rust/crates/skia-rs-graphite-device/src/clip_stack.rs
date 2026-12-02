//! Safe Rust port of algorithmic logic from `ClipStack.cpp` and `ClipAtlasManager.cpp`.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};

use skia_rs_geometry::{IPoint, IRect, Rect, V4};
use skia_rs_graphite_geom::rect::GraphiteRect;
use skia_rs_graphite_geom::transform::{Transform, TransformType};

use crate::{grect_area, grect_round_out, irect_contains};

/// Reserved generation IDs matching `ClipStack.cpp`.
pub const INVALID_GEN_ID: u32 = 0;
pub const EMPTY_GEN_ID: u32 = 1;
pub const WIDE_OPEN_GEN_ID: u32 = 2;
const FIRST_UNRESERVED_GEN_ID: u32 = 3;

/// Default pixel tolerance matching `Shape::kDefaultPixelTolerance` (`1e-3f`).
pub const DEFAULT_PIXEL_TOLERANCE: f32 = 1e-3;

static NEXT_CLIP_GEN_ID: AtomicU32 = AtomicU32::new(FIRST_UNRESERVED_GEN_ID);

/// Generates the next unreserved clip generation ID (`ClipStack.cpp::next_gen_id`).
pub fn next_clip_gen_id() -> u32 {
    loop {
        let id = NEXT_CLIP_GEN_ID.fetch_add(1, Ordering::Relaxed);
        if id >= FIRST_UNRESERVED_GEN_ID {
            return id;
        }
    }
}

/// Matches `SkClipOp`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ClipOp {
    Difference = 0,
    Intersect = 1,
}

impl ClipOp {
    #[inline]
    pub const fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::Difference),
            1 => Some(Self::Intersect),
            _ => None,
        }
    }
}

/// Matches `ClipStack::ClipState`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ClipState {
    Empty = 0,
    WideOpen = 1,
    DeviceRect = 2,
    DeviceRRect = 3,
    Complex = 4,
}

/// Matches `ClipStack::SimplifyResult`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SimplifyResult {
    Empty = 0,
    AOnly = 1,
    BOnly = 2,
    Both = 3,
}

/// Matches `ClipStack::DrawInfluence` (same discriminants as `SimplifyResult`).
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum DrawInfluence {
    ClipsOutDraw = 0,
    ReplacesDraw = 1,
    None = 2,
    ComplexInteraction = 3,
}

/// Matches `EdgeAAQuad::Flags` bitmask (`kNone=0, kLeft=1, kTop=2, kRight=4, kBottom=8, kAll=15`).
pub const EDGE_AA_NONE: u8 = 0;
pub const EDGE_AA_LEFT: u8 = 1 << 0;
pub const EDGE_AA_TOP: u8 = 1 << 1;
pub const EDGE_AA_RIGHT: u8 = 1 << 2;
pub const EDGE_AA_BOTTOM: u8 = 1 << 3;
pub const EDGE_AA_ALL: u8 = EDGE_AA_LEFT | EDGE_AA_TOP | EDGE_AA_RIGHT | EDGE_AA_BOTTOM;

/// Matches `SkRRectPriv::IsRelativelyCircular(rx, ry, tol)`.
#[inline]
pub fn is_relatively_circular(rx: f32, ry: f32, tol: f32) -> bool {
    (rx <= tol && ry <= tol) || (rx - ry).abs() <= tol * rx.max(ry)
}

/// Exact port of `SkRectPriv::Subtract(const SkRect& a, const SkRect& b, SkRect* out)`.
/// Returns `(is_exact, out_rect)`.
pub fn sk_rect_subtract(a: Rect, b: Rect) -> (bool, Rect) {
    if a.is_empty() || b.is_empty() || !Rect::intersects(a, b) {
        return (true, a);
    }
    let a_area = (a.right - a.left) * (a.bottom - a.top);
    let mut best = Rect::make_empty();
    let mut best_area = 0.0f32;
    let mut count = 0u32;

    let candidates = [
        Rect::from_ltrb(a.left, a.top, b.left.min(a.right), a.bottom),
        Rect::from_ltrb(b.right.max(a.left), a.top, a.right, a.bottom),
        Rect::from_ltrb(a.left, a.top, a.right, b.top.min(a.bottom)),
        Rect::from_ltrb(a.left, b.bottom.max(a.top), a.right, a.bottom),
    ];

    for c in candidates {
        if !c.is_empty() {
            let area = (c.right - c.left) * (c.bottom - c.top);
            if area > best_area {
                best = c;
                best_area = area;
            }
            count += 1;
        }
    }

    if count == 0 {
        (true, Rect::make_empty())
    } else if count == 1 {
        (true, best)
    } else {
        let _ = a_area;
        (false, best)
    }
}

/// Exact port of `ClipStack.cpp::subtract(const Rect& a, const Rect& b, bool exact)`.
pub fn subtract_rect(a: GraphiteRect, b: GraphiteRect, exact: bool) -> GraphiteRect {
    let (is_exact, diff) = sk_rect_subtract(a.as_sk_rect(), b.as_sk_rect());
    if is_exact || !exact {
        GraphiteRect::from_sk_rect(diff)
    } else {
        a
    }
}

/// Exact port of `ClipStack.cpp::snap_scissor(const Rect& a, const Rect& deviceBounds)`.
pub fn snap_scissor(a: GraphiteRect, device_bounds: GraphiteRect) -> GraphiteRect {
    const RES: f32 = 4.0;
    let snapped = a.make_outset(RES - 1.0, RES - 1.0);
    let scaled = grect_round_out(GraphiteRect {
        vals: [
            snapped.vals[0] * (1.0 / RES),
            snapped.vals[1] * (1.0 / RES),
            snapped.vals[2] * (1.0 / RES),
            snapped.vals[3] * (1.0 / RES),
        ],
    });
    let rescaled = GraphiteRect {
        vals: [
            scaled.vals[0] * RES,
            scaled.vals[1] * RES,
            scaled.vals[2] * RES,
            scaled.vals[3] * RES,
        ],
    };
    rescaled.make_intersect(device_bounds)
}

/// Exact port of `ClipStack.cpp::clipped_edges(const Rect& shape, const Rect& other)`.
#[inline]
pub fn clipped_edges(shape: GraphiteRect, other: GraphiteRect) -> u8 {
    let mut flags = EDGE_AA_NONE;
    if other.vals[0] >= shape.vals[0] {
        flags |= EDGE_AA_LEFT;
    }
    if other.vals[1] >= shape.vals[1] {
        flags |= EDGE_AA_TOP;
    }
    if other.vals[2] >= shape.vals[2] {
        flags |= EDGE_AA_RIGHT;
    }
    if other.vals[3] >= shape.vals[3] {
        flags |= EDGE_AA_BOTTOM;
    }
    flags
}

/// Exact port of `ClipStack.cpp::oriented_bbox_intersection`.
pub fn oriented_bbox_intersection(
    a: GraphiteRect,
    a_xform: &Transform,
    b: GraphiteRect,
    b_xform: &Transform,
) -> bool {
    debug_assert!(
        a_xform.typ != TransformType::Perspective && b_xform.typ != TransformType::Perspective
    );
    let quad_a: [V4; 4] = a_xform.map_rect_points(a);
    let quad_b: [V4; 4] = b_xform.map_rect_points(b);

    let am = &a_xform.m;
    let bm = &b_xform.m;
    let axes_x = [-am.rc(1, 0), -am.rc(1, 1), -bm.rc(1, 0), -bm.rc(1, 1)];
    let axes_y = [am.rc(0, 0), am.rc(0, 1), bm.rc(0, 0), bm.rc(0, 1)];

    for axis in 0..4 {
        let ax = axes_x[axis];
        let ay = axes_y[axis];

        let mut min_a = f32::INFINITY;
        let mut max_a = f32::NEG_INFINITY;
        let mut min_b = f32::INFINITY;
        let mut max_b = f32::NEG_INFINITY;

        for corner in 0..4 {
            let pa = quad_a[corner].x * ax + quad_a[corner].y * ay;
            if pa < min_a {
                min_a = pa;
            }
            if pa > max_a {
                max_a = pa;
            }
            let pb = quad_b[corner].x * ax + quad_b[corner].y * ay;
            if pb < min_b {
                min_b = pb;
            }
            if pb > max_b {
                max_b = pb;
            }
        }

        if !(min_b <= max_a && min_a <= max_b) {
            return false;
        }
    }
    true
}

/// Exact port of `ClipStack::Simplify` state transition table.
#[inline]
pub fn simplify_clip_pair<FA, FB, FI>(
    op_a: ClipOp,
    op_b: ClipOp,
    a_intersects_b: FI,
    a_contains_b: FA,
    b_contains_a: FB,
) -> SimplifyResult
where
    FI: FnOnce() -> bool,
    FA: FnOnce() -> bool,
    FB: FnOnce() -> bool,
{
    match (op_a, op_b) {
        (ClipOp::Intersect, ClipOp::Intersect) => {
            if !a_intersects_b() {
                SimplifyResult::Empty
            } else if b_contains_a() {
                SimplifyResult::AOnly
            } else if a_contains_b() {
                SimplifyResult::BOnly
            } else {
                SimplifyResult::Both
            }
        }
        (ClipOp::Intersect, ClipOp::Difference) => {
            if !a_intersects_b() {
                SimplifyResult::AOnly
            } else if b_contains_a() {
                SimplifyResult::Empty
            } else {
                SimplifyResult::Both
            }
        }
        (ClipOp::Difference, ClipOp::Intersect) => {
            if !a_intersects_b() {
                SimplifyResult::BOnly
            } else if a_contains_b() {
                SimplifyResult::Empty
            } else {
                SimplifyResult::Both
            }
        }
        (ClipOp::Difference, ClipOp::Difference) => {
            if a_contains_b() {
                SimplifyResult::AOnly
            } else if b_contains_a() {
                SimplifyResult::BOnly
            } else {
                SimplifyResult::Both
            }
        }
    }
}

/// Converts a `SimplifyResult` to `DrawInfluence` (`ClipStack::SimplifyForDraw`).
#[inline]
pub const fn simplify_result_to_draw_influence(res: SimplifyResult) -> DrawInfluence {
    match res {
        SimplifyResult::Empty => DrawInfluence::ClipsOutDraw,
        SimplifyResult::AOnly => DrawInfluence::ReplacesDraw,
        SimplifyResult::BOnly => DrawInfluence::None,
        SimplifyResult::Both => DrawInfluence::ComplexInteraction,
    }
}

/// Output matching `skgpu::graphite::AnalyticClip`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct AnalyticClipParams {
    pub rect: Rect,
    pub radii: [f32; 4],
    pub xform: [f32; 4],
    pub inverted: bool,
}

/// Exact port of `ClipStack.cpp::can_apply_analytic_clip`.
/// `radii_xy` contains `[(rx, ry); 4]` for UL, UR, LR, LL corners when `is_rrect` is true.
pub fn can_apply_analytic_clip(
    is_rect: bool,
    is_rrect: bool,
    inverted: bool,
    shape_rect: Rect,
    radii_xy: [[f32; 2]; 4],
    local_to_device: &Transform,
) -> Option<AnalyticClipParams> {
    if (local_to_device.typ as u8) > (TransformType::Affine as u8) {
        return None;
    }

    let dev_to_local = &local_to_device.inv_m;
    let mut xform = [
        dev_to_local.rc(0, 0),
        dev_to_local.rc(1, 0),
        dev_to_local.rc(0, 1),
        dev_to_local.rc(1, 1),
    ];
    let l2d = &local_to_device.m;
    let tx = xform[0] * l2d.rc(0, 3) + xform[2] * l2d.rc(1, 3);
    let ty = xform[1] * l2d.rc(0, 3) + xform[3] * l2d.rc(1, 3);

    if is_rect {
        return Some(AnalyticClipParams {
            rect: Rect::from_ltrb(
                shape_rect.left + tx,
                shape_rect.top + ty,
                shape_rect.right + tx,
                shape_rect.bottom + ty,
            ),
            radii: [0.0; 4],
            xform,
            inverted,
        });
    }

    if !is_rrect {
        return None;
    }

    let bounds = GraphiteRect::from_sk_rect(shape_rect);
    let tolerance = local_to_device.local_aa_radius(bounds) * DEFAULT_PIXEL_TOLERANCE;

    let mut scale_y_axis: Option<f32> = None;
    let mut radii = [0.0f32; 4];
    for i in 0..4 {
        let rx = radii_xy[i][0];
        let ry = radii_xy[i][1];
        let corner_scale = if is_relatively_circular(rx, ry, tolerance) {
            1.0f32
        } else {
            rx / ry
        };

        if rx < tolerance || ry < tolerance {
            radii[i] = 0.0f32;
        } else if let Some(existing) = scale_y_axis {
            if (corner_scale - existing).abs() > tolerance {
                return None;
            }
            radii[i] = rx;
        } else {
            scale_y_axis = Some(corner_scale);
            radii[i] = rx;
        }
    }

    let mut rect = Rect::from_ltrb(
        shape_rect.left + tx,
        shape_rect.top + ty,
        shape_rect.right + tx,
        shape_rect.bottom + ty,
    );
    if let Some(s) = scale_y_axis {
        if (s - 1.0f32).abs() > tolerance {
            rect.top *= s;
            rect.bottom *= s;
            xform[1] *= s;
            xform[3] *= s;
        }
    }

    Some(AnalyticClipParams {
        rect,
        radii,
        xform,
        inverted,
    })
}

/// Computes `ClipStack::RawElement::drawClip` scissor and drawBounds.
/// Returns `Some((scissor, draw_bounds))` or `None` if empty.
pub fn compute_clip_element_draw_bounds(
    op: ClipOp,
    usage_bounds: GraphiteRect,
    outer_bounds: GraphiteRect,
    device_bounds: GraphiteRect,
) -> Option<(GraphiteRect, GraphiteRect)> {
    let snapped_outer = snap_scissor(outer_bounds, device_bounds);
    let mut scissor = usage_bounds.make_intersect(snapped_outer);
    if 0.5f32 * grect_area(snapped_outer) < grect_area(scissor) {
        scissor = snapped_outer;
    }
    let draw_bounds = if op == ClipOp::Intersect {
        scissor
    } else {
        outer_bounds.make_intersect(scissor)
    };
    if draw_bounds.is_empty_negative_or_nan() {
        None
    } else {
        Some((scissor, draw_bounds))
    }
}

/// Computes `ClipStack::conservativeBounds` from SaveRecord state.
pub fn compute_conservative_clip_bounds(
    state: ClipState,
    op: ClipOp,
    outer_bounds: GraphiteRect,
    inner_bounds: GraphiteRect,
    device_bounds: GraphiteRect,
) -> GraphiteRect {
    match state {
        ClipState::Empty => GraphiteRect::infinite_inverted(),
        ClipState::WideOpen => device_bounds,
        _ => {
            if op == ClipOp::Difference {
                subtract_rect(device_bounds, inner_bounds, true)
            } else {
                outer_bounds
            }
        }
    }
}

// ============================================================================
// ClipAtlasManager helpers (`ClipAtlasManager.cpp`)
// ============================================================================

pub const CLIP_ATLAS_WIDTH: i32 = 2048;
pub const CLIP_ATLAS_HEIGHT: i32 = 2048;
pub const CLIP_ATLAS_ENTRY_PADDING: i32 = 1;

/// Exact port of `initial_alpha_for_elements` in `ClipAtlasManager.cpp`.
#[inline]
pub const fn clip_atlas_initial_alpha(first_op: ClipOp) -> u8 {
    match first_op {
        ClipOp::Intersect => 0x00,
        ClipOp::Difference => 0xFF,
    }
}

/// Exact port of per-element `(alpha, invert)` selection in `render_elements`
/// (`ClipAtlasManager.cpp`, lines 65-83).
#[inline]
pub const fn clip_atlas_element_draw_params(op: ClipOp, is_first: bool) -> (u8, bool) {
    match op {
        ClipOp::Intersect => {
            if is_first {
                (0xFF, false)
            } else {
                (0x00, true)
            }
        }
        ClipOp::Difference => (0x00, false),
    }
}

/// Computes `outPos` when reusing an existing cached clip mask whose `entry_bounds` contains
/// `key_bounds` (`ClipAtlasManager::DrawAtlasMgr::findOrCreateEntry`).
#[inline]
pub const fn clip_atlas_subset_pos(
    locator_top_left: IPoint,
    entry_bounds: IRect,
    key_bounds: IRect,
) -> IPoint {
    IPoint {
        x: locator_top_left.x + CLIP_ATLAS_ENTRY_PADDING + (key_bounds.left - entry_bounds.left),
        y: locator_top_left.y + CLIP_ATLAS_ENTRY_PADDING + (key_bounds.top - entry_bounds.top),
    }
}

/// Pure-Rust model of `ClipAtlasManager::DrawAtlasMgr`'s multi-bounds mask cache + per-plot
/// eviction list with exact entry-count invariant tracking.
#[derive(Clone, Debug)]
pub struct SafeClipMaskEntry<L> {
    pub bounds: IRect,
    pub locator: L,
}

#[derive(Clone, Debug)]
pub struct SafeClipMaskCache<K: Eq + std::hash::Hash + Clone, L: Copy> {
    map: HashMap<K, Vec<SafeClipMaskEntry<L>>>,
    plot_lists: Vec<Vec<(K, IRect)>>,
    hash_entry_count: usize,
    list_entry_count: usize,
}

impl<K: Eq + std::hash::Hash + Clone, L: Copy> SafeClipMaskCache<K, L> {
    pub fn new(num_plot_lists: usize) -> Self {
        Self {
            map: HashMap::new(),
            plot_lists: vec![Vec::new(); num_plot_lists],
            hash_entry_count: 0,
            list_entry_count: 0,
        }
    }

    /// Finds the first cached entry whose `bounds` contains `key_bounds`.
    pub fn find_containing(&self, key: &K, key_bounds: IRect) -> Option<(IRect, L)> {
        let entries = self.map.get(key)?;
        for entry in entries {
            if irect_contains(entry.bounds, key_bounds) {
                return Some((entry.bounds, entry.locator));
            }
        }
        None
    }

    /// Inserts a new entry at the tail of `key`'s list and registers it on `plot_list_index`.
    pub fn insert(&mut self, key: K, key_bounds: IRect, locator: L, plot_list_index: usize) {
        self.map
            .entry(key.clone())
            .or_default()
            .push(SafeClipMaskEntry {
                bounds: key_bounds,
                locator,
            });
        self.hash_entry_count += 1;
        self.plot_lists[plot_list_index].push((key, key_bounds));
        self.list_entry_count += 1;
        debug_assert_eq!(self.hash_entry_count, self.list_entry_count);
    }

    /// Evicts all entries belonging to `plot_list_index`.
    pub fn evict_plot(&mut self, plot_list_index: usize) {
        let items = std::mem::take(&mut self.plot_lists[plot_list_index]);
        for (key, bounds) in items {
            if let Some(vec) = self.map.get_mut(&key) {
                if let Some(pos) = vec.iter().position(|e| e.bounds == bounds) {
                    vec.remove(pos);
                    self.hash_entry_count -= 1;
                }
                if vec.is_empty() {
                    self.map.remove(&key);
                }
            }
            self.list_entry_count -= 1;
            debug_assert_eq!(self.hash_entry_count, self.list_entry_count);
        }
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    #[inline]
    pub fn entry_count(&self) -> usize {
        self.hash_entry_count
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ipoint;
    use skia_rs_geometry::M44;

    #[test]
    fn clip_gen_id_skips_reserved() {
        let id = next_clip_gen_id();
        assert!(id >= FIRST_UNRESERVED_GEN_ID);
    }

    #[test]
    fn snap_scissor_and_subtract() {
        let dev = GraphiteRect::wh(100.0, 100.0);
        // Outsets by 3 -> [-3, -3, 13, 13], /4 -> [-0.75, -0.75, 3.25, 3.25],
        // roundOut -> [-1, -1, 4, 4], *4 -> [-4, -4, 16, 16], intersect dev -> [0, 0, 16, 16]
        let s = snap_scissor(GraphiteRect::new(0.0, 0.0, 10.0, 10.0), dev);
        assert_eq!(s.ltrb(), [0.0, 0.0, 16.0, 16.0]);

        let a = GraphiteRect::new(0.0, 0.0, 100.0, 100.0);
        let b = GraphiteRect::new(0.0, 0.0, 40.0, 100.0);
        let diff = subtract_rect(a, b, true);
        assert_eq!(diff.ltrb(), [40.0, 0.0, 100.0, 100.0]);
    }

    #[test]
    fn oriented_bbox_separation() {
        let r1 = GraphiteRect::new(0.0, 0.0, 10.0, 10.0);
        let mut m2 = M44::identity();
        m2.pre_translate(20.0, 0.0, 0.0);
        let t1 = Transform::identity();
        let t2 = Transform::from_m44(m2);
        assert!(!oriented_bbox_intersection(r1, &t1, r1, &t2));

        let mut m3 = M44::identity();
        m3.pre_translate(5.0, 5.0, 0.0);
        let t3 = Transform::from_m44(m3);
        assert!(oriented_bbox_intersection(r1, &t1, r1, &t3));
    }

    #[test]
    fn analytic_clip_rect_and_elliptical_uniform_rrect() {
        let id = Transform::identity();
        let r_clip = can_apply_analytic_clip(
            true,
            false,
            false,
            Rect::from_ltrb(10.0, 20.0, 50.0, 60.0),
            [[0.0; 2]; 4],
            &id,
        )
        .unwrap();
        assert_eq!(r_clip.rect, Rect::from_ltrb(10.0, 20.0, 50.0, 60.0));
        assert_eq!(r_clip.radii, [0.0; 4]);

        // RRect with uniform elliptical ratio rx=8, ry=4 -> s = 2.0
        let rr_clip = can_apply_analytic_clip(
            false,
            true,
            true,
            Rect::from_ltrb(0.0, 10.0, 100.0, 50.0),
            [[8.0, 4.0]; 4],
            &id,
        )
        .unwrap();
        assert_eq!(rr_clip.radii, [8.0; 4]);
        assert_eq!(rr_clip.rect, Rect::from_ltrb(0.0, 20.0, 100.0, 100.0));
        assert_eq!(rr_clip.xform, [1.0, 0.0, 0.0, 2.0]);
        assert!(rr_clip.inverted);

        // RRect with incompatible corner ratios -> None
        let bad = can_apply_analytic_clip(
            false,
            true,
            false,
            Rect::from_ltrb(0.0, 0.0, 100.0, 100.0),
            [[8.0, 4.0], [4.0, 8.0], [8.0, 4.0], [8.0, 4.0]],
            &id,
        );
        assert!(bad.is_none());
    }

    #[test]
    fn clip_atlas_cache_subset_lookup_and_evict() {
        assert_eq!(clip_atlas_initial_alpha(ClipOp::Intersect), 0x00);
        assert_eq!(clip_atlas_initial_alpha(ClipOp::Difference), 0xFF);
        assert_eq!(clip_atlas_element_draw_params(ClipOp::Intersect, true), (0xFF, false));
        assert_eq!(clip_atlas_element_draw_params(ClipOp::Intersect, false), (0x00, true));
        assert_eq!(clip_atlas_element_draw_params(ClipOp::Difference, true), (0x00, false));

        let mut cache = SafeClipMaskCache::new(4);
        cache.insert(42u32, IRect::from_ltrb(0, 0, 100, 100), (1u32, 2u32), 0);
        let hit = cache.find_containing(&42, IRect::from_ltrb(10, 20, 50, 60));
        assert_eq!(hit, Some((IRect::from_ltrb(0, 0, 100, 100), (1, 2))));
        let pos = clip_atlas_subset_pos(
            ipoint(50, 60),
            IRect::from_ltrb(0, 0, 100, 100),
            IRect::from_ltrb(10, 20, 50, 60),
        );
        assert_eq!(pos, ipoint(61, 81));

        cache.evict_plot(0);
        assert!(cache.is_empty());
        assert_eq!(cache.entry_count(), 0);
    }
}
