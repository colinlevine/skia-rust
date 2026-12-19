//! Safe Rust port of `src/gpu/graphite/draw/DrawListLayer.cpp` and `DrawListTypes.h`.

use crate::types::{depth_stencil_flags, dst_usage, BarrierType};

/// Mirror of `skgpu::graphite::BoundsFlags`.
pub mod bounds_flags {
    pub const NONE: u32 = 0x0;
    pub const STENCIL: u32 = 0x1;
    pub const COLOR: u32 = 0x2;
    pub const MUST_BE_DISJOINT: u32 = 0x4;
}

/// Mirror of `skgpu::graphite::BoundsTestResult`.
pub mod bounds_test_result {
    pub const BLOCKED: u32 = 0x0;
    pub const ALLOWED_IN_LAYER: u32 = 0x1;
    pub const ALLOWED_BEFORE_LAYER: u32 = 0x2;
}

/// Mirror of `DrawListLayer::searchBackwards` search limit.
pub const MAX_LAYER_SEARCH_LIMIT: usize = 8;

/// Mirror of `BoundsBlock::kN`.
pub const BOUNDS_BLOCK_SLOTS: usize = 16;

/// Graphite `Rect` representation (`[left, top, -right, -bottom]`) matching `src/gpu/graphite/geom/Rect.h`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct GraphiteRect {
    pub l: f32,
    pub t: f32,
    pub neg_r: f32,
    pub neg_b: f32,
}

impl GraphiteRect {
    #[inline]
    pub const fn infinite_inverted() -> Self {
        Self {
            l: f32::INFINITY,
            t: f32::INFINITY,
            neg_r: f32::INFINITY,
            neg_b: f32::INFINITY,
        }
    }

    #[inline]
    pub const fn from_ltrb(l: f32, t: f32, r: f32, b: f32) -> Self {
        Self {
            l,
            t,
            neg_r: -r,
            neg_b: -b,
        }
    }

    #[inline]
    pub const fn complement(self) -> ComplementRect {
        ComplementRect {
            r: -self.neg_r,
            b: -self.neg_b,
            neg_l: -self.l,
            neg_t: -self.t,
        }
    }

    #[inline]
    pub fn intersects_complement(self, comp: ComplementRect) -> bool {
        self.l < comp.r && self.t < comp.b && self.neg_r < comp.neg_l && self.neg_b < comp.neg_t
    }

    #[inline]
    pub fn join(&mut self, other: Self) {
        self.l = if other.l < self.l { other.l } else { self.l };
        self.t = if other.t < self.t { other.t } else { self.t };
        self.neg_r = if other.neg_r < self.neg_r {
            other.neg_r
        } else {
            self.neg_r
        };
        self.neg_b = if other.neg_b < self.neg_b {
            other.neg_b
        } else {
            self.neg_b
        };
    }
}

/// Mirror of `skgpu::graphite::Rect::ComplementRect`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ComplementRect {
    pub r: f32,
    pub b: f32,
    pub neg_l: f32,
    pub neg_t: f32,
}

/// Mirror of `skgpu::graphite::BoundsBlock`.
#[derive(Clone, Debug)]
pub struct BoundsBlock {
    bounds: GraphiteRect,
    rects: [GraphiteRect; BOUNDS_BLOCK_SLOTS],
    join_index: usize,
}

impl Default for BoundsBlock {
    #[inline]
    fn default() -> Self {
        Self::new()
    }
}

impl BoundsBlock {
    #[inline]
    pub const fn new() -> Self {
        Self {
            bounds: GraphiteRect::infinite_inverted(),
            rects: [GraphiteRect::infinite_inverted(); BOUNDS_BLOCK_SLOTS],
            join_index: 0,
        }
    }

    #[inline]
    pub fn intersects(&self, test: ComplementRect) -> bool {
        if !self.bounds.intersects_complement(test) {
            return false;
        }
        let count = self.join_index.min(BOUNDS_BLOCK_SLOTS);
        for i in 0..count {
            if self.rects[i].intersects_complement(test) {
                return true;
            }
        }
        false
    }

