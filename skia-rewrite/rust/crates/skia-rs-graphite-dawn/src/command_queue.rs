//! Safe Rust port of `DawnAsyncWait.cpp`, `DawnErrorChecker.cpp`,
//! `DawnQueueManager.cpp`, and `DawnCommandBuffer.cpp`.

use skia_rs_graphite_core::texture_format::{
    texture_format_has_depth, texture_format_has_stencil, TextureFormat,
};
use skia_rs_graphite_core::types::{DstReadStrategy, SampleCount};

use crate::wgpu_constants::{
    dawn_error_type, load_op, pipeline_bindings, store_op, uniform_slot, wgpu_error_type,
    wgpu_load_op, wgpu_store_op,
};

// ============================================================================
// DawnAsyncWait (`DawnAsyncWait.cpp`)
// ============================================================================

/// Decision for `DawnAsyncWait::yieldAndCheck()`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum YieldAndCheckDecision {
    /// Already signaled — return `true` immediately without ticking.
    AlreadySignaled = 0,
    /// Should call `sharedContext->tick()` and re-check atomic flag.
    TickAndRecheck = 1,
    /// No tick function available — return current signaled value directly.
    ReturnCurrent = 2,
}

/// Exact port of `DawnAsyncWait::yieldAndCheck()` control flow.
#[inline]
pub const fn decide_yield_and_check(has_tick: bool, currently_signaled: bool) -> YieldAndCheckDecision {
    if has_tick {
        if currently_signaled {
            YieldAndCheckDecision::AlreadySignaled
        } else {
            YieldAndCheckDecision::TickAndRecheck
        }
    } else {
        YieldAndCheckDecision::ReturnCurrent
    }
}

// ============================================================================
// DawnErrorChecker (`DawnErrorChecker.cpp`)
// ============================================================================

pub const ERROR_SCOPE_NAMES: [&str; 3] = ["validation", "out-of-memory", "internal"];
pub const ERROR_SCOPE_TYPES: [u32; 3] = [
    dawn_error_type::VALIDATION,
    dawn_error_type::OUT_OF_MEMORY,
    dawn_error_type::INTERNAL,
];

/// Pure state machine for popping Dawn's 3 nested error scopes
/// (Internal -> OutOfMemory -> Validation).
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct DawnErrorScopePopState {
    pub error_mask: u32,
    pub scope_idx: i32,
}

impl Default for DawnErrorScopePopState {
    fn default() -> Self {
        Self::new()
    }
}

impl DawnErrorScopePopState {
    pub const fn new() -> Self {
        Self {
            error_mask: dawn_error_type::NO_ERROR,
            scope_idx: (ERROR_SCOPE_TYPES.len() as i32) - 1,
        }
    }

    /// Processes one `PopErrorScope` callback result.
    /// Returns `Some(scope_name)` if an error occurred and should be logged.
    pub fn on_scope_popped(&mut self, wgpu_error_type: u32) -> Option<&'static str> {
        let mut logged_scope = None;
        if wgpu_error_type != wgpu_error_type::NO_ERROR && self.scope_idx >= 0 {
            let idx = self.scope_idx as usize;
            if idx < ERROR_SCOPE_TYPES.len() {
                self.error_mask |= ERROR_SCOPE_TYPES[idx];
                logged_scope = Some(ERROR_SCOPE_NAMES[idx]);
            }
        }
        self.scope_idx -= 1;
        logged_scope
    }
}

// ============================================================================
// DawnCommandBuffer: Stats Queries & Timestamps (`DawnCommandBuffer.cpp`)
// ============================================================================

/// Plan for `DawnCommandBuffer::startStatsQuery`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct DawnStatsQueryStartPlan {
    pub allowed: u8,
    pub query_buffer_size: usize,
    pub needs_xfer_buffer: u8,
    pub write_cb_timestamp_begin: u8,
    pub reset_wrote_first_pass: u8,
}

