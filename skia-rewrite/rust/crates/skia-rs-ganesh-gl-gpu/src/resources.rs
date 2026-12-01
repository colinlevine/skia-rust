//! Safe Rust port of Ganesh GL resources & lifecycle:
//! - `GrGLAttachment.cpp`
//! - `GrGLBuffer.cpp`
//! - `GrGLTexture.cpp`
//! - `GrGLRenderTarget.cpp`
//! - `GrGLTextureRenderTarget.cpp`
//! - `GrGLSemaphore.cpp`
//! - `GrGLFinishCallbacks.cpp`

use std::collections::VecDeque;

use crate::gl_constants::{
    AccessPattern, BufferMapType, GlFormat, GpuBufferType, InvalidateBufferType, MapBufferType,
    MsFboType, ResolveDirection, TransferBufferType, GR_GL_ARRAY_BUFFER,
    GR_GL_DRAW_INDIRECT_BUFFER, GR_GL_DYNAMIC_READ, GR_GL_ELEMENT_ARRAY_BUFFER,
    GR_GL_MAP_INVALIDATE_BUFFER_BIT, GR_GL_MAP_READ_BIT, GR_GL_MAP_WRITE_BIT,
    GR_GL_PIXEL_PACK_BUFFER, GR_GL_PIXEL_PACK_TRANSFER_BUFFER_CHROMIUM, GR_GL_PIXEL_UNPACK_BUFFER,
    GR_GL_PIXEL_UNPACK_TRANSFER_BUFFER_CHROMIUM, GR_GL_READ_ONLY, GR_GL_STATIC_DRAW,
    GR_GL_STATIC_READ, GR_GL_STREAM_DRAW, GR_GL_STREAM_READ, GR_GL_WRITE_ONLY,
};

// ============================================================================
// 1. GrGLAttachment
// ============================================================================

/// Which GL renderbuffer storage entrypoint to invoke when allocating an attachment.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum RenderbufferStorageKind {
    Unsupported = 0,
    SingleSample = 1,
    StandardMsaa = 2,
    AppleMsaa = 3,
    ExtMsaa = 4,
}

/// Plans renderbuffer storage allocation for MSAA renderbuffers (`renderbuffer_storage_msaa`).
pub const fn plan_msaa_renderbuffer_storage(ms_fbo_type: MsFboType) -> RenderbufferStorageKind {
    match ms_fbo_type {
        MsFboType::Standard => RenderbufferStorageKind::StandardMsaa,
        MsFboType::EsApple => RenderbufferStorageKind::AppleMsaa,
        MsFboType::EsExtMsToTexture | MsFboType::EsImgMsToTexture => {
            RenderbufferStorageKind::ExtMsaa
        }
        MsFboType::None => RenderbufferStorageKind::Unsupported,
    }
}

/// Plans renderbuffer storage allocation for a stencil attachment (`GrGLAttachment::MakeStencil`).
pub const fn plan_stencil_renderbuffer_storage(
    sample_cnt: i32,
    ms_fbo_type: MsFboType,
) -> RenderbufferStorageKind {
    if sample_cnt > 1 {
        plan_msaa_renderbuffer_storage(ms_fbo_type)
    } else {
        RenderbufferStorageKind::SingleSample
    }
}

/// Formats an object debug label with Skia's `"_Skia_"` prefix when non-empty.
pub fn format_skia_object_label(label: &str) -> Option<String> {
    if label.is_empty() {
        None
    } else {
        let mut s = String::with_capacity(6 + label.len());
        s.push_str("_Skia_");
        s.push_str(label);
        Some(s)
    }
}

/// Formats a KHR debug label for texture creation (`set_khr_debug_label`): defaults to `"Skia"`.
pub fn format_khr_debug_label(label: &str) -> String {
    if label.is_empty() {
        String::from("Skia")
    } else {
        String::from(label)
    }
}

// ============================================================================
// 2. GrGLBuffer
// ============================================================================

