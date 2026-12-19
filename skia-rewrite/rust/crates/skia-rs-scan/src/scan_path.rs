#![forbid(unsafe_code)]

//! Safe Rust port of `src/core/SkScan_Path.cpp`.

use crate::blitter::Blitter;
use crate::edge::{CubicEdgeState, EdgeBase, EdgeType, QuadEdgeState};
use crate::edge_builder::{combine_vertical_basic, drive_edge_builder, is_vertical_basic, Combine, EdgeSink};
use crate::fixed::{fixed_round_to_int, sk_tqsort_copy, SkFixed, SK_MAX_S32, SK_MIN_S32};
use core::cell::RefCell;
use skia_rs_geometry::{IRect, Point, Rect};
use skia_rs_path::{FillType, PathRaw};

const NONE: u32 = u32::MAX;
const HEAD_IDX: u32 = 0;
const TAIL_IDX: u32 = 1;

const EDGE_HEAD_Y: i32 = SK_MIN_S32;
const EDGE_TAIL_Y: i32 = SK_MAX_S32;
const RUN_TYPE_SENTINEL: i32 = 0x7FFF_FFFF;

/// Compact 32-byte (power-of-2 stride) active edge node storing hot `EdgeBase` fields inline
/// with zero enum-tag branching during edge walking. Rare curve continuation states live in
/// side `quads` / `cubics` vectors indexed by `curve_idx`.
#[derive(Copy, Clone, Default)]
struct CompactEdgeNode {
    base: EdgeBase,
    prev: u32,
    next: u32,
    curve_idx: u32,
}

const _: () = assert!(core::mem::size_of::<CompactEdgeNode>() == 32);

#[inline(always)]
const fn pack_edge_key(first_y: i32, x: SkFixed) -> u64 {
    ((((first_y as u32) ^ 0x8000_0000) as u64) << 32) | (((x as u32) ^ 0x8000_0000) as u64)
}

struct EdgeArena {
    nodes: Vec<CompactEdgeNode>,
    quads: Vec<QuadEdgeState>,
    cubics: Vec<CubicEdgeState>,
    sort_keys: Vec<(u64, u32)>,
}

impl EdgeArena {
    fn new() -> Self {
        Self {
            nodes: Vec::with_capacity(64),
            quads: Vec::new(),
            cubics: Vec::new(),
            sort_keys: Vec::new(),
        }
    }

    #[inline]
    fn reset(&mut self, est_edges: usize) {
        self.nodes.clear();
        self.quads.clear();
        self.cubics.clear();
        self.sort_keys.clear();

        let needed = est_edges.saturating_add(2);
        if self.nodes.capacity() < needed {
            self.nodes.reserve(needed);
        }

        let mut head_base = EdgeBase::default();
        head_base.first_y = EDGE_HEAD_Y;
        head_base.x = SK_MIN_S32;
        self.nodes.push(CompactEdgeNode {
            base: head_base,
            prev: NONE,
            next: TAIL_IDX,
            curve_idx: 0,
        });

        let mut tail_base = EdgeBase::default();
        tail_base.first_y = EDGE_TAIL_Y;
        tail_base.x = SK_MAX_S32;
        self.nodes.push(CompactEdgeNode {
            base: tail_base,
            prev: HEAD_IDX,
            next: NONE,
            curve_idx: 0,
        });
    }

    #[inline]
    fn edge_count(&self) -> usize {
        self.nodes.len() - 2
    }