pub const fn plan_stats_query_start(
    already_has_stats_query: bool,
    draw_buffer_can_be_mapped: bool,
    supports_cb_timestamps: bool,
) -> DawnStatsQueryStartPlan {
    if already_has_stats_query {
        return DawnStatsQueryStartPlan {
            allowed: 0,
            query_buffer_size: 0,
            needs_xfer_buffer: 0,
            write_cb_timestamp_begin: 0,
            reset_wrote_first_pass: 0,
        };
    }
    DawnStatsQueryStartPlan {
        allowed: 1,
        query_buffer_size: 2 * core::mem::size_of::<u64>(),
        needs_xfer_buffer: (!draw_buffer_can_be_mapped) as u8,
        write_cb_timestamp_begin: supports_cb_timestamps as u8,
        reset_wrote_first_pass: (!supports_cb_timestamps) as u8,
    }
}

/// Plan for `DawnCommandBuffer::endStatsQuery`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct DawnStatsQueryEndPlan {
    pub write_cb_timestamp_end: u8,
    pub abort_no_passes: u8,
    pub resolve_query_set: u8,
    pub copy_to_xfer_buffer: u8,
    pub queue_async_map: u8,
}

pub const fn plan_stats_query_end(
    supports_cb_timestamps: bool,
    wrote_first_pass: bool,
    has_xfer_buffer: bool,
    buffer_maps_are_async: bool,
) -> DawnStatsQueryEndPlan {
    if !supports_cb_timestamps && !wrote_first_pass {
        return DawnStatsQueryEndPlan {
            write_cb_timestamp_end: 0,
            abort_no_passes: 1,
            resolve_query_set: 0,
            copy_to_xfer_buffer: 0,
            queue_async_map: 0,
        };
    }
    DawnStatsQueryEndPlan {
        write_cb_timestamp_end: supports_cb_timestamps as u8,
        abort_no_passes: 0,
        resolve_query_set: 1,
        copy_to_xfer_buffer: has_xfer_buffer as u8,
        queue_async_map: buffer_maps_are_async as u8,
    }
}

/// Computes elapsed GPU nanoseconds from the two resolved timestamp `u64`s.
#[inline]
pub const fn compute_elapsed_time_stats(start_ts: u64, end_ts: u64) -> Option<u64> {
    if end_ts < start_ts {
        None
    } else {
        Some(end_ts - start_ts)
    }
}

/// Plan for pass-level timestamp writes (shared by render pass & compute pass).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct DawnPassTimestampsPlan {
    pub attach_timestamps: u8,
    pub set_beginning_of_pass: u8,
    pub beginning_index: u32,
    pub end_index: u32,
    pub new_wrote_first_pass: u8,
}

pub const fn plan_pass_timestamps(
    supports_cb_timestamps: bool,
    has_timestamp_query_buffer: bool,
    wrote_first_pass: bool,
) -> DawnPassTimestampsPlan {
    if !supports_cb_timestamps && has_timestamp_query_buffer {
        let set_begin = !wrote_first_pass;
        DawnPassTimestampsPlan {
            attach_timestamps: 1,
            set_beginning_of_pass: set_begin as u8,
            beginning_index: 0,
            end_index: 1,
            new_wrote_first_pass: 1,
        }
    } else {
        DawnPassTimestampsPlan {
            attach_timestamps: 0,
            set_beginning_of_pass: 0,
            beginning_index: 0,
            end_index: 0,
            new_wrote_first_pass: wrote_first_pass as u8,
        }
    }
}

// ============================================================================
// DawnCommandBuffer: RenderPass Planning (`DawnCommandBuffer.cpp`)
// ============================================================================