/// Returns true if a GL buffer of `intended_type` can be created under `transfer_buffer_type`.
pub const fn can_create_gl_buffer(
    transfer_buffer_type: TransferBufferType,
    intended_type: GpuBufferType,
) -> bool {
    !(matches!(transfer_buffer_type, TransferBufferType::None)
        && matches!(
            intended_type,
            GpuBufferType::XferCpuToGpu | GpuBufferType::XferGpuToCpu
        ))
}

/// Exact port of `gr_to_gl_access_pattern` in `GrGLBuffer.cpp`.
pub const fn buffer_usage_enum(
    buffer_type: GpuBufferType,
    access_pattern: AccessPattern,
    transfer_buffer_type: TransferBufferType,
) -> u32 {
    let draw_usage = match access_pattern {
        // DYNAMIC_DRAW_PARAM == GR_GL_STREAM_DRAW (Chromium GPU process optimization)
        AccessPattern::Dynamic => GR_GL_STREAM_DRAW,
        AccessPattern::Static => GR_GL_STATIC_DRAW,
        AccessPattern::Stream => GR_GL_STREAM_DRAW,
    };
    let read_usage = match access_pattern {
        AccessPattern::Dynamic => GR_GL_DYNAMIC_READ,
        AccessPattern::Static => GR_GL_STATIC_READ,
        AccessPattern::Stream => GR_GL_STREAM_READ,
    };

    // GL_NV_pixel_buffer_object adds transfer buffers but not the related <usage> values.
    if matches!(transfer_buffer_type, TransferBufferType::NvPbo) {
        return draw_usage;
    }

    match buffer_type {
        GpuBufferType::Vertex
        | GpuBufferType::Index
        | GpuBufferType::DrawIndirect
        | GpuBufferType::XferCpuToGpu
        | GpuBufferType::Uniform => draw_usage,
        GpuBufferType::XferGpuToCpu => read_usage,
    }
}

/// Maps `GrGpuBufferType` + `TransferBufferType` to the GL buffer target enum used in `GrGLGpu`.
pub const fn buffer_target_enum(
    buffer_type: GpuBufferType,
    transfer_buffer_type: TransferBufferType,
) -> u32 {
    match buffer_type {
        GpuBufferType::Vertex => GR_GL_ARRAY_BUFFER,
        GpuBufferType::Index => GR_GL_ELEMENT_ARRAY_BUFFER,
        GpuBufferType::DrawIndirect => GR_GL_DRAW_INDIRECT_BUFFER,
        GpuBufferType::XferCpuToGpu => {
            if matches!(transfer_buffer_type, TransferBufferType::Chromium) {
                GR_GL_PIXEL_UNPACK_TRANSFER_BUFFER_CHROMIUM
            } else {
                GR_GL_PIXEL_UNPACK_BUFFER
            }
        }
        GpuBufferType::XferGpuToCpu => {
            if matches!(transfer_buffer_type, TransferBufferType::Chromium) {
                GR_GL_PIXEL_PACK_TRANSFER_BUFFER_CHROMIUM
            } else {
                GR_GL_PIXEL_PACK_BUFFER
            }
        }
        GpuBufferType::Uniform => 0,
    }
}

#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum BufferInvalidateKind {
    None = 0,
    NullBufferData = 1,
    InvalidateBufferData = 2,
}

/// Plans buffer invalidation (`invalidate_buffer` in `GrGLBuffer.cpp`).
pub const fn plan_buffer_invalidate(
    invalidate_type: InvalidateBufferType,
) -> BufferInvalidateKind {
    match invalidate_type {
        InvalidateBufferType::None => BufferInvalidateKind::None,
        InvalidateBufferType::NullData => BufferInvalidateKind::NullBufferData,
        InvalidateBufferType::Invalidate => BufferInvalidateKind::InvalidateBufferData,
    }
}