    fn sort_and_link(&mut self) {
        let count = self.edge_count();
        debug_assert!(count > 0);

        const STACK_MAX: usize = 64;
        if count <= STACK_MAX {
            let mut stack_keys = [(0u64, 0u32); STACK_MAX];
            for (i, slot) in stack_keys[..count].iter_mut().enumerate() {
                let idx = 2 + i;
                let base = &self.nodes[idx].base;
                *slot = (pack_edge_key(base.first_y, base.x), idx as u32);
            }
            let keys = &mut stack_keys[..count];
            sk_tqsort_copy(keys, &|a, b| a.0 < b.0);
            Self::link_from_keys(&mut self.nodes, keys);
        } else {
            self.sort_keys.clear();
            self.sort_keys.reserve(count);
            for i in 0..count {
                let idx = 2 + i;
                let base = &self.nodes[idx].base;
                self.sort_keys
                    .push((pack_edge_key(base.first_y, base.x), idx as u32));
            }
            sk_tqsort_copy(&mut self.sort_keys, &|a, b| a.0 < b.0);
            Self::link_from_keys(&mut self.nodes, &self.sort_keys);
        }
    }

    #[inline]
    fn link_from_keys(nodes: &mut [CompactEdgeNode], keys: &[(u64, u32)]) {
        let count = keys.len();
        let first_idx = keys[0].1;
        let last_idx = keys[count - 1].1;
        nodes[HEAD_IDX as usize].next = first_idx;
        nodes[TAIL_IDX as usize].prev = last_idx;
        for i in 0..count {
            let idx = keys[i].1;
            let prev = if i == 0 { HEAD_IDX } else { keys[i - 1].1 };
            let next = if i + 1 == count {
                TAIL_IDX
            } else {
                keys[i + 1].1
            };
            let node = &mut nodes[idx as usize];
            node.prev = prev;
            node.next = next;
        }
    }
}

std::thread_local! {
    static EDGE_ARENA_POOL: RefCell<Option<EdgeArena>> = const { RefCell::new(None) };
}

struct PooledArena(Option<EdgeArena>);

impl PooledArena {
    #[inline]
    fn take() -> Self {
        let arena = EDGE_ARENA_POOL
            .try_with(|cell| cell.borrow_mut().take())
            .ok()
            .flatten()
            .unwrap_or_else(EdgeArena::new);
        Self(Some(arena))
    }

    #[inline]
    fn get_mut(&mut self) -> &mut EdgeArena {
        self.0.as_mut().unwrap()
    }
}

const EDGE_ARENA_MAX_NODES: usize = 1024;
const EDGE_ARENA_MAX_QUADS: usize = 512;
const EDGE_ARENA_MAX_CUBICS: usize = 512;
const EDGE_ARENA_MAX_SORT_KEYS: usize = 1024;

impl Drop for PooledArena {
    fn drop(&mut self) {
        if let Some(mut arena) = self.0.take() {
            let _ = EDGE_ARENA_POOL.try_with(|cell| {
                if let Ok(mut slot) = cell.try_borrow_mut() {
                    if slot.is_none() {
                        if arena.nodes.capacity() > EDGE_ARENA_MAX_NODES {
                            arena.nodes = Vec::new();
                        }
                        if arena.quads.capacity() > EDGE_ARENA_MAX_QUADS {
                            arena.quads = Vec::new();
                        }
                        if arena.cubics.capacity() > EDGE_ARENA_MAX_CUBICS {
                            arena.cubics = Vec::new();
                        }
                        if arena.sort_keys.capacity() > EDGE_ARENA_MAX_SORT_KEYS {
                            arena.sort_keys = Vec::new();
                        }
                        *slot = Some(arena);
                    }
                }
            });
        }
    }
}

struct CompactEdgeSink<'a> {
    arena: &'a mut EdgeArena,
    can_cull_to_the_right: bool,
}