/// Plain-data integer rectangle `(left, top, right, bottom)`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct DawnIRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl DawnIRect {
    #[inline]
    pub const fn make_wh(w: i32, h: i32) -> Self {
        Self {
            left: 0,
            top: 0,
            right: w,
            bottom: h,
        }
    }

    #[inline]
    pub const fn width(self) -> i32 {
        self.right - self.left
    }

    #[inline]
    pub const fn height(self) -> i32 {
        self.bottom - self.top
    }

    #[inline]
    pub const fn offset(self, dx: i32, dy: i32) -> Self {
        Self {
            left: self.left + dx,
            top: self.top + dy,
            right: self.right + dx,
            bottom: self.bottom + dy,
        }
    }

    #[inline]
    pub const fn intersect(self, other: Self) -> Option<Self> {
        let l = if self.left > other.left {
            self.left
        } else {
            other.left
        };
        let t = if self.top > other.top {
            self.top
        } else {
            other.top
        };
        let r = if self.right < other.right {
            self.right
        } else {
            other.right
        };
        let b = if self.bottom < other.bottom {
            self.bottom
        } else {
            other.bottom
        };
        if l < r && t < b {
            Some(Self {
                left: l,
                top: t,
                right: r,
                bottom: b,
            })
        } else {
            None
        }
    }

    #[inline]
    pub const fn intersects(self, other: Self) -> bool {
        self.intersect(other).is_some()
    }
}

/// Maps `skgpu::graphite::LoadOp` to `wgpu::LoadOp`.
#[inline]
pub const fn map_load_op(op: u8, discard_load_op: u32) -> u32 {
    match op {
        load_op::LOAD => wgpu_load_op::LOAD,
        load_op::CLEAR => wgpu_load_op::CLEAR,
        load_op::DISCARD => discard_load_op,
        _ => discard_load_op,
    }
}

/// Maps `skgpu::graphite::StoreOp` to `wgpu::StoreOp`.
#[inline]
pub const fn map_store_op(op: u8, discard_store_op: u32) -> u32 {
    match op {
        store_op::STORE => wgpu_store_op::STORE,
        store_op::DISCARD => discard_store_op,
        _ => discard_store_op,
    }
}

/// Input to `plan_render_pass`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct DawnRenderPassInput {
    pub has_color_texture: u8,
    pub has_resolve_texture: u8,
    pub has_depth_stencil_texture: u8,

    pub color_load_op: u8,
    pub color_store_op: u8,
    pub color_sample_count: u8,
    pub color_width: i32,
    pub color_height: i32,

    pub resolve_load_op: u8,
    pub resolve_width: i32,
    pub resolve_height: i32,
    pub resolve_offset_x: i32,
    pub resolve_offset_y: i32,

    pub ds_format: u8,
    pub ds_load_op: u8,
    pub ds_store_op: u8,

    pub render_pass_sample_count: u8,
    pub render_area_bounds: DawnIRect,

    pub discard_load_op: u32,
    pub discard_store_op: u32,
    pub emulate_load_store_resolve: u8,
    pub has_resolve_texture_load_op: u8,
    pub resolve_texture_load_op: u32,
    pub supports_partial_load_resolve: u8,
    pub supports_render_pass_render_area: u8,
    pub supports_cb_timestamps: u8,
    pub has_timestamp_query_buffer: u8,
    pub wrote_first_pass_timestamps: u8,
}

/// Complete planned `wgpu::RenderPassDescriptor` state for `DawnCommandBuffer::beginRenderPass`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct DawnRenderPassPlan {
    pub attach_render_area: u8,
    pub render_area_x: u32,
    pub render_area_y: u32,
    pub render_area_w: u32,
    pub render_area_h: u32,

    pub timestamps: DawnPassTimestampsPlan,

    pub color_load_op: u32,
    pub color_store_op: u32,
    pub emulate_load_store_resolve: u8,

    pub attach_partial_resolve_rect: u8,
    pub partial_color_offset_x: u32,
    pub partial_color_offset_y: u32,
    pub partial_resolve_offset_x: u32,
    pub partial_resolve_offset_y: u32,
    pub partial_width: u32,
    pub partial_height: u32,

    pub is_msaa_to_single_sampled: u8,
    pub msaa_rtss_sample_count: u32,

    pub ds_has_depth: u8,
    pub ds_depth_load_op: u32,
    pub ds_depth_store_op: u32,
    pub ds_has_stencil: u8,
    pub ds_stencil_load_op: u32,
    pub ds_stencil_store_op: u32,
}