#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum BufferMapMethod {
    None = 0,
    MapBuffer = 1,
    MapBufferRange = 2,
    MapBufferSubData = 3,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct BufferMapPlan {
    pub method: BufferMapMethod,
    pub invalidate_kind: BufferInvalidateKind,
    pub access_flags: u32,
}

/// Plans `GrGLBuffer::onMap`.
pub const fn plan_buffer_map(
    map_buffer_type: MapBufferType,
    invalidate_buffer_type: InvalidateBufferType,
    map_type: BufferMapType,
) -> BufferMapPlan {
    match map_buffer_type {
        MapBufferType::None => BufferMapPlan {
            method: BufferMapMethod::None,
            invalidate_kind: BufferInvalidateKind::None,
            access_flags: 0,
        },
        MapBufferType::MapBuffer => {
            let inv = match map_type {
                BufferMapType::WriteDiscard => plan_buffer_invalidate(invalidate_buffer_type),
                BufferMapType::Read => BufferInvalidateKind::None,
            };
            let access = match map_type {
                BufferMapType::Read => GR_GL_READ_ONLY,
                BufferMapType::WriteDiscard => GR_GL_WRITE_ONLY,
            };
            BufferMapPlan {
                method: BufferMapMethod::MapBuffer,
                invalidate_kind: inv,
                access_flags: access,
            }
        }
        MapBufferType::MapBufferRange => {
            let access = match map_type {
                BufferMapType::Read => GR_GL_MAP_READ_BIT,
                BufferMapType::WriteDiscard => GR_GL_MAP_WRITE_BIT | GR_GL_MAP_INVALIDATE_BUFFER_BIT,
            };
            BufferMapPlan {
                method: BufferMapMethod::MapBufferRange,
                invalidate_kind: BufferInvalidateKind::None,
                access_flags: access,
            }
        }
        MapBufferType::Chromium => {
            let access = match map_type {
                BufferMapType::Read => GR_GL_READ_ONLY,
                BufferMapType::WriteDiscard => GR_GL_WRITE_ONLY,
            };
            BufferMapPlan {
                method: BufferMapMethod::MapBufferSubData,
                invalidate_kind: BufferInvalidateKind::None,
                access_flags: access,
            }
        }
    }
}

#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum BufferUnmapMethod {
    None = 0,
    UnmapBuffer = 1,
    UnmapBufferSubData = 2,
}

/// Plans `GrGLBuffer::onUnmap`.
pub const fn plan_buffer_unmap(map_buffer_type: MapBufferType) -> BufferUnmapMethod {
    match map_buffer_type {
        MapBufferType::None => BufferUnmapMethod::None,
        MapBufferType::MapBuffer | MapBufferType::MapBufferRange => BufferUnmapMethod::UnmapBuffer,
        MapBufferType::Chromium => BufferUnmapMethod::UnmapBufferSubData,
    }
}

/// Plans `GrGLBuffer::onUpdateData` invalidation step.
pub const fn plan_buffer_update_invalidate(
    preserve: bool,
    invalidate_buffer_type: InvalidateBufferType,
) -> BufferInvalidateKind {
    if preserve {
        BufferInvalidateKind::None
    } else {
        plan_buffer_invalidate(invalidate_buffer_type)
    }
}

// ============================================================================
// 3. GrGLTexture & GrGLRenderTarget & GrGLTextureRenderTarget
// ============================================================================

/// Exact port of `stencil_bits_to_format` in `GrGLRenderTarget.cpp`.
pub const fn stencil_bits_to_gl_format(stencil_bits: i32) -> GlFormat {
    match stencil_bits {
        8 => GlFormat::Depth24Stencil8,
        16 => GlFormat::StencilIndex16,
        _ => GlFormat::Unknown,
    }
}

/// Returns true if the render target wraps FBO 0 (`GrGLRenderTarget::setFlags`).
pub const fn rt_is_fbo0_flag(multisample_fbo_id: u32, single_sample_fbo_id: u32) -> bool {
    (multisample_fbo_id | single_sample_fbo_id) == 0
}

