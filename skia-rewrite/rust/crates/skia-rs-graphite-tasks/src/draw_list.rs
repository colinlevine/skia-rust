//! Safe Rust port of `src/gpu/graphite/draw/DrawList.cpp` and `src/gpu/graphite/draw/DrawPass.cpp`.

use crate::types::{next_size_pow2, BarrierType};

/// Sentinel index for invalid/absent entries in `GraphicsPipelineCache`, `UniformDataCache`,
/// and `TextureDataCache` (matches `PipelineDataCache::kInvalidIndex = ~0u` / `1 << 29` etc.).
pub const INVALID_PIPELINE_INDEX: u32 = u32::MAX;
pub const INVALID_UNIFORM_INDEX: u32 = u32::MAX;
pub const INVALID_TEXTURE_INDEX: u32 = u32::MAX;

/// Bitfield layout constants matching `DrawList::SortKey`.
pub mod sort_key_fields {
    pub const COLOR_DEPTH_ORDER_BITS: u64 = 16;
    pub const COLOR_DEPTH_ORDER_OFFSET: u64 = 48;
    pub const COLOR_DEPTH_ORDER_MASK: u64 = (1u64 << COLOR_DEPTH_ORDER_BITS) - 1;

    pub const STENCIL_INDEX_BITS: u64 = 16;
    pub const STENCIL_INDEX_OFFSET: u64 = 32;
    pub const STENCIL_INDEX_MASK: u64 = (1u64 << STENCIL_INDEX_BITS) - 1;

    pub const RENDER_STEP_BITS: u64 = 2;
    pub const RENDER_STEP_OFFSET: u64 = 30;
    pub const RENDER_STEP_MASK: u64 = (1u64 << RENDER_STEP_BITS) - 1;

    pub const PIPELINE_BITS: u64 = 30;
    pub const PIPELINE_OFFSET: u64 = 0;
    pub const PIPELINE_MASK: u64 = (1u64 << PIPELINE_BITS) - 1;

    pub const UNIFORM_BITS: u64 = 34;
    pub const UNIFORM_OFFSET: u64 = 30;
    pub const UNIFORM_MASK: u64 = (1u64 << UNIFORM_BITS) - 1;

    pub const TEXTURE_BINDINGS_BITS: u64 = 30;
    pub const TEXTURE_BINDINGS_OFFSET: u64 = 0;
    pub const TEXTURE_BINDINGS_MASK: u64 = (1u64 << TEXTURE_BINDINGS_BITS) - 1;
}

/// Exact binary-compatible mirror of `DrawList::SortKey` (`24` bytes on 64-bit).
#[repr(C)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct SortKey {
    pub pipeline_key: u64,
    pub uniform_key: u64,
    pub draw_payload: usize,
}

impl SortKey {
    #[inline]
    pub const fn new(
        paint_order_bits: u16,
        stencil_index_bits: u16,
        render_step: u32,
        pipeline_index: u32,
        uniform_index: u32,
        texture_binding_index: u32,
        draw_payload: usize,
    ) -> Self {
        use sort_key_fields::*;
        let pipeline_key = (((paint_order_bits as u64) & COLOR_DEPTH_ORDER_MASK)
            << COLOR_DEPTH_ORDER_OFFSET)
            | (((stencil_index_bits as u64) & STENCIL_INDEX_MASK) << STENCIL_INDEX_OFFSET)
            | (((render_step as u64) & RENDER_STEP_MASK) << RENDER_STEP_OFFSET)
            | (((pipeline_index as u64) & PIPELINE_MASK) << PIPELINE_OFFSET);
        let uniform_key = (((uniform_index as u64) & UNIFORM_MASK) << UNIFORM_OFFSET)
            | (((texture_binding_index as u64) & TEXTURE_BINDINGS_MASK) << TEXTURE_BINDINGS_OFFSET);
        Self {
            pipeline_key,
            uniform_key,
            draw_payload,
        }
    }

    #[inline]
    pub const fn paint_order_bits(self) -> u16 {
        ((self.pipeline_key >> sort_key_fields::COLOR_DEPTH_ORDER_OFFSET)
            & sort_key_fields::COLOR_DEPTH_ORDER_MASK) as u16
    }

    #[inline]
    pub const fn stencil_index_bits(self) -> u16 {
        ((self.pipeline_key >> sort_key_fields::STENCIL_INDEX_OFFSET)
            & sort_key_fields::STENCIL_INDEX_MASK) as u16
    }