impl EdgeSink for CompactEdgeSink<'_> {
    #[inline]
    fn add_line(&mut self, pts: &[Point; 2]) {
        let mut edge = EdgeBase::default();
        if edge.set_line(pts[0], pts[1], None) {
            if is_vertical_basic(&edge) && self.arena.nodes.len() > 2 {
                let last = &mut self.arena.nodes.last_mut().unwrap().base;
                match combine_vertical_basic(&edge, last, self.can_cull_to_the_right) {
                    Combine::Total => {
                        self.arena.nodes.pop();
                        return;
                    }
                    Combine::Partial => return,
                    Combine::No => {}
                }
            }
            self.arena.nodes.push(CompactEdgeNode {
                base: edge,
                prev: 0,
                next: 0,
                curve_idx: 0,
            });
        }
    }

    #[inline]
    fn add_quad(&mut self, pts: &[Point; 3]) {
        let mut edge = QuadEdgeState::default();
        if edge.set_quadratic(pts) {
            let curve_idx = self.arena.quads.len() as u32;
            let base = edge.base;
            self.arena.quads.push(edge);
            self.arena.nodes.push(CompactEdgeNode {
                base,
                prev: 0,
                next: 0,
                curve_idx,
            });
        }
    }

    #[inline]
    fn add_cubic(&mut self, pts: &[Point; 4]) {
        let mut edge = CubicEdgeState::default();
        if edge.set_cubic(pts) {
            let curve_idx = self.arena.cubics.len() as u32;
            let base = edge.base;
            self.arena.cubics.push(edge);
            self.arena.nodes.push(CompactEdgeNode {
                base,
                prev: 0,
                next: 0,
                curve_idx,
            });
        }
    }
}

#[inline(always)]
fn remove_edge(nodes: &mut [CompactEdgeNode], idx: u32) {
    let prev = nodes[idx as usize].prev;
    let next = nodes[idx as usize].next;
    nodes[prev as usize].next = next;
    nodes[next as usize].prev = prev;
}

#[inline(always)]
fn insert_edge_after(nodes: &mut [CompactEdgeNode], idx: u32, after_me: u32) {
    let after_next = nodes[after_me as usize].next;
    let node = &mut nodes[idx as usize];
    node.prev = after_me;
    node.next = after_next;
    nodes[after_next as usize].prev = idx;
    nodes[after_me as usize].next = idx;
}

#[inline]
fn backward_insert_start(nodes: &[CompactEdgeNode], mut prev: u32, x: SkFixed) -> u32 {
    loop {
        let n = &nodes[prev as usize];
        if n.prev == NONE || n.base.x <= x {
            return prev;
        }
        prev = n.prev;
    }
}

#[inline]
fn backward_insert_edge_based_on_x(nodes: &mut [CompactEdgeNode], idx: u32) {
    let cur = &nodes[idx as usize];
    let x = cur.base.x;
    let mut prev = cur.prev;
    loop {
        let p = &nodes[prev as usize];
        if p.prev == NONE || p.base.x <= x {
            break;
        }
        prev = p.prev;
    }
    if nodes[prev as usize].next != idx {
        remove_edge(nodes, idx);
        insert_edge_after(nodes, idx, prev);
    }
}

#[inline]
fn insert_new_edges(nodes: &mut [CompactEdgeNode], mut new_edge: u32, curr_y: i32) {
    let first = &nodes[new_edge as usize];
    let prev = first.prev;
    let first_x = first.base.x;
    if nodes[prev as usize].base.x <= first_x {
        return;
    }
    let mut start = backward_insert_start(nodes, prev, first_x);
    loop {
        let cur = &nodes[new_edge as usize];
        let next = cur.next;
        let new_x = cur.base.x;
        let mut need_move = true;
        loop {
            let after = nodes[start as usize].next;
            if after == new_edge {
                need_move = false;
                break;
            }
            if nodes[after as usize].base.x >= new_x {
                break;
            }
            start = after;
        }
        if need_move {
            remove_edge(nodes, new_edge);
            insert_edge_after(nodes, new_edge, start);
        }
        start = new_edge;
        new_edge = next;
        if nodes[new_edge as usize].base.first_y != curr_y {
            break;
        }
    }
}

#[inline]
fn advance_curve_segment(
    node: &mut CompactEdgeNode,
    quads: &mut [QuadEdgeState],
    cubics: &mut [CubicEdgeState],
) -> bool {
    match EdgeType::from_i8(node.base.edge_type) {
        EdgeType::Quad => {
            let q = &mut quads[node.curve_idx as usize];
            if q.next_segment() {
                node.base = q.base;
                true
            } else {
                false
            }
        }
        EdgeType::Cubic => {
            let c = &mut cubics[node.curve_idx as usize];
            if c.next_segment() {
                node.base = c.base;
                true
            } else {
                false
            }
        }
        EdgeType::Line => false,
    }
}