/// Returns true if a render target can attempt to attach a stencil buffer.
pub const fn rt_can_attempt_stencil(
    is_owned: bool,
    num_samples: i32,
    use_multisample_fbo: bool,
) -> bool {
    is_owned || (num_samples == 1 && use_multisample_fbo)
}

/// Computes `numSamplesNotInTexture` in `GrGLRenderTarget::dumpMemoryStatistics`.
pub const fn rt_samples_not_in_texture(
    total_memory_samples_per_pixel: i32,
    has_texture: bool,
) -> i32 {
    if has_texture {
        total_memory_samples_per_pixel - 1
    } else {
        total_memory_samples_per_pixel
    }
}

#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum DynamicMsaaAction {
    AlreadyReady = 0,
    Unsupported = 1,
    ReuseSingleSampleFbo = 2,
    CreateNewFboAndAttachment = 3,
}

/// Plans `GrGLRenderTarget::ensureDynamicMSAAAttachment`.
pub const fn plan_ensure_dynamic_msaa(
    multisample_fbo_id: u32,
    internal_sample_count: i32,
    msaa_resolves_automatically: bool,
    has_texture: bool,
) -> DynamicMsaaAction {
    if multisample_fbo_id != 0 {
        return DynamicMsaaAction::AlreadyReady;
    }
    if internal_sample_count <= 1 {
        return DynamicMsaaAction::Unsupported;
    }
    if msaa_resolves_automatically && has_texture {
        return DynamicMsaaAction::ReuseSingleSampleFbo;
    }
    DynamicMsaaAction::CreateNewFboAndAttachment
}

#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct RtBindPlan {
    pub fbo_id: u32,
    pub reconfigure_dmsaa_tex_attachment: bool,
    pub bind_texture0_first: bool,
    pub attach_tex_multisample: bool,
    pub tex_sample_count: i32,
    pub new_dmsaa_is_multisample: bool,
    pub bind_stencil: bool,
    pub attach_packed_depth: bool,
}