/// Exact port of `DawnCommandBuffer::beginRenderPass` descriptor planning.
pub fn plan_render_pass(inp: &DawnRenderPassInput) -> DawnRenderPassPlan {
    let mut plan = DawnRenderPassPlan::default();

    if inp.supports_render_pass_render_area != 0 {
        plan.attach_render_area = 1;
        plan.render_area_x = inp.render_area_bounds.left as u32;
        plan.render_area_y = inp.render_area_bounds.top as u32;
        plan.render_area_w = inp.render_area_bounds.width() as u32;
        plan.render_area_h = inp.render_area_bounds.height() as u32;
    }

    plan.timestamps = plan_pass_timestamps(
        inp.supports_cb_timestamps != 0,
        inp.has_timestamp_query_buffer != 0,
        inp.wrote_first_pass_timestamps != 0,
    );

    if inp.has_color_texture != 0 {
        plan.color_load_op = map_load_op(inp.color_load_op, inp.discard_load_op);
        plan.color_store_op = map_store_op(inp.color_store_op, inp.discard_store_op);

        if inp.has_resolve_texture != 0 {
            let mut emulate = false;
            if inp.emulate_load_store_resolve != 0 {
                emulate = true;
            } else if inp.resolve_load_op == load_op::LOAD {
                if inp.has_resolve_texture_load_op != 0 {
                    plan.color_load_op = inp.resolve_texture_load_op;
                } else {
                    emulate = true;
                }
            }
            plan.emulate_load_store_resolve = emulate as u8;

            if !emulate && inp.supports_partial_load_resolve != 0 {
                let msaa_area = inp
                    .render_area_bounds
                    .intersect(DawnIRect::make_wh(inp.color_width, inp.color_height))
                    .unwrap_or_default();
                let resolve_area = inp
                    .render_area_bounds
                    .offset(inp.resolve_offset_x, inp.resolve_offset_y)
                    .intersect(DawnIRect::make_wh(inp.resolve_width, inp.resolve_height))
                    .unwrap_or_default();
                plan.attach_partial_resolve_rect = 1;
                plan.partial_color_offset_x = msaa_area.left as u32;
                plan.partial_color_offset_y = msaa_area.top as u32;
                plan.partial_resolve_offset_x = resolve_area.left as u32;
                plan.partial_resolve_offset_y = resolve_area.top as u32;
                plan.partial_width = resolve_area.width() as u32;
                plan.partial_height = resolve_area.height() as u32;
            }
        } else {
            let is_msrtss = inp.render_pass_sample_count > (SampleCount::K1 as u8)
                && inp.color_sample_count == (SampleCount::K1 as u8);
            if is_msrtss {
                plan.is_msaa_to_single_sampled = 1;
                plan.msaa_rtss_sample_count = inp.render_pass_sample_count as u32;
            }
        }
    }

    if inp.has_depth_stencil_texture != 0 {
        let ds_tf = TextureFormat::from_u8(inp.ds_format).unwrap_or(TextureFormat::Unsupported);
        if texture_format_has_depth(ds_tf) {
            plan.ds_has_depth = 1;
            plan.ds_depth_load_op = map_load_op(inp.ds_load_op, inp.discard_load_op);
            plan.ds_depth_store_op = map_store_op(inp.ds_store_op, inp.discard_store_op);
        }
        if texture_format_has_stencil(ds_tf) {
            plan.ds_has_stencil = 1;
            plan.ds_stencil_load_op = map_load_op(inp.ds_load_op, inp.discard_load_op);
            plan.ds_stencil_store_op = map_store_op(inp.ds_store_op, inp.discard_store_op);
        }
    }

    plan
}

/// Plan for `DawnCommandBuffer::emulateLoadMSAAFromResolveAndBeginRenderPassEncoder`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct DawnEmulateLoadMsaaPlan {
    pub load_resolve: u8,
    pub override_color_load_op: u32,
    pub override_color_store_op: u32,
    pub msaa_area: DawnIRect,
    pub resolve_area: DawnIRect,
}