/// Helper matching `InverseBlitter` in `SkScan_Path.cpp`.
struct InverseState {
    first_x: i32,
    last_x: i32,
    prev_x: i32,
}

impl InverseState {
    #[inline]
    fn new(clip: IRect) -> Self {
        Self {
            first_x: clip.left,
            last_x: clip.right,
            prev_x: clip.left,
        }
    }

    #[inline(always)]
    fn pre(&mut self) {
        self.prev_x = self.first_x;
    }

    #[inline(always)]
    fn post<B: Blitter + ?Sized>(&mut self, blitter: &mut B, y: i32) {
        let inv_width = self.last_x - self.prev_x;
        if inv_width > 0 {
            blitter.blit_h(self.prev_x, y, inv_width);
        }
    }

    #[inline(always)]
    fn blit_h<B: Blitter + ?Sized>(&mut self, blitter: &mut B, x: i32, y: i32, width: i32) {
        let inv_width = x - self.prev_x;
        if inv_width > 0 {
            blitter.blit_h(self.prev_x, y, inv_width);
        }
        self.prev_x = x + width;
    }
}

fn walk_edges<const IS_INVERSE: bool, B: Blitter + ?Sized>(
    nodes: &mut [CompactEdgeNode],
    quads: &mut [QuadEdgeState],
    cubics: &mut [CubicEdgeState],
    fill_type: FillType,
    blitter: &mut B,
    start_y: i32,
    stop_y: i32,
    clip_rect: IRect,
) {
    let mut curr_y = start_y;
    let winding_mask: i32 = if fill_type.is_even_odd() { 1 } else { -1 };
    let right_clip = clip_rect.right;
    let mut inv = InverseState::new(clip_rect);

    loop {
        let mut w = 0i32;
        let mut left = 0i32;
        let mut curr_e = nodes[HEAD_IDX as usize].next;
        let mut prev_x = nodes[HEAD_IDX as usize].base.x;

        if IS_INVERSE {
            inv.pre();
        }

        loop {
            let cur_node = nodes[curr_e as usize];
            if cur_node.base.first_y > curr_y {
                break;
            }
            let x = fixed_round_to_int(cur_node.base.x);

            if (w & winding_mask) == 0 {
                left = x;
            }

            w += cur_node.base.winding as i32;

            if (w & winding_mask) == 0 {
                let width = x - left;
                debug_assert!(width >= 0);
                if width > 0 {
                    if IS_INVERSE {
                        inv.blit_h(blitter, left, curr_y, width);
                    } else {
                        blitter.blit_h(left, curr_y, width);
                    }
                }
            }

            let next = cur_node.next;
            if cur_node.base.last_y == curr_y {
                let advanced = if cur_node.base.segment_count != 0 {
                    advance_curve_segment(&mut nodes[curr_e as usize], quads, cubics)
                } else {
                    false
                };
                if advanced {
                    let new_x = nodes[curr_e as usize].base.x;
                    if new_x < prev_x {
                        backward_insert_edge_based_on_x(nodes, curr_e);
                    } else {
                        prev_x = new_x;
                    }
                } else {
                    remove_edge(nodes, curr_e);
                }
            } else {
                let new_x = cur_node.base.x.wrapping_add(cur_node.base.dx_dy);
                nodes[curr_e as usize].base.x = new_x;
                if new_x < prev_x {
                    backward_insert_edge_based_on_x(nodes, curr_e);
                } else {
                    prev_x = new_x;
                }
            }
            curr_e = next;
        }

        if (w & winding_mask) != 0 {
            let width = right_clip - left;
            if width > 0 {
                if IS_INVERSE {
                    inv.blit_h(blitter, left, curr_y, width);
                } else {
                    blitter.blit_h(left, curr_y, width);
                }
            }
        }

        if IS_INVERSE {
            inv.post(blitter, curr_y);
        }

        curr_y += 1;
        if curr_y >= stop_y {
            break;
        }
        if nodes[curr_e as usize].base.first_y == curr_y {
            insert_new_edges(nodes, curr_e, curr_y);
        }
    }
}