    #[inline]
    pub fn add(&mut self, rect: GraphiteRect) {
        self.bounds.join(rect);
        let slot = self.join_index % BOUNDS_BLOCK_SLOTS;
        self.join_index += 1;
        self.rects[slot].join(rect);
    }
}

/// Mirror of `skgpu::graphite::LayerKey`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct LayerKey {
    pub pipeline_index: u32,
    pub texture_index: u32,
    pub uniform_index: u32,
    pub flags: u32,
}

impl LayerKey {
    #[inline]
    pub const fn performs_shading(self) -> bool {
        (self.flags & bounds_flags::COLOR) != 0
    }

    #[inline]
    pub const fn uses_stencil(self) -> bool {
        (self.flags & bounds_flags::STENCIL) != 0
    }

    #[inline]
    pub const fn is_depth_only(self) -> bool {
        self.flags == bounds_flags::NONE
    }

    #[inline]
    pub const fn is_simple_shading(self) -> bool {
        self.flags == bounds_flags::COLOR
    }

    #[inline]
    pub const fn is_equal(self, other: Self) -> bool {
        self.pipeline_index == other.pipeline_index
            && self.texture_index == other.texture_index
            && self.uniform_index == other.uniform_index
    }

    /// Exact port of `BindingList::isBetterMatch`.
    #[inline]
    pub const fn is_better_match(self, candidate: Self, existing: Option<Self>) -> bool {
        if self.pipeline_index != candidate.pipeline_index {
            return false;
        }
        let Some(existing) = existing else {
            return true;
        };
        let existing_tex = existing.texture_index == self.texture_index;
        let new_tex = candidate.texture_index == self.texture_index;
        if existing_tex != new_tex {
            return new_tex;
        }
        let existing_uni = existing.uniform_index == self.uniform_index;
        let new_uni = candidate.uniform_index == self.uniform_index;
        if existing_uni != new_uni {
            return new_uni;
        }
        true
    }
}

/// Masks computed at the start of `DrawListLayer::recordDraw`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct DrawLayerMasks {
    pub test_mask: u32,
    pub base_layer_mask: u32,
    pub depends_on_dst: bool,
    pub can_jump_to_early_layer: bool,
}

/// Exact port of mask computation in `DrawListLayer::recordDraw`.
#[inline]
pub const fn compute_draw_layer_masks(
    renderer_ds_flags: u32,
    paint_id_valid: bool,
    usage: u8,
    avoid_depth: bool,
    barrier_before_draws: BarrierType,
    num_render_steps: i32,
) -> DrawLayerMasks {
    let mut test_mask = bounds_flags::NONE;
    if (renderer_ds_flags & depth_stencil_flags::STENCIL) != 0 {
        test_mask |= bounds_flags::STENCIL;
    }
    let is_depth_only = !paint_id_valid;
    let depends_on_dst = (usage & dst_usage::DEPENDS_ON_DST) != 0 || avoid_depth;
    if depends_on_dst || is_depth_only {
        test_mask |= bounds_flags::COLOR;
    }

    let mut base_layer_mask = bounds_flags::NONE;
    if !matches!(barrier_before_draws, BarrierType::None) || num_render_steps > 1 {
        base_layer_mask |= bounds_flags::MUST_BE_DISJOINT;
    }

    let can_jump_to_early_layer =
        test_mask == bounds_flags::NONE && base_layer_mask == bounds_flags::NONE;

    DrawLayerMasks {
        test_mask,
        base_layer_mask,
        depends_on_dst,
        can_jump_to_early_layer,
    }
}

/// Exact port of per-step `layerMask` computation in `DrawListLayer::recordDraw`.
#[inline]
pub const fn compute_step_layer_mask(
    base_layer_mask: u32,
    step_ds_flags: u32,
    step_performs_shading: bool,
    paint_id_valid: bool,
) -> u32 {
    let mut layer_mask = base_layer_mask;
    if (step_ds_flags & depth_stencil_flags::STENCIL) != 0 {
        layer_mask |= bounds_flags::STENCIL;
    }
    if step_performs_shading && paint_id_valid {
        layer_mask |= bounds_flags::COLOR;
    }
    layer_mask
}

