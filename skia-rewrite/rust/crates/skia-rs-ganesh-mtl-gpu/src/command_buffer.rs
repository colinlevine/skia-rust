//! Safe Rust command buffer encoder lifecycle and render-pass compatibility logic
//! for Ganesh Metal (`GrMtlCommandBuffer.mm`).

/// Apple `MTLCommandBufferStatus` (`NSUInteger`).
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum MtlCommandBufferStatus {
    NotEnqueued = 0,
    Enqueued = 1,
    Committed = 2,
    Scheduled = 3,
    Completed = 4,
    Error = 5,
}

impl MtlCommandBufferStatus {
    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::NotEnqueued),
            1 => Some(Self::Enqueued),
            2 => Some(Self::Committed),
            3 => Some(Self::Scheduled),
            4 => Some(Self::Completed),
            5 => Some(Self::Error),
            _ => None,
        }
    }

    pub const fn is_completed(self) -> bool {
        matches!(self, Self::Completed | Self::Error)
    }
}

/// Apple `MTLLoadAction` (`NSUInteger`).
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum MtlLoadAction {
    DontCare = 0,
    Load = 1,
    Clear = 2,
}

impl MtlLoadAction {
    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::DontCare),
            1 => Some(Self::Load),
            2 => Some(Self::Clear),
            _ => None,
        }
    }
}

/// Apple `MTLStoreAction` (`NSUInteger`).
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum MtlStoreAction {
    DontCare = 0,
    Store = 1,
    MultisampleResolve = 2,
    StoreAndMultisampleResolve = 3,
    Unknown = 4,
    CustomSampleDepthStore = 5,
}

impl MtlStoreAction {
    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::DontCare),
            1 => Some(Self::Store),
            2 => Some(Self::MultisampleResolve),
            3 => Some(Self::StoreAndMultisampleResolve),
            4 => Some(Self::Unknown),
            5 => Some(Self::CustomSampleDepthStore),
            _ => None,
        }
    }
}

/// Input parameters for checking whether two `MTLRenderPassAttachmentDescriptor`s
/// are mutually compatible for reusing the same `MTLRenderCommandEncoder`.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct AttachmentCompatInput {
    pub first_texture_id: u64,
    pub second_texture_id: u64,
    pub first_resolve_texture_id: u64,
    pub second_resolve_texture_id: u64,
    pub first_store_action: u32,
    pub second_store_action: u32,
    pub second_load_action: u32,
    pub second_doesnt_sample_first: bool,
    pub avail_macos_10_12_ios_10: bool,
}

/// Mirrors `compatible(first, second, pipelineState)` in `GrMtlCommandBuffer.mm`.
///
/// From the Metal Best Practices Guide:
/// Two render pass descriptors are compatible if:
/// * they share the same render targets
/// * the first's store actions are either Store or DontCare (or matching resolve actions)
/// * the second's load actions are either Load or DontCare
/// * the second doesn't sample from any render targets in the first
/// * both store actions are mutually compatible so the same encoder can be reused.
pub fn attachments_compatible(input: AttachmentCompatInput) -> bool {
    let render_targets_match = input.first_texture_id == input.second_texture_id;
    let first_store = MtlStoreAction::from_u32(input.first_store_action);
    let second_store = MtlStoreAction::from_u32(input.second_store_action);
    let second_load = MtlLoadAction::from_u32(input.second_load_action);

    let mut store_actions_valid = matches!(
        first_store,
        Some(MtlStoreAction::Store) | Some(MtlStoreAction::DontCare)
    );
    let load_actions_valid = matches!(
        second_load,
        Some(MtlLoadAction::Load) | Some(MtlLoadAction::DontCare)
    );

    let second_store_valid = match second_store {
        Some(MtlStoreAction::DontCare) => first_store == Some(MtlStoreAction::DontCare),
        Some(MtlStoreAction::Store) => {
            if input.avail_macos_10_12_ios_10 {
                matches!(
                    first_store,
                    Some(MtlStoreAction::Store) | Some(MtlStoreAction::StoreAndMultisampleResolve)
                )
            } else {
                first_store == Some(MtlStoreAction::Store)
            }
        }
        Some(MtlStoreAction::MultisampleResolve) => {
            let resolve_match = input.first_resolve_texture_id == input.second_resolve_texture_id;
            let valid = if input.avail_macos_10_12_ios_10 {
                resolve_match
                    && matches!(
                        first_store,
                        Some(MtlStoreAction::MultisampleResolve)
                            | Some(MtlStoreAction::StoreAndMultisampleResolve)
                    )
            } else {
                resolve_match && first_store == Some(MtlStoreAction::MultisampleResolve)
            };
            // When checking storeActionsValid initially we don't consider resolves,
            // so mirror upstream by resetting storeActionsValid here.
            store_actions_valid = valid;
            valid
        }
        Some(MtlStoreAction::StoreAndMultisampleResolve) => {
            if input.avail_macos_10_12_ios_10 {
                let valid = input.first_resolve_texture_id == input.second_resolve_texture_id
                    && first_store == Some(MtlStoreAction::StoreAndMultisampleResolve);
                store_actions_valid = valid;
                valid
            } else {
                true
            }
        }
        _ => true,
    };

    render_targets_match
        && (input.first_texture_id == 0
            || (store_actions_valid
                && load_actions_valid
                && input.second_doesnt_sample_first
                && second_store_valid))
}

/// Checks if both color[0] and stencil attachments are compatible to reuse the
/// active `MTLRenderCommandEncoder`.
pub fn can_reuse_render_encoder(
    has_previous_desc: bool,
    color: AttachmentCompatInput,
    stencil: AttachmentCompatInput,
) -> bool {
    has_previous_desc && attachments_compatible(color) && attachments_compatible(stencil)
}