#[inline]
fn update_edge(
    node: &mut CompactEdgeNode,
    quads: &mut [QuadEdgeState],
    cubics: &mut [CubicEdgeState],
    last_y: i32,
) -> bool {
    debug_assert!(node.base.last_y >= last_y);
    if last_y != node.base.last_y {
        return true;
    }
    if node.base.segment_count == 0 {
        return false;
    }
    advance_curve_segment(node, quads, cubics)
}

fn walk_simple_edges<B: Blitter + ?Sized>(
    nodes: &mut [CompactEdgeNode],
    quads: &mut [QuadEdgeState],
    cubics: &mut [CubicEdgeState],
    blitter: &mut B,
    start_y: i32,
    stop_y: i32,
) {
    let mut left_e = nodes[HEAD_IDX as usize].next;
    let mut rite_e = nodes[left_e as usize].next;
    let mut curr_e = nodes[rite_e as usize].next;

    let mut local_top = nodes[left_e as usize]
        .base
        .first_y
        .max(nodes[rite_e as usize].base.first_y);
    if local_top < start_y {
        return;
    }

    while local_top < stop_y {
        let lb = nodes[left_e as usize].base;
        let rb = nodes[rite_e as usize].base;
        let local_bot = lb.last_y.min(rb.last_y).min(stop_y - 1);
        if local_top > local_bot {
            return;
        }

        let mut left = lb.x;
        let d_left = lb.dx_dy;
        let mut rite = rb.x;
        let d_rite = rb.dx_dy;
        let mut count = local_bot - local_top;
        if count < 0 {
            return;
        }

        if d_left == 0 && d_rite == 0 {
            let mut l = fixed_round_to_int(left);
            let mut r = fixed_round_to_int(rite);
            if l > r {
                core::mem::swap(&mut l, &mut r);
            }
            if l < r {
                blitter.blit_rect(l, local_top, r - l, count + 1);
            }
            local_top = local_bot + 1;
        } else {
            loop {
                let mut l = fixed_round_to_int(left);
                let mut r = fixed_round_to_int(rite);
                if l > r {
                    core::mem::swap(&mut l, &mut r);
                }
                if l < r {
                    blitter.blit_h(l, local_top, r - l);
                }
                left = left.wrapping_add(d_left);
                rite = rite.wrapping_add(d_rite);
                local_top += 1;
                count -= 1;
                if count < 0 {
                    break;
                }
            }
        }

        nodes[left_e as usize].base.x = left;
        nodes[rite_e as usize].base.x = rite;

        if !update_edge(&mut nodes[left_e as usize], quads, cubics, local_bot) {
            if nodes[curr_e as usize].base.first_y >= stop_y {
                return;
            }
            left_e = curr_e;
            curr_e = nodes[curr_e as usize].next;
            if nodes[left_e as usize].base.first_y != local_top {
                return;
            }
        }
        if !update_edge(&mut nodes[rite_e as usize], quads, cubics, local_bot) {
            if nodes[curr_e as usize].base.first_y >= stop_y {
                return;
            }
            rite_e = curr_e;
            curr_e = nodes[curr_e as usize].next;
            if nodes[rite_e as usize].base.first_y != local_top {
                return;
            }
        }
    }
}

/// Safe Rust complex-region clip blitter with an O(1) monotonic Y scanline cursor.
///
/// Mirrors `SkRgnClipBlitter::{blitH, blitRect}` bit-for-bit without crossing FFI or
/// restarting `findScanline(y)` from the top of the region on every scanline.
pub struct RegionClipBlitter<'a, B: Blitter + ?Sized> {
    inner: &'a mut B,
    bounds: IRect,
    runs: &'a [i32],
    cur_top: i32,
    cur_bottom: i32,
    cur_next_idx: usize,
    cur_pairs: &'a [i32],
}