/// Maximum number of render steps in a Graphite `Renderer` (`Renderer::kMaxRenderSteps == 4`).
pub const MAX_RENDER_STEPS: usize = 4;

/// Composite result combining [`DrawLayerMasks`] with precomputed per-step layer masks for all
/// steps of a renderer in a single call.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct DrawLayerPrep {
    pub test_mask: u32,
    pub base_layer_mask: u32,
    pub depends_on_dst: bool,
    pub can_jump_to_early_layer: bool,
    pub step_layer_masks: [u32; MAX_RENDER_STEPS],
}

/// Computes `DrawLayerMasks` and all per-step layer masks in one shot.
#[inline]
#[allow(clippy::too_many_arguments)]
pub const fn prepare_draw_layer(
    renderer_ds_flags: u32,
    paint_id_valid: bool,
    usage: u8,
    avoid_depth: bool,
    barrier_before_draws: BarrierType,
    num_render_steps: i32,
    step_ds_flags: [u32; MAX_RENDER_STEPS],
    step_performs_shading_bits: u8,
) -> DrawLayerPrep {
    let m = compute_draw_layer_masks(
        renderer_ds_flags,
        paint_id_valid,
        usage,
        avoid_depth,
        barrier_before_draws,
        num_render_steps,
    );
    let mut step_layer_masks = [0u32; MAX_RENDER_STEPS];
    let mut i = 0usize;
    while i < MAX_RENDER_STEPS {
        if (i as i32) < num_render_steps {
            step_layer_masks[i] = compute_step_layer_mask(
                m.base_layer_mask,
                step_ds_flags[i],
                ((step_performs_shading_bits >> i) & 1) != 0,
                paint_id_valid,
            );
        }
        i += 1;
    }
    DrawLayerPrep {
        test_mask: m.test_mask,
        base_layer_mask: m.base_layer_mask,
        depends_on_dst: m.depends_on_dst,
        can_jump_to_early_layer: m.can_jump_to_early_layer,
        step_layer_masks,
    }
}

/// Pure-Rust implementation of `Layer::test`.
#[inline]
pub fn test_layer_bounds(
    color_bounds: &BoundsBlock,
    stencil_bounds: &BoundsBlock,
    draw_bounds: ComplementRect,
    test_mask: u32,
) -> u32 {
    let mut result = bounds_test_result::BLOCKED;
    if (test_mask & bounds_flags::COLOR) == 0 || !color_bounds.intersects(draw_bounds) {
        result |= bounds_test_result::ALLOWED_BEFORE_LAYER;
        if (test_mask & bounds_flags::STENCIL) == 0 || !stencil_bounds.intersects(draw_bounds) {
            result |= bounds_test_result::ALLOWED_IN_LAYER;
        }
    }
    result
}

/// Decision for where to insert a new `BindingList` inside `Layer::addNewBinding`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum BindingInsertPosition {
    FirstInEmptyLayer = 0,
    BeforeTarget = 1,
    TailOfLayer = 2,
    HeadOfLayer = 3,
}

/// Exact port of placement logic in `Layer::addNewBinding`.
#[inline]
pub const fn decide_binding_insert_position(
    layer_is_empty: bool,
    has_insert_before: bool,
    insert_before_performs_shading: bool,
    key_performs_shading: bool,
) -> BindingInsertPosition {
    if layer_is_empty {
        BindingInsertPosition::FirstInEmptyLayer
    } else if has_insert_before && key_performs_shading == insert_before_performs_shading {
        BindingInsertPosition::BeforeTarget
    } else if key_performs_shading {
        BindingInsertPosition::TailOfLayer
    } else {
        BindingInsertPosition::HeadOfLayer
    }
}

/// Self-contained safe Rust arena model of `DrawListLayer` for full algorithmic verification
/// (layers, binding lists, draws, backwards search, forward merge, and ordered traversal).
#[derive(Clone, Debug)]
pub struct LayerDrawEntry {
    pub draw_id: usize,
    pub bounds: GraphiteRect,
    pub uniform_index: u32,
}

#[derive(Clone, Debug)]
pub struct LayerBindingList {
    pub key: LayerKey,
    pub step_id: usize,
    pub draws: Vec<LayerDrawEntry>,
}

