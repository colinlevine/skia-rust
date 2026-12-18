//! Graphite Metal command buffer & queue manager planning and state machine
//! (`MtlCommandBuffer.mm`, `MtlQueueManager.mm`).

use crate::types::{
    pipeline_bindings, LoadOp, MtlCommandBufferStatus, MtlLoadAction, MtlPrimitiveType,
    MtlStorageMode, MtlStoreAction, PrimitiveType, StoreOp, TextureFormat, UniformSlot,
};

/// Maps Graphite `LoadOp` to Apple `MTLLoadAction`.
pub const fn load_op_to_mtl(op: LoadOp) -> MtlLoadAction {
    match op {
        LoadOp::Load => MtlLoadAction::Load,
        LoadOp::Clear => MtlLoadAction::Clear,
        LoadOp::Discard => MtlLoadAction::DontCare,
    }
}

/// Maps Graphite `StoreOp` to Apple `MTLStoreAction`.
pub const fn store_op_to_mtl(op: StoreOp) -> MtlStoreAction {
    match op {
        StoreOp::Store => MtlStoreAction::Store,
        StoreOp::Discard => MtlStoreAction::DontCare,
    }
}

/// Maps Graphite `PrimitiveType` to Apple `MTLPrimitiveType`.
/// Mirrors `graphite_to_mtl_primitive` in `MtlCommandBuffer.mm`.
pub const fn primitive_type_to_mtl(prim: PrimitiveType) -> MtlPrimitiveType {
    match prim {
        PrimitiveType::Triangles => MtlPrimitiveType::Triangle,
        PrimitiveType::TriangleStrip => MtlPrimitiveType::TriangleStrip,
        PrimitiveType::Points => MtlPrimitiveType::Point,
    }
}

/// Maps Graphite `UniformSlot` to `MtlGraphicsPipeline` buffer binding index.
pub const fn uniform_slot_to_buffer_index(slot: UniformSlot) -> u32 {
    match slot {
        UniformSlot::CombinedUniforms => pipeline_bindings::COMBINED_UNIFORM_INDEX,
        UniformSlot::Storage => pipeline_bindings::STORAGE_BUFFER_INDEX,
    }
}

/// Planned `MTLRenderPassDescriptor` actions for `MtlCommandBuffer::beginRenderPass`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct RenderPassAttachmentPlan {
    pub has_color: bool,
    pub color_load_action: MtlLoadAction,
    pub color_store_action: MtlStoreAction,
    pub has_resolve: bool,
    pub load_msaa_from_resolve: bool,
    pub has_depth: bool,
    pub depth_load_action: MtlLoadAction,
    pub depth_store_action: MtlStoreAction,
    pub has_stencil: bool,
    pub stencil_load_action: MtlLoadAction,
    pub stencil_store_action: MtlStoreAction,
}

/// Mirrors `MtlCommandBuffer::beginRenderPass` attachment action planning.
#[allow(clippy::too_many_arguments)]
pub const fn plan_render_pass_attachments(
    has_color_texture: bool,
    color_load_op: LoadOp,
    color_store_op: StoreOp,
    has_resolve_texture: bool,
    resolve_load_op: LoadOp,
    has_ds_texture: bool,
    ds_format: TextureFormat,
    ds_load_op: LoadOp,
    ds_store_op: StoreOp,
) -> RenderPassAttachmentPlan {
    let color_load_action = load_op_to_mtl(color_load_op);
    let mut color_store_action = store_op_to_mtl(color_store_op);
    let mut load_msaa_from_resolve = false;

    if has_color_texture && has_resolve_texture {
        color_store_action = MtlStoreAction::MultisampleResolve;
        load_msaa_from_resolve = matches!(resolve_load_op, LoadOp::Load);
    }

    let has_depth = has_ds_texture && ds_format.has_depth();
    let has_stencil = has_ds_texture && ds_format.has_stencil();
    let ds_load = load_op_to_mtl(ds_load_op);
    let ds_store = store_op_to_mtl(ds_store_op);

    RenderPassAttachmentPlan {
        has_color: has_color_texture,
        color_load_action,
        color_store_action,
        has_resolve: has_color_texture && has_resolve_texture,
        load_msaa_from_resolve,
        has_depth,
        depth_load_action: ds_load,
        depth_store_action: ds_store,
        has_stencil,
        stencil_load_action: ds_load,
        stencil_store_action: ds_store,
    }
}

/// Computes byte offset into a 16-bit index buffer (`MtlCommandBuffer::drawIndexed` & `drawIndexedInstanced`).
pub const fn indexed_draw_byte_offset(base_buffer_offset: usize, base_index: u32) -> usize {
    base_buffer_offset + (core::mem::size_of::<u16>() * (base_index as usize))
}

/// Mirrors `check_max_blit_width` in `MtlCommandBuffer.mm` (Metal 16-bit signed width guard).
pub const fn check_max_blit_width(width_in_pixels: i32) -> bool {
    width_in_pixels >= 0 && width_in_pixels <= 32767
}

/// Mirrors `MtlCommandBuffer::onSynchronizeBufferToCpu` — only macOS managed buffers need blit sync.
pub const fn needs_sync_buffer_to_cpu(is_mac_build: bool, storage_mode: u32) -> bool {
    is_mac_build && storage_mode == (MtlStorageMode::Managed as u32)
}