    #[inline]
    pub const fn render_step_index(self) -> u32 {
        ((self.pipeline_key >> sort_key_fields::RENDER_STEP_OFFSET)
            & sort_key_fields::RENDER_STEP_MASK) as u32
    }

    #[inline]
    pub const fn pipeline_index(self) -> u32 {
        ((self.pipeline_key >> sort_key_fields::PIPELINE_OFFSET) & sort_key_fields::PIPELINE_MASK)
            as u32
    }

    #[inline]
    pub const fn uniform_index(self) -> u32 {
        ((self.uniform_key >> sort_key_fields::UNIFORM_OFFSET) & sort_key_fields::UNIFORM_MASK)
            as u32
    }

    #[inline]
    pub const fn texture_binding_index(self) -> u32 {
        ((self.uniform_key >> sort_key_fields::TEXTURE_BINDINGS_OFFSET)
            & sort_key_fields::TEXTURE_BINDINGS_MASK) as u32
    }
}

impl Ord for SortKey {
    #[inline]
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.pipeline_key
            .cmp(&other.pipeline_key)
            .then_with(|| self.uniform_key.cmp(&other.uniform_key))
    }
}

impl PartialOrd for SortKey {
    #[inline]
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// Exact port of `std::sort(fSortKeys.begin(), fSortKeys.end())` in `DrawList::snapDrawPass`.
#[inline]
pub fn sort_draw_keys(keys: &mut [SortKey]) {
    keys.sort_unstable();
}

/// DrawWriter transition action decided per draw step during `snapDrawPass`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum DrawWriterTransition {
    None = 0,
    NewPipelineState = 1,
    NewDynamicState = 2,
    FlushForBarrier = 3,
}

/// Planned state transitions for a single draw step in `DrawList::snapDrawPass` or
/// `DrawListLayer::snapDrawPass`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct DrawStepStatePlan {
    pub pipeline_change: bool,
    pub texture_bindings_change: bool,
    pub state_change: bool,
    pub writer_transition: DrawWriterTransition,
}

/// Exact port of state change & DrawWriter transition logic in `DrawList::snapDrawPass`.
#[inline]
pub const fn plan_draw_list_step(
    pipeline_index: u32,
    last_pipeline: u32,
    uniform_binding_change: bool,
    texture_binding_tracker_changed: bool,
    rebind_textures_on_pipeline_change: bool,
    texture_binding_index: u32,
    invalid_texture_index: u32,
    has_new_scissor: bool,
    barrier_before_draws: BarrierType,
    paint_order_bits: u16,
    prior_paint_order_bits: u16,
) -> DrawStepStatePlan {
    let pipeline_change = pipeline_index != last_pipeline;
    let texture_bindings_change = texture_binding_tracker_changed
        || (rebind_textures_on_pipeline_change
            && pipeline_change
            && texture_binding_index != invalid_texture_index);
    let state_change = uniform_binding_change || texture_bindings_change || has_new_scissor;

    let writer_transition = if pipeline_change {
        DrawWriterTransition::NewPipelineState
    } else if state_change {
        DrawWriterTransition::NewDynamicState
    } else if !matches!(barrier_before_draws, BarrierType::None)
        && prior_paint_order_bits != paint_order_bits
    {
        DrawWriterTransition::FlushForBarrier
    } else {
        DrawWriterTransition::None
    };

    DrawStepStatePlan {
        pipeline_change,
        texture_bindings_change,
        state_change,
        writer_transition,
    }
}

/// Exact port of state change & DrawWriter transition logic in `DrawListLayer::snapDrawPass`.
#[inline]
pub const fn plan_draw_list_layer_step(
    bindings_are_invariant: bool,
    pipeline_index: u32,
    last_pipeline: u32,
    uniform_binding_change: bool,
    texture_binding_tracker_changed: bool,
    rebind_textures_on_pipeline_change: bool,
    texture_binding_index: u32,
    invalid_texture_index: u32,
    has_new_scissor: bool,
    barrier_before_draws: BarrierType,
    start_of_layer: bool,
) -> DrawStepStatePlan {
    let (pipeline_change, texture_bindings_change) = if !bindings_are_invariant {
        let pc = pipeline_index != last_pipeline;
        let tbc = texture_binding_tracker_changed
            || (rebind_textures_on_pipeline_change
                && pc
                && texture_binding_index != invalid_texture_index);
        (pc, tbc)
    } else {
        (false, false)
    };
    let state_change = uniform_binding_change || texture_bindings_change || has_new_scissor;

    let writer_transition = if pipeline_change {
        DrawWriterTransition::NewPipelineState
    } else if state_change {
        DrawWriterTransition::NewDynamicState
    } else if !matches!(barrier_before_draws, BarrierType::None) && start_of_layer {
        DrawWriterTransition::FlushForBarrier
    } else {
        DrawWriterTransition::None
    };

    DrawStepStatePlan {
        pipeline_change,
        texture_bindings_change,
        state_change,
        writer_transition,
    }
}