impl LayerBindingList {
    pub fn add_draw(&mut self, entry: LayerDrawEntry, back_to_front: bool) {
        if back_to_front {
            self.draws.push(entry);
        } else {
            self.draws.insert(0, entry);
        }
    }
}

#[derive(Clone, Debug)]
pub struct LayerNode {
    pub order: u16,
    pub color_bounds: BoundsBlock,
    pub stencil_bounds: BoundsBlock,
    pub bindings: Vec<LayerBindingList>,
}

impl LayerNode {
    pub fn new(order: u16) -> Self {
        Self {
            order,
            color_bounds: BoundsBlock::new(),
            stencil_bounds: BoundsBlock::new(),
            bindings: Vec::new(),
        }
    }

    pub fn test(&self, comp: ComplementRect, test_mask: u32) -> u32 {
        test_layer_bounds(&self.color_bounds, &self.stencil_bounds, comp, test_mask)
    }

    pub fn search_binding(&self, key: LayerKey, exclusive_end: Option<usize>) -> Option<usize> {
        let mut pipeline_match: Option<usize> = None;
        let end = exclusive_end.unwrap_or(self.bindings.len());
        for idx in (0..end).rev() {
            let list = &self.bindings[idx];
            if list.key.is_equal(key) {
                return Some(idx);
            } else if key.is_better_match(list.key, pipeline_match.map(|i| self.bindings[i].key)) {
                pipeline_match = Some(idx);
            } else if key.performs_shading() && !list.key.performs_shading() {
                break;
            }
        }
        pipeline_match
    }

    pub fn add_new_binding(
        &mut self,
        insert_before: Option<usize>,
        key: LayerKey,
        step_id: usize,
    ) -> usize {
        let pos = decide_binding_insert_position(
            self.bindings.is_empty(),
            insert_before.is_some(),
            insert_before.map_or(false, |i| self.bindings[i].key.performs_shading()),
            key.performs_shading(),
        );
        let new_list = LayerBindingList {
            key,
            step_id,
            draws: Vec::new(),
        };
        match pos {
            BindingInsertPosition::FirstInEmptyLayer | BindingInsertPosition::TailOfLayer => {
                self.bindings.push(new_list);
                self.bindings.len() - 1
            }
            BindingInsertPosition::BeforeTarget => {
                let idx = insert_before.unwrap();
                self.bindings.insert(idx, new_list);
                idx
            }
            BindingInsertPosition::HeadOfLayer => {
                self.bindings.insert(0, new_list);
                0
            }
        }
    }

    pub fn update_for_draw(&mut self, bounds: GraphiteRect, flags: u32) {
        if (flags & bounds_flags::COLOR) != 0 {
            self.color_bounds.add(bounds);
        }
        if (flags & bounds_flags::STENCIL) != 0 {
            self.stencil_bounds.add(bounds);
        }
    }
}

/// Complete safe Rust `DrawListLayer` engine matching `DrawListLayer::searchBackwards` and
/// `DrawListLayer::findOrCreateBindingInLayer`.
#[derive(Clone, Debug)]
pub struct DrawListLayerEngine {
    pub layers: Vec<LayerNode>,
    pub order_counter: u16,
}

impl Default for DrawListLayerEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl DrawListLayerEngine {
    pub fn new() -> Self {
        Self {
            layers: Vec::new(),
            order_counter: 1, // CompressedPaintersOrder::First() == 1
        }
    }

    pub fn reset(&mut self) {
        self.layers.clear();
        self.order_counter = 1;
    }