pub fn plan_emulate_load_msaa(
    intended_color_load_op: u32,
    resolve_load_op: u8,
    render_area_bounds: DawnIRect,
    resolve_offset_x: i32,
    resolve_offset_y: i32,
    msaa_width: i32,
    msaa_height: i32,
    resolve_width: i32,
    resolve_height: i32,
) -> DawnEmulateLoadMsaaPlan {
    let load_resolve = resolve_load_op == load_op::LOAD;
    let override_color_load_op = if load_resolve {
        wgpu_load_op::LOAD
    } else {
        intended_color_load_op
    };
    let msaa_area = render_area_bounds
        .intersect(DawnIRect::make_wh(msaa_width, msaa_height))
        .unwrap_or_default();
    let resolve_area = render_area_bounds
        .offset(resolve_offset_x, resolve_offset_y)
        .intersect(DawnIRect::make_wh(resolve_width, resolve_height))
        .unwrap_or_default();

    DawnEmulateLoadMsaaPlan {
        load_resolve: load_resolve as u8,
        override_color_load_op,
        override_color_store_op: wgpu_store_op::STORE,
        msaa_area,
        resolve_area,
    }
}

// ============================================================================
// DawnCommandBuffer: Uniforms, Pipelines & Texture/Sampler Binding
// ============================================================================

/// Maps `UniformSlot` to uniform buffer index in `DawnCommandBuffer::fBoundUniforms`.
#[inline]
pub const fn uniform_slot_to_buffer_index(slot: u8) -> u32 {
    match slot {
        uniform_slot::COMBINED_UNIFORMS => pipeline_bindings::COMBINED_UNIFORM_INDEX,
        uniform_slot::STORAGE => pipeline_bindings::STORAGE_BUFFER_INDEX,
        _ => pipeline_bindings::COMBINED_UNIFORM_INDEX,
    }
}

/// Checks if `DawnCommandBuffer::bindGraphicsPipeline` needs to bind the dstCopy texture immediately.
#[inline]
pub const fn bind_pipeline_needs_immediate_dst_copy(
    dst_read_strategy: u8,
    num_frag_textures_and_samplers: i32,
) -> bool {
    dst_read_strategy == (DstReadStrategy::TextureCopy as u8) && num_frag_textures_and_samplers == 2
}

/// Slot binding action for `DawnCommandBuffer::syncUniformBuffers`.
pub mod uniform_slot_action {
    pub const BIND_NULL_BUFFER: u8 = 0;
    pub const BIND_UNIFORM_BUFFER: u8 = 1;
    pub const BIND_FALLBACK_TEXTURE: u8 = 2;
    pub const BIND_NULL_TEXTURE: u8 = 3;
}

/// Plan for `DawnCommandBuffer::syncUniformBuffers`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct DawnSyncUniformBuffersPlan {
    pub use_single_uniform_fast_path: u8,
    pub num_dynamic_offsets: u32,
    pub dynamic_offsets: [u32; 3],
    pub binding_indices: [u32; 3],
    pub slot_actions: [u8; 3],
}