/// Command buffer completion / wait / commit status predicates (`MtlCommandBuffer.h` & `.mm`).
pub const fn command_buffer_is_finished(status: MtlCommandBufferStatus) -> bool {
    matches!(
        status,
        MtlCommandBufferStatus::Completed | MtlCommandBufferStatus::Error
    )
}

pub const fn command_buffer_needs_wait(status: MtlCommandBufferStatus) -> bool {
    matches!(
        status,
        MtlCommandBufferStatus::Scheduled | MtlCommandBufferStatus::Committed
    )
}

pub const fn command_buffer_commit_ok(status: MtlCommandBufferStatus) -> bool {
    !matches!(status, MtlCommandBufferStatus::Error)
}

/// Decision for how to bind the storage slot during `MtlCommandBuffer::bindUniformBuffers`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum StorageSlotBindAction {
    None = 0,
    BindBuffer = 1,
    BindFallbackTexture = 2,
    ClearTexture = 3,
}

/// Complete binding plan returned by `plan_uniform_buffer_bindings`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct UniformBufferBindPlan {
    pub bind_combined_buffer: bool,
    pub storage_action: StorageSlotBindAction,
    pub bind_storage_vertex: bool,
    pub bind_storage_fragment: bool,
}

/// Mirrors `MtlCommandBuffer::bindUniformBuffers` decision tree.
pub const fn plan_uniform_buffer_bindings(
    has_combined_buffer: bool,
    pipeline_uses_storage_buffer: bool,
    pipeline_vs_uses_storage: bool,
    pipeline_fs_uses_storage: bool,
    has_storage_buffer: bool,
    has_storage_fallback_texture: bool,
) -> UniformBufferBindPlan {
    let storage_action = if !pipeline_uses_storage_buffer {
        StorageSlotBindAction::None
    } else if has_storage_buffer {
        StorageSlotBindAction::BindBuffer
    } else if has_storage_fallback_texture {
        StorageSlotBindAction::BindFallbackTexture
    } else {
        StorageSlotBindAction::ClearTexture
    };

    UniformBufferBindPlan {
        bind_combined_buffer: has_combined_buffer,
        storage_action,
        bind_storage_vertex: pipeline_uses_storage_buffer && pipeline_vs_uses_storage,
        bind_storage_fragment: pipeline_uses_storage_buffer && pipeline_fs_uses_storage,
    }
}

/// Active encoder phase tracked by `MtlCommandBufferState`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum ActiveEncoderKind {
    #[default]
    None = 0,
    Render = 1,
    Compute = 2,
    Blit = 3,
}

/// Pure safe-Rust state machine tracking a `MtlCommandBuffer` lifecycle.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MtlCommandBufferState {
    pub active_encoder: ActiveEncoderKind,
    pub bound_uniform_buffers_dirty: bool,
    pub draw_is_offscreen: bool,
    pub index_buffer_offset: usize,
    pub indirect_buffer_offset: usize,
    pub render_pass_count: u64,
    pub compute_pass_count: u64,
    pub blit_op_count: u64,
    pub committed: bool,
}

impl MtlCommandBufferState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset(&mut self) {
        self.active_encoder = ActiveEncoderKind::None;
        self.bound_uniform_buffers_dirty = false;
        self.draw_is_offscreen = false;
        self.index_buffer_offset = 0;
        self.indirect_buffer_offset = 0;
        self.committed = false;
    }

    pub fn begin_render_pass(&mut self) {
        self.active_encoder = ActiveEncoderKind::Render;
        self.render_pass_count += 1;
    }

    pub fn end_render_pass(&mut self) {
        self.active_encoder = ActiveEncoderKind::None;
        self.bound_uniform_buffers_dirty = false;
        self.draw_is_offscreen = false;
    }

    pub fn begin_compute_pass(&mut self) {
        self.active_encoder = ActiveEncoderKind::Compute;
        self.compute_pass_count += 1;
    }

    pub fn end_compute_pass(&mut self) {
        self.active_encoder = ActiveEncoderKind::None;
    }

    pub fn begin_blit_encoder(&mut self) {
        self.active_encoder = ActiveEncoderKind::Blit;
    }

    pub fn record_blit_op(&mut self) {
        self.blit_op_count += 1;
    }

    pub fn end_blit_encoder(&mut self) {
        if self.active_encoder == ActiveEncoderKind::Blit {
            self.active_encoder = ActiveEncoderKind::None;
        }
    }

    pub fn mark_committed(&mut self) {
        self.end_blit_encoder();
        self.committed = true;
    }
}

/// Tracks `MtlQueueManager` submission lifecycle and GPU capture state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MtlQueueManagerState {
    pub created_command_buffers: u64,
    pub submitted_command_buffers: u64,
    pub failed_commits: u64,
    pub capture_active: bool,
}

impl MtlQueueManagerState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn on_new_command_buffer(&mut self) {
        self.created_command_buffers += 1;
    }

    pub fn on_submit_result(&mut self, committed_ok: bool) {
        if committed_ok {
            self.submitted_command_buffers += 1;
        } else {
            self.failed_commits += 1;
        }
    }

    pub fn set_capture_active(&mut self, active: bool) {
        self.capture_active = active;
    }
}