    /// Exact port of `DrawListLayer::searchBackwards`.
    /// Returns `(layer_index, binding_index)`.
    pub fn search_backwards(
        &mut self,
        step_id: usize,
        key: LayerKey,
        test_mask: u32,
        draw_bounds: GraphiteRect,
        stop_order: u16,
    ) -> (usize, usize) {
        let comp = draw_bounds.complement();
        let mut target_layer: Option<usize> = None;

        if !self.layers.is_empty() {
            let mut idx = self.layers.len() - 1;
            for _ in 0..MAX_LAYER_SEARCH_LIMIT {
                let result = self.layers[idx].test(comp, test_mask);
                if (result & bounds_test_result::ALLOWED_IN_LAYER) != 0 {
                    target_layer = Some(idx);
                }
                if (result & bounds_test_result::ALLOWED_BEFORE_LAYER) == 0
                    || self.layers[idx].order == stop_order
                    || idx == 0
                {
                    break;
                }
                idx -= 1;
            }
        }

        let mut target_match: Option<usize> = None;
        let mut forward_merge: Option<usize> = None;

        if let Some(layer_idx) = target_layer {
            target_match = self.layers[layer_idx].search_binding(key, None);
        } else if key.is_simple_shading() && !self.layers.is_empty() {
            let tail_idx = self.layers.len() - 1;
            if let Some(m) = self.layers[tail_idx].search_binding(key, None) {
                if self.layers[tail_idx].bindings[m].key.is_equal(key) {
                    if self.layers[tail_idx].bindings.len() == 1 {
                        target_layer = Some(tail_idx);
                        target_match = Some(m);
                    } else {
                        forward_merge = Some(m);
                    }
                }
            }
        }

        let layer_idx = match target_layer {
            Some(idx) => idx,
            None => {
                self.order_counter = self.order_counter.wrapping_add(1);
                let mut new_layer = LayerNode::new(self.order_counter);
                if let Some(fm_idx) = forward_merge {
                    let tail_idx = self.layers.len() - 1;
                    let transferred = self.layers[tail_idx].bindings.remove(fm_idx);
                    for d in &transferred.draws {
                        new_layer.color_bounds.add(d.bounds);
                    }
                    new_layer.bindings.insert(0, transferred);
                    target_match = Some(0);
                }
                self.layers.push(new_layer);
                self.layers.len() - 1
            }
        };

        let binding_idx = match target_match {
            Some(m) if self.layers[layer_idx].bindings[m].key.is_equal(key) => m,
            other => self.layers[layer_idx].add_new_binding(other, key, step_id),
        };

        (layer_idx, binding_idx)
    }