/// Exact port of `DawnCommandBuffer::syncUniformBuffers` binding & dynamic-offset logic.
#[allow(clippy::too_many_arguments)]
pub fn plan_sync_uniform_buffers(
    use_push_constants: bool,
    use_storage_buffers: bool,
    pipeline_uses_storage_buffer: bool,
    pipeline_has_combined_uniforms: bool,
    has_bound_uniform: [bool; 3],
    bound_offsets: [u32; 3],
    has_storage_fallback_texture: bool,
) -> DawnSyncUniformBuffersPlan {
    let num_dynamic_offsets = if use_storage_buffers { 3 } else { 2 };
    let binding_indices = [
        pipeline_bindings::INTRINSIC_UNIFORM_BUFFER_INDEX,
        pipeline_bindings::COMBINED_UNIFORM_INDEX,
        pipeline_bindings::STORAGE_BUFFER_INDEX,
    ];

    if use_push_constants && !pipeline_uses_storage_buffer && pipeline_has_combined_uniforms {
        let mut dynamic_offsets = [0u32; 3];
        dynamic_offsets[pipeline_bindings::COMBINED_UNIFORM_INDEX as usize] =
            bound_offsets[pipeline_bindings::COMBINED_UNIFORM_INDEX as usize];
        return DawnSyncUniformBuffersPlan {
            use_single_uniform_fast_path: 1,
            num_dynamic_offsets,
            dynamic_offsets,
            binding_indices,
            slot_actions: [0; 3],
        };
    }

    let enabled = [
        !use_push_constants,
        pipeline_has_combined_uniforms,
        pipeline_uses_storage_buffer,
    ];
    let mut dynamic_offsets = [0u32; 3];
    let mut slot_actions = [uniform_slot_action::BIND_NULL_BUFFER; 3];

    for i in 0..3 {
        if i == 2 && !use_storage_buffers {
            slot_actions[i] = if has_storage_fallback_texture {
                uniform_slot_action::BIND_FALLBACK_TEXTURE
            } else {
                uniform_slot_action::BIND_NULL_TEXTURE
            };
        } else if enabled[i] && has_bound_uniform[i] {
            slot_actions[i] = uniform_slot_action::BIND_UNIFORM_BUFFER;
            dynamic_offsets[i] = bound_offsets[i];
        } else {
            slot_actions[i] = uniform_slot_action::BIND_NULL_BUFFER;
            dynamic_offsets[i] = 0;
        }
    }

    DawnSyncUniformBuffersPlan {
        use_single_uniform_fast_path: 0,
        num_dynamic_offsets,
        dynamic_offsets,
        binding_indices,
        slot_actions,
    }
}

/// Entry action for `DawnCommandBuffer::bindTextureAndSamplers`.
pub mod tex_sampler_entry_kind {
    pub const SAMPLER: u8 = 0;
    pub const TEXTURE: u8 = 1;
    pub const DST_COPY_SAMPLER: u8 = 2;
    pub const DST_COPY_TEXTURE: u8 = 3;
}

/// Single planned bind group entry for `bindTextureAndSamplers`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct DawnTexSamplerBindEntry {
    pub binding: u32,
    pub kind: u8,
    pub command_index: i32,
}

/// Zero-allocation version of [`plan_bind_textures_and_samplers`] that invokes `emit` for each
/// planned entry in exact binding order.
///
/// Returns `true` if the single-dynamic fast path applies (in which case `emit` is not called).
#[inline]
pub fn for_each_bind_texture_and_sampler<F: FnMut(DawnTexSamplerBindEntry)>(
    num_cmd_tex_samplers: i32,
    dst_read_strategy: u8,
    is_static_sampler: &[u8],
    mut emit: F,
) -> bool {
    let is_dst_copy = dst_read_strategy == (DstReadStrategy::TextureCopy as u8);
    let total_pairs = num_cmd_tex_samplers + if is_dst_copy { 1 } else { 0 };
    let using_single_static =
        num_cmd_tex_samplers == 1 && is_static_sampler.first().copied().unwrap_or(0) != 0;

    if total_pairs == 1 && !using_single_static {
        return true;
    }

    for i in 0..num_cmd_tex_samplers {
        let is_static = is_static_sampler.get(i as usize).copied().unwrap_or(0) != 0;
        if !is_static {
            emit(DawnTexSamplerBindEntry {
                binding: (2 * i) as u32,
                kind: tex_sampler_entry_kind::SAMPLER,
                command_index: i,
            });
        }
        emit(DawnTexSamplerBindEntry {
            binding: (2 * i + 1) as u32,
            kind: tex_sampler_entry_kind::TEXTURE,
            command_index: i,
        });
    }

    if is_dst_copy {
        emit(DawnTexSamplerBindEntry {
            binding: (2 * total_pairs - 2) as u32,
            kind: tex_sampler_entry_kind::DST_COPY_SAMPLER,
            command_index: -1,
        });
        emit(DawnTexSamplerBindEntry {
            binding: (2 * total_pairs - 1) as u32,
            kind: tex_sampler_entry_kind::DST_COPY_TEXTURE,
            command_index: -1,
        });
    }

    false
}