/// Computes the uniform binding size for UBO vs SSBO (`UniformTracker::writeUniforms`).
#[inline]
pub const fn uniform_binding_size(uniform_data_size: usize, use_storage_buffers: bool) -> usize {
    if use_storage_buffers {
        uniform_data_size
    } else {
        next_size_pow2(uniform_data_size)
    }
}

/// Pure-Rust decision for whether uniform data needs uploading and whether a rebind is required.
#[inline]
pub const fn uniform_needs_upload(
    has_existing_buffer: bool,
    use_storage_buffers: bool,
    existing_buffer_matches_last: bool,
) -> bool {
    !has_existing_buffer || (use_storage_buffers && !existing_buffer_matches_last)
}

#[inline]
pub const fn uniform_needs_rebind(
    buffer_differs_from_last: bool,
    use_storage_buffers: bool,
    offset_differs_from_last: bool,
) -> bool {
    buffer_differs_from_last || (!use_storage_buffers && offset_differs_from_last)
}

/// Exact port of `DrawPass::prepareResources` proxy validity check.
#[inline]
pub const fn is_sampled_proxy_ready(is_instantiated: bool, is_lazy: bool) -> bool {
    is_instantiated || is_lazy
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sort_key_packing_and_ordering() {
        let k1 = SortKey::new(1, 0, 0, 5, 10, 2, 100);
        let k2 = SortKey::new(1, 0, 1, 3, 1, 1, 200);
        let k3 = SortKey::new(2, 0, 0, 1, 0, 0, 300);
        let k4 = SortKey::new(1, 0, 0, 5, 10, 1, 400);

        assert_eq!(k1.paint_order_bits(), 1);
        assert_eq!(k1.stencil_index_bits(), 0);
        assert_eq!(k1.render_step_index(), 0);
        assert_eq!(k1.pipeline_index(), 5);
        assert_eq!(k1.uniform_index(), 10);
        assert_eq!(k1.texture_binding_index(), 2);

        let mut keys = [k3, k2, k1, k4];
        sort_draw_keys(&mut keys);
        assert_eq!(
            keys.map(|k| k.draw_payload),
            [400, 100, 200, 300]
        );
    }

    #[test]
    fn draw_list_step_transitions() {
        // Pipeline change overrides everything
        let p = plan_draw_list_step(
            2,
            1,
            false,
            false,
            true,
            0,
            INVALID_TEXTURE_INDEX,
            false,
            BarrierType::None,
            1,
            1,
        );
        assert!(p.pipeline_change);
        assert!(p.texture_bindings_change);
        assert_eq!(p.writer_transition, DrawWriterTransition::NewPipelineState);

        // Same pipeline, no state change, barrier + overlapping paint orders -> FlushForBarrier
        let b = plan_draw_list_step(
            2,
            2,
            false,
            false,
            false,
            0,
            INVALID_TEXTURE_INDEX,
            false,
            BarrierType::ReadDstFromInput,
            4,
            3,
        );
        assert!(!b.pipeline_change);
        assert!(!b.state_change);
        assert_eq!(b.writer_transition, DrawWriterTransition::FlushForBarrier);

        // Same paint order with barrier -> no flush needed
        let same_order = plan_draw_list_step(
            2,
            2,
            false,
            false,
            false,
            0,
            INVALID_TEXTURE_INDEX,
            false,
            BarrierType::ReadDstFromInput,
            4,
            4,
        );
        assert_eq!(same_order.writer_transition, DrawWriterTransition::None);
    }

    #[test]
    fn uniform_helpers() {
        assert_eq!(uniform_binding_size(48, false), 64);
        assert_eq!(uniform_binding_size(48, true), 48);
        assert!(uniform_needs_upload(false, false, false));
        assert!(!uniform_needs_upload(true, false, false));
        assert!(uniform_needs_upload(true, true, false));
        assert!(!uniform_needs_upload(true, true, true));
        assert!(uniform_needs_rebind(false, false, true));
        assert!(!uniform_needs_rebind(false, true, true));
    }
}