/// Plans `GrGLRenderTarget::bindInternal`.
#[allow(clippy::too_many_arguments)]
pub const fn plan_rt_bind_internal(
    single_sample_fbo_id: u32,
    multisample_fbo_id: u32,
    use_multisample_fbo: bool,
    dmsaa_r2t_is_multisample: bool,
    bind_texture0_when_changing_msaa: bool,
    rt_num_samples: i32,
    internal_msaa_count: i32,
    needs_stencil_bind: bool,
    has_stencil_attachment: bool,
    stencil_is_packed_depth_stencil: bool,
) -> RtBindPlan {
    let fbo_id = if use_multisample_fbo {
        multisample_fbo_id
    } else {
        single_sample_fbo_id
    };
    let reconfigure = single_sample_fbo_id != 0
        && single_sample_fbo_id == multisample_fbo_id
        && use_multisample_fbo != dmsaa_r2t_is_multisample;
    let tex_sample_count = if reconfigure && use_multisample_fbo {
        if rt_num_samples > 1 {
            rt_num_samples
        } else {
            internal_msaa_count
        }
    } else {
        0
    };
    let effective_needs_stencil = needs_stencil_bind || reconfigure;
    RtBindPlan {
        fbo_id,
        reconfigure_dmsaa_tex_attachment: reconfigure,
        bind_texture0_first: reconfigure && bind_texture0_when_changing_msaa,
        attach_tex_multisample: reconfigure && use_multisample_fbo,
        tex_sample_count,
        new_dmsaa_is_multisample: if reconfigure {
            use_multisample_fbo
        } else {
            dmsaa_r2t_is_multisample
        },
        bind_stencil: effective_needs_stencil,
        attach_packed_depth: effective_needs_stencil
            && has_stencil_attachment
            && stencil_is_packed_depth_stencil,
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct RtResolveBindPlan {
    pub read_use_multisample: bool,
    pub draw_use_multisample: bool,
}

/// Plans `GrGLRenderTarget::bindForResolve`.
pub const fn plan_rt_bind_for_resolve(direction: ResolveDirection) -> RtResolveBindPlan {
    match direction {
        ResolveDirection::MsaaToSingle => RtResolveBindPlan {
            read_use_multisample: true,
            draw_use_multisample: false,
        },
        ResolveDirection::SingleToMsaa => RtResolveBindPlan {
            read_use_multisample: false,
            draw_use_multisample: true,
        },
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct RtReleasePlan {
    pub delete_single_fbo: bool,
    pub delete_multisample_fbo: bool,
    pub delete_ms_color_rb: bool,
}

/// Plans `GrGLRenderTarget::onRelease`.
pub const fn plan_rt_release(
    is_borrowed: bool,
    single_sample_fbo_id: u32,
    multisample_fbo_id: u32,
    ms_color_rb_id: u32,
) -> RtReleasePlan {
    if is_borrowed {
        return RtReleasePlan {
            delete_single_fbo: false,
            delete_multisample_fbo: false,
            delete_ms_color_rb: false,
        };
    }
    RtReleasePlan {
        delete_single_fbo: single_sample_fbo_id != 0,
        delete_multisample_fbo: multisample_fbo_id != 0 && multisample_fbo_id != single_sample_fbo_id,
        delete_ms_color_rb: ms_color_rb_id != 0,
    }
}

/// Plans whether `GrGLTexture::onRelease` should delete the GL texture ID.
pub const fn should_delete_texture_on_release(tex_id: u32, is_borrowed: bool) -> bool {
    tex_id != 0 && !is_borrowed
}

/// Plans whether `GrGLSemaphore::~GrGLSemaphore` should delete the GL sync object.
pub const fn should_delete_semaphore_sync(has_sync: bool, is_owned: bool) -> bool {
    has_sync && is_owned
}

// ============================================================================
// 4. GrGLFinishCallbacks (Safe Rust FIFO Sync Callback Queue)
// ============================================================================

/// Entry stored inside [`FinishCallbackQueue`].
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct FinishCallbackEntry {
    pub callback_token: u64,
    pub sync_handle: usize,
    pub timer_query: i32,
}

/// Safe Rust queue managing the lifecycle and FIFO draining order of `GrGLFinishCallbacks`.
///
/// Mirrors the re-entrancy invariants of `GrGLFinishCallbacks.cpp`:
/// - `check()` stops at the first unfinished sync because GL fences signal in insertion order.
/// - Each ready entry is popped from the queue *before* invoking user callbacks so re-entrant
///   `check()` or `callAll()` invocations never double-fire or double-delete a sync.
#[derive(Debug, Default)]
pub struct FinishCallbackQueue {
    entries: VecDeque<FinishCallbackEntry>,
}

impl FinishCallbackQueue {
    pub fn new() -> Self {
        Self {
            entries: VecDeque::new(),
        }
    }

    pub fn push(&mut self, callback_token: u64, sync_handle: usize, timer_query: i32) {
        self.entries.push_back(FinishCallbackEntry {
            callback_token,
            sync_handle,
            timer_query,
        });
    }

    pub fn front(&self) -> Option<FinishCallbackEntry> {
        self.entries.front().copied()
    }

    pub fn pop_front(&mut self) -> Option<FinishCallbackEntry> {
        self.entries.pop_front()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Drains ready entries in FIFO order using `test_sync`, stopping at the first unfinished sync.
    /// Pops each ready entry before invoking `on_ready`.
    pub fn check_with<T, F>(&mut self, mut test_sync: T, mut on_ready: F)
    where
        T: FnMut(usize) -> bool,
        F: FnMut(FinishCallbackEntry),
    {
        while let Some(front) = self.entries.front().copied() {
            if !test_sync(front.sync_handle) {
                break;
            }
            self.entries.pop_front();
            on_ready(front);
        }
    }

    /// Drains all entries in FIFO order, popping each before calling `on_entry`.
    pub fn drain_all_with<F>(&mut self, mut on_entry: F)
    where
        F: FnMut(FinishCallbackEntry),
    {
        while let Some(entry) = self.entries.pop_front() {
            on_entry(entry);
        }
    }
}

/// Plans whether `callAll(do_delete)` should delete the sync and query timer results.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct FinishCallbackCleanupPlan {
    pub delete_sync: bool,
    pub query_timer: bool,
}

pub const fn plan_finish_callback_check_cleanup(
    has_sync: bool,
    timer_query: i32,
) -> FinishCallbackCleanupPlan {
    FinishCallbackCleanupPlan {
        delete_sync: has_sync,
        query_timer: timer_query != 0,
    }
}

pub const fn plan_finish_callback_call_all_cleanup(
    do_delete: bool,
    has_sync: bool,
    timer_query: i32,
) -> FinishCallbackCleanupPlan {
    let del = do_delete && has_sync;
    FinishCallbackCleanupPlan {
        delete_sync: del,
        query_timer: del && timer_query != 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_attachment_storage_plans() {
        assert_eq!(
            plan_stencil_renderbuffer_storage(1, MsFboType::None),
            RenderbufferStorageKind::SingleSample
        );
        assert_eq!(
            plan_stencil_renderbuffer_storage(4, MsFboType::Standard),
            RenderbufferStorageKind::StandardMsaa
        );
        assert_eq!(
            plan_stencil_renderbuffer_storage(4, MsFboType::EsApple),
            RenderbufferStorageKind::AppleMsaa
        );
        assert_eq!(
            plan_stencil_renderbuffer_storage(4, MsFboType::EsImgMsToTexture),
            RenderbufferStorageKind::ExtMsaa
        );
        assert_eq!(
            plan_msaa_renderbuffer_storage(MsFboType::EsExtMsToTexture),
            RenderbufferStorageKind::ExtMsaa
        );
        assert_eq!(
            plan_msaa_renderbuffer_storage(MsFboType::None),
            RenderbufferStorageKind::Unsupported
        );
    }

    #[test]
    fn test_labels() {
        assert_eq!(format_skia_object_label(""), None);
        assert_eq!(
            format_skia_object_label("MyBuf"),
            Some("_Skia_MyBuf".to_string())
        );
        assert_eq!(format_khr_debug_label(""), "Skia");
        assert_eq!(format_khr_debug_label("Custom"), "Custom");
    }

    #[test]
    fn test_buffer_usage_and_mapping() {
        assert!(!can_create_gl_buffer(
            TransferBufferType::None,
            GpuBufferType::XferCpuToGpu
        ));
        assert!(can_create_gl_buffer(
            TransferBufferType::None,
            GpuBufferType::Vertex
        ));
        assert_eq!(
            buffer_usage_enum(
                GpuBufferType::Vertex,
                AccessPattern::Dynamic,
                TransferBufferType::ArbPbo
            ),
            GR_GL_STREAM_DRAW
        );
        assert_eq!(
            buffer_usage_enum(
                GpuBufferType::XferGpuToCpu,
                AccessPattern::Dynamic,
                TransferBufferType::ArbPbo
            ),
            GR_GL_DYNAMIC_READ
        );
        // NV_PBO forces draw usage even for XferGpuToCpu
        assert_eq!(
            buffer_usage_enum(
                GpuBufferType::XferGpuToCpu,
                AccessPattern::Static,
                TransferBufferType::NvPbo
            ),
            GR_GL_STATIC_DRAW
        );

        let range_plan = plan_buffer_map(
            MapBufferType::MapBufferRange,
            InvalidateBufferType::NullData,
            BufferMapType::WriteDiscard,
        );
        assert_eq!(range_plan.method, BufferMapMethod::MapBufferRange);
        assert_eq!(
            range_plan.access_flags,
            GR_GL_MAP_WRITE_BIT | GR_GL_MAP_INVALIDATE_BUFFER_BIT
        );
        assert_eq!(range_plan.invalidate_kind, BufferInvalidateKind::None);

        let mb_plan = plan_buffer_map(
            MapBufferType::MapBuffer,
            InvalidateBufferType::Invalidate,
            BufferMapType::WriteDiscard,
        );
        assert_eq!(mb_plan.method, BufferMapMethod::MapBuffer);
        assert_eq!(mb_plan.invalidate_kind, BufferInvalidateKind::InvalidateBufferData);
        assert_eq!(mb_plan.access_flags, GR_GL_WRITE_ONLY);
    }

    #[test]
    fn test_render_target_plans() {
        assert_eq!(stencil_bits_to_gl_format(8), GlFormat::Depth24Stencil8);
        assert_eq!(stencil_bits_to_gl_format(16), GlFormat::StencilIndex16);
        assert_eq!(stencil_bits_to_gl_format(4), GlFormat::Unknown);

        assert!(rt_is_fbo0_flag(0, 0));
        assert!(!rt_is_fbo0_flag(0, 3));

        assert_eq!(
            plan_ensure_dynamic_msaa(0, 4, true, true),
            DynamicMsaaAction::ReuseSingleSampleFbo
        );
        assert_eq!(
            plan_ensure_dynamic_msaa(0, 4, false, true),
            DynamicMsaaAction::CreateNewFboAndAttachment
        );
        assert_eq!(
            plan_ensure_dynamic_msaa(0, 1, false, true),
            DynamicMsaaAction::Unsupported
        );
        assert_eq!(
            plan_ensure_dynamic_msaa(7, 4, false, true),
            DynamicMsaaAction::AlreadyReady
        );

        let bind_plan = plan_rt_bind_internal(5, 5, true, false, true, 1, 4, false, true, true);
        assert_eq!(bind_plan.fbo_id, 5);
        assert!(bind_plan.reconfigure_dmsaa_tex_attachment);
        assert!(bind_plan.bind_texture0_first);
        assert!(bind_plan.attach_tex_multisample);
        assert_eq!(bind_plan.tex_sample_count, 4);
        assert!(bind_plan.bind_stencil);
        assert!(bind_plan.attach_packed_depth);

        let rel = plan_rt_release(false, 5, 5, 0);
        assert!(rel.delete_single_fbo);
        assert!(!rel.delete_multisample_fbo);
        assert!(!rel.delete_ms_color_rb);

        let rel_borrowed = plan_rt_release(true, 5, 6, 7);
        assert!(!rel_borrowed.delete_single_fbo);
        assert!(!rel_borrowed.delete_multisample_fbo);
        assert!(!rel_borrowed.delete_ms_color_rb);
    }

    #[test]
    fn test_finish_callback_queue_fifo_and_early_stop() {
        let mut q = FinishCallbackQueue::new();
        q.push(1, 100, 0);
        q.push(2, 200, 10);
        q.push(3, 300, 20);

        let mut fired = Vec::new();
        // Sync 100 is ready, 200 is not ready, 300 would be ready but must NOT fire!
        q.check_with(
            |sync| sync == 100 || sync == 300,
            |entry| fired.push(entry.callback_token),
        );
        assert_eq!(fired, vec![1]);
        assert_eq!(q.len(), 2);

        q.drain_all_with(|entry| fired.push(entry.callback_token));
        assert_eq!(fired, vec![1, 2, 3]);
        assert!(q.is_empty());

        let cleanup_no_del = plan_finish_callback_call_all_cleanup(false, true, 10);
        assert!(!cleanup_no_del.delete_sync);
        assert!(!cleanup_no_del.query_timer);
        let cleanup_del = plan_finish_callback_call_all_cleanup(true, true, 10);
        assert!(cleanup_del.delete_sync);
        assert!(cleanup_del.query_timer);
    }
}