/// Exact port of `DawnCommandBuffer::bindTextureAndSamplers` entry layout & fast-path check.
///
/// Returns `(use_single_dynamic_fast_path, entries)`.
pub fn plan_bind_textures_and_samplers(
    num_cmd_tex_samplers: i32,
    dst_read_strategy: u8,
    is_static_sampler: &[u8],
) -> (bool, Vec<DawnTexSamplerBindEntry>) {
    let is_dst_copy = dst_read_strategy == (DstReadStrategy::TextureCopy as u8);
    let total_pairs = (num_cmd_tex_samplers + if is_dst_copy { 1 } else { 0 }).max(0) as usize;
    let mut entries = Vec::new();
    let fast = for_each_bind_texture_and_sampler(
        num_cmd_tex_samplers,
        dst_read_strategy,
        is_static_sampler,
        |entry| {
            if entries.is_empty() {
                entries.reserve(total_pairs * 2);
            }
            entries.push(entry);
        },
    );
    (fast, entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn async_wait_and_error_checker() {
        assert_eq!(
            decide_yield_and_check(true, true),
            YieldAndCheckDecision::AlreadySignaled
        );
        assert_eq!(
            decide_yield_and_check(true, false),
            YieldAndCheckDecision::TickAndRecheck
        );
        assert_eq!(
            decide_yield_and_check(false, false),
            YieldAndCheckDecision::ReturnCurrent
        );

        let mut pop = DawnErrorScopePopState::new();
        // Pop order: internal (2), out-of-memory (1), validation (0)
        assert_eq!(pop.on_scope_popped(wgpu_error_type::NO_ERROR), None);
        assert_eq!(
            pop.on_scope_popped(wgpu_error_type::OUT_OF_MEMORY),
            Some("out-of-memory")
        );
        assert_eq!(
            pop.on_scope_popped(wgpu_error_type::VALIDATION),
            Some("validation")
        );
        assert_eq!(
            pop.error_mask,
            dawn_error_type::OUT_OF_MEMORY | dawn_error_type::VALIDATION
        );
    }

    #[test]
    fn render_pass_plan_partial_resolve_and_emulation() {
        let inp = DawnRenderPassInput {
            has_color_texture: 1,
            has_resolve_texture: 1,
            has_depth_stencil_texture: 1,
            color_load_op: load_op::DISCARD,
            color_store_op: store_op::DISCARD,
            color_sample_count: 4,
            color_width: 200,
            color_height: 200,
            resolve_load_op: load_op::LOAD,
            resolve_width: 400,
            resolve_height: 400,
            resolve_offset_x: 50,
            resolve_offset_y: 60,
            ds_format: TextureFormat::D24S8 as u8,
            ds_load_op: load_op::CLEAR,
            ds_store_op: store_op::DISCARD,
            render_pass_sample_count: 4,
            render_area_bounds: DawnIRect {
                left: 10,
                top: 20,
                right: 110,
                bottom: 120,
            },
            discard_load_op: wgpu_load_op::UNDEFINED,
            discard_store_op: wgpu_store_op::UNDEFINED,
            emulate_load_store_resolve: 0,
            has_resolve_texture_load_op: 1,
            resolve_texture_load_op: wgpu_load_op::EXPAND_RESOLVE_TEXTURE,
            supports_partial_load_resolve: 1,
            supports_render_pass_render_area: 1,
            supports_cb_timestamps: 0,
            has_timestamp_query_buffer: 1,
            wrote_first_pass_timestamps: 0,
        };
        let plan = plan_render_pass(&inp);
        assert_eq!(plan.attach_render_area, 1);
        assert_eq!(plan.render_area_w, 100);
        assert_eq!(plan.timestamps.attach_timestamps, 1);
        assert_eq!(plan.timestamps.set_beginning_of_pass, 1);
        assert_eq!(plan.color_load_op, wgpu_load_op::EXPAND_RESOLVE_TEXTURE);
        assert_eq!(plan.attach_partial_resolve_rect, 1);
        assert_eq!(plan.partial_color_offset_x, 10);
        assert_eq!(plan.partial_color_offset_y, 20);
        assert_eq!(plan.partial_resolve_offset_x, 60);
        assert_eq!(plan.partial_resolve_offset_y, 80);
        assert_eq!(plan.partial_width, 100);
        assert_eq!(plan.partial_height, 100);
        assert_eq!(plan.ds_has_depth, 1);
        assert_eq!(plan.ds_has_stencil, 1);
        assert_eq!(plan.ds_depth_load_op, wgpu_load_op::CLEAR);
        assert_eq!(plan.ds_stencil_store_op, wgpu_store_op::UNDEFINED);
    }

    #[test]
    fn sync_uniform_buffers_and_bind_textures_plans() {
        let fast = plan_sync_uniform_buffers(
            true,
            true,
            false,
            true,
            [false, true, false],
            [0, 512, 0],
            false,
        );
        assert_eq!(fast.use_single_uniform_fast_path, 1);
        assert_eq!(fast.num_dynamic_offsets, 3);
        assert_eq!(fast.dynamic_offsets[1], 512);

        let fallback = plan_sync_uniform_buffers(
            false,
            false,
            false,
            true,
            [true, true, false],
            [256, 1024, 0],
            true,
        );
        assert_eq!(fallback.use_single_uniform_fast_path, 0);
        assert_eq!(fallback.num_dynamic_offsets, 2);
        assert_eq!(fallback.slot_actions[0], uniform_slot_action::BIND_UNIFORM_BUFFER);
        assert_eq!(fallback.slot_actions[1], uniform_slot_action::BIND_UNIFORM_BUFFER);
        assert_eq!(fallback.slot_actions[2], uniform_slot_action::BIND_FALLBACK_TEXTURE);
        assert_eq!(fallback.dynamic_offsets, [256, 1024, 0]);

        // Single dynamic sampler -> fast path
        let (is_fast, entries) = plan_bind_textures_and_samplers(1, 0, &[0]);
        assert!(is_fast);
        assert!(entries.is_empty());

        // Single static sampler (YCbCr) -> skips sampler binding, only binds texture at slot 1
        let (is_fast2, entries2) = plan_bind_textures_and_samplers(1, 0, &[1]);
        assert!(!is_fast2);
        assert_eq!(entries2.len(), 1);
        assert_eq!(entries2[0].binding, 1);
        assert_eq!(entries2[0].kind, tex_sampler_entry_kind::TEXTURE);

        // 1 dynamic sampler + dstCopy -> 4 entries (0,1,2,3)
        let (is_fast3, entries3) =
            plan_bind_textures_and_samplers(1, DstReadStrategy::TextureCopy as u8, &[0]);
        assert!(!is_fast3);
        assert_eq!(entries3.len(), 4);
        assert_eq!(entries3[2].binding, 2);
        assert_eq!(entries3[2].kind, tex_sampler_entry_kind::DST_COPY_SAMPLER);
        assert_eq!(entries3[3].binding, 3);
        assert_eq!(entries3[3].kind, tex_sampler_entry_kind::DST_COPY_TEXTURE);
    }

    #[test]
    fn stats_query_and_elapsed_time() {
        let start = plan_stats_query_start(false, false, false);
        assert_eq!(start.allowed, 1);
        assert_eq!(start.query_buffer_size, 16);
        assert_eq!(start.needs_xfer_buffer, 1);
        assert_eq!(start.reset_wrote_first_pass, 1);

        let end_abort = plan_stats_query_end(false, false, true, true);
        assert_eq!(end_abort.abort_no_passes, 1);
        assert_eq!(end_abort.resolve_query_set, 0);

        let end_ok = plan_stats_query_end(true, false, true, true);
        assert_eq!(end_ok.write_cb_timestamp_end, 1);
        assert_eq!(end_ok.resolve_query_set, 1);
        assert_eq!(end_ok.copy_to_xfer_buffer, 1);
        assert_eq!(end_ok.queue_async_map, 1);

        assert_eq!(compute_elapsed_time_stats(100, 250), Some(150));
        assert_eq!(compute_elapsed_time_stats(250, 100), None);
    }
}