impl<'a, B: Blitter + ?Sized> RegionClipBlitter<'a, B> {
    #[inline]
    pub fn new(inner: &'a mut B, bounds: IRect, runs: &'a [i32]) -> Self {
        Self {
            inner,
            bounds,
            runs,
            cur_top: i32::MAX,
            cur_bottom: i32::MIN,
            cur_next_idx: 1,
            cur_pairs: &[],
        }
    }

    #[cold]
    #[inline(never)]
    fn seek_scanline(&mut self, y: i32) {
        let (mut idx, mut top) = if y >= self.cur_bottom && self.cur_top <= self.cur_bottom {
            (self.cur_next_idx, self.cur_bottom)
        } else {
            let Some(&first_top) = self.runs.first() else {
                self.cur_top = i32::MIN;
                self.cur_bottom = i32::MAX;
                self.cur_pairs = &[];
                return;
            };
            (1usize, first_top)
        };

        while let Some(&[bot, intervals_i32, ..]) = self.runs.get(idx..) {
            if bot == RUN_TYPE_SENTINEL {
                break;
            }
            let pair_start = idx + 2;
            let pair_end = pair_start + (intervals_i32 as usize) * 2;
            if y < bot {
                self.cur_top = top;
                self.cur_bottom = bot;
                self.cur_next_idx = pair_end + 1;
                self.cur_pairs = self.runs.get(pair_start..pair_end).unwrap_or(&[]);
                return;
            }
            top = bot;
            idx = pair_end + 1;
        }
        self.cur_top = y;
        self.cur_bottom = i32::MAX;
        self.cur_pairs = &[];
    }
}

impl<B: Blitter + ?Sized> Blitter for RegionClipBlitter<'_, B> {
    #[inline(always)]
    fn blit_h(&mut self, x: i32, y: i32, width: i32) {
        if width <= 0 {
            return;
        }
        let left = x;
        let right = x.wrapping_add(width);
        if y < self.bounds.top
            || y >= self.bounds.bottom
            || right <= self.bounds.left
            || left >= self.bounds.right
        {
            return;
        }
        if y < self.cur_top || y >= self.cur_bottom {
            self.seek_scanline(y);
        }
        for pair in self.cur_pairs.chunks_exact(2) {
            let rl = pair[0];
            if rl >= right {
                break;
            }
            let rr = pair[1];
            if rr <= left {
                continue;
            }
            let cl = left.max(rl);
            let cr = right.min(rr);
            self.inner.blit_h(cl, y, cr - cl);
        }
    }

    fn blit_rect(&mut self, x: i32, y: i32, width: i32, height: i32) {
        if width <= 0 || height <= 0 {
            return;
        }
        let q_left = x;
        let q_top = y;
        let q_right = x.wrapping_add(width);
        let q_bottom = y.wrapping_add(height);
        if q_top >= self.bounds.bottom
            || q_bottom <= self.bounds.top
            || q_left >= self.bounds.right
            || q_right <= self.bounds.left
        {
            return;
        }
        let Some(&mut_top) = self.runs.first() else {
            return;
        };
        let mut top = mut_top;
        let mut idx = 1usize;
        while let Some(&[bot, intervals_i32, ..]) = self.runs.get(idx..) {
            if bot == RUN_TYPE_SENTINEL || top >= q_bottom {
                break;
            }
            let pair_start = idx + 2;
            let pair_end = pair_start + (intervals_i32 as usize) * 2;
            if bot > q_top && intervals_i32 > 0 {
                if let Some(pairs) = self.runs.get(pair_start..pair_end) {
                    let ct = top.max(q_top);
                    let cb = bot.min(q_bottom);
                    let ch = cb - ct;
                    for pair in pairs.chunks_exact(2) {
                        let rl = pair[0];
                        if rl >= q_right {
                            break;
                        }
                        let rr = pair[1];
                        if rr <= q_left {
                            continue;
                        }
                        let cl = q_left.max(rl);
                        let cr = q_right.min(rr);
                        self.inner.blit_rect(cl, ct, cr - cl, ch);
                    }
                }
            }
            top = bot;
            idx = pair_end + 1;
        }
    }

    fn blit_anti_h(&mut self, x: i32, y: i32, antialias: &mut [u8], runs: &mut [i16]) {
        self.inner.blit_anti_h(x, y, antialias, runs);
    }

    fn blit_mask_a8(&mut self, image: &[u8], bounds: IRect, row_bytes: u32, clip: IRect) {
        self.inner.blit_mask_a8(image, bounds, row_bytes, clip);
    }

    fn blit_fat_anti_rect(&mut self, rect: Rect) {
        self.inner.blit_fat_anti_rect(rect);
    }
}