    /// Exact port of `DrawListLayer::findOrCreateBindingInLayer`.
    pub fn find_or_create_binding_in_layer(
        &mut self,
        layer_idx: usize,
        mut parent: Option<usize>,
        step_id: usize,
        key: LayerKey,
    ) -> usize {
        if let Some(m) = self.layers[layer_idx].search_binding(key, parent) {
            if self.layers[layer_idx].bindings[m].key.is_equal(key) {
                return m;
            }
            parent = Some(m);
        }
        self.layers[layer_idx].add_new_binding(parent, key, step_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounds_block_exact_and_cyclic() {
        let mut bb = BoundsBlock::new();
        let r1 = GraphiteRect::from_ltrb(0.0, 0.0, 10.0, 10.0);
        let r2 = GraphiteRect::from_ltrb(20.0, 20.0, 30.0, 30.0);
        bb.add(r1);
        bb.add(r2);

        assert!(bb.intersects(GraphiteRect::from_ltrb(5.0, 5.0, 15.0, 15.0).complement()));
        // Touching edge is disjoint (strict <)
        assert!(!bb.intersects(GraphiteRect::from_ltrb(10.0, 0.0, 20.0, 10.0).complement()));
        // Gap between r1 and r2
        assert!(!bb.intersects(GraphiteRect::from_ltrb(11.0, 11.0, 19.0, 19.0).complement()));
    }

    #[test]
    fn draw_layer_masks_and_step_masks() {
        let opaque = compute_draw_layer_masks(
            depth_stencil_flags::NONE,
            true,
            dst_usage::NONE,
            false,
            BarrierType::None,
            1,
        );
        assert!(opaque.can_jump_to_early_layer);
        assert!(!opaque.depends_on_dst);
        assert_eq!(opaque.test_mask, bounds_flags::NONE);

        let blended = compute_draw_layer_masks(
            depth_stencil_flags::STENCIL,
            true,
            dst_usage::DEPENDS_ON_DST,
            false,
            BarrierType::None,
            2,
        );
        assert!(!blended.can_jump_to_early_layer);
        assert!(blended.depends_on_dst);
        assert_eq!(blended.test_mask, bounds_flags::STENCIL | bounds_flags::COLOR);
        assert_eq!(blended.base_layer_mask, bounds_flags::MUST_BE_DISJOINT);

        let step_mask =
            compute_step_layer_mask(blended.base_layer_mask, depth_stencil_flags::STENCIL, false, true);
        assert_eq!(step_mask, bounds_flags::MUST_BE_DISJOINT | bounds_flags::STENCIL);

        let prep = prepare_draw_layer(
            depth_stencil_flags::STENCIL,
            true,
            dst_usage::DEPENDS_ON_DST,
            false,
            BarrierType::None,
            2,
            [depth_stencil_flags::STENCIL, 0, 0, 0],
            0b10,
        );
        assert_eq!(prep.test_mask, blended.test_mask);
        assert_eq!(prep.base_layer_mask, blended.base_layer_mask);
        assert_eq!(prep.depends_on_dst, blended.depends_on_dst);
        assert_eq!(prep.can_jump_to_early_layer, blended.can_jump_to_early_layer);
        assert_eq!(prep.step_layer_masks[0], bounds_flags::MUST_BE_DISJOINT | bounds_flags::STENCIL);
        assert_eq!(prep.step_layer_masks[1], bounds_flags::MUST_BE_DISJOINT | bounds_flags::COLOR);
        assert_eq!(prep.step_layer_masks[2], 0);
    }

    #[test]
    fn engine_batches_disjoint_and_forward_merges_overlapping() {
        let mut engine = DrawListLayerEngine::new();
        let key_a = LayerKey {
            pipeline_index: 1,
            texture_index: 0,
            uniform_index: 0,
            flags: bounds_flags::COLOR,
        };
        let key_b = LayerKey {
            pipeline_index: 2,
            texture_index: 0,
            uniform_index: 0,
            flags: bounds_flags::COLOR,
        };

        // Draw 1 (key A) at [0,0,10,10]
        let (l1, b1) = engine.search_backwards(
            0,
            key_a,
            bounds_flags::COLOR,
            GraphiteRect::from_ltrb(0.0, 0.0, 10.0, 10.0),
            0,
        );
        engine.layers[l1].bindings[b1].add_draw(
            LayerDrawEntry {
                draw_id: 1,
                bounds: GraphiteRect::from_ltrb(0.0, 0.0, 10.0, 10.0),
                uniform_index: 0,
            },
            true,
        );
        engine.layers[l1].update_for_draw(GraphiteRect::from_ltrb(0.0, 0.0, 10.0, 10.0), bounds_flags::COLOR);

        // Draw 2 (key B) disjoint at [20,0,30,10] -> same layer!
        let (l2, b2) = engine.search_backwards(
            1,
            key_b,
            bounds_flags::COLOR,
            GraphiteRect::from_ltrb(20.0, 0.0, 30.0, 10.0),
            0,
        );
        assert_eq!(l2, l1);
        engine.layers[l2].bindings[b2].add_draw(
            LayerDrawEntry {
                draw_id: 2,
                bounds: GraphiteRect::from_ltrb(20.0, 0.0, 30.0, 10.0),
                uniform_index: 0,
            },
            true,
        );
        engine.layers[l2].update_for_draw(GraphiteRect::from_ltrb(20.0, 0.0, 30.0, 10.0), bounds_flags::COLOR);

        // Draw 3 (key A) overlapping [5,0,25,10] -> forward-merges key_a binding list into a new layer!
        let (l3, b3) = engine.search_backwards(
            0,
            key_a,
            bounds_flags::COLOR,
            GraphiteRect::from_ltrb(5.0, 0.0, 25.0, 10.0),
            0,
        );
        assert_eq!(l3, 1);
        assert_eq!(b3, 0);
        assert_eq!(engine.layers.len(), 2);
        // Layer 0 now only has key_b; layer 1 has key_a with draw 1 already transferred
        assert_eq!(engine.layers[0].bindings.len(), 1);
        assert_eq!(engine.layers[0].bindings[0].key, key_b);
        assert_eq!(engine.layers[1].bindings[0].key, key_a);
        assert_eq!(engine.layers[1].bindings[0].draws.len(), 1);
    }
}