/// Active encoder kind tracked by `CommandBufferState`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum ActiveEncoderKind {
    None = 0,
    Blit = 1,
    Render = 2,
}

/// Action recommended when requesting an encoder on a command buffer.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum EncoderAcquireAction {
    ReuseExisting = 0,
    EndAndCreateNew = 1,
    InvalidState = 2,
}

/// Commit action decision for `GrMtlCommandBuffer::commit`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct CommitPlan {
    pub can_commit: bool,
    pub end_active_encoders: bool,
    pub wait_until_completed: bool,
    pub wait_until_scheduled: bool,
}

/// Pure-Rust state machine for `GrMtlCommandBuffer`.
#[derive(Clone, Debug, Default)]
pub struct CommandBufferState {
    active_encoder: ActiveEncoderKind,
    has_work: bool,
    committed: bool,
    tracked_buffers: usize,
    tracked_surfaces: usize,
    pending_finished_callbacks: usize,
    signal_events_encoded: usize,
    wait_events_encoded: usize,
}

impl Default for ActiveEncoderKind {
    fn default() -> Self {
        Self::None
    }
}

impl CommandBufferState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn active_encoder(&self) -> ActiveEncoderKind {
        self.active_encoder
    }

    pub fn has_work(&self) -> bool {
        self.has_work
    }

    pub fn is_committed(&self) -> bool {
        self.committed
    }

    pub fn tracked_buffers(&self) -> usize {
        self.tracked_buffers
    }

    pub fn tracked_surfaces(&self) -> usize {
        self.tracked_surfaces
    }

    pub fn pending_finished_callbacks(&self) -> usize {
        self.pending_finished_callbacks
    }

    pub fn signal_events_encoded(&self) -> usize {
        self.signal_events_encoded
    }

    pub fn wait_events_encoded(&self) -> usize {
        self.wait_events_encoded
    }

    pub fn track_buffer(&mut self) {
        self.tracked_buffers += 1;
    }

    pub fn track_surface(&mut self) {
        self.tracked_surfaces += 1;
    }

    pub fn add_finished_callback(&mut self) {
        self.pending_finished_callbacks += 1;
    }

    pub fn clear_finished_callbacks(&mut self) {
        self.pending_finished_callbacks = 0;
    }

    pub fn release_resources(&mut self) {
        self.tracked_buffers = 0;
        self.tracked_surfaces = 0;
    }

    /// Requests acquisition of a blit command encoder.
    pub fn begin_blit_encoder(&mut self, mtl_status: u32) -> EncoderAcquireAction {
        if self.active_encoder == ActiveEncoderKind::Blit {
            return EncoderAcquireAction::ReuseExisting;
        }
        self.end_all_encoding();
        if mtl_status != MtlCommandBufferStatus::NotEnqueued as u32 {
            return EncoderAcquireAction::InvalidState;
        }
        self.active_encoder = ActiveEncoderKind::Blit;
        self.has_work = true;
        EncoderAcquireAction::EndAndCreateNew
    }

    /// Requests acquisition of a render command encoder, reusing the active one
    /// if `can_reuse` is true.
    pub fn begin_render_encoder(
        &mut self,
        mtl_status: u32,
        can_reuse: bool,
    ) -> EncoderAcquireAction {
        if self.active_encoder == ActiveEncoderKind::Render && can_reuse {
            return EncoderAcquireAction::ReuseExisting;
        }
        self.end_all_encoding();
        if mtl_status != MtlCommandBufferStatus::NotEnqueued as u32 {
            return EncoderAcquireAction::InvalidState;
        }
        self.active_encoder = ActiveEncoderKind::Render;
        self.has_work = true;
        EncoderAcquireAction::EndAndCreateNew
    }

    /// Ends any active blit or render command encoder.
    pub fn end_all_encoding(&mut self) -> ActiveEncoderKind {
        let prev = self.active_encoder;
        self.active_encoder = ActiveEncoderKind::None;
        prev
    }

    /// Transitions state for `encodeSignalEvent`.
    pub fn encode_signal_event(&mut self) -> ActiveEncoderKind {
        let ended = self.end_all_encoding();
        self.signal_events_encoded += 1;
        self.has_work = true;
        ended
    }

    /// Transitions state for `encodeWaitForEvent`.
    pub fn encode_wait_for_event(&mut self) -> ActiveEncoderKind {
        let ended = self.end_all_encoding();
        self.wait_events_encoded += 1;
        self.has_work = true;
        ended
    }

    /// Plans a command buffer commit matching `GrMtlCommandBuffer::commit`.
    pub fn plan_commit(
        &mut self,
        mtl_status: u32,
        wait_until_completed: bool,
        ios_wait_until_scheduled: bool,
    ) -> CommitPlan {
        let ended = self.end_all_encoding();
        let end_active_encoders = ended != ActiveEncoderKind::None;
        if mtl_status != MtlCommandBufferStatus::NotEnqueued as u32 {
            return CommitPlan {
                can_commit: false,
                end_active_encoders,
                wait_until_completed: false,
                wait_until_scheduled: false,
            };
        }
        self.committed = true;
        CommitPlan {
            can_commit: true,
            end_active_encoders,
            wait_until_completed,
            wait_until_scheduled: !wait_until_completed && ios_wait_until_scheduled,
        }
    }

    /// Evaluates whether a post-commit status represents success.
    pub fn commit_succeeded(post_commit_status: u32) -> bool {
        post_commit_status != MtlCommandBufferStatus::Error as u32
    }
}