/// Matches `sk_fill_path` in `SkScan_Path.cpp`.
pub fn fill_path_clipped<B: Blitter + ?Sized>(
    raw: &PathRaw<'_>,
    clip_rect: IRect,
    blitter: &mut B,
    mut start_y: i32,
    mut stop_y: i32,
    path_contained_in_clip: bool,
) {
    let mut pooled = PooledArena::take();
    let arena = pooled.get_mut();
    arena.reset(raw.verbs.len().max(8));

    let can_cull_to_the_right = !raw.convexity.is_convex();
    let ok = {
        let mut sink = CompactEdgeSink {
            arena,
            can_cull_to_the_right,
        };
        drive_edge_builder(
            raw,
            if path_contained_in_clip {
                None
            } else {
                Some(clip_rect)
            },
            can_cull_to_the_right,
            &mut sink,
        )
    };

    let count = if ok { arena.edge_count() } else { 0 };
    if count == 0 {
        if raw.fill_type.is_inverse() {
            let mut rect = clip_rect;
            if rect.top < start_y {
                rect.top = start_y;
            }
            if rect.bottom > stop_y {
                rect.bottom = stop_y;
            }
            if !rect.is_empty() {
                blitter.blit_rect(rect.left, rect.top, rect.width(), rect.height());
            }
        }
        return;
    }

    arena.sort_and_link();

    if !path_contained_in_clip && start_y < clip_rect.top {
        start_y = clip_rect.top;
    }
    if !path_contained_in_clip && stop_y > clip_rect.bottom {
        stop_y = clip_rect.bottom;
    }

    let is_inverse = raw.fill_type.is_inverse();
    if raw.convexity.is_convex() && !is_inverse && count >= 2 {
        walk_simple_edges(
            &mut arena.nodes,
            &mut arena.quads,
            &mut arena.cubics,
            blitter,
            start_y,
            stop_y,
        );
    } else if is_inverse {
        walk_edges::<true, B>(
            &mut arena.nodes,
            &mut arena.quads,
            &mut arena.cubics,
            raw.fill_type,
            blitter,
            start_y,
            stop_y,
            clip_rect,
        );
    } else {
        walk_edges::<false, B>(
            &mut arena.nodes,
            &mut arena.quads,
            &mut arena.cubics,
            raw.fill_type,
            blitter,
            start_y,
            stop_y,
            clip_rect,
        );
    }
}

/// Complex-region-clipped variant of `fill_path_clipped`.
/// Runs region span clipping directly inside safe Rust with a monotonic Y cursor,
/// eliminating per-scanline FFI bounces into `SkRgnClipBlitter` / `SkRegion::Spanerator`.
pub fn fill_path_rgn_clipped<B: Blitter + ?Sized>(
    raw: &PathRaw<'_>,
    clip_bounds: IRect,
    clip_runs: &[i32],
    blitter: &mut B,
    start_y: i32,
    stop_y: i32,
) {
    if clip_runs.len() < 7 {
        return;
    }
    let mut rgn_blitter = RegionClipBlitter::new(blitter, clip_bounds, clip_runs);
    fill_path_clipped(raw, clip_bounds, &mut rgn_blitter, start_y, stop_y, false);
}

/// Matches `sk_fill_triangle` in `SkScan_Path.cpp` (stack-only, zero heap allocations).
pub fn fill_triangle_clipped<B: Blitter + ?Sized>(
    pts: &[Point; 3],
    clip_rect: Option<IRect>,
    blitter: &mut B,
    ir: IRect,
) {
    let mut nodes = [CompactEdgeNode::default(); 5];
    nodes[HEAD_IDX as usize].base.first_y = EDGE_HEAD_Y;
    nodes[HEAD_IDX as usize].base.x = SK_MIN_S32;
    nodes[HEAD_IDX as usize].prev = NONE;

    nodes[TAIL_IDX as usize].base.first_y = EDGE_TAIL_Y;
    nodes[TAIL_IDX as usize].base.x = SK_MAX_S32;
    nodes[TAIL_IDX as usize].next = NONE;

    let mut count = 0usize;
    let pairs = [(pts[0], pts[1]), (pts[1], pts[2]), (pts[2], pts[0])];
    for (p0, p1) in pairs {
        let mut e = EdgeBase::default();
        if e.set_line(p0, p1, clip_rect) {
            nodes[2 + count].base = e;
            count += 1;
        }
    }
    if count < 2 {
        return;
    }

    let mut keys = [(0u64, 0u32); 3];
    for i in 0..count {
        let idx = 2 + i;
        let b = &nodes[idx].base;
        keys[i] = (pack_edge_key(b.first_y, b.x), idx as u32);
    }
    sk_tqsort_copy(&mut keys[..count], &|a, b| a.0 < b.0);
    EdgeArena::link_from_keys(&mut nodes, &keys[..count]);

    let mut stop_y = ir.bottom;
    if let Some(cr) = clip_rect {
        if stop_y > cr.bottom {
            stop_y = cr.bottom;
        }
    }
    let mut start_y = ir.top;
    if let Some(cr) = clip_rect {
        if start_y < cr.top {
            start_y = cr.top;
        }
    }
    walk_simple_edges(&mut nodes, &mut [], &mut [], blitter, start_y, stop_y);
}

#[cfg(test)]
mod pool_tests {
    use super::*;

    #[test]
    fn pooled_arena_trims_oversized_vecs_and_retains_normal() {
        {
            let mut pooled = PooledArena::take();
            let arena = pooled.get_mut();
            arena.nodes.reserve(EDGE_ARENA_MAX_NODES + 1);
            arena.quads.reserve(EDGE_ARENA_MAX_QUADS + 1);
            arena.cubics.reserve(EDGE_ARENA_MAX_CUBICS + 1);
            arena.sort_keys.reserve(EDGE_ARENA_MAX_SORT_KEYS + 1);
        }
        {
            let mut pooled = PooledArena::take();
            let arena = pooled.get_mut();
            assert_eq!(arena.nodes.capacity(), 0);
            assert_eq!(arena.quads.capacity(), 0);
            assert_eq!(arena.cubics.capacity(), 0);
            assert_eq!(arena.sort_keys.capacity(), 0);

            arena.nodes.reserve_exact(128);
            arena.quads.reserve_exact(64);
            arena.cubics.reserve_exact(64);
            arena.sort_keys.reserve_exact(128);
        }
        {
            let mut pooled = PooledArena::take();
            let arena = pooled.get_mut();
            assert!(arena.nodes.capacity() >= 128 && arena.nodes.capacity() <= EDGE_ARENA_MAX_NODES);
            assert!(arena.quads.capacity() >= 64 && arena.quads.capacity() <= EDGE_ARENA_MAX_QUADS);
            assert!(arena.cubics.capacity() >= 64 && arena.cubics.capacity() <= EDGE_ARENA_MAX_CUBICS);
            assert!(
                arena.sort_keys.capacity() >= 128
                    && arena.sort_keys.capacity() <= EDGE_ARENA_MAX_SORT_KEYS
            );
        }
    }
}
