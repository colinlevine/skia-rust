//! C++/Rust FFI exports for Phase 4B/5.5 Graphite Dawn (`skia-rs-graphite-dawn`).
//!
//! Invokes Dawn `webgpu.h` C API (`wgpu*`) directly under `#[cfg(feature = "dawn")]`
//! while delegating all pure planning/format/caps/tracking logic to the
//! `#![forbid(unsafe_code)]` crate `skia_rs_graphite_dawn`.

use core::ffi::c_void;
use core::ptr;
use core::slice;

use skia_rs_graphite_core::texture_format::{TextureFormat, TEXTURE_FORMAT_COUNT};
use skia_rs_graphite_dawn::caps::{
    self, DawnCapsInitOutput, DawnDeviceCapsInput, DawnFormatSupportEntry, DawnShaderCapsOutput,
    DawnTextureUsageResult, ExtractedDawnGraphicsDescs, DawnTextureResourceKeyWords,
};
use skia_rs_graphite_dawn::command_queue::{
    self, DawnEmulateLoadMsaaPlan, DawnIRect, DawnRenderPassInput, DawnStatsQueryStartPlan,
};
use skia_rs_graphite_dawn::formats;
#[cfg(feature = "dawn")]
use skia_rs_graphite_dawn::formats::ShaderCompilationMessage;
use skia_rs_graphite_dawn::pipelines::{self, DawnGraphicsPipelineInput};
use skia_rs_graphite_dawn::resources::{
    self, IntrinsicConstantsTracker, IntrinsicLookupResult,
};
use skia_rs_graphite_dawn::texture_info::{self, DawnTextureInfoData};
use skia_rs_graphite_dawn::ycbcr::{self, ImmutableSamplerInfoData, YcbcrVkDescriptor};

// ============================================================================
// Re-exported `#[repr(C)]` types for `gen-ffi-headers`
// ============================================================================

pub type SkiaRsDawnYcbcrVkDescriptor = YcbcrVkDescriptor;
pub type SkiaRsDawnImmutableSamplerInfo = ImmutableSamplerInfoData;
pub type SkiaRsDawnTextureInfoData = DawnTextureInfoData;
pub type SkiaRsDawnDeviceCapsInput = DawnDeviceCapsInput;
pub type SkiaRsDawnCapsInitOutput = DawnCapsInitOutput;
pub type SkiaRsDawnShaderCapsOutput = DawnShaderCapsOutput;
pub type SkiaRsDawnFormatSupportEntry = DawnFormatSupportEntry;
pub type SkiaRsDawnTextureUsageResult = DawnTextureUsageResult;
pub type SkiaRsDawnExtractedGraphicsDescs = ExtractedDawnGraphicsDescs;
pub type SkiaRsDawnTextureResourceKeyWords = DawnTextureResourceKeyWords;
pub type SkiaRsDawnIntrinsicLookupResult = IntrinsicLookupResult;
pub type SkiaRsDawnGraphicsPipelineInput = DawnGraphicsPipelineInput;
pub type SkiaRsDawnIRect = DawnIRect;
pub type SkiaRsDawnRenderPassInput = DawnRenderPassInput;
pub type SkiaRsDawnEmulateLoadMsaaPlan = DawnEmulateLoadMsaaPlan;
pub type SkiaRsDawnStatsQueryStartPlan = DawnStatsQueryStartPlan;

/// Callback invoked by Rust when logging a Dawn error message via C++ `SKIA_LOG_E`.
pub type SkiaRsDawnLogCallback =
    Option<unsafe extern "C" fn(ctx: *mut c_void, msg_ptr: *const u8, msg_len: usize)>;

/// Callback invoked by Rust when `wgpuDeviceCreateRenderPipelineAsync` finishes.
pub type SkiaRsDawnAsyncPipelineCallback = Option<
    unsafe extern "C" fn(
        status: u32,
        pipeline: *mut c_void,
        msg_ptr: *const u8,
        msg_len: usize,
        userdata: *mut c_void,
    ),
>;

/// Output of `skia_rs_graphite_dawn_create_graphics_pipeline`.
#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct SkiaRsDawnGraphicsPipelineOut {
    pub pipeline: *mut c_void,
    pub future_id: u64,
    pub uniform_bgl_index: u32,
    pub custom_tex_bgl: *mut c_void,
    pub used_single_tex_bgl: u8,
    pub used_async: u8,
    pub for_precompilation: u8,
    pub ok: u8,
}

/// One compute dispatch binding passed to `skia_rs_graphite_dawn_bind_compute_dispatch`.
#[repr(C)]
#[derive(Copy, Clone)]
pub struct SkiaRsDawnComputeBinding {
    pub binding: u32,
    /// 0 = buffer, 1 = texture_view, 2 = sampler
    pub kind: u8,
    pub handle: *mut c_void,
    pub offset: u64,
    pub size: u64,
}

/// One buffer-to-texture copy region passed to `skia_rs_graphite_dawn_copy_buffer_to_texture`.
#[repr(C)]
#[derive(Copy, Clone)]
pub struct SkiaRsDawnBufToTexCopy {
    pub buffer_offset: u64,
    pub buffer_row_bytes: u32,
    pub mip_level: u32,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// Flags returned by `skia_rs_graphite_dawn_end_stats_query`.
#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct SkiaRsDawnEndStatsFlags {
    pub abort_no_passes: u8,
    pub reset_query_buf: u8,
    pub queue_async_map: u8,
}

// ============================================================================
// Direct Dawn `webgpu.h` C ABI bindings (gated on `feature = "dawn"`)
// ============================================================================

#[cfg(feature = "dawn")]
#[allow(dead_code, non_camel_case_types, non_upper_case_globals)]
mod wgpu_abi {
    use core::ffi::c_void;
    use core::ptr;
    use core::slice;

    use skia_rs_graphite_dawn::command_queue::DawnErrorScopePopState;
    use skia_rs_graphite_dawn::ycbcr::YcbcrVkDescriptor;

    pub const WGPU_STRLEN: usize = usize::MAX;
    pub const WGPU_WHOLE_SIZE: u64 = u64::MAX;
    pub const WGPU_WHOLE_MAP_SIZE: usize = usize::MAX;
    pub const WGPU_LIMIT_U32_UNDEFINED: u32 = u32::MAX;
    pub const WGPU_LIMIT_U64_UNDEFINED: u64 = u64::MAX;
    pub const WGPU_MIP_LEVEL_COUNT_UNDEFINED: u32 = u32::MAX;
    pub const WGPU_ARRAY_LAYER_COUNT_UNDEFINED: u32 = u32::MAX;
    pub const WGPU_DEPTH_SLICE_UNDEFINED: u32 = u32::MAX;
    pub const WGPU_QUERY_SET_INDEX_UNDEFINED: u32 = u32::MAX;
    pub const WGPU_COPY_STRIDE_UNDEFINED: u32 = u32::MAX;

    // WGPUSType
    pub const WGPUSType_ShaderSourceWGSL: u32 = 0x2;
    pub const WGPUSType_CompatibilityModeLimits: u32 = 0xF;
    pub const WGPUSType_DawnRenderPassSampleCount: u32 = 0x5000F;
    pub const WGPUSType_ColorTargetStateExpandResolveTextureDawn: u32 = 0x5001A;
    pub const WGPUSType_RenderPassRenderAreaRect: u32 = 0x5001B;
    pub const WGPUSType_StaticSamplerBindingLayout: u32 = 0x50035;
    pub const WGPUSType_YCbCrVkDescriptor: u32 = 0x50036;
    pub const WGPUSType_DawnTexelCopyBufferRowAlignmentLimits: u32 = 0x5003A;
    pub const WGPUSType_RenderPassDescriptorResolveRect: u32 = 0x50044;

    // WGPUFeatureName
    pub const WGPUFeatureName_CoreFeaturesAndLimits: u32 = 0x1;
    pub const WGPUFeatureName_TextureCompressionBC: u32 = 0x4;
    pub const WGPUFeatureName_TextureCompressionETC2: u32 = 0x6;
    pub const WGPUFeatureName_TimestampQuery: u32 = 0x9;
    pub const WGPUFeatureName_ShaderF16: u32 = 0xB;
    pub const WGPUFeatureName_RG11B10UfloatRenderable: u32 = 0xC;
    pub const WGPUFeatureName_BGRA8UnormStorage: u32 = 0xD;
    pub const WGPUFeatureName_Float32Filterable: u32 = 0xE;
    pub const WGPUFeatureName_Float32Blendable: u32 = 0xF;
    pub const WGPUFeatureName_DualSourceBlending: u32 = 0x11;
    pub const WGPUFeatureName_Subgroups: u32 = 0x12;
    pub const WGPUFeatureName_TextureFormatsTier1: u32 = 0x13;
    pub const WGPUFeatureName_TextureFormatsTier2: u32 = 0x14;
    pub const WGPUFeatureName_TransientAttachments: u32 = 0x50006;
    pub const WGPUFeatureName_MSAARenderToSingleSampled: u32 = 0x50007;
    pub const WGPUFeatureName_Unorm16TextureFormats: u32 = 0x5000C;
    pub const WGPUFeatureName_FramebufferFetch: u32 = 0x50012;
    pub const WGPUFeatureName_BufferMapExtendedUsages: u32 = 0x50013;
    pub const WGPUFeatureName_YCbCrVulkanSamplers: u32 = 0x5002D;
    pub const WGPUFeatureName_DawnLoadResolveTexture: u32 = 0x5002F;
    pub const WGPUFeatureName_DawnPartialLoadResolveTexture: u32 = 0x50030;
    pub const WGPUFeatureName_DawnTexelCopyBufferRowAlignment: u32 = 0x50032;
    pub const WGPUFeatureName_RenderPassRenderArea: u32 = 0x5003E;
    pub const WGPUFeatureName_DawnAllowUndefinedLoadStoreOp: u32 = 0x50040;

    pub const WGPUWGSLLanguageFeatureName_SubgroupId: u32 = 6;
    pub const WGPUCallbackMode_WaitAnyOnly: u32 = 1;
    pub const WGPUErrorFilter_Validation: u32 = 1;
    pub const WGPUErrorFilter_OutOfMemory: u32 = 2;
    pub const WGPUErrorFilter_Internal: u32 = 3;
    pub const WGPUWaitStatus_Success: u32 = 1;
    pub const WGPUStatus_Success: u32 = 1;
    pub const WGPUQueryType_Timestamp: u32 = 2;
    pub const WGPUOptionalBool_False: u32 = 0;
    pub const WGPUOptionalBool_True: u32 = 1;
    pub const WGPUOptionalBool_Undefined: u32 = 2;
    pub const WGPUColorWriteMask_All: u64 = 0xF;
    pub const WGPUShaderStage_Fragment: u64 = 0x2;
    pub const WGPUSamplerBindingType_Filtering: u32 = 2;
    pub const WGPUTextureSampleType_Float: u32 = 2;
    pub const WGPUTextureViewDimension_2D: u32 = 2;
    pub const WGPUCompareFunction_Always: u32 = 8;
    pub const WGPUFrontFace_CCW: u32 = 1;
    pub const WGPUCullMode_None: u32 = 1;
    pub const WGPUPrimitiveTopology_TriangleStrip: u32 = 5;
    pub const WGPULoadOp_Load: u32 = 1;
    pub const WGPUStoreOp_Store: u32 = 1;

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct WGPUStringView {
        pub data: *const u8,
        pub length: usize,
    }
    impl WGPUStringView {
        pub const EMPTY: Self = Self {
            data: ptr::null(),
            length: WGPU_STRLEN,
        };
        pub fn from_bytes(b: &[u8]) -> Self {
            Self {
                data: b.as_ptr(),
                length: b.len(),
            }
        }
        pub fn from_str(s: &str) -> Self {
            Self::from_bytes(s.as_bytes())
        }
        pub unsafe fn from_opt_raw(ptr: *const u8, len: usize) -> Self {
            if ptr.is_null() {
                Self::EMPTY
            } else {
                Self {
                    data: ptr,
                    length: len,
                }
            }
        }
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct WGPUChainedStruct {
        pub next: *mut WGPUChainedStruct,
        pub s_type: u32,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct WGPUFuture {
        pub id: u64,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct WGPUFutureWaitInfo {
        pub future: WGPUFuture,
        pub completed: u32,
    }

    #[repr(C)]
    pub struct WGPUAdapterInfo {
        pub next_in_chain: *mut WGPUChainedStruct,
        pub vendor: WGPUStringView,
        pub architecture: WGPUStringView,
        pub device: WGPUStringView,
        pub description: WGPUStringView,
        pub backend_type: u32,
        pub adapter_type: u32,
        pub vendor_id: u32,
        pub device_id: u32,
        pub subgroup_min_size: u32,
        pub subgroup_max_size: u32,
    }
    impl Default for WGPUAdapterInfo {
        fn default() -> Self {
            Self {
                next_in_chain: ptr::null_mut(),
                vendor: WGPUStringView::EMPTY,
                architecture: WGPUStringView::EMPTY,
                device: WGPUStringView::EMPTY,
                description: WGPUStringView::EMPTY,
                backend_type: 0,
                adapter_type: 0,
                vendor_id: 0,
                device_id: 0,
                subgroup_min_size: 0,
                subgroup_max_size: 0,
            }
        }
    }

    #[repr(C)]
    pub struct WGPULimits {
        pub next_in_chain: *mut WGPUChainedStruct,
        pub max_texture_dimension_1d: u32,
        pub max_texture_dimension_2d: u32,
        pub max_texture_dimension_3d: u32,
        pub max_texture_array_layers: u32,
        pub max_bind_groups: u32,
        pub max_bind_groups_plus_vertex_buffers: u32,
        pub max_bindings_per_bind_group: u32,
        pub max_dynamic_uniform_buffers_per_pipeline_layout: u32,
        pub max_dynamic_storage_buffers_per_pipeline_layout: u32,
        pub max_sampled_textures_per_shader_stage: u32,
        pub max_samplers_per_shader_stage: u32,
        pub max_storage_buffers_per_shader_stage: u32,
        pub max_storage_textures_per_shader_stage: u32,
        pub max_uniform_buffers_per_shader_stage: u32,
        pub max_uniform_buffer_binding_size: u64,
        pub max_storage_buffer_binding_size: u64,
        pub min_uniform_buffer_offset_alignment: u32,
        pub min_storage_buffer_offset_alignment: u32,
        pub max_vertex_buffers: u32,
        pub max_buffer_size: u64,
        pub max_vertex_attributes: u32,
        pub max_vertex_buffer_array_stride: u32,
        pub max_inter_stage_shader_variables: u32,
        pub max_color_attachments: u32,
        pub max_color_attachment_bytes_per_sample: u32,
        pub max_compute_workgroup_storage_size: u32,
        pub max_compute_invocations_per_workgroup: u32,
        pub max_compute_workgroup_size_x: u32,
        pub max_compute_workgroup_size_y: u32,
        pub max_compute_workgroup_size_z: u32,
        pub max_compute_workgroups_per_dimension: u32,
        pub max_immediate_size: u32,
    }
    impl Default for WGPULimits {
        fn default() -> Self {
            Self {
                next_in_chain: ptr::null_mut(),
                max_texture_dimension_1d: WGPU_LIMIT_U32_UNDEFINED,
                max_texture_dimension_2d: WGPU_LIMIT_U32_UNDEFINED,
                max_texture_dimension_3d: WGPU_LIMIT_U32_UNDEFINED,
                max_texture_array_layers: WGPU_LIMIT_U32_UNDEFINED,
                max_bind_groups: WGPU_LIMIT_U32_UNDEFINED,
                max_bind_groups_plus_vertex_buffers: WGPU_LIMIT_U32_UNDEFINED,
                max_bindings_per_bind_group: WGPU_LIMIT_U32_UNDEFINED,
                max_dynamic_uniform_buffers_per_pipeline_layout: WGPU_LIMIT_U32_UNDEFINED,
                max_dynamic_storage_buffers_per_pipeline_layout: WGPU_LIMIT_U32_UNDEFINED,
                max_sampled_textures_per_shader_stage: WGPU_LIMIT_U32_UNDEFINED,
                max_samplers_per_shader_stage: WGPU_LIMIT_U32_UNDEFINED,
                max_storage_buffers_per_shader_stage: WGPU_LIMIT_U32_UNDEFINED,
                max_storage_textures_per_shader_stage: WGPU_LIMIT_U32_UNDEFINED,
                max_uniform_buffers_per_shader_stage: WGPU_LIMIT_U32_UNDEFINED,
                max_uniform_buffer_binding_size: WGPU_LIMIT_U64_UNDEFINED,
                max_storage_buffer_binding_size: WGPU_LIMIT_U64_UNDEFINED,
                min_uniform_buffer_offset_alignment: WGPU_LIMIT_U32_UNDEFINED,
                min_storage_buffer_offset_alignment: WGPU_LIMIT_U32_UNDEFINED,
                max_vertex_buffers: WGPU_LIMIT_U32_UNDEFINED,
                max_buffer_size: WGPU_LIMIT_U64_UNDEFINED,
                max_vertex_attributes: WGPU_LIMIT_U32_UNDEFINED,
                max_vertex_buffer_array_stride: WGPU_LIMIT_U32_UNDEFINED,
                max_inter_stage_shader_variables: WGPU_LIMIT_U32_UNDEFINED,
                max_color_attachments: WGPU_LIMIT_U32_UNDEFINED,
                max_color_attachment_bytes_per_sample: WGPU_LIMIT_U32_UNDEFINED,
                max_compute_workgroup_storage_size: WGPU_LIMIT_U32_UNDEFINED,
                max_compute_invocations_per_workgroup: WGPU_LIMIT_U32_UNDEFINED,
                max_compute_workgroup_size_x: WGPU_LIMIT_U32_UNDEFINED,
                max_compute_workgroup_size_y: WGPU_LIMIT_U32_UNDEFINED,
                max_compute_workgroup_size_z: WGPU_LIMIT_U32_UNDEFINED,
                max_compute_workgroups_per_dimension: WGPU_LIMIT_U32_UNDEFINED,
                max_immediate_size: WGPU_LIMIT_U32_UNDEFINED,
            }
        }
    }

    #[repr(C)]
    pub struct WGPUCompatibilityModeLimits {
        pub chain: WGPUChainedStruct,
        pub max_storage_buffers_in_vertex_stage: u32,
        pub max_storage_textures_in_vertex_stage: u32,
        pub max_storage_buffers_in_fragment_stage: u32,
        pub max_storage_textures_in_fragment_stage: u32,
    }
    impl Default for WGPUCompatibilityModeLimits {
        fn default() -> Self {
            Self {
                chain: WGPUChainedStruct {
                    next: ptr::null_mut(),
                    s_type: WGPUSType_CompatibilityModeLimits,
                },
                max_storage_buffers_in_vertex_stage: WGPU_LIMIT_U32_UNDEFINED,
                max_storage_textures_in_vertex_stage: WGPU_LIMIT_U32_UNDEFINED,
                max_storage_buffers_in_fragment_stage: WGPU_LIMIT_U32_UNDEFINED,
                max_storage_textures_in_fragment_stage: WGPU_LIMIT_U32_UNDEFINED,
            }
        }
    }

    #[repr(C)]
    pub struct WGPUDawnTexelCopyBufferRowAlignmentLimits {
        pub chain: WGPUChainedStruct,
        pub min_texel_copy_buffer_row_alignment: u32,
    }
    impl Default for WGPUDawnTexelCopyBufferRowAlignmentLimits {
        fn default() -> Self {
            Self {
                chain: WGPUChainedStruct {
                    next: ptr::null_mut(),
                    s_type: WGPUSType_DawnTexelCopyBufferRowAlignmentLimits,
                },
                min_texel_copy_buffer_row_alignment: WGPU_LIMIT_U32_UNDEFINED,
            }
        }
    }

    #[repr(C)]
    pub struct WGPUShaderSourceWGSL {
        pub chain: WGPUChainedStruct,
        pub code: WGPUStringView,
    }

    #[repr(C)]
    pub struct WGPUShaderModuleDescriptor {
        pub next_in_chain: *mut WGPUChainedStruct,
        pub label: WGPUStringView,
    }

    #[repr(C)]
    pub struct WGPUCompilationMessage {
        pub next_in_chain: *mut WGPUChainedStruct,
        pub message: WGPUStringView,
        pub msg_type: u32,
        pub line_num: u64,
        pub line_pos: u64,
        pub offset: u64,
        pub length: u64,
    }

    #[repr(C)]
    pub struct WGPUCompilationInfo {
        pub next_in_chain: *mut WGPUChainedStruct,
        pub message_count: usize,
        pub messages: *const WGPUCompilationMessage,
    }

    pub type WGPUCompilationInfoCallback = Option<
        unsafe extern "C" fn(
            status: u32,
            info: *const WGPUCompilationInfo,
            userdata1: *mut c_void,
            userdata2: *mut c_void,
        ),
    >;

    #[repr(C)]
    pub struct WGPUCompilationInfoCallbackInfo {
        pub next_in_chain: *mut WGPUChainedStruct,
        pub mode: u32,
        pub callback: WGPUCompilationInfoCallback,
        pub userdata1: *mut c_void,
        pub userdata2: *mut c_void,
    }

    pub type WGPUPopErrorScopeCallback = Option<
        unsafe extern "C" fn(
            status: u32,
            err_type: u32,
            message: WGPUStringView,
            userdata1: *mut c_void,
            userdata2: *mut c_void,
        ),
    >;

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct WGPUPopErrorScopeCallbackInfo {
        pub next_in_chain: *mut WGPUChainedStruct,
        pub mode: u32,
        pub callback: WGPUPopErrorScopeCallback,
        pub userdata1: *mut c_void,
        pub userdata2: *mut c_void,
    }

    pub type WGPUQueueWorkDoneCallback = Option<
        unsafe extern "C" fn(
            status: u32,
            message: WGPUStringView,
            userdata1: *mut c_void,
            userdata2: *mut c_void,
        ),
    >;

    #[repr(C)]
    pub struct WGPUQueueWorkDoneCallbackInfo {
        pub next_in_chain: *mut WGPUChainedStruct,
        pub mode: u32,
        pub callback: WGPUQueueWorkDoneCallback,
        pub userdata1: *mut c_void,
        pub userdata2: *mut c_void,
    }

    pub type WGPUCreateRenderPipelineAsyncCallback = Option<
        unsafe extern "C" fn(
            status: u32,
            pipeline: *mut c_void,
            message: WGPUStringView,
            userdata1: *mut c_void,
            userdata2: *mut c_void,
        ),
    >;

    #[repr(C)]
    pub struct WGPUCreateRenderPipelineAsyncCallbackInfo {
        pub next_in_chain: *mut WGPUChainedStruct,
        pub mode: u32,
        pub callback: WGPUCreateRenderPipelineAsyncCallback,
        pub userdata1: *mut c_void,
        pub userdata2: *mut c_void,
    }

    #[repr(C)]
    pub struct WGPUBufferDescriptor {
        pub next_in_chain: *mut WGPUChainedStruct,
        pub label: WGPUStringView,
        pub usage: u64,
        pub size: u64,
        pub mapped_at_creation: u32,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct WGPUExtent3D {
        pub width: u32,
        pub height: u32,
        pub depth_or_array_layers: u32,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct WGPUOrigin3D {
        pub x: u32,
        pub y: u32,
        pub z: u32,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct WGPUOrigin2D {
        pub x: u32,
        pub y: u32,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct WGPUExtent2D {
        pub width: u32,
        pub height: u32,
    }

    #[repr(C)]
    pub struct WGPUTextureDescriptor {
        pub next_in_chain: *mut WGPUChainedStruct,
        pub label: WGPUStringView,
        pub usage: u64,
        pub dimension: u32,
        pub size: WGPUExtent3D,
        pub format: u32,
        pub mip_level_count: u32,
        pub sample_count: u32,
        pub view_format_count: usize,
        pub view_formats: *const u32,
    }

    #[repr(C)]
    pub struct WGPUTextureViewDescriptor {
        pub next_in_chain: *mut WGPUChainedStruct,
        pub label: WGPUStringView,
        pub format: u32,
        pub dimension: u32,
        pub base_mip_level: u32,
        pub mip_level_count: u32,
        pub base_array_layer: u32,
        pub array_layer_count: u32,
        pub aspect: u32,
        pub usage: u64,
    }
    impl Default for WGPUTextureViewDescriptor {
        fn default() -> Self {
            Self {
                next_in_chain: ptr::null_mut(),
                label: WGPUStringView::EMPTY,
                format: 0,
                dimension: 0,
                base_mip_level: 0,
                mip_level_count: WGPU_MIP_LEVEL_COUNT_UNDEFINED,
                base_array_layer: 0,
                array_layer_count: WGPU_ARRAY_LAYER_COUNT_UNDEFINED,
                aspect: 0,
                usage: 0,
            }
        }
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct WGPUYCbCrVkDescriptor {
        pub chain: WGPUChainedStruct,
        pub vk_format: u32,
        pub vk_ycbcr_model: u32,
        pub vk_ycbcr_range: u32,
        pub vk_component_swizzle_red: u32,
        pub vk_component_swizzle_green: u32,
        pub vk_component_swizzle_blue: u32,
        pub vk_component_swizzle_alpha: u32,
        pub vk_x_chroma_offset: u32,
        pub vk_y_chroma_offset: u32,
        pub vk_chroma_filter: u32,
        pub force_explicit_reconstruction: u32,
        pub external_format: u64,
    }
    impl WGPUYCbCrVkDescriptor {
        pub fn from_ycbcr(d: &YcbcrVkDescriptor) -> Self {
            Self {
                chain: WGPUChainedStruct {
                    next: ptr::null_mut(),
                    s_type: WGPUSType_YCbCrVkDescriptor,
                },
                vk_format: d.vk_format,
                vk_ycbcr_model: d.vk_ycbcr_model,
                vk_ycbcr_range: d.vk_ycbcr_range,
                vk_component_swizzle_red: d.vk_component_swizzle_red,
                vk_component_swizzle_green: d.vk_component_swizzle_green,
                vk_component_swizzle_blue: d.vk_component_swizzle_blue,
                vk_component_swizzle_alpha: d.vk_component_swizzle_alpha,
                vk_x_chroma_offset: d.vk_x_chroma_offset,
                vk_y_chroma_offset: d.vk_y_chroma_offset,
                vk_chroma_filter: d.vk_chroma_filter,
                force_explicit_reconstruction: (d.force_explicit_reconstruction != 0) as u32,
                external_format: d.external_format,
            }
        }
    }

    #[repr(C)]
    pub struct WGPUSamplerDescriptor {
        pub next_in_chain: *mut WGPUChainedStruct,
        pub label: WGPUStringView,
        pub address_mode_u: u32,
        pub address_mode_v: u32,
        pub address_mode_w: u32,
        pub mag_filter: u32,
        pub min_filter: u32,
        pub mipmap_filter: u32,
        pub lod_min_clamp: f32,
        pub lod_max_clamp: f32,
        pub compare: u32,
        pub max_anisotropy: u16,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct WGPUStaticSamplerBindingLayout {
        pub chain: WGPUChainedStruct,
        pub sampler: *mut c_void,
        pub sampled_texture_binding: u32,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct WGPUBufferBindingLayout {
        pub next_in_chain: *mut WGPUChainedStruct,
        pub binding_type: u32,
        pub has_dynamic_offset: u32,
        pub min_binding_size: u64,
    }
    impl Default for WGPUBufferBindingLayout {
        fn default() -> Self {
            Self {
                next_in_chain: ptr::null_mut(),
                binding_type: 0, // BindingNotUsed
                has_dynamic_offset: 0,
                min_binding_size: 0,
            }
        }
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct WGPUSamplerBindingLayout {
        pub next_in_chain: *mut WGPUChainedStruct,
        pub binding_type: u32,
    }
    impl Default for WGPUSamplerBindingLayout {
        fn default() -> Self {
            Self {
                next_in_chain: ptr::null_mut(),
                binding_type: 0, // BindingNotUsed
            }
        }
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct WGPUTextureBindingLayout {
        pub next_in_chain: *mut WGPUChainedStruct,
        pub sample_type: u32,
        pub view_dimension: u32,
        pub multisampled: u32,
    }
    impl Default for WGPUTextureBindingLayout {
        fn default() -> Self {
            Self {
                next_in_chain: ptr::null_mut(),
                sample_type: 0, // BindingNotUsed
                view_dimension: 0,
                multisampled: 0,
            }
        }
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct WGPUStorageTextureBindingLayout {
        pub next_in_chain: *mut WGPUChainedStruct,
        pub access: u32,
        pub format: u32,
        pub view_dimension: u32,
    }
    impl Default for WGPUStorageTextureBindingLayout {
        fn default() -> Self {
            Self {
                next_in_chain: ptr::null_mut(),
                access: 0, // BindingNotUsed
                format: 0,
                view_dimension: 0,
            }
        }
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct WGPUBindGroupLayoutEntry {
        pub next_in_chain: *mut WGPUChainedStruct,
        pub binding: u32,
        pub visibility: u64,
        pub binding_array_size: u32,
        pub buffer: WGPUBufferBindingLayout,
        pub sampler: WGPUSamplerBindingLayout,
        pub texture: WGPUTextureBindingLayout,
        pub storage_texture: WGPUStorageTextureBindingLayout,
    }
    impl Default for WGPUBindGroupLayoutEntry {
        fn default() -> Self {
            Self {
                next_in_chain: ptr::null_mut(),
                binding: 0,
                visibility: 0,
                binding_array_size: 0,
                buffer: WGPUBufferBindingLayout::default(),
                sampler: WGPUSamplerBindingLayout::default(),
                texture: WGPUTextureBindingLayout::default(),
                storage_texture: WGPUStorageTextureBindingLayout::default(),
            }
        }
    }

    #[repr(C)]
    pub struct WGPUBindGroupLayoutDescriptor {
        pub next_in_chain: *mut WGPUChainedStruct,
        pub label: WGPUStringView,
        pub entry_count: usize,
        pub entries: *const WGPUBindGroupLayoutEntry,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct WGPUBindGroupEntry {
        pub next_in_chain: *mut WGPUChainedStruct,
        pub binding: u32,
        pub buffer: *mut c_void,
        pub offset: u64,
        pub size: u64,
        pub sampler: *mut c_void,
        pub texture_view: *mut c_void,
    }
    impl Default for WGPUBindGroupEntry {
        fn default() -> Self {
            Self {
                next_in_chain: ptr::null_mut(),
                binding: 0,
                buffer: ptr::null_mut(),
                offset: 0,
                size: WGPU_WHOLE_SIZE,
                sampler: ptr::null_mut(),
                texture_view: ptr::null_mut(),
            }
        }
    }

    #[repr(C)]
    pub struct WGPUBindGroupDescriptor {
        pub next_in_chain: *mut WGPUChainedStruct,
        pub label: WGPUStringView,
        pub layout: *mut c_void,
        pub entry_count: usize,
        pub entries: *const WGPUBindGroupEntry,
    }

    #[repr(C)]
    pub struct WGPUPipelineLayoutDescriptor {
        pub next_in_chain: *mut WGPUChainedStruct,
        pub label: WGPUStringView,
        pub bind_group_layout_count: usize,
        pub bind_group_layouts: *const *mut c_void,
        pub immediate_size: u32,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct WGPUVertexAttribute {
        pub next_in_chain: *mut WGPUChainedStruct,
        pub format: u32,
        pub offset: u64,
        pub shader_location: u32,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct WGPUVertexBufferLayout {
        pub next_in_chain: *mut WGPUChainedStruct,
        pub step_mode: u32,
        pub array_stride: u64,
        pub attribute_count: usize,
        pub attributes: *const WGPUVertexAttribute,
    }

    #[repr(C)]
    pub struct WGPUVertexState {
        pub next_in_chain: *mut WGPUChainedStruct,
        pub module: *mut c_void,
        pub entry_point: WGPUStringView,
        pub constant_count: usize,
        pub constants: *const c_void,
        pub buffer_count: usize,
        pub buffers: *const WGPUVertexBufferLayout,
    }

    #[repr(C)]
    pub struct WGPUPrimitiveState {
        pub next_in_chain: *mut WGPUChainedStruct,
        pub topology: u32,
        pub strip_index_format: u32,
        pub front_face: u32,
        pub cull_mode: u32,
        pub unclipped_depth: u32,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct WGPUStencilFaceState {
        pub compare: u32,
        pub fail_op: u32,
        pub depth_fail_op: u32,
        pub pass_op: u32,
    }

    #[repr(C)]
    pub struct WGPUDepthStencilState {
        pub next_in_chain: *mut WGPUChainedStruct,
        pub format: u32,
        pub depth_write_enabled: u32,
        pub depth_compare: u32,
        pub stencil_front: WGPUStencilFaceState,
        pub stencil_back: WGPUStencilFaceState,
        pub stencil_read_mask: u32,
        pub stencil_write_mask: u32,
        pub depth_bias: i32,
        pub depth_bias_slope_scale: f32,
        pub depth_bias_clamp: f32,
    }
    impl Default for WGPUDepthStencilState {
        fn default() -> Self {
            Self {
                next_in_chain: ptr::null_mut(),
                format: 0,
                depth_write_enabled: WGPUOptionalBool_Undefined,
                depth_compare: 0,
                stencil_front: WGPUStencilFaceState::default(),
                stencil_back: WGPUStencilFaceState::default(),
                stencil_read_mask: 0xFFFF_FFFF,
                stencil_write_mask: 0xFFFF_FFFF,
                depth_bias: 0,
                depth_bias_slope_scale: 0.0,
                depth_bias_clamp: 0.0,
            }
        }
    }

    #[repr(C)]
    pub struct WGPUMultisampleState {
        pub next_in_chain: *mut WGPUChainedStruct,
        pub count: u32,
        pub mask: u32,
        pub alpha_to_coverage_enabled: u32,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct WGPUBlendComponent {
        pub operation: u32,
        pub src_factor: u32,
        pub dst_factor: u32,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct WGPUBlendState {
        pub color: WGPUBlendComponent,
        pub alpha: WGPUBlendComponent,
    }

    #[repr(C)]
    pub struct WGPUColorTargetStateExpandResolveTextureDawn {
        pub chain: WGPUChainedStruct,
        pub enabled: u32,
    }

    #[repr(C)]
    pub struct WGPUColorTargetState {
        pub next_in_chain: *mut WGPUChainedStruct,
        pub format: u32,
        pub blend: *const WGPUBlendState,
        pub write_mask: u64,
    }

    #[repr(C)]
    pub struct WGPUFragmentState {
        pub next_in_chain: *mut WGPUChainedStruct,
        pub module: *mut c_void,
        pub entry_point: WGPUStringView,
        pub constant_count: usize,
        pub constants: *const c_void,
        pub target_count: usize,
        pub targets: *const WGPUColorTargetState,
    }

    #[repr(C)]
    pub struct WGPURenderPipelineDescriptor {
        pub next_in_chain: *mut WGPUChainedStruct,
        pub label: WGPUStringView,
        pub layout: *mut c_void,
        pub vertex: WGPUVertexState,
        pub primitive: WGPUPrimitiveState,
        pub depth_stencil: *const WGPUDepthStencilState,
        pub multisample: WGPUMultisampleState,
        pub fragment: *const WGPUFragmentState,
    }

    #[repr(C)]
    pub struct WGPUComputeState {
        pub next_in_chain: *mut WGPUChainedStruct,
        pub module: *mut c_void,
        pub entry_point: WGPUStringView,
        pub constant_count: usize,
        pub constants: *const c_void,
    }

    #[repr(C)]
    pub struct WGPUComputePipelineDescriptor {
        pub next_in_chain: *mut WGPUChainedStruct,
        pub label: WGPUStringView,
        pub layout: *mut c_void,
        pub compute: WGPUComputeState,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct WGPUColor {
        pub r: f64,
        pub g: f64,
        pub b: f64,
        pub a: f64,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct WGPURenderPassColorAttachment {
        pub next_in_chain: *mut WGPUChainedStruct,
        pub view: *mut c_void,
        pub depth_slice: u32,
        pub resolve_target: *mut c_void,
        pub load_op: u32,
        pub store_op: u32,
        pub clear_value: WGPUColor,
    }
    impl Default for WGPURenderPassColorAttachment {
        fn default() -> Self {
            Self {
                next_in_chain: ptr::null_mut(),
                view: ptr::null_mut(),
                depth_slice: WGPU_DEPTH_SLICE_UNDEFINED,
                resolve_target: ptr::null_mut(),
                load_op: 0,
                store_op: 0,
                clear_value: WGPUColor::default(),
            }
        }
    }

    #[repr(C)]
    pub struct WGPURenderPassDepthStencilAttachment {
        pub next_in_chain: *mut WGPUChainedStruct,
        pub view: *mut c_void,
        pub depth_load_op: u32,
        pub depth_store_op: u32,
        pub depth_clear_value: f32,
        pub depth_read_only: u32,
        pub stencil_load_op: u32,
        pub stencil_store_op: u32,
        pub stencil_clear_value: u32,
        pub stencil_read_only: u32,
    }
    impl Default for WGPURenderPassDepthStencilAttachment {
        fn default() -> Self {
            Self {
                next_in_chain: ptr::null_mut(),
                view: ptr::null_mut(),
                depth_load_op: 0,
                depth_store_op: 0,
                depth_clear_value: f32::NAN,
                depth_read_only: 0,
                stencil_load_op: 0,
                stencil_store_op: 0,
                stencil_clear_value: 0,
                stencil_read_only: 0,
            }
        }
    }

    #[repr(C)]
    pub struct WGPUPassTimestampWrites {
        pub next_in_chain: *mut WGPUChainedStruct,
        pub query_set: *mut c_void,
        pub beginning_of_pass_write_index: u32,
        pub end_of_pass_write_index: u32,
    }
    impl Default for WGPUPassTimestampWrites {
        fn default() -> Self {
            Self {
                next_in_chain: ptr::null_mut(),
                query_set: ptr::null_mut(),
                beginning_of_pass_write_index: WGPU_QUERY_SET_INDEX_UNDEFINED,
                end_of_pass_write_index: WGPU_QUERY_SET_INDEX_UNDEFINED,
            }
        }
    }

    #[repr(C)]
    pub struct WGPUDawnRenderPassSampleCount {
        pub chain: WGPUChainedStruct,
        pub sample_count: u32,
    }

    #[repr(C)]
    pub struct WGPURenderPassDescriptorResolveRect {
        pub chain: WGPUChainedStruct,
        pub color_offset_x: u32,
        pub color_offset_y: u32,
        pub resolve_offset_x: u32,
        pub resolve_offset_y: u32,
        pub width: u32,
        pub height: u32,
    }

    #[repr(C)]
    pub struct WGPURenderPassRenderAreaRect {
        pub chain: WGPUChainedStruct,
        pub origin: WGPUOrigin2D,
        pub size: WGPUExtent2D,
    }

    #[repr(C)]
    pub struct WGPURenderPassDescriptor {
        pub next_in_chain: *mut WGPUChainedStruct,
        pub label: WGPUStringView,
        pub color_attachment_count: usize,
        pub color_attachments: *const WGPURenderPassColorAttachment,
        pub depth_stencil_attachment: *const WGPURenderPassDepthStencilAttachment,
        pub occlusion_query_set: *mut c_void,
        pub timestamp_writes: *const WGPUPassTimestampWrites,
    }

    #[repr(C)]
    pub struct WGPUComputePassDescriptor {
        pub next_in_chain: *mut WGPUChainedStruct,
        pub label: WGPUStringView,
        pub timestamp_writes: *const WGPUPassTimestampWrites,
    }

    #[repr(C)]
    pub struct WGPUQuerySetDescriptor {
        pub next_in_chain: *mut WGPUChainedStruct,
        pub label: WGPUStringView,
        pub query_type: u32,
        pub count: u32,
    }

    #[repr(C)]
    pub struct WGPUTexelCopyBufferLayout {
        pub offset: u64,
        pub bytes_per_row: u32,
        pub rows_per_image: u32,
    }

    #[repr(C)]
    pub struct WGPUTexelCopyBufferInfo {
        pub layout: WGPUTexelCopyBufferLayout,
        pub buffer: *mut c_void,
    }

    #[repr(C)]
    pub struct WGPUTexelCopyTextureInfo {
        pub texture: *mut c_void,
        pub mip_level: u32,
        pub origin: WGPUOrigin3D,
        pub aspect: u32,
    }

    // Compile-time ABI verification against `dawn/webgpu.h` (x86_64/aarch64 64-bit).
    #[cfg(target_pointer_width = "64")]
    const _: () = {
        use core::mem::size_of;
        assert!(size_of::<WGPUStringView>() == 16);
        assert!(size_of::<WGPUChainedStruct>() == 16);
        assert!(size_of::<WGPUFuture>() == 8);
        assert!(size_of::<WGPUFutureWaitInfo>() == 16);
        assert!(size_of::<WGPUAdapterInfo>() == 96);
        assert!(size_of::<WGPULimits>() == 152);
        assert!(size_of::<WGPUCompatibilityModeLimits>() == 32);
        assert!(size_of::<WGPUDawnTexelCopyBufferRowAlignmentLimits>() == 24);
        assert!(size_of::<WGPUShaderSourceWGSL>() == 32);
        assert!(size_of::<WGPUShaderModuleDescriptor>() == 24);
        assert!(size_of::<WGPUCompilationMessage>() == 64);
        assert!(size_of::<WGPUCompilationInfo>() == 24);
        assert!(size_of::<WGPUCompilationInfoCallbackInfo>() == 40);
        assert!(size_of::<WGPUPopErrorScopeCallbackInfo>() == 40);
        assert!(size_of::<WGPUQueueWorkDoneCallbackInfo>() == 40);
        assert!(size_of::<WGPUCreateRenderPipelineAsyncCallbackInfo>() == 40);
        assert!(size_of::<WGPUBufferDescriptor>() == 48);
        assert!(size_of::<WGPUTextureDescriptor>() == 80);
        assert!(size_of::<WGPUTextureViewDescriptor>() == 64);
        assert!(size_of::<WGPUYCbCrVkDescriptor>() == 72);
        assert!(size_of::<WGPUSamplerDescriptor>() == 64);
        assert!(size_of::<WGPUStaticSamplerBindingLayout>() == 32);
        assert!(size_of::<WGPUBindGroupLayoutEntry>() == 120);
        assert!(size_of::<WGPUBindGroupLayoutDescriptor>() == 40);
        assert!(size_of::<WGPUBindGroupEntry>() == 56);
        assert!(size_of::<WGPUBindGroupDescriptor>() == 48);
        assert!(size_of::<WGPUPipelineLayoutDescriptor>() == 48);
        assert!(size_of::<WGPUVertexAttribute>() == 32);
        assert!(size_of::<WGPUVertexBufferLayout>() == 40);
        assert!(size_of::<WGPUVertexState>() == 64);
        assert!(size_of::<WGPUPrimitiveState>() == 32);
        assert!(size_of::<WGPUDepthStencilState>() == 72);
        assert!(size_of::<WGPUMultisampleState>() == 24);
        assert!(size_of::<WGPUBlendState>() == 24);
        assert!(size_of::<WGPUColorTargetStateExpandResolveTextureDawn>() == 24);
        assert!(size_of::<WGPUColorTargetState>() == 32);
        assert!(size_of::<WGPUFragmentState>() == 64);
        assert!(size_of::<WGPURenderPipelineDescriptor>() == 168);
        assert!(size_of::<WGPUComputeState>() == 48);
        assert!(size_of::<WGPUComputePipelineDescriptor>() == 80);
        assert!(size_of::<WGPURenderPassColorAttachment>() == 72);
        assert!(size_of::<WGPURenderPassDepthStencilAttachment>() == 48);
        assert!(size_of::<WGPUPassTimestampWrites>() == 24);
        assert!(size_of::<WGPUDawnRenderPassSampleCount>() == 24);
        assert!(size_of::<WGPURenderPassDescriptorResolveRect>() == 40);
        assert!(size_of::<WGPURenderPassRenderAreaRect>() == 32);
        assert!(size_of::<WGPURenderPassDescriptor>() == 64);
        assert!(size_of::<WGPUComputePassDescriptor>() == 32);
        assert!(size_of::<WGPUQuerySetDescriptor>() == 32);
        assert!(size_of::<WGPUTexelCopyBufferLayout>() == 16);
        assert!(size_of::<WGPUTexelCopyBufferInfo>() == 24);
        assert!(size_of::<WGPUTexelCopyTextureInfo>() == 32);
    };

    extern "C" {
        pub fn wgpuDeviceHasFeature(device: *mut c_void, feature: u32) -> u32;
        pub fn wgpuDeviceGetAdapter(device: *mut c_void) -> *mut c_void;
        pub fn wgpuDeviceGetLimits(device: *mut c_void, limits: *mut WGPULimits) -> u32;
        pub fn wgpuAdapterGetInfo(adapter: *mut c_void, info: *mut WGPUAdapterInfo) -> u32;
        pub fn wgpuAdapterInfoFreeMembers(info: WGPUAdapterInfo);
        pub fn wgpuAdapterGetInstance(adapter: *mut c_void) -> *mut c_void;
        pub fn wgpuAdapterRelease(adapter: *mut c_void);
        pub fn wgpuInstanceHasWGSLLanguageFeature(instance: *mut c_void, feature: u32) -> u32;
        pub fn wgpuInstanceWaitAny(
            instance: *mut c_void,
            future_count: usize,
            futures: *mut WGPUFutureWaitInfo,
            timeout_ns: u64,
        ) -> u32;
        pub fn wgpuInstanceRelease(instance: *mut c_void);
        pub fn wgpuDeviceCreateShaderModule(
            device: *mut c_void,
            descriptor: *const WGPUShaderModuleDescriptor,
        ) -> *mut c_void;
        pub fn wgpuShaderModuleGetCompilationInfo(
            module: *mut c_void,
            callback_info: WGPUCompilationInfoCallbackInfo,
        ) -> WGPUFuture;
        pub fn wgpuShaderModuleRelease(module: *mut c_void);
        pub fn wgpuDevicePushErrorScope(device: *mut c_void, filter: u32);
        pub fn wgpuDevicePopErrorScope(
            device: *mut c_void,
            callback_info: WGPUPopErrorScopeCallbackInfo,
        ) -> WGPUFuture;
        pub fn wgpuDeviceCreateBuffer(
            device: *mut c_void,
            descriptor: *const WGPUBufferDescriptor,
        ) -> *mut c_void;
        pub fn wgpuBufferGetMappedRange(
            buffer: *mut c_void,
            offset: usize,
            size: usize,
        ) -> *mut c_void;
        pub fn wgpuDeviceCreateTexture(
            device: *mut c_void,
            descriptor: *const WGPUTextureDescriptor,
        ) -> *mut c_void;
        pub fn wgpuTextureCreateView(
            texture: *mut c_void,
            descriptor: *const WGPUTextureViewDescriptor,
        ) -> *mut c_void;
        pub fn wgpuTextureGetSampleCount(texture: *mut c_void) -> u32;
        pub fn wgpuTextureGetMipLevelCount(texture: *mut c_void) -> u32;
        pub fn wgpuTextureGetFormat(texture: *mut c_void) -> u32;
        pub fn wgpuTextureGetUsage(texture: *mut c_void) -> u64;
        pub fn wgpuTextureSetLabel(texture: *mut c_void, label: WGPUStringView);
        pub fn wgpuTextureViewSetLabel(view: *mut c_void, label: WGPUStringView);
        pub fn wgpuTextureRelease(texture: *mut c_void);
        pub fn wgpuDeviceCreateSampler(
            device: *mut c_void,
            descriptor: *const WGPUSamplerDescriptor,
        ) -> *mut c_void;
        pub fn wgpuDeviceCreateBindGroupLayout(
            device: *mut c_void,
            descriptor: *const WGPUBindGroupLayoutDescriptor,
        ) -> *mut c_void;
        pub fn wgpuBindGroupLayoutRelease(bgl: *mut c_void);
        pub fn wgpuDeviceCreateBindGroup(
            device: *mut c_void,
            descriptor: *const WGPUBindGroupDescriptor,
        ) -> *mut c_void;
        pub fn wgpuBindGroupRelease(bg: *mut c_void);
        pub fn wgpuDeviceCreatePipelineLayout(
            device: *mut c_void,
            descriptor: *const WGPUPipelineLayoutDescriptor,
        ) -> *mut c_void;
        pub fn wgpuPipelineLayoutRelease(pl: *mut c_void);
        pub fn wgpuDeviceCreateRenderPipeline(
            device: *mut c_void,
            descriptor: *const WGPURenderPipelineDescriptor,
        ) -> *mut c_void;
        pub fn wgpuDeviceCreateRenderPipelineAsync(
            device: *mut c_void,
            descriptor: *const WGPURenderPipelineDescriptor,
            callback_info: WGPUCreateRenderPipelineAsyncCallbackInfo,
        ) -> WGPUFuture;
        pub fn wgpuRenderPipelineGetBindGroupLayout(
            pipeline: *mut c_void,
            group_index: u32,
        ) -> *mut c_void;
        pub fn wgpuRenderPipelineRelease(pipeline: *mut c_void);
        pub fn wgpuDeviceCreateComputePipeline(
            device: *mut c_void,
            descriptor: *const WGPUComputePipelineDescriptor,
        ) -> *mut c_void;
        pub fn wgpuComputePipelineRelease(pipeline: *mut c_void);
        pub fn wgpuDeviceCreateQuerySet(
            device: *mut c_void,
            descriptor: *const WGPUQuerySetDescriptor,
        ) -> *mut c_void;
        pub fn wgpuCommandEncoderBeginRenderPass(
            encoder: *mut c_void,
            descriptor: *const WGPURenderPassDescriptor,
        ) -> *mut c_void;
        pub fn wgpuCommandEncoderBeginComputePass(
            encoder: *mut c_void,
            descriptor: *const WGPUComputePassDescriptor,
        ) -> *mut c_void;
        pub fn wgpuCommandEncoderWriteTimestamp(
            encoder: *mut c_void,
            query_set: *mut c_void,
            query_index: u32,
        );
        pub fn wgpuCommandEncoderResolveQuerySet(
            encoder: *mut c_void,
            query_set: *mut c_void,
            first_query: u32,
            query_count: u32,
            destination: *mut c_void,
            destination_offset: u64,
        );
        pub fn wgpuCommandEncoderCopyBufferToBuffer(
            encoder: *mut c_void,
            source: *mut c_void,
            source_offset: u64,
            destination: *mut c_void,
            destination_offset: u64,
            size: u64,
        );
        pub fn wgpuCommandEncoderCopyTextureToBuffer(
            encoder: *mut c_void,
            source: *const WGPUTexelCopyTextureInfo,
            destination: *const WGPUTexelCopyBufferInfo,
            copy_size: *const WGPUExtent3D,
        );
        pub fn wgpuCommandEncoderCopyBufferToTexture(
            encoder: *mut c_void,
            source: *const WGPUTexelCopyBufferInfo,
            destination: *const WGPUTexelCopyTextureInfo,
            copy_size: *const WGPUExtent3D,
        );
        pub fn wgpuCommandEncoderCopyTextureToTexture(
            encoder: *mut c_void,
            source: *const WGPUTexelCopyTextureInfo,
            destination: *const WGPUTexelCopyTextureInfo,
            copy_size: *const WGPUExtent3D,
        );
        pub fn wgpuRenderPassEncoderSetPipeline(encoder: *mut c_void, pipeline: *mut c_void);
        pub fn wgpuRenderPassEncoderSetBindGroup(
            encoder: *mut c_void,
            group_index: u32,
            group: *mut c_void,
            dynamic_offset_count: usize,
            dynamic_offsets: *const u32,
        );
        pub fn wgpuRenderPassEncoderSetScissorRect(
            encoder: *mut c_void,
            x: u32,
            y: u32,
            width: u32,
            height: u32,
        );
        pub fn wgpuRenderPassEncoderSetViewport(
            encoder: *mut c_void,
            x: f32,
            y: f32,
            width: f32,
            height: f32,
            min_depth: f32,
            max_depth: f32,
        );
        pub fn wgpuRenderPassEncoderDraw(
            encoder: *mut c_void,
            vertex_count: u32,
            instance_count: u32,
            first_vertex: u32,
            first_instance: u32,
        );
        pub fn wgpuComputePassEncoderSetBindGroup(
            encoder: *mut c_void,
            group_index: u32,
            group: *mut c_void,
            dynamic_offset_count: usize,
            dynamic_offsets: *const u32,
        );
        pub fn wgpuQueueSubmit(
            queue: *mut c_void,
            command_count: usize,
            commands: *const *mut c_void,
        );
        pub fn wgpuQueueOnSubmittedWorkDone(
            queue: *mut c_void,
            callback_info: WGPUQueueWorkDoneCallbackInfo,
        ) -> WGPUFuture;
    }

    pub unsafe fn query_feature_bits_raw(device: *mut c_void) -> u32 {
        if device.is_null() {
            return 0;
        }
        const TABLE: &[(u32, u32)] = &[
            (WGPUFeatureName_CoreFeaturesAndLimits, 1 << 0),
            (WGPUFeatureName_TextureFormatsTier1, 1 << 1),
            (WGPUFeatureName_TextureFormatsTier2, 1 << 2),
            (WGPUFeatureName_BGRA8UnormStorage, 1 << 3),
            (WGPUFeatureName_Float32Filterable, 1 << 4),
            (WGPUFeatureName_Float32Blendable, 1 << 5),
            (WGPUFeatureName_RG11B10UfloatRenderable, 1 << 6),
            (WGPUFeatureName_TextureCompressionBC, 1 << 7),
            (WGPUFeatureName_TextureCompressionETC2, 1 << 8),
            (WGPUFeatureName_Unorm16TextureFormats, 1 << 9),
            (WGPUFeatureName_YCbCrVulkanSamplers, 1 << 10),
            (WGPUFeatureName_ShaderF16, 1 << 11),
            (WGPUFeatureName_BufferMapExtendedUsages, 1 << 12),
            (WGPUFeatureName_MSAARenderToSingleSampled, 1 << 13),
            (WGPUFeatureName_TransientAttachments, 1 << 14),
            (WGPUFeatureName_DawnLoadResolveTexture, 1 << 15),
            (WGPUFeatureName_DawnPartialLoadResolveTexture, 1 << 16),
            (WGPUFeatureName_RenderPassRenderArea, 1 << 17),
            (WGPUFeatureName_DawnAllowUndefinedLoadStoreOp, 1 << 18),
            (WGPUFeatureName_TimestampQuery, 1 << 19),
            (WGPUFeatureName_DualSourceBlending, 1 << 20),
            (WGPUFeatureName_FramebufferFetch, 1 << 21),
            (WGPUFeatureName_Subgroups, 1 << 22),
            (WGPUFeatureName_DawnTexelCopyBufferRowAlignment, 1 << 23),
        ];
        let mut bits = 0u32;
        for &(feat, bit) in TABLE {
            if wgpuDeviceHasFeature(device, feat) != 0 {
                bits |= bit;
            }
        }
        bits
    }

    pub unsafe fn create_wgsl_shader_module_raw(
        device: *mut c_void,
        code: WGPUStringView,
        label: WGPUStringView,
    ) -> *mut c_void {
        let mut wgsl = WGPUShaderSourceWGSL {
            chain: WGPUChainedStruct {
                next: ptr::null_mut(),
                s_type: WGPUSType_ShaderSourceWGSL,
            },
            code,
        };
        let desc = WGPUShaderModuleDescriptor {
            next_in_chain: &mut wgsl.chain,
            label,
        };
        wgpuDeviceCreateShaderModule(device, &desc)
    }

    pub unsafe fn push_error_scopes_raw(device: *mut c_void) {
        wgpuDevicePushErrorScope(device, WGPUErrorFilter_Validation);
        wgpuDevicePushErrorScope(device, WGPUErrorFilter_OutOfMemory);
        wgpuDevicePushErrorScope(device, WGPUErrorFilter_Internal);
    }

    struct PopErrorCtx {
        pop_state: DawnErrorScopePopState,
        log_cb: super::SkiaRsDawnLogCallback,
        log_ctx: *mut c_void,
    }

    unsafe extern "C" fn pop_error_scope_trampoline(
        _status: u32,
        err_type: u32,
        msg: WGPUStringView,
        userdata1: *mut c_void,
        _userdata2: *mut c_void,
    ) {
        let ctx = &mut *(userdata1 as *mut PopErrorCtx);
        if let Some(scope_name) = ctx.pop_state.on_scope_popped(err_type) {
            if let Some(cb) = ctx.log_cb {
                let msg_bytes = if msg.data.is_null() || msg.length == 0 {
                    &[]
                } else {
                    slice::from_raw_parts(msg.data, msg.length)
                };
                let msg_str = core::str::from_utf8(msg_bytes).unwrap_or("");
                let formatted = format!("Failed in error scope ({scope_name}): {msg_str}");
                cb(ctx.log_ctx, formatted.as_ptr(), formatted.len());
            }
        }
    }

    pub unsafe fn pop_error_scopes_raw(
        instance: *mut c_void,
        device: *mut c_void,
        log_cb: super::SkiaRsDawnLogCallback,
        log_ctx: *mut c_void,
    ) -> u32 {
        let mut ctx = PopErrorCtx {
            pop_state: DawnErrorScopePopState::new(),
            log_cb,
            log_ctx,
        };
        let cb_info = WGPUPopErrorScopeCallbackInfo {
            next_in_chain: ptr::null_mut(),
            mode: WGPUCallbackMode_WaitAnyOnly,
            callback: Some(pop_error_scope_trampoline),
            userdata1: (&mut ctx as *mut PopErrorCtx) as *mut c_void,
            userdata2: ptr::null_mut(),
        };
        let futures = [
            (wgpuDevicePopErrorScope(device, cb_info), "internal"),
            (wgpuDevicePopErrorScope(device, cb_info), "out-of-memory"),
            (wgpuDevicePopErrorScope(device, cb_info), "validation"),
        ];
        for (future, name) in futures {
            let mut wait_info = WGPUFutureWaitInfo {
                future,
                completed: 0,
            };
            let status = wgpuInstanceWaitAny(instance, 1, &mut wait_info, u64::MAX);
            if status != WGPUWaitStatus_Success {
                if let Some(cb) = log_cb {
                    let formatted = format!("Failed waiting for '{name}' error scope to pop.");
                    cb(log_ctx, formatted.as_ptr(), formatted.len());
                }
            }
        }
        ctx.pop_state.error_mask
    }

    pub unsafe extern "C" fn noop_queue_work_done_cb(
        _status: u32,
        _msg: WGPUStringView,
        _u1: *mut c_void,
        _u2: *mut c_void,
    ) {
    }

    pub unsafe extern "C" fn async_pipeline_trampoline(
        status: u32,
        pipeline: *mut c_void,
        msg: WGPUStringView,
        userdata1: *mut c_void,
        userdata2: *mut c_void,
    ) {
        if userdata1.is_null() {
            return;
        }
        let cb: unsafe extern "C" fn(u32, *mut c_void, *const u8, usize, *mut c_void) =
            core::mem::transmute(userdata1);
        let len = if msg.data.is_null() || msg.length == WGPU_STRLEN {
            0
        } else {
            msg.length
        };
        cb(status, pipeline, msg.data, len, userdata2);
    }
}

// ============================================================================
// Helper
// ============================================================================

unsafe fn write_str_to_c(s: &str, out_buf: *mut u8, out_cap: usize) -> usize {
    let bytes = s.as_bytes();
    if !out_buf.is_null() && out_cap > 0 {
        let n = bytes.len().min(out_cap);
        ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, n);
    }
    bytes.len()
}

// ============================================================================
// 1. Formats, YCbCr & Shader Compilation (`GraphiteDawnCaps_rust.cpp`)
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_graphite_dawn_format_to_texture_format(wgpu_format: u32) -> u8 {
    formats::dawn_format_to_texture_format(wgpu_format) as u8
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_dawn_texture_format_to_dawn_format(format: u8) -> u32 {
    let tf = TextureFormat::from_u8(format).unwrap_or(TextureFormat::Unsupported);
    formats::texture_format_to_dawn_format(tf)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_texture_format_support_from_device(
    device: *mut c_void,
    wgpu_format: u32,
) -> u32 {
    #[cfg(feature = "dawn")]
    {
        let bits = wgpu_abi::query_feature_bits_raw(device);
        formats::dawn_texture_format_support(bits, wgpu_format)
    }
    #[cfg(not(feature = "dawn"))]
    {
        let _ = (device, wgpu_format);
        0
    }
}

/// Compile WGSL into a `WGPUShaderModule`, synchronously checking compilation info via
/// `wgpuInstanceWaitAny`. Returns owned `WGPUShaderModule` on success or null on failure
/// (invoking `err_cb` with the formatted compilation error string).
#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_compile_wgsl_shader_module(
    instance: *mut c_void,
    device: *mut c_void,
    label_ptr: *const u8,
    label_len: usize,
    set_label: u8,
    wgsl_ptr: *const u8,
    wgsl_len: usize,
    err_cb: SkiaRsDawnLogCallback,
    err_ctx: *mut c_void,
) -> *mut c_void {
    #[cfg(feature = "dawn")]
    {
        use wgpu_abi::*;
        if instance.is_null() || device.is_null() || wgsl_ptr.is_null() {
            return ptr::null_mut();
        }
        let code = WGPUStringView {
            data: wgsl_ptr,
            length: wgsl_len,
        };
        let label = if set_label != 0 {
            WGPUStringView::from_opt_raw(label_ptr, label_len)
        } else {
            WGPUStringView::EMPTY
        };
        let module = create_wgsl_shader_module_raw(device, code, label);
        if module.is_null() {
            return ptr::null_mut();
        }

        struct CompCtx {
            ok: bool,
            err_cb: SkiaRsDawnLogCallback,
            err_ctx: *mut c_void,
        }
        unsafe extern "C" fn comp_cb(
            _status: u32,
            info: *const WGPUCompilationInfo,
            userdata1: *mut c_void,
            _userdata2: *mut c_void,
        ) {
            let ctx = &mut *(userdata1 as *mut CompCtx);
            let msgs_raw = if info.is_null() || (*info).messages.is_null() || (*info).message_count == 0 {
                &[]
            } else {
                slice::from_raw_parts((*info).messages, (*info).message_count)
            };
            let mut parsed = Vec::with_capacity(msgs_raw.len());
            for m in msgs_raw {
                let s = if m.message.data.is_null() || m.message.length == 0 || m.message.length == WGPU_STRLEN {
                    ""
                } else {
                    core::str::from_utf8(slice::from_raw_parts(m.message.data, m.message.length))
                        .unwrap_or("")
                };
                parsed.push(ShaderCompilationMessage {
                    msg_type: m.msg_type,
                    line_num: m.line_num,
                    line_pos: m.line_pos,
                    message: s,
                });
            }
            match formats::check_shader_compilation_messages(&parsed) {
                Ok(()) => ctx.ok = true,
                Err(err) => {
                    ctx.ok = false;
                    if let Some(cb) = ctx.err_cb {
                        cb(ctx.err_ctx, err.as_ptr(), err.len());
                    }
                }
            }
        }

        let mut comp_ctx = CompCtx {
            ok: false,
            err_cb,
            err_ctx,
        };
        let future = wgpuShaderModuleGetCompilationInfo(
            module,
            WGPUCompilationInfoCallbackInfo {
                next_in_chain: ptr::null_mut(),
                mode: WGPUCallbackMode_WaitAnyOnly,
                callback: Some(comp_cb),
                userdata1: (&mut comp_ctx as *mut CompCtx) as *mut c_void,
                userdata2: ptr::null_mut(),
            },
        );
        let mut wait_info = WGPUFutureWaitInfo {
            future,
            completed: 0,
        };
        let _ = wgpuInstanceWaitAny(instance, 1, &mut wait_info, u64::MAX);
        if !comp_ctx.ok {
            wgpuShaderModuleRelease(module);
            return ptr::null_mut();
        }
        module
    }
    #[cfg(not(feature = "dawn"))]
    {
        let _ = (instance, device, label_ptr, label_len, set_label, wgsl_ptr, wgsl_len, err_cb, err_ctx);
        ptr::null_mut()
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_ycbcr_are_equivalent(
    a: *const YcbcrVkDescriptor,
    b: *const YcbcrVkDescriptor,
) -> u8 {
    if a.is_null() || b.is_null() {
        return 0;
    }
    ycbcr::descriptors_are_equivalent(&*a, &*b) as u8
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_ycbcr_is_valid(
    desc: *const YcbcrVkDescriptor,
) -> u8 {
    if desc.is_null() {
        return 0;
    }
    ycbcr::descriptor_is_valid(&*desc) as u8
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_ycbcr_uses_external_format(
    desc: *const YcbcrVkDescriptor,
) -> u8 {
    if desc.is_null() {
        return 0;
    }
    ycbcr::descriptor_uses_external_format(&*desc) as u8
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_ycbcr_to_immutable_sampler_info(
    desc: *const YcbcrVkDescriptor,
    out: *mut ImmutableSamplerInfoData,
) {
    if desc.is_null() || out.is_null() {
        return;
    }
    *out = ycbcr::descriptor_to_immutable_sampler_info(&*desc);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_ycbcr_from_immutable_sampler_info(
    info: ImmutableSamplerInfoData,
    out: *mut YcbcrVkDescriptor,
) {
    if out.is_null() {
        return;
    }
    *out = ycbcr::descriptor_from_immutable_sampler_info(info);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_format_immutable_sampler_info(
    info: ImmutableSamplerInfoData,
    out_buf: *mut u8,
    out_cap: usize,
) -> usize {
    let s = ycbcr::format_immutable_sampler_info(info);
    write_str_to_c(&s, out_buf, out_cap)
}

// ============================================================================
// 2. TextureInfo & BackendTexture
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_texture_info_from_texture(
    texture: *mut c_void,
    out: *mut DawnTextureInfoData,
) {
    if texture.is_null() || out.is_null() {
        return;
    }
    #[cfg(feature = "dawn")]
    {
        use wgpu_abi::*;
        *out = texture_info::info_from_wgpu_texture_props(
            wgpuTextureGetSampleCount(texture),
            wgpuTextureGetMipLevelCount(texture),
            wgpuTextureGetFormat(texture),
            wgpuTextureGetUsage(texture),
        );
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_texture_info_view_format(
    info: *const DawnTextureInfoData,
) -> u8 {
    if info.is_null() {
        return TextureFormat::Unsupported as u8;
    }
    texture_info::view_texture_format(&*info) as u8
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_texture_info_to_backend_string(
    info: *const DawnTextureInfoData,
    out_buf: *mut u8,
    out_cap: usize,
) -> usize {
    if info.is_null() {
        return 0;
    }
    let s = texture_info::to_backend_string(&*info);
    write_str_to_c(&s, out_buf, out_cap)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_texture_info_is_compatible(
    lhs: *const DawnTextureInfoData,
    rhs: *const DawnTextureInfoData,
    require_exact: u8,
) -> u8 {
    if lhs.is_null() || rhs.is_null() {
        return 0;
    }
    texture_info::is_compatible(&*lhs, &*rhs, require_exact != 0) as u8
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_dawn_strip_copy_usage(usage: u64) -> u64 {
    texture_info::strip_copy_usage(usage)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_dawn_is_valid_plane_aspect(aspect: u32) -> u8 {
    texture_info::is_valid_plane_aspect(aspect) as u8
}

// ============================================================================
// 3. Caps (`DawnCaps.cpp`) — Direct Device/Adapter/Limits Queries in Rust
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_caps_init_from_device(
    device: *mut c_void,
    has_tick: u8,
    out: *mut DawnCapsInitOutput,
    out_device_name_buf: *mut u8,
    out_device_name_cap: usize,
    out_device_name_len: *mut usize,
) {
    if device.is_null() || out.is_null() {
        return;
    }
    #[cfg(feature = "dawn")]
    {
        use wgpu_abi::*;
        let mut input = DawnDeviceCapsInput::default();
        let adapter = wgpuDeviceGetAdapter(device);
        if !adapter.is_null() {
            let mut info = WGPUAdapterInfo::default();
            let _ = wgpuAdapterGetInfo(adapter, &mut info);
            input.backend_type = info.backend_type;
            if !info.device.data.is_null() && info.device.length > 0 && info.device.length != WGPU_STRLEN {
                let s = core::str::from_utf8(slice::from_raw_parts(info.device.data, info.device.length))
                    .unwrap_or("");
                let written = write_str_to_c(s, out_device_name_buf, out_device_name_cap);
                if !out_device_name_len.is_null() {
                    *out_device_name_len = written;
                }
            }
            wgpuAdapterInfoFreeMembers(info);
            wgpuAdapterRelease(adapter);
        }

        let mut compat_limits = WGPUCompatibilityModeLimits::default();
        let mut alignment_limits = WGPUDawnTexelCopyBufferRowAlignmentLimits::default();
        if wgpuDeviceHasFeature(device, WGPUFeatureName_DawnTexelCopyBufferRowAlignment) != 0 {
            compat_limits.chain.next = &mut alignment_limits.chain;
        }
        let mut limits = WGPULimits::default();
        limits.next_in_chain = &mut compat_limits.chain;
        let _ = wgpuDeviceGetLimits(device, &mut limits);

        input.max_texture_dimension_2d = limits.max_texture_dimension_2d;
        input.min_uniform_buffer_offset_alignment = limits.min_uniform_buffer_offset_alignment;
        input.min_storage_buffer_offset_alignment = limits.min_storage_buffer_offset_alignment;
        input.max_inter_stage_shader_variables = limits.max_inter_stage_shader_variables;
        input.max_immediate_size = limits.max_immediate_size;
        input.max_storage_buffer_binding_size = limits.max_storage_buffer_binding_size;
        input.max_storage_buffers_in_vertex_stage = compat_limits.max_storage_buffers_in_vertex_stage;
        input.max_storage_buffers_in_fragment_stage =
            compat_limits.max_storage_buffers_in_fragment_stage;
        input.min_texel_copy_buffer_row_alignment =
            alignment_limits.min_texel_copy_buffer_row_alignment;
        input.feature_bits = query_feature_bits_raw(device);
        input.has_tick = has_tick;

        *out = caps::compute_caps_init(&input);
    }
    #[cfg(not(feature = "dawn"))]
    {
        let _ = (has_tick, out_device_name_buf, out_device_name_cap, out_device_name_len);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_shader_caps_init_from_device(
    device: *mut c_void,
    out: *mut DawnShaderCapsOutput,
) {
    if device.is_null() || out.is_null() {
        return;
    }
    #[cfg(feature = "dawn")]
    {
        use wgpu_abi::*;
        let mut input = DawnDeviceCapsInput::default();
        input.feature_bits = query_feature_bits_raw(device);
        let adapter = wgpuDeviceGetAdapter(device);
        if !adapter.is_null() {
            let instance = wgpuAdapterGetInstance(adapter);
            if !instance.is_null() {
                input.has_subgroup_id_wgsl = (wgpuInstanceHasWGSLLanguageFeature(
                    instance,
                    WGPUWGSLLanguageFeatureName_SubgroupId,
                ) != 0) as u8;
                wgpuInstanceRelease(instance);
            }
            if wgpuDeviceHasFeature(device, WGPUFeatureName_Subgroups) != 0
                && input.has_subgroup_id_wgsl != 0
            {
                let mut info = WGPUAdapterInfo::default();
                let _ = wgpuAdapterGetInfo(adapter, &mut info);
                input.backend_type = info.backend_type;
                wgpuAdapterInfoFreeMembers(info);
            }
            wgpuAdapterRelease(adapter);
        }
        *out = caps::compute_shader_caps(&input);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_caps_init_format_table_from_device(
    device: *mut c_void,
    msaa_rtss: u8,
    out_entries: *mut DawnFormatSupportEntry,
    out_count: usize,
) {
    if out_entries.is_null() || out_count < TEXTURE_FORMAT_COUNT {
        return;
    }
    #[cfg(feature = "dawn")]
    let feature_bits = wgpu_abi::query_feature_bits_raw(device);
    #[cfg(not(feature = "dawn"))]
    let feature_bits = {
        let _ = device;
        0u32
    };
    let table = caps::compute_format_table(feature_bits, msaa_rtss != 0);
    ptr::copy_nonoverlapping(table.as_ptr(), out_entries, TEXTURE_FORMAT_COUNT);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_caps_get_texture_usage(
    info: *const DawnTextureInfoData,
    view_tf: u8,
    msaa_rtss: u8,
    out: *mut DawnTextureUsageResult,
) {
    if info.is_null() || out.is_null() {
        return;
    }
    let tf = TextureFormat::from_u8(view_tf).unwrap_or(TextureFormat::Unsupported);
    *out = caps::get_texture_usage(&*info, tf, msaa_rtss != 0);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_caps_get_default_texture_info(
    usage: u8,
    format: u8,
    sample_count: u8,
    mipmapped: u8,
    discardable: u8,
    supported_transient_usage: u64,
    emulate_load_store_resolve: u8,
    out: *mut DawnTextureInfoData,
) {
    if out.is_null() {
        return;
    }
    let tf = TextureFormat::from_u8(format).unwrap_or(TextureFormat::Unsupported);
    *out = caps::get_default_texture_info(
        usage,
        tf,
        sample_count,
        mipmapped,
        discardable != 0,
        supported_transient_usage,
        emulate_load_store_resolve != 0,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_caps_get_depth_attachment_dims(
    dawn_format: u32,
    dawn_aspect: u32,
    color_w: i32,
    color_h: i32,
    out_w: *mut i32,
    out_h: *mut i32,
) {
    let (w, h) = caps::get_depth_attachment_dimensions(dawn_format, dawn_aspect, color_w, color_h);
    if !out_w.is_null() {
        *out_w = w;
    }
    if !out_h.is_null() {
        *out_h = h;
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_dawn_caps_get_rp_desc_key(
    color_format: u8,
    color_sample_count: u8,
    ds_format: u8,
    ds_sample_count: u8,
    resolve_format: u8,
    resolve_load_op: u8,
    load_op_affects_msaa: u8,
    additional_flag: u8,
) -> u32 {
    caps::get_render_pass_desc_key_for_pipeline(
        color_format,
        color_sample_count,
        ds_format,
        ds_sample_count,
        resolve_format,
        resolve_load_op,
        load_op_affects_msaa != 0,
        additional_flag != 0,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_caps_make_graphics_pipeline_key(
    render_step_id: u32,
    paint_params_id: u32,
    color_format: u8,
    color_sample_count: u8,
    ds_format: u8,
    ds_sample_count: u8,
    resolve_format: u8,
    resolve_load_op: u8,
    load_op_affects_msaa: u8,
    write_swizzle_key: u16,
    out_words: *mut u32,
) {
    if out_words.is_null() {
        return;
    }
    let words = caps::make_graphics_pipeline_key_words(
        render_step_id,
        paint_params_id,
        color_format,
        color_sample_count,
        ds_format,
        ds_sample_count,
        resolve_format,
        resolve_load_op,
        load_op_affects_msaa != 0,
        write_swizzle_key,
    );
    ptr::copy_nonoverlapping(words.as_ptr(), out_words, 4);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_caps_extract_graphics_descs(
    raw_key_data: *const u32,
    avoid_msaa: u8,
    avoid_depth_mode: u8,
    dst_read_strategy: u8,
    out: *mut ExtractedDawnGraphicsDescs,
) {
    if raw_key_data.is_null() || out.is_null() {
        return;
    }
    let words = [
        *raw_key_data.add(0),
        *raw_key_data.add(1),
        *raw_key_data.add(2),
        *raw_key_data.add(3),
    ];
    *out = caps::extract_graphics_descs(
        words,
        avoid_msaa != 0,
        avoid_depth_mode != 0,
        dst_read_strategy,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_caps_build_texture_key(
    width: i32,
    height: i32,
    info: *const DawnTextureInfoData,
    out: *mut DawnTextureResourceKeyWords,
) {
    if info.is_null() || out.is_null() {
        return;
    }
    *out = caps::build_key_for_texture(width, height, &*info);
}

// ============================================================================
// 4. Resources (`GraphiteDawnResources_rust.cpp`) — Direct `wgpu*` Creation
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_create_buffer(
    device: *mut c_void,
    size: usize,
    buffer_type: i32,
    access_pattern: u8,
    draw_buffer_can_be_mapped: u8,
    out_mapped_ptr: *mut *mut c_void,
) -> *mut c_void {
    if !out_mapped_ptr.is_null() {
        *out_mapped_ptr = ptr::null_mut();
    }
    let plan = resources::plan_buffer_create(
        size,
        buffer_type,
        access_pattern,
        draw_buffer_can_be_mapped != 0,
    );
    if plan.valid == 0 || device.is_null() {
        return ptr::null_mut();
    }
    #[cfg(feature = "dawn")]
    {
        use wgpu_abi::*;
        let desc = WGPUBufferDescriptor {
            next_in_chain: ptr::null_mut(),
            label: WGPUStringView::EMPTY,
            usage: plan.usage,
            size: plan.size as u64,
            mapped_at_creation: (plan.mapped_at_creation != 0) as u32,
        };
        let buf = wgpuDeviceCreateBuffer(device, &desc);
        if buf.is_null() {
            return ptr::null_mut();
        }
        if plan.mapped_at_creation != 0 && !out_mapped_ptr.is_null() {
            *out_mapped_ptr = wgpuBufferGetMappedRange(buf, 0, WGPU_WHOLE_MAP_SIZE);
        }
        buf
    }
    #[cfg(not(feature = "dawn"))]
    {
        ptr::null_mut()
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_dawn_is_buffer_map_succeeded(status: u32) -> u8 {
    resources::is_buffer_map_succeeded(status) as u8
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_buffer_map_error_name(
    status: u32,
    out_buf: *mut u8,
    out_cap: usize,
) -> usize {
    match resources::buffer_map_error_status_name(status) {
        Some(name) => write_str_to_c(name, out_buf, out_cap),
        None => 0,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_dawn_is_buffer_unmappable(map_state: u32) -> u8 {
    resources::is_buffer_unmappable(map_state) as u8
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_dawn_buffer_async_map_mode(usage: u64) -> u64 {
    resources::buffer_async_map_mode(usage)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_create_texture(
    device: *mut c_void,
    width: i32,
    height: i32,
    max_texture_size: i32,
    info: *const DawnTextureInfoData,
    is_texturable: u8,
    is_readable: u8,
    is_renderable: u8,
    is_storage: u8,
    out_too_large: *mut u8,
) -> *mut c_void {
    if !out_too_large.is_null() {
        *out_too_large = 0;
    }
    if device.is_null() || info.is_null() {
        return ptr::null_mut();
    }
    let plan = resources::plan_texture_create(
        width,
        height,
        max_texture_size,
        &*info,
        is_texturable != 0,
        is_readable != 0,
        is_renderable != 0,
        is_storage != 0,
    );
    if !out_too_large.is_null() {
        *out_too_large = plan.too_large;
    }
    if plan.valid == 0 {
        return ptr::null_mut();
    }
    #[cfg(feature = "dawn")]
    {
        use wgpu_abi::*;
        let desc = WGPUTextureDescriptor {
            next_in_chain: ptr::null_mut(),
            label: WGPUStringView::EMPTY,
            usage: plan.usage,
            dimension: plan.dimension,
            size: WGPUExtent3D {
                width: plan.width,
                height: plan.height,
                depth_or_array_layers: plan.depth_or_array_layers,
            },
            format: plan.format,
            mip_level_count: plan.mip_level_count,
            sample_count: plan.sample_count,
            view_format_count: 0,
            view_formats: ptr::null(),
        };
        wgpuDeviceCreateTexture(device, &desc)
    }
    #[cfg(not(feature = "dawn"))]
    {
        ptr::null_mut()
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_dawn_has_transient_usage(usage: u64) -> u8 {
    resources::has_transient_usage(usage) as u8
}

/// Creates sample and optional separate render `WGPUTextureView`s.
/// If `out_render_view` is null on return, C++ should reuse `out_sample_view`.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_create_texture_views(
    texture: *mut c_void,
    info: *const DawnTextureInfoData,
    out_sample_view: *mut *mut c_void,
    out_render_view: *mut *mut c_void,
) {
    if !out_sample_view.is_null() {
        *out_sample_view = ptr::null_mut();
    }
    if !out_render_view.is_null() {
        *out_render_view = ptr::null_mut();
    }
    if texture.is_null() || info.is_null() {
        return;
    }
    #[cfg(feature = "dawn")]
    {
        use wgpu_abi::*;
        let plan = resources::plan_texture_views(&*info);
        if plan.is_all_aspect != 0 {
            let mut ycbcr = WGPUYCbCrVkDescriptor::from_ycbcr(&(*info).ycbcr);
            let mut desc = WGPUTextureViewDescriptor {
                dimension: plan.dimension,
                base_array_layer: plan.base_array_layer,
                array_layer_count: plan.array_layer_count,
                ..WGPUTextureViewDescriptor::default()
            };
            if plan.attach_ycbcr != 0 {
                desc.next_in_chain = &mut ycbcr.chain;
            }
            let sample_view = wgpuTextureCreateView(texture, &desc);
            if !out_sample_view.is_null() {
                *out_sample_view = sample_view;
            }
            if plan.needs_separate_render_view != 0 {
                desc.base_mip_level = plan.render_base_mip_level;
                desc.mip_level_count = plan.render_mip_level_count;
                let render_view = wgpuTextureCreateView(texture, &desc);
                if !out_render_view.is_null() {
                    *out_render_view = render_view;
                }
            }
        } else {
            let desc = WGPUTextureViewDescriptor {
                format: plan.view_format,
                dimension: plan.dimension,
                aspect: plan.aspect,
                base_array_layer: plan.base_array_layer,
                array_layer_count: plan.array_layer_count,
                ..WGPUTextureViewDescriptor::default()
            };
            let plane_view = wgpuTextureCreateView(texture, &desc);
            if !out_sample_view.is_null() {
                *out_sample_view = plane_view;
            }
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_set_texture_labels(
    texture: *mut c_void,
    sample_view: *mut c_void,
    render_view: *mut c_void,
    label_ptr: *const u8,
    label_len: usize,
) {
    #[cfg(feature = "dawn")]
    {
        use wgpu_abi::*;
        let label = if label_ptr.is_null() || label_len == 0 {
            ""
        } else {
            core::str::from_utf8(slice::from_raw_parts(label_ptr, label_len)).unwrap_or("")
        };
        if !texture.is_null() {
            wgpuTextureSetLabel(texture, WGPUStringView::from_str(label));
        }
        let same_view = sample_view == render_view;
        let (sample_lbl, render_lbl) = resources::format_texture_view_labels(label, same_view);
        if !sample_view.is_null() {
            wgpuTextureViewSetLabel(sample_view, WGPUStringView::from_str(&sample_lbl));
        }
        if !same_view && !render_view.is_null() {
            wgpuTextureViewSetLabel(render_view, WGPUStringView::from_str(&render_lbl));
        }
    }
    #[cfg(not(feature = "dawn"))]
    {
        let _ = (texture, sample_view, render_view, label_ptr, label_len);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_derive_discardable_msaa_load_info(
    msaa_info: *const DawnTextureInfoData,
    out: *mut DawnTextureInfoData,
) {
    if msaa_info.is_null() || out.is_null() {
        return;
    }
    *out = resources::derive_discardable_msaa_load_texture_info(&*msaa_info);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_create_sampler(
    device: *mut c_void,
    tile_x: u32,
    tile_y: u32,
    filter: u32,
    mipmap: u32,
    is_immutable: u8,
    immutable_info: ImmutableSamplerInfoData,
    set_backend_labels: u8,
) -> *mut c_void {
    if device.is_null() {
        return ptr::null_mut();
    }
    #[cfg(feature = "dawn")]
    {
        use wgpu_abi::*;
        let (plan, label) = resources::plan_sampler_create(
            tile_x,
            tile_y,
            filter,
            mipmap,
            is_immutable != 0,
            immutable_info,
            set_backend_labels != 0,
        );
        let mut ycbcr = WGPUYCbCrVkDescriptor::from_ycbcr(&plan.ycbcr);
        let mut desc = WGPUSamplerDescriptor {
            next_in_chain: ptr::null_mut(),
            label: if set_backend_labels != 0 {
                WGPUStringView::from_str(&label)
            } else {
                WGPUStringView::EMPTY
            },
            address_mode_u: plan.address_mode_u,
            address_mode_v: plan.address_mode_v,
            address_mode_w: 0,
            mag_filter: plan.mag_filter,
            min_filter: plan.min_filter,
            mipmap_filter: plan.mipmap_filter,
            lod_min_clamp: plan.lod_min_clamp,
            lod_max_clamp: plan.lod_max_clamp,
            compare: plan.compare,
            max_anisotropy: plan.max_anisotropy,
        };
        if plan.has_ycbcr != 0 {
            desc.next_in_chain = &mut ycbcr.chain;
        }
        wgpuDeviceCreateSampler(device, &desc)
    }
    #[cfg(not(feature = "dawn"))]
    {
        let _ = (tile_x, tile_y, filter, mipmap, is_immutable, immutable_info, set_backend_labels);
        ptr::null_mut()
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_create_noop_fragment(
    device: *mut c_void,
) -> *mut c_void {
    if device.is_null() {
        return ptr::null_mut();
    }
    #[cfg(feature = "dawn")]
    {
        use wgpu_abi::*;
        create_wgsl_shader_module_raw(
            device,
            WGPUStringView::from_str(resources::NOOP_FRAGMENT_WGSL),
            WGPUStringView::from_str("no-op"),
        )
    }
    #[cfg(not(feature = "dawn"))]
    {
        ptr::null_mut()
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_create_uniform_bgls(
    device: *mut c_void,
    storage_buffer_support: u8,
    set_backend_labels: u8,
    out_bgls_4: *mut *mut c_void,
) {
    if device.is_null() || out_bgls_4.is_null() {
        return;
    }
    #[cfg(feature = "dawn")]
    {
        use wgpu_abi::*;
        let plan = resources::plan_uniform_buffers_bind_group_layouts(storage_buffer_support != 0);
        let mut entries = [WGPUBindGroupLayoutEntry::default(); 3];
        for i in 0..3 {
            let pe = &plan.entries[i];
            entries[i].binding = pe.binding;
            entries[i].visibility = pe.visibility;
            if pe.is_buffer != 0 {
                entries[i].buffer.binding_type = pe.buffer_type;
                entries[i].buffer.has_dynamic_offset = (pe.has_dynamic_offset != 0) as u32;
                entries[i].buffer.min_binding_size = pe.min_binding_size;
            } else {
                entries[i].texture.sample_type = pe.texture_sample_type;
                entries[i].texture.view_dimension = pe.texture_view_dimension;
                entries[i].texture.multisampled = (pe.texture_multisampled != 0) as u32;
            }
        }
        let label = if set_backend_labels != 0 {
            WGPUStringView::from_str("Uniform buffers bind group layout")
        } else {
            WGPUStringView::EMPTY
        };
        for i in 0..4 {
            entries[2].visibility = plan.visibilities[i];
            let desc = WGPUBindGroupLayoutDescriptor {
                next_in_chain: ptr::null_mut(),
                label,
                entry_count: entries.len(),
                entries: entries.as_ptr(),
            };
            *out_bgls_4.add(i) = wgpuDeviceCreateBindGroupLayout(device, &desc);
        }
    }
    #[cfg(not(feature = "dawn"))]
    {
        let _ = (storage_buffer_support, set_backend_labels);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_create_single_tex_sampler_bgl(
    device: *mut c_void,
    set_backend_labels: u8,
) -> *mut c_void {
    if device.is_null() {
        return ptr::null_mut();
    }
    #[cfg(feature = "dawn")]
    {
        use wgpu_abi::*;
        let plan = resources::plan_single_texture_sampler_bind_group_layout();
        let mut entries = [WGPUBindGroupLayoutEntry::default(); 2];
        entries[0].binding = plan.sampler_binding;
        entries[0].visibility = plan.sampler_visibility;
        entries[0].sampler.binding_type = plan.sampler_type;

        entries[1].binding = plan.texture_binding;
        entries[1].visibility = plan.texture_visibility;
        entries[1].texture.sample_type = plan.texture_sample_type;
        entries[1].texture.view_dimension = plan.texture_view_dimension;
        entries[1].texture.multisampled = (plan.texture_multisampled != 0) as u32;

        let desc = WGPUBindGroupLayoutDescriptor {
            next_in_chain: ptr::null_mut(),
            label: if set_backend_labels != 0 {
                WGPUStringView::from_str("Single texture + sampler bind group layout")
            } else {
                WGPUStringView::EMPTY
            },
            entry_count: entries.len(),
            entries: entries.as_ptr(),
        };
        wgpuDeviceCreateBindGroupLayout(device, &desc)
    }
    #[cfg(not(feature = "dawn"))]
    {
        let _ = set_backend_labels;
        ptr::null_mut()
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_create_null_buffer(
    device: *mut c_void,
    set_backend_labels: u8,
) -> *mut c_void {
    if device.is_null() {
        return ptr::null_mut();
    }
    #[cfg(feature = "dawn")]
    {
        use wgpu_abi::*;
        let plan = resources::plan_null_buffer();
        let desc = WGPUBufferDescriptor {
            next_in_chain: ptr::null_mut(),
            label: if set_backend_labels != 0 {
                WGPUStringView::from_str("UnusedBufferSlot")
            } else {
                WGPUStringView::EMPTY
            },
            usage: plan.usage,
            size: plan.size as u64,
            mapped_at_creation: (plan.mapped_at_creation != 0) as u32,
        };
        wgpuDeviceCreateBuffer(device, &desc)
    }
    #[cfg(not(feature = "dawn"))]
    {
        let _ = set_backend_labels;
        ptr::null_mut()
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_create_null_texture_view(
    device: *mut c_void,
    set_backend_labels: u8,
) -> *mut c_void {
    if device.is_null() {
        return ptr::null_mut();
    }
    #[cfg(feature = "dawn")]
    {
        use wgpu_abi::*;
        let plan = resources::plan_null_texture();
        let desc = WGPUTextureDescriptor {
            next_in_chain: ptr::null_mut(),
            label: if set_backend_labels != 0 {
                WGPUStringView::from_str("UnusedTextureSlot")
            } else {
                WGPUStringView::EMPTY
            },
            usage: plan.usage,
            dimension: plan.dimension,
            size: WGPUExtent3D {
                width: plan.width,
                height: plan.height,
                depth_or_array_layers: plan.depth_or_array_layers,
            },
            format: plan.format,
            mip_level_count: plan.mip_level_count,
            sample_count: plan.sample_count,
            view_format_count: 0,
            view_formats: ptr::null(),
        };
        let tex = wgpuDeviceCreateTexture(device, &desc);
        if tex.is_null() {
            return ptr::null_mut();
        }
        let view = wgpuTextureCreateView(tex, ptr::null());
        wgpuTextureRelease(tex);
        view
    }
    #[cfg(not(feature = "dawn"))]
    {
        let _ = set_backend_labels;
        ptr::null_mut()
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_create_blit_pipeline(
    instance: *mut c_void,
    device: *mut c_void,
    src_sample_count: u8,
    color_wgpu_format: u32,
    ds_wgpu_format: u32,
    sample_count: u8,
    allow_scoped_error_checks: u8,
    log_cb: SkiaRsDawnLogCallback,
    log_ctx: *mut c_void,
) -> *mut c_void {
    if device.is_null() {
        return ptr::null_mut();
    }
    #[cfg(feature = "dawn")]
    {
        use wgpu_abi::*;
        let (wgsl, fs_entry) = resources::generate_blit_with_draw_wgsl(src_sample_count);
        let shader = create_wgsl_shader_module_raw(
            device,
            WGPUStringView::from_str(&wgsl),
            WGPUStringView::EMPTY,
        );
        if shader.is_null() {
            return ptr::null_mut();
        }

        let color_target = WGPUColorTargetState {
            next_in_chain: ptr::null_mut(),
            format: color_wgpu_format,
            blend: ptr::null(),
            write_mask: WGPUColorWriteMask_All,
        };
        let depth_stencil = WGPUDepthStencilState {
            format: ds_wgpu_format,
            depth_write_enabled: WGPUOptionalBool_False,
            depth_compare: WGPUCompareFunction_Always,
            ..WGPUDepthStencilState::default()
        };
        let fragment = WGPUFragmentState {
            next_in_chain: ptr::null_mut(),
            module: shader,
            entry_point: WGPUStringView::from_str(fs_entry),
            constant_count: 0,
            constants: ptr::null(),
            target_count: 1,
            targets: &color_target,
        };
        let desc = WGPURenderPipelineDescriptor {
            next_in_chain: ptr::null_mut(),
            label: WGPUStringView::from_str("BlitWithDraw"),
            layout: ptr::null_mut(),
            vertex: WGPUVertexState {
                next_in_chain: ptr::null_mut(),
                module: shader,
                entry_point: WGPUStringView::from_str("VS"),
                constant_count: 0,
                constants: ptr::null(),
                buffer_count: 0,
                buffers: ptr::null(),
            },
            primitive: WGPUPrimitiveState {
                next_in_chain: ptr::null_mut(),
                topology: WGPUPrimitiveTopology_TriangleStrip,
                strip_index_format: 0,
                front_face: WGPUFrontFace_CCW,
                cull_mode: WGPUCullMode_None,
                unclipped_depth: 0,
            },
            depth_stencil: if ds_wgpu_format != 0 {
                &depth_stencil
            } else {
                ptr::null()
            },
            multisample: WGPUMultisampleState {
                next_in_chain: ptr::null_mut(),
                count: sample_count as u32,
                mask: 0xFFFF_FFFF,
                alpha_to_coverage_enabled: 0,
            },
            fragment: &fragment,
        };

        if allow_scoped_error_checks != 0 {
            push_error_scopes_raw(device);
        }
        let pipeline = wgpuDeviceCreateRenderPipeline(device, &desc);
        wgpuShaderModuleRelease(shader);
        if allow_scoped_error_checks != 0 {
            let err = pop_error_scopes_raw(instance, device, log_cb, log_ctx);
            if err != 0 {
                if !pipeline.is_null() {
                    wgpuRenderPipelineRelease(pipeline);
                }
                return ptr::null_mut();
            }
        }
        pipeline
    }
    #[cfg(not(feature = "dawn"))]
    {
        let _ = (
            instance,
            src_sample_count,
            color_wgpu_format,
            ds_wgpu_format,
            sample_count,
            allow_scoped_error_checks,
            log_cb,
            log_ctx,
        );
        ptr::null_mut()
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_encode_blit(
    device: *mut c_void,
    render_encoder: *mut c_void,
    pipeline: *mut c_void,
    src_texture_view: *mut c_void,
    src_is_msaa: u8,
    src_offset_x: i32,
    src_offset_y: i32,
    dst_left: i32,
    dst_top: i32,
    dst_right: i32,
    dst_bottom: i32,
) {
    if device.is_null() || render_encoder.is_null() || pipeline.is_null() {
        return;
    }
    #[cfg(feature = "dawn")]
    {
        use wgpu_abi::*;
        let plan = resources::plan_blit_encode(
            src_is_msaa != 0,
            src_offset_x,
            src_offset_y,
            dst_left,
            dst_top,
            dst_right,
            dst_bottom,
        );
        wgpuRenderPassEncoderSetPipeline(render_encoder, pipeline);
        let bgl = wgpuRenderPipelineGetBindGroupLayout(pipeline, 0);
        let entry = WGPUBindGroupEntry {
            binding: plan.binding,
            texture_view: src_texture_view,
            ..WGPUBindGroupEntry::default()
        };
        let bg_desc = WGPUBindGroupDescriptor {
            next_in_chain: ptr::null_mut(),
            label: WGPUStringView::EMPTY,
            layout: bgl,
            entry_count: 1,
            entries: &entry,
        };
        let bg = wgpuDeviceCreateBindGroup(device, &bg_desc);
        wgpuRenderPassEncoderSetBindGroup(render_encoder, 0, bg, 0, ptr::null());
        wgpuBindGroupRelease(bg);
        wgpuBindGroupLayoutRelease(bgl);

        wgpuRenderPassEncoderSetScissorRect(
            render_encoder,
            plan.scissor_x,
            plan.scissor_y,
            plan.scissor_w,
            plan.scissor_h,
        );
        wgpuRenderPassEncoderSetViewport(
            render_encoder,
            plan.viewport_x,
            plan.viewport_y,
            plan.viewport_w,
            plan.viewport_h,
            0.0,
            1.0,
        );
        wgpuRenderPassEncoderDraw(
            render_encoder,
            plan.vertex_count,
            plan.instance_count,
            plan.first_vertex,
            plan.first_instance,
        );
    }
    #[cfg(not(feature = "dawn"))]
    {
        let _ = (
            src_texture_view,
            src_is_msaa,
            src_offset_x,
            src_offset_y,
            dst_left,
            dst_top,
            dst_right,
            dst_bottom,
        );
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_create_single_uniform_bind_group(
    device: *mut c_void,
    layout: *mut c_void,
    null_buffer: *mut c_void,
    uniform_buffer: *mut c_void,
    binding_size: u32,
    storage_buffer_support: u8,
    null_tex_view: *mut c_void,
) -> *mut c_void {
    if device.is_null() || layout.is_null() {
        return ptr::null_mut();
    }
    #[cfg(feature = "dawn")]
    {
        use wgpu_abi::*;
        let mut entries = [WGPUBindGroupEntry::default(); 3];
        entries[0].binding = 0;
        entries[0].buffer = null_buffer;

        entries[1].binding = 1;
        entries[1].offset = 0;
        entries[1].buffer = uniform_buffer;
        entries[1].size = resources::align_buffer_binding_size(binding_size) as u64;

        entries[2].binding = 2;
        if storage_buffer_support != 0 {
            entries[2].buffer = null_buffer;
        } else {
            entries[2].texture_view = null_tex_view;
        }
        let desc = WGPUBindGroupDescriptor {
            next_in_chain: ptr::null_mut(),
            label: WGPUStringView::EMPTY,
            layout,
            entry_count: entries.len(),
            entries: entries.as_ptr(),
        };
        wgpuDeviceCreateBindGroup(device, &desc)
    }
    #[cfg(not(feature = "dawn"))]
    {
        let _ = (null_buffer, uniform_buffer, binding_size, storage_buffer_support, null_tex_view);
        ptr::null_mut()
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_create_single_tex_sampler_bind_group(
    device: *mut c_void,
    layout: *mut c_void,
    sampler: *mut c_void,
    tex_view: *mut c_void,
) -> *mut c_void {
    if device.is_null() || layout.is_null() {
        return ptr::null_mut();
    }
    #[cfg(feature = "dawn")]
    {
        use wgpu_abi::*;
        let mut entries = [WGPUBindGroupEntry::default(); 2];
        entries[0].binding = 0;
        entries[0].sampler = sampler;
        entries[1].binding = 1;
        entries[1].texture_view = tex_view;
        let desc = WGPUBindGroupDescriptor {
            next_in_chain: ptr::null_mut(),
            label: WGPUStringView::EMPTY,
            layout,
            entry_count: entries.len(),
            entries: entries.as_ptr(),
        };
        wgpuDeviceCreateBindGroup(device, &desc)
    }
    #[cfg(not(feature = "dawn"))]
    {
        let _ = (sampler, tex_view);
        ptr::null_mut()
    }
}

// ============================================================================
// 4b. IntrinsicConstantsTracker opaque FFI handle
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_graphite_dawn_intrinsic_tracker_new() -> *mut IntrinsicConstantsTracker {
    Box::into_raw(Box::new(IntrinsicConstantsTracker::new()))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_intrinsic_tracker_destroy(
    tracker: *mut IntrinsicConstantsTracker,
) {
    if !tracker.is_null() {
        drop(Box::from_raw(tracker));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_intrinsic_tracker_lookup_or_prepare(
    tracker: *mut IntrinsicConstantsTracker,
    data_ptr: *const u8,
    data_len: usize,
    uniform_alignment: usize,
    now_ns: u64,
    out: *mut IntrinsicLookupResult,
) {
    if tracker.is_null() || out.is_null() {
        return;
    }
    let data = if data_ptr.is_null() || data_len == 0 {
        &[]
    } else {
        slice::from_raw_parts(data_ptr, data_len)
    };
    *out = (*tracker).lookup_or_prepare(data, uniform_alignment, now_ns);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_intrinsic_tracker_commit_new(
    tracker: *mut IntrinsicConstantsTracker,
    data_ptr: *const u8,
    data_len: usize,
    now_ns: u64,
) -> u64 {
    if tracker.is_null() {
        return 0;
    }
    let data = if data_ptr.is_null() || data_len == 0 {
        &[]
    } else {
        slice::from_raw_parts(data_ptr, data_len)
    };
    (*tracker).commit_new_buffer(data, now_ns)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_intrinsic_tracker_purge(
    tracker: *mut IntrinsicConstantsTracker,
    purge_time_ns: u64,
    has_quit_time: u8,
    quit_time_ns: u64,
    now_ns: u64,
    out_ids: *mut u64,
    out_cap: usize,
) -> usize {
    if tracker.is_null() {
        return 0;
    }
    let purged =
        (*tracker).purge_not_used_since(purge_time_ns, has_quit_time != 0, quit_time_ns, now_ns);
    if !out_ids.is_null() && out_cap > 0 {
        let n = purged.len().min(out_cap);
        ptr::copy_nonoverlapping(purged.as_ptr(), out_ids, n);
    }
    purged.len()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_intrinsic_tracker_release_pending(
    tracker: *mut IntrinsicConstantsTracker,
    out_ids: *mut u64,
    out_cap: usize,
) -> usize {
    if tracker.is_null() {
        return 0;
    }
    let released = (*tracker).release_pending();
    if !out_ids.is_null() && out_cap > 0 {
        let n = released.len().min(out_cap);
        ptr::copy_nonoverlapping(released.as_ptr(), out_ids, n);
    }
    released.len()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_intrinsic_tracker_clear_all(
    tracker: *mut IntrinsicConstantsTracker,
    out_ids: *mut u64,
    out_cap: usize,
) -> usize {
    if tracker.is_null() {
        return 0;
    }
    let all = (*tracker).clear_all();
    if !out_ids.is_null() && out_cap > 0 {
        let n = all.len().min(out_cap);
        ptr::copy_nonoverlapping(all.as_ptr(), out_ids, n);
    }
    all.len()
}

// ============================================================================
// 5. Pipelines (`GraphiteDawnPipelines_rust.cpp`) — Direct `wgpu*` Creation
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_create_graphics_pipeline(
    instance: *mut c_void,
    device: *mut c_void,
    input: *const DawnGraphicsPipelineInput,
    pipeline_label_ptr: *const u8,
    pipeline_label_len: usize,
    vs_label_ptr: *const u8,
    vs_label_len: usize,
    fs_label_ptr: *const u8,
    fs_label_len: usize,
    set_backend_labels: u8,
    allow_scoped_error_checks: u8,
    vs_module: *mut c_void,
    fs_module: *mut c_void,
    uniform_bgls_4: *const *mut c_void,
    single_tex_sampler_bgl: *mut c_void,
    static_cpu_types: *const u8,
    static_align4_sizes: *const u32,
    static_count: usize,
    append_cpu_types: *const u8,
    append_align4_sizes: *const u32,
    append_count: usize,
    static_samplers: *const *mut c_void,
    static_samplers_count: usize,
    async_cb: SkiaRsDawnAsyncPipelineCallback,
    async_userdata: *mut c_void,
    log_cb: SkiaRsDawnLogCallback,
    log_ctx: *mut c_void,
    out: *mut SkiaRsDawnGraphicsPipelineOut,
) {
    if out.is_null() {
        return;
    }
    *out = SkiaRsDawnGraphicsPipelineOut::default();
    if device.is_null() || input.is_null() || uniform_bgls_4.is_null() {
        return;
    }

    #[cfg(feature = "dawn")]
    {
        use wgpu_abi::*;
        let mut static_plans = Vec::new();
        let static_stride = if !static_cpu_types.is_null() && !static_align4_sizes.is_null() && static_count > 0 {
            pipelines::build_vertex_attributes(
                slice::from_raw_parts(static_cpu_types, static_count),
                slice::from_raw_parts(static_align4_sizes, static_count),
                0,
                &mut static_plans,
            )
        } else {
            0
        };
        let mut append_plans = Vec::new();
        let append_stride = if !append_cpu_types.is_null() && !append_align4_sizes.is_null() && append_count > 0 {
            pipelines::build_vertex_attributes(
                slice::from_raw_parts(append_cpu_types, append_count),
                slice::from_raw_parts(append_align4_sizes, append_count),
                static_count as u32,
                &mut append_plans,
            )
        } else {
            0
        };

        let mut inp = *input;
        inp.static_stride = static_stride;
        inp.append_stride = append_stride;
        let plan = pipelines::plan_graphics_pipeline(&inp);

        // Select uniform BGL (storage_visibility is 0..=3: None, Vertex, Fragment, Vertex|Fragment)
        let bgl0_idx = if plan.storage_visibility <= 3 {
            plan.storage_visibility as u32
        } else {
            0
        };
        let bgl0 = *uniform_bgls_4.add(bgl0_idx as usize);
        if bgl0.is_null() {
            return;
        }
        (*out).uniform_bgl_index = bgl0_idx;

        let mut group_layouts = [bgl0, ptr::null_mut()];
        let mut created_custom_bgl: *mut c_void = ptr::null_mut();

        if plan.has_fragment_samplers != 0 {
            if plan.use_single_texture_sampler_layout != 0 {
                group_layouts[1] = single_tex_sampler_bgl;
                (*out).used_single_tex_bgl = 1;
            } else {
                let n = inp.num_textures_and_samplers.max(0) as usize;
                let samplers_slice = if static_samplers.is_null() || static_samplers_count == 0 {
                    &[]
                } else {
                    slice::from_raw_parts(static_samplers, static_samplers_count)
                };
                let mut entries = vec![WGPUBindGroupLayoutEntry::default(); n];
                let mut static_layouts: Vec<WGPUStaticSamplerBindingLayout> =
                    Vec::with_capacity(n / 2);
                let mut static_indices: Vec<usize> = Vec::with_capacity(n / 2);

                let mut i = 0usize;
                while i + 1 < n {
                    entries[i].binding = i as u32;
                    entries[i].visibility = WGPUShaderStage_Fragment;
                    let s_handle = samplers_slice.get(i / 2).copied().unwrap_or(ptr::null_mut());
                    if !s_handle.is_null() {
                        static_layouts.push(WGPUStaticSamplerBindingLayout {
                            chain: WGPUChainedStruct {
                                next: ptr::null_mut(),
                                s_type: WGPUSType_StaticSamplerBindingLayout,
                            },
                            sampler: s_handle,
                            sampled_texture_binding: (i + 1) as u32,
                        });
                        static_indices.push(i);
                    } else {
                        entries[i].sampler.binding_type = WGPUSamplerBindingType_Filtering;
                    }
                    entries[i + 1].binding = (i + 1) as u32;
                    entries[i + 1].visibility = WGPUShaderStage_Fragment;
                    entries[i + 1].texture.sample_type = WGPUTextureSampleType_Float;
                    entries[i + 1].texture.view_dimension = WGPUTextureViewDimension_2D;
                    entries[i + 1].texture.multisampled = 0;
                    i += 2;
                }
                for (slot, &entry_idx) in static_indices.iter().enumerate() {
                    entries[entry_idx].next_in_chain = &mut static_layouts[slot].chain;
                }

                let bgl_desc = WGPUBindGroupLayoutDescriptor {
                    next_in_chain: ptr::null_mut(),
                    label: if set_backend_labels != 0 {
                        WGPUStringView::from_opt_raw(vs_label_ptr, vs_label_len)
                    } else {
                        WGPUStringView::EMPTY
                    },
                    entry_count: entries.len(),
                    entries: entries.as_ptr(),
                };
                created_custom_bgl = wgpuDeviceCreateBindGroupLayout(device, &bgl_desc);
                group_layouts[1] = created_custom_bgl;
            }
            if group_layouts[1].is_null() {
                return;
            }
        }

        let pl_desc = WGPUPipelineLayoutDescriptor {
            next_in_chain: ptr::null_mut(),
            label: if set_backend_labels != 0 {
                WGPUStringView::from_opt_raw(fs_label_ptr, fs_label_len)
            } else {
                WGPUStringView::EMPTY
            },
            bind_group_layout_count: plan.bind_group_layout_count as usize,
            bind_group_layouts: group_layouts.as_ptr(),
            immediate_size: plan.immediate_size,
        };
        let pipeline_layout = wgpuDeviceCreatePipelineLayout(device, &pl_desc);
        if pipeline_layout.is_null() {
            if !created_custom_bgl.is_null() {
                wgpuBindGroupLayoutRelease(created_custom_bgl);
            }
            return;
        }

        let blend = WGPUBlendState {
            color: WGPUBlendComponent {
                operation: plan.blend_color_op,
                src_factor: plan.blend_color_src,
                dst_factor: plan.blend_color_dst,
            },
            alpha: WGPUBlendComponent {
                operation: plan.blend_alpha_op,
                src_factor: plan.blend_alpha_src,
                dst_factor: plan.blend_alpha_dst,
            },
        };
        let mut expand_resolve = WGPUColorTargetStateExpandResolveTextureDawn {
            chain: WGPUChainedStruct {
                next: ptr::null_mut(),
                s_type: WGPUSType_ColorTargetStateExpandResolveTextureDawn,
            },
            enabled: 1,
        };
        let color_target = WGPUColorTargetState {
            next_in_chain: if plan.expand_resolve_texture != 0 {
                &mut expand_resolve.chain
            } else {
                ptr::null_mut()
            },
            format: plan.color_format,
            blend: if plan.blend_on != 0 { &blend } else { ptr::null() },
            write_mask: plan.color_write_mask,
        };
        let fragment = WGPUFragmentState {
            next_in_chain: ptr::null_mut(),
            module: fs_module,
            entry_point: WGPUStringView::from_str("main"),
            constant_count: 0,
            constants: ptr::null(),
            target_count: 1,
            targets: &color_target,
        };

        let mut depth_stencil = WGPUDepthStencilState::default();
        if plan.has_depth_stencil != 0 {
            depth_stencil.format = plan.ds_format;
            if inp.depth_enabled != 0 {
                depth_stencil.depth_write_enabled = if plan.depth_write_enabled != 0 {
                    WGPUOptionalBool_True
                } else {
                    WGPUOptionalBool_False
                };
                depth_stencil.depth_compare = plan.depth_compare;
            }
            if plan.has_stencil != 0 {
                depth_stencil.stencil_front = WGPUStencilFaceState {
                    compare: plan.stencil_front.compare,
                    fail_op: plan.stencil_front.fail_op,
                    depth_fail_op: plan.stencil_front.depth_fail_op,
                    pass_op: plan.stencil_front.pass_op,
                };
                depth_stencil.stencil_back = WGPUStencilFaceState {
                    compare: plan.stencil_back.compare,
                    fail_op: plan.stencil_back.fail_op,
                    depth_fail_op: plan.stencil_back.depth_fail_op,
                    pass_op: plan.stencil_back.pass_op,
                };
                depth_stencil.stencil_read_mask = plan.stencil_read_mask;
                depth_stencil.stencil_write_mask = plan.stencil_write_mask;
            }
        }

        let static_attrs: Vec<WGPUVertexAttribute> = static_plans
            .iter()
            .map(|p| WGPUVertexAttribute {
                next_in_chain: ptr::null_mut(),
                format: p.format,
                offset: p.offset,
                shader_location: p.shader_location,
            })
            .collect();
        let append_attrs: Vec<WGPUVertexAttribute> = append_plans
            .iter()
            .map(|p| WGPUVertexAttribute {
                next_in_chain: ptr::null_mut(),
                format: p.format,
                offset: p.offset,
                shader_location: p.shader_location,
            })
            .collect();
        let vertex_buffers = [
            WGPUVertexBufferLayout {
                next_in_chain: ptr::null_mut(),
                step_mode: plan.static_step_mode,
                array_stride: static_stride,
                attribute_count: if static_stride != 0 { static_attrs.len() } else { 0 },
                attributes: if static_stride != 0 {
                    static_attrs.as_ptr()
                } else {
                    ptr::null()
                },
            },
            WGPUVertexBufferLayout {
                next_in_chain: ptr::null_mut(),
                step_mode: plan.append_step_mode,
                array_stride: append_stride,
                attribute_count: if append_stride != 0 { append_attrs.len() } else { 0 },
                attributes: if append_stride != 0 {
                    append_attrs.as_ptr()
                } else {
                    ptr::null()
                },
            },
        ];

        let desc = WGPURenderPipelineDescriptor {
            next_in_chain: ptr::null_mut(),
            label: WGPUStringView::from_opt_raw(pipeline_label_ptr, pipeline_label_len),
            layout: pipeline_layout,
            vertex: WGPUVertexState {
                next_in_chain: ptr::null_mut(),
                module: vs_module,
                entry_point: WGPUStringView::from_str("main"),
                constant_count: 0,
                constants: ptr::null(),
                buffer_count: vertex_buffers.len(),
                buffers: vertex_buffers.as_ptr(),
            },
            primitive: WGPUPrimitiveState {
                next_in_chain: ptr::null_mut(),
                topology: plan.topology,
                strip_index_format: plan.strip_index_format,
                front_face: plan.front_face,
                cull_mode: plan.cull_mode,
                unclipped_depth: 0,
            },
            depth_stencil: if plan.has_depth_stencil != 0 {
                &depth_stencil
            } else {
                ptr::null()
            },
            multisample: WGPUMultisampleState {
                next_in_chain: ptr::null_mut(),
                count: plan.multisample_count,
                mask: plan.multisample_mask,
                alpha_to_coverage_enabled: 0,
            },
            fragment: &fragment,
        };

        (*out).for_precompilation = plan.for_precompilation;
        (*out).used_async = plan.use_async;
        (*out).custom_tex_bgl = created_custom_bgl;

        if plan.use_async != 0 {
            let cb_ptr: *mut c_void = match async_cb {
                Some(f) => f as *mut c_void,
                None => ptr::null_mut(),
            };
            let future = wgpuDeviceCreateRenderPipelineAsync(
                device,
                &desc,
                WGPUCreateRenderPipelineAsyncCallbackInfo {
                    next_in_chain: ptr::null_mut(),
                    mode: WGPUCallbackMode_WaitAnyOnly,
                    callback: Some(async_pipeline_trampoline),
                    userdata1: cb_ptr,
                    userdata2: async_userdata,
                },
            );
            wgpuPipelineLayoutRelease(pipeline_layout);
            (*out).future_id = future.id;
            (*out).ok = 1;
        } else {
            if allow_scoped_error_checks != 0 {
                push_error_scopes_raw(device);
            }
            let pipeline = wgpuDeviceCreateRenderPipeline(device, &desc);
            wgpuPipelineLayoutRelease(pipeline_layout);
            let mut failed = pipeline.is_null();
            if allow_scoped_error_checks != 0 {
                let err = pop_error_scopes_raw(instance, device, log_cb, log_ctx);
                if err != 0 {
                    failed = true;
                }
            }
            if failed {
                if !pipeline.is_null() {
                    wgpuRenderPipelineRelease(pipeline);
                }
                if !created_custom_bgl.is_null() {
                    wgpuBindGroupLayoutRelease(created_custom_bgl);
                    (*out).custom_tex_bgl = ptr::null_mut();
                }
                return;
            }
            (*out).pipeline = pipeline;
            (*out).ok = 1;
        }
    }
    #[cfg(not(feature = "dawn"))]
    {
        let _ = (
            instance,
            pipeline_label_ptr,
            pipeline_label_len,
            vs_label_ptr,
            vs_label_len,
            fs_label_ptr,
            fs_label_len,
            set_backend_labels,
            allow_scoped_error_checks,
            vs_module,
            fs_module,
            single_tex_sampler_bgl,
            static_cpu_types,
            static_align4_sizes,
            static_count,
            append_cpu_types,
            append_align4_sizes,
            append_count,
            static_samplers,
            static_samplers_count,
            async_cb,
            async_userdata,
            log_cb,
            log_ctx,
        );
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_check_async_pipeline_failed(
    has_async_info: u8,
    finished: u8,
    has_pipeline: u8,
    err_ptr: *const u8,
    err_len: usize,
    out_buf: *mut u8,
    out_cap: usize,
    out_len: *mut usize,
) -> u8 {
    let err_str = if err_ptr.is_null() || err_len == 0 {
        ""
    } else {
        core::str::from_utf8(slice::from_raw_parts(err_ptr, err_len)).unwrap_or("")
    };
    match pipelines::check_async_compilation_failed(
        has_async_info != 0,
        finished != 0,
        has_pipeline != 0,
        err_str,
    ) {
        Some(msg) => {
            let len = write_str_to_c(msg, out_buf, out_cap);
            if !out_len.is_null() {
                *out_len = len;
            }
            1
        }
        None => {
            if !out_len.is_null() {
                *out_len = 0;
            }
            0
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_create_compute_pipeline(
    instance: *mut c_void,
    device: *mut c_void,
    shader_module: *mut c_void,
    entry_point_ptr: *const u8,
    entry_point_len: usize,
    label_ptr: *const u8,
    label_len: usize,
    set_backend_labels: u8,
    allow_scoped_error_checks: u8,
    resource_types: *const u8,
    storage_formats: *const u32,
    resource_count: usize,
    log_cb: SkiaRsDawnLogCallback,
    log_ctx: *mut c_void,
    out_pipeline: *mut *mut c_void,
    out_bgl: *mut *mut c_void,
) -> u8 {
    if !out_pipeline.is_null() {
        *out_pipeline = ptr::null_mut();
    }
    if !out_bgl.is_null() {
        *out_bgl = ptr::null_mut();
    }
    if device.is_null() || shader_module.is_null() {
        return 0;
    }
    #[cfg(feature = "dawn")]
    {
        use wgpu_abi::*;
        let types_slice = if resource_types.is_null() || resource_count == 0 {
            &[]
        } else {
            slice::from_raw_parts(resource_types, resource_count)
        };
        let fmts_slice = if storage_formats.is_null() || resource_count == 0 {
            &[]
        } else {
            slice::from_raw_parts(storage_formats, resource_count)
        };
        let plans = pipelines::plan_compute_bind_group_layout(types_slice, fmts_slice);
        let mut entries = vec![WGPUBindGroupLayoutEntry::default(); plans.len()];
        for (i, p) in plans.iter().enumerate() {
            entries[i].binding = p.binding;
            entries[i].visibility = p.visibility;
            match p.kind {
                0 => entries[i].buffer.binding_type = p.buffer_type,
                1 => {
                    entries[i].texture.sample_type = p.texture_sample_type;
                    entries[i].texture.view_dimension = p.view_dimension;
                }
                2 => {
                    entries[i].storage_texture.access = p.storage_access;
                    entries[i].storage_texture.view_dimension = p.view_dimension;
                    entries[i].storage_texture.format = p.storage_format;
                }
                3 => entries[i].sampler.binding_type = p.sampler_type,
                _ => {}
            }
        }
        let bgl_desc = WGPUBindGroupLayoutDescriptor {
            next_in_chain: ptr::null_mut(),
            label: WGPUStringView::EMPTY,
            entry_count: entries.len(),
            entries: entries.as_ptr(),
        };
        let bgl = wgpuDeviceCreateBindGroupLayout(device, &bgl_desc);
        if bgl.is_null() {
            return 0;
        }
        let pl_desc = WGPUPipelineLayoutDescriptor {
            next_in_chain: ptr::null_mut(),
            label: if set_backend_labels != 0 {
                WGPUStringView::from_opt_raw(label_ptr, label_len)
            } else {
                WGPUStringView::EMPTY
            },
            bind_group_layout_count: 1,
            bind_group_layouts: &bgl,
            immediate_size: 0,
        };
        let pl = wgpuDeviceCreatePipelineLayout(device, &pl_desc);
        if pl.is_null() {
            wgpuBindGroupLayoutRelease(bgl);
            return 0;
        }

        let desc = WGPUComputePipelineDescriptor {
            next_in_chain: ptr::null_mut(),
            label: WGPUStringView::from_opt_raw(label_ptr, label_len),
            layout: pl,
            compute: WGPUComputeState {
                next_in_chain: ptr::null_mut(),
                module: shader_module,
                entry_point: WGPUStringView::from_opt_raw(entry_point_ptr, entry_point_len),
                constant_count: 0,
                constants: ptr::null(),
            },
        };
        if allow_scoped_error_checks != 0 {
            push_error_scopes_raw(device);
        }
        let pipeline = wgpuDeviceCreateComputePipeline(device, &desc);
        wgpuPipelineLayoutRelease(pl);
        let mut failed = pipeline.is_null();
        if allow_scoped_error_checks != 0 {
            let err = pop_error_scopes_raw(instance, device, log_cb, log_ctx);
            if err != 0 {
                failed = true;
            }
        }
        if failed {
            if !pipeline.is_null() {
                wgpuComputePipelineRelease(pipeline);
            }
            wgpuBindGroupLayoutRelease(bgl);
            return 0;
        }
        if !out_pipeline.is_null() {
            *out_pipeline = pipeline;
        }
        if !out_bgl.is_null() {
            *out_bgl = bgl;
        }
        1
    }
    #[cfg(not(feature = "dawn"))]
    {
        let _ = (
            instance,
            entry_point_ptr,
            entry_point_len,
            label_ptr,
            label_len,
            set_backend_labels,
            allow_scoped_error_checks,
            resource_types,
            storage_formats,
            resource_count,
            log_cb,
            log_ctx,
        );
        0
    }
}

// ============================================================================
// 6. CommandBuffer, QueueManager, AsyncWait, ErrorChecker
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_graphite_dawn_decide_yield_and_check(
    has_tick: u8,
    currently_signaled: u8,
) -> u8 {
    command_queue::decide_yield_and_check(has_tick != 0, currently_signaled != 0) as u8
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_push_error_scopes(device: *mut c_void) {
    #[cfg(feature = "dawn")]
    if !device.is_null() {
        wgpu_abi::push_error_scopes_raw(device);
    }
    #[cfg(not(feature = "dawn"))]
    let _ = device;
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_pop_error_scopes(
    instance: *mut c_void,
    device: *mut c_void,
    log_cb: SkiaRsDawnLogCallback,
    log_ctx: *mut c_void,
) -> u32 {
    #[cfg(feature = "dawn")]
    {
        if instance.is_null() || device.is_null() {
            return 0;
        }
        wgpu_abi::pop_error_scopes_raw(instance, device, log_cb, log_ctx)
    }
    #[cfg(not(feature = "dawn"))]
    {
        let _ = (instance, device, log_cb, log_ctx);
        0
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_queue_submit_and_track(
    queue: *mut c_void,
    cmd_buffer: *mut c_void,
) -> u64 {
    #[cfg(feature = "dawn")]
    {
        use wgpu_abi::*;
        if queue.is_null() || cmd_buffer.is_null() {
            return 0;
        }
        wgpuQueueSubmit(queue, 1, &cmd_buffer);
        let future = wgpuQueueOnSubmittedWorkDone(
            queue,
            WGPUQueueWorkDoneCallbackInfo {
                next_in_chain: ptr::null_mut(),
                mode: WGPUCallbackMode_WaitAnyOnly,
                callback: Some(noop_queue_work_done_cb),
                userdata1: ptr::null_mut(),
                userdata2: ptr::null_mut(),
            },
        );
        future.id
    }
    #[cfg(not(feature = "dawn"))]
    {
        let _ = (queue, cmd_buffer);
        0
    }
}

/// Waits on a single `WGPUFuture` ID. Returns `1` if `WaitStatus::Success && completed`, else `0`.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_wait_future(
    instance: *mut c_void,
    future_id: u64,
    timeout_ns: u64,
) -> u8 {
    #[cfg(feature = "dawn")]
    {
        use wgpu_abi::*;
        if instance.is_null() {
            return 0;
        }
        let mut info = WGPUFutureWaitInfo {
            future: WGPUFuture { id: future_id },
            completed: 0,
        };
        let status = wgpuInstanceWaitAny(instance, 1, &mut info, timeout_ns);
        (status == WGPUWaitStatus_Success && info.completed != 0) as u8
    }
    #[cfg(not(feature = "dawn"))]
    {
        let _ = (instance, future_id, timeout_ns);
        0
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_plan_stats_query_start(
    has_stats_query: u8,
    draw_buffer_can_be_mapped: u8,
    supports_cb_timestamps: u8,
    out: *mut DawnStatsQueryStartPlan,
) {
    if out.is_null() {
        return;
    }
    *out = command_queue::plan_stats_query_start(
        has_stats_query != 0,
        draw_buffer_can_be_mapped != 0,
        supports_cb_timestamps != 0,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_create_timestamp_query_set(
    device: *mut c_void,
) -> *mut c_void {
    if device.is_null() {
        return ptr::null_mut();
    }
    #[cfg(feature = "dawn")]
    {
        use wgpu_abi::*;
        let desc = WGPUQuerySetDescriptor {
            next_in_chain: ptr::null_mut(),
            label: WGPUStringView::from_str("Command Buffer Timer Query"),
            query_type: WGPUQueryType_Timestamp,
            count: 2,
        };
        wgpuDeviceCreateQuerySet(device, &desc)
    }
    #[cfg(not(feature = "dawn"))]
    {
        ptr::null_mut()
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_end_stats_query(
    encoder: *mut c_void,
    query_set: *mut c_void,
    query_buf: *mut c_void,
    xfer_buf: *mut c_void,
    query_buf_size: u64,
    supports_cb_timestamps: u8,
    wrote_first_pass: u8,
    buffer_maps_are_async: u8,
    out_flags: *mut SkiaRsDawnEndStatsFlags,
) {
    let plan = command_queue::plan_stats_query_end(
        supports_cb_timestamps != 0,
        wrote_first_pass != 0,
        !xfer_buf.is_null(),
        buffer_maps_are_async != 0,
    );
    if !out_flags.is_null() {
        *out_flags = SkiaRsDawnEndStatsFlags {
            abort_no_passes: plan.abort_no_passes,
            reset_query_buf: plan.copy_to_xfer_buffer,
            queue_async_map: plan.queue_async_map,
        };
    }
    if plan.abort_no_passes != 0 {
        return;
    }
    #[cfg(feature = "dawn")]
    {
        use wgpu_abi::*;
        if plan.write_cb_timestamp_end != 0 {
            wgpuCommandEncoderWriteTimestamp(encoder, query_set, 1);
        }
        if plan.resolve_query_set != 0 {
            wgpuCommandEncoderResolveQuerySet(encoder, query_set, 0, 2, query_buf, 0);
        }
        if plan.copy_to_xfer_buffer != 0 {
            wgpuCommandEncoderCopyBufferToBuffer(encoder, query_buf, 0, xfer_buf, 0, query_buf_size);
        }
    }
    #[cfg(not(feature = "dawn"))]
    {
        let _ = (encoder, query_set, query_buf, query_buf_size);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_compute_elapsed_time(
    start_ts: u64,
    end_ts: u64,
    out_elapsed: *mut u64,
) -> u8 {
    match command_queue::compute_elapsed_time_stats(start_ts, end_ts) {
        Some(v) => {
            if !out_elapsed.is_null() {
                *out_elapsed = v;
            }
            1
        }
        None => 0,
    }
}

/// Plans and begins a Dawn render pass directly on `encoder`.
/// If `emulate_load_store_resolve` is active, automatically applies the MSAA-emulation
/// color-attachment overrides before beginning the pass, and populates `out_emulate_plan`
/// (with `*out_used_emulate = 1`) so C++ can issue the optional initial blit-with-draw.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_begin_render_pass(
    encoder: *mut c_void,
    input: *const DawnRenderPassInput,
    clear_color_4: *const f32,
    clear_depth: f32,
    clear_stencil: u32,
    color_view: *mut c_void,
    resolve_view: *mut c_void,
    ds_view: *mut c_void,
    timestamp_query_set: *mut c_void,
    out_wrote_first_pass: *mut u8,
    out_used_emulate: *mut u8,
    out_emulate_plan: *mut DawnEmulateLoadMsaaPlan,
) -> *mut c_void {
    if !out_used_emulate.is_null() {
        *out_used_emulate = 0;
    }
    if encoder.is_null() || input.is_null() {
        return ptr::null_mut();
    }
    #[cfg(feature = "dawn")]
    {
        use wgpu_abi::*;
        let inp = &*input;
        let plan = command_queue::plan_render_pass(inp);

        let mut rp_desc = WGPURenderPassDescriptor {
            next_in_chain: ptr::null_mut(),
            label: WGPUStringView::EMPTY,
            color_attachment_count: 0,
            color_attachments: ptr::null(),
            depth_stencil_attachment: ptr::null(),
            occlusion_query_set: ptr::null_mut(),
            timestamp_writes: ptr::null(),
        };
        let mut render_area = WGPURenderPassRenderAreaRect {
            chain: WGPUChainedStruct {
                next: ptr::null_mut(),
                s_type: WGPUSType_RenderPassRenderAreaRect,
            },
            origin: WGPUOrigin2D {
                x: plan.render_area_x,
                y: plan.render_area_y,
            },
            size: WGPUExtent2D {
                width: plan.render_area_w,
                height: plan.render_area_h,
            },
        };
        if plan.attach_render_area != 0 {
            rp_desc.next_in_chain = &mut render_area.chain;
        }

        let mut partial_rect = WGPURenderPassDescriptorResolveRect {
            chain: WGPUChainedStruct {
                next: ptr::null_mut(),
                s_type: WGPUSType_RenderPassDescriptorResolveRect,
            },
            color_offset_x: plan.partial_color_offset_x,
            color_offset_y: plan.partial_color_offset_y,
            resolve_offset_x: plan.partial_resolve_offset_x,
            resolve_offset_y: plan.partial_resolve_offset_y,
            width: plan.partial_width,
            height: plan.partial_height,
        };
        let mut msaa_rtss = WGPUDawnRenderPassSampleCount {
            chain: WGPUChainedStruct {
                next: ptr::null_mut(),
                s_type: WGPUSType_DawnRenderPassSampleCount,
            },
            sample_count: plan.msaa_rtss_sample_count,
        };

        let mut ts_writes = WGPUPassTimestampWrites::default();
        if plan.timestamps.attach_timestamps != 0 {
            ts_writes.query_set = timestamp_query_set;
            if plan.timestamps.set_beginning_of_pass != 0 {
                ts_writes.beginning_of_pass_write_index = plan.timestamps.beginning_index;
            }
            if !out_wrote_first_pass.is_null() {
                *out_wrote_first_pass = plan.timestamps.new_wrote_first_pass;
            }
            ts_writes.end_of_pass_write_index = plan.timestamps.end_index;
            rp_desc.timestamp_writes = &ts_writes;
        }

        let mut color_att = WGPURenderPassColorAttachment::default();
        let has_color = !color_view.is_null();
        if has_color {
            color_att.view = color_view;
            if !clear_color_4.is_null() {
                color_att.clear_value = WGPUColor {
                    r: *clear_color_4.add(0) as f64,
                    g: *clear_color_4.add(1) as f64,
                    b: *clear_color_4.add(2) as f64,
                    a: *clear_color_4.add(3) as f64,
                };
            }
            color_att.load_op = plan.color_load_op;
            color_att.store_op = plan.color_store_op;

            if !resolve_view.is_null() {
                color_att.resolve_target = resolve_view;
                if plan.emulate_load_store_resolve == 0 && plan.attach_partial_resolve_rect != 0 {
                    partial_rect.chain.next = rp_desc.next_in_chain;
                    rp_desc.next_in_chain = &mut partial_rect.chain;
                }
            } else if plan.is_msaa_to_single_sampled != 0 {
                msaa_rtss.chain.next = rp_desc.next_in_chain;
                rp_desc.next_in_chain = &mut msaa_rtss.chain;
            }
        }

        let mut ds_att = WGPURenderPassDepthStencilAttachment::default();
        if !ds_view.is_null() {
            ds_att.view = ds_view;
            if plan.ds_has_depth != 0 {
                ds_att.depth_clear_value = clear_depth;
                ds_att.depth_load_op = plan.ds_depth_load_op;
                ds_att.depth_store_op = plan.ds_depth_store_op;
            }
            if plan.ds_has_stencil != 0 {
                ds_att.stencil_clear_value = clear_stencil;
                ds_att.stencil_load_op = plan.ds_stencil_load_op;
                ds_att.stencil_store_op = plan.ds_stencil_store_op;
            }
            rp_desc.depth_stencil_attachment = &ds_att;
        }

        if plan.emulate_load_store_resolve != 0 {
            let emu = command_queue::plan_emulate_load_msaa(
                color_att.load_op,
                inp.resolve_load_op,
                inp.render_area_bounds,
                inp.resolve_offset_x,
                inp.resolve_offset_y,
                inp.color_width,
                inp.color_height,
                inp.resolve_width,
                inp.resolve_height,
            );
            color_att.resolve_target = ptr::null_mut();
            color_att.load_op = emu.override_color_load_op;
            color_att.store_op = emu.override_color_store_op;
            if !out_used_emulate.is_null() {
                *out_used_emulate = 1;
            }
            if !out_emulate_plan.is_null() {
                *out_emulate_plan = emu;
            }
        }

        if has_color {
            rp_desc.color_attachment_count = 1;
            rp_desc.color_attachments = &color_att;
        }

        wgpuCommandEncoderBeginRenderPass(encoder, &rp_desc)
    }
    #[cfg(not(feature = "dawn"))]
    {
        let _ = (
            clear_color_4,
            clear_depth,
            clear_stencil,
            color_view,
            resolve_view,
            ds_view,
            timestamp_query_set,
            out_wrote_first_pass,
            out_emulate_plan,
        );
        ptr::null_mut()
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_begin_intermediate_resolve_pass(
    encoder: *mut c_void,
    resolve_view: *mut c_void,
) -> *mut c_void {
    if encoder.is_null() || resolve_view.is_null() {
        return ptr::null_mut();
    }
    #[cfg(feature = "dawn")]
    {
        use wgpu_abi::*;
        let att = WGPURenderPassColorAttachment {
            view: resolve_view,
            load_op: WGPULoadOp_Load,
            store_op: WGPUStoreOp_Store,
            clear_value: WGPUColor::default(),
            ..WGPURenderPassColorAttachment::default()
        };
        let desc = WGPURenderPassDescriptor {
            next_in_chain: ptr::null_mut(),
            label: WGPUStringView::EMPTY,
            color_attachment_count: 1,
            color_attachments: &att,
            depth_stencil_attachment: ptr::null(),
            occlusion_query_set: ptr::null_mut(),
            timestamp_writes: ptr::null(),
        };
        wgpuCommandEncoderBeginRenderPass(encoder, &desc)
    }
    #[cfg(not(feature = "dawn"))]
    {
        ptr::null_mut()
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_begin_compute_pass(
    encoder: *mut c_void,
    timestamp_query_set: *mut c_void,
    supports_cb_timestamps: u8,
    has_timestamp_query_buffer: u8,
    in_out_wrote_first_pass: *mut u8,
) -> *mut c_void {
    if encoder.is_null() {
        return ptr::null_mut();
    }
    #[cfg(feature = "dawn")]
    {
        use wgpu_abi::*;
        let wrote = !in_out_wrote_first_pass.is_null() && *in_out_wrote_first_pass != 0;
        let ts_plan = command_queue::plan_pass_timestamps(
            supports_cb_timestamps != 0,
            has_timestamp_query_buffer != 0,
            wrote,
        );
        let mut ts_writes = WGPUPassTimestampWrites::default();
        let mut desc = WGPUComputePassDescriptor {
            next_in_chain: ptr::null_mut(),
            label: WGPUStringView::EMPTY,
            timestamp_writes: ptr::null(),
        };
        if ts_plan.attach_timestamps != 0 {
            ts_writes.query_set = timestamp_query_set;
            if ts_plan.set_beginning_of_pass != 0 {
                ts_writes.beginning_of_pass_write_index = ts_plan.beginning_index;
            }
            if !in_out_wrote_first_pass.is_null() {
                *in_out_wrote_first_pass = ts_plan.new_wrote_first_pass;
            }
            ts_writes.end_of_pass_write_index = ts_plan.end_index;
            desc.timestamp_writes = &ts_writes;
        }
        wgpuCommandEncoderBeginComputePass(encoder, &desc)
    }
    #[cfg(not(feature = "dawn"))]
    {
        let _ = (timestamp_query_set, supports_cb_timestamps, has_timestamp_query_buffer, in_out_wrote_first_pass);
        ptr::null_mut()
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_dawn_uniform_slot_to_index(slot: u8) -> u32 {
    command_queue::uniform_slot_to_buffer_index(slot)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_dawn_bind_pipeline_needs_dst_copy(
    dst_read_strategy: u8,
    num_frag_tex_samplers: i32,
) -> u8 {
    command_queue::bind_pipeline_needs_immediate_dst_copy(dst_read_strategy, num_frag_tex_samplers)
        as u8
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_sync_uniform_buffers(
    device: *mut c_void,
    render_encoder: *mut c_void,
    group_layout: *mut c_void,
    use_push_constants: u8,
    use_storage_buffers: u8,
    pipeline_uses_storage: u8,
    pipeline_has_combined_uniforms: u8,
    bound_buffers_3: *const *mut c_void,
    bound_offsets_3: *const u32,
    bound_sizes_3: *const u32,
    null_buffer: *mut c_void,
    fallback_tex_view: *mut c_void,
    null_tex_view: *mut c_void,
    cached_single_bg: *mut c_void,
) {
    if device.is_null() || render_encoder.is_null() || bound_buffers_3.is_null()
        || bound_offsets_3.is_null() || bound_sizes_3.is_null()
    {
        return;
    }
    #[cfg(feature = "dawn")]
    {
        use wgpu_abi::*;
        let bufs = [
            *bound_buffers_3.add(0),
            *bound_buffers_3.add(1),
            *bound_buffers_3.add(2),
        ];
        let offsets = [
            *bound_offsets_3.add(0),
            *bound_offsets_3.add(1),
            *bound_offsets_3.add(2),
        ];
        let sizes = [
            *bound_sizes_3.add(0),
            *bound_sizes_3.add(1),
            *bound_sizes_3.add(2),
        ];
        let plan = command_queue::plan_sync_uniform_buffers(
            use_push_constants != 0,
            use_storage_buffers != 0,
            pipeline_uses_storage != 0,
            pipeline_has_combined_uniforms != 0,
            [!bufs[0].is_null(), !bufs[1].is_null(), !bufs[2].is_null()],
            offsets,
            !fallback_tex_view.is_null(),
        );

        let (bg, owns_bg) = if plan.use_single_uniform_fast_path != 0 && !cached_single_bg.is_null() {
            (cached_single_bg, false)
        } else {
            let mut entries = [WGPUBindGroupEntry::default(); 3];
            for i in 0..3 {
                entries[i].binding = plan.binding_indices[i];
                match plan.slot_actions[i] {
                    0 => entries[i].buffer = null_buffer,
                    1 => {
                        entries[i].size = sizes[i] as u64;
                        entries[i].buffer = bufs[i];
                    }
                    2 => entries[i].texture_view = fallback_tex_view,
                    3 => entries[i].texture_view = null_tex_view,
                    _ => {}
                }
            }
            let desc = WGPUBindGroupDescriptor {
                next_in_chain: ptr::null_mut(),
                label: WGPUStringView::EMPTY,
                layout: group_layout,
                entry_count: entries.len(),
                entries: entries.as_ptr(),
            };
            (wgpuDeviceCreateBindGroup(device, &desc), true)
        };

        wgpuRenderPassEncoderSetBindGroup(
            render_encoder,
            0,
            bg,
            plan.num_dynamic_offsets as usize,
            plan.dynamic_offsets.as_ptr(),
        );
        if owns_bg && !bg.is_null() {
            wgpuBindGroupRelease(bg);
        }
    }
    #[cfg(not(feature = "dawn"))]
    {
        let _ = (
            group_layout,
            use_push_constants,
            use_storage_buffers,
            pipeline_uses_storage,
            pipeline_has_combined_uniforms,
            null_buffer,
            fallback_tex_view,
            null_tex_view,
            cached_single_bg,
        );
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_bind_textures_and_samplers(
    device: *mut c_void,
    render_encoder: *mut c_void,
    group_layout: *mut c_void,
    num_cmd_tex_samplers: i32,
    dst_read_strategy: u8,
    is_static_sampler: *const u8,
    samplers: *const *mut c_void,
    tex_views: *const *mut c_void,
    dst_copy_sampler: *mut c_void,
    dst_copy_tex_view: *mut c_void,
) {
    if device.is_null() || render_encoder.is_null() || group_layout.is_null() {
        return;
    }
    #[cfg(feature = "dawn")]
    {
        use wgpu_abi::*;
        let n = num_cmd_tex_samplers.max(0) as usize;
        let static_slice = if is_static_sampler.is_null() || n == 0 {
            &[]
        } else {
            slice::from_raw_parts(is_static_sampler, n)
        };
        let samplers_slice = if samplers.is_null() || n == 0 {
            &[]
        } else {
            slice::from_raw_parts(samplers, n)
        };
        let views_slice = if tex_views.is_null() || n == 0 {
            &[]
        } else {
            slice::from_raw_parts(tex_views, n)
        };
        const STACK_CAP: usize = 16;
        let mut stack_entries = [WGPUBindGroupEntry::default(); STACK_CAP];
        let mut stack_len = 0usize;
        let mut heap_entries: Vec<WGPUBindGroupEntry> = Vec::new();
        let _fast = command_queue::for_each_bind_texture_and_sampler(
            num_cmd_tex_samplers,
            dst_read_strategy,
            static_slice,
            |pe| {
                let mut e = WGPUBindGroupEntry {
                    binding: pe.binding,
                    ..WGPUBindGroupEntry::default()
                };
                match pe.kind {
                    0 => e.sampler = samplers_slice[pe.command_index as usize],
                    1 => e.texture_view = views_slice[pe.command_index as usize],
                    2 => e.sampler = dst_copy_sampler,
                    3 => e.texture_view = dst_copy_tex_view,
                    _ => {}
                }
                if heap_entries.is_empty() && stack_len < STACK_CAP {
                    stack_entries[stack_len] = e;
                    stack_len += 1;
                } else {
                    if heap_entries.is_empty() {
                        heap_entries.reserve(STACK_CAP * 2);
                        heap_entries.extend_from_slice(&stack_entries[..stack_len]);
                    }
                    heap_entries.push(e);
                }
            },
        );
        let entries_slice: &[WGPUBindGroupEntry] = if heap_entries.is_empty() {
            &stack_entries[..stack_len]
        } else {
            &heap_entries
        };
        let desc = WGPUBindGroupDescriptor {
            next_in_chain: ptr::null_mut(),
            label: WGPUStringView::EMPTY,
            layout: group_layout,
            entry_count: entries_slice.len(),
            entries: entries_slice.as_ptr(),
        };
        let bg = wgpuDeviceCreateBindGroup(device, &desc);
        wgpuRenderPassEncoderSetBindGroup(render_encoder, 1, bg, 0, ptr::null());
        if !bg.is_null() {
            wgpuBindGroupRelease(bg);
        }
    }
    #[cfg(not(feature = "dawn"))]
    {
        let _ = (
            num_cmd_tex_samplers,
            dst_read_strategy,
            is_static_sampler,
            samplers,
            tex_views,
            dst_copy_sampler,
            dst_copy_tex_view,
        );
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_bind_compute_dispatch(
    device: *mut c_void,
    compute_encoder: *mut c_void,
    group_layout: *mut c_void,
    bindings: *const SkiaRsDawnComputeBinding,
    count: usize,
) {
    if device.is_null() || compute_encoder.is_null() || group_layout.is_null() {
        return;
    }
    #[cfg(feature = "dawn")]
    {
        use wgpu_abi::*;
        let slice_in = if bindings.is_null() || count == 0 {
            &[]
        } else {
            slice::from_raw_parts(bindings, count)
        };
        const STACK_CAP: usize = 16;
        let mut stack_entries = [WGPUBindGroupEntry::default(); STACK_CAP];
        let mut heap_entries: Vec<WGPUBindGroupEntry> = Vec::new();
        let make_entry = |b: &SkiaRsDawnComputeBinding| {
            let mut e = WGPUBindGroupEntry {
                binding: b.binding,
                ..WGPUBindGroupEntry::default()
            };
            match b.kind {
                0 => {
                    e.buffer = b.handle;
                    e.offset = b.offset;
                    e.size = b.size;
                }
                1 => e.texture_view = b.handle,
                2 => e.sampler = b.handle,
                _ => {}
            }
            e
        };
        let entries_slice: &[WGPUBindGroupEntry] = if slice_in.len() <= STACK_CAP {
            for (idx, b) in slice_in.iter().enumerate() {
                stack_entries[idx] = make_entry(b);
            }
            &stack_entries[..slice_in.len()]
        } else {
            heap_entries.reserve(slice_in.len());
            for b in slice_in {
                heap_entries.push(make_entry(b));
            }
            &heap_entries
        };
        let desc = WGPUBindGroupDescriptor {
            next_in_chain: ptr::null_mut(),
            label: WGPUStringView::EMPTY,
            layout: group_layout,
            entry_count: entries_slice.len(),
            entries: entries_slice.as_ptr(),
        };
        let bg = wgpuDeviceCreateBindGroup(device, &desc);
        wgpuComputePassEncoderSetBindGroup(compute_encoder, 0, bg, 0, ptr::null());
        if !bg.is_null() {
            wgpuBindGroupRelease(bg);
        }
    }
    #[cfg(not(feature = "dawn"))]
    {
        let _ = (bindings, count);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_copy_texture_to_buffer(
    encoder: *mut c_void,
    texture: *mut c_void,
    aspect: u32,
    src_x: u32,
    src_y: u32,
    width: u32,
    height: u32,
    buffer: *mut c_void,
    buffer_offset: u64,
    buffer_row_bytes: u32,
) {
    if encoder.is_null() {
        return;
    }
    #[cfg(feature = "dawn")]
    {
        use wgpu_abi::*;
        let src = WGPUTexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: WGPUOrigin3D {
                x: src_x,
                y: src_y,
                z: 0,
            },
            aspect,
        };
        let dst = WGPUTexelCopyBufferInfo {
            layout: WGPUTexelCopyBufferLayout {
                offset: buffer_offset,
                bytes_per_row: buffer_row_bytes,
                rows_per_image: WGPU_COPY_STRIDE_UNDEFINED,
            },
            buffer,
        };
        let extent = WGPUExtent3D {
            width,
            height,
            depth_or_array_layers: 1,
        };
        wgpuCommandEncoderCopyTextureToBuffer(encoder, &src, &dst, &extent);
    }
    #[cfg(not(feature = "dawn"))]
    {
        let _ = (texture, aspect, src_x, src_y, width, height, buffer, buffer_offset, buffer_row_bytes);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_copy_buffer_to_texture(
    encoder: *mut c_void,
    buffer: *mut c_void,
    texture: *mut c_void,
    copies: *const SkiaRsDawnBufToTexCopy,
    count: usize,
) {
    if encoder.is_null() || copies.is_null() || count == 0 {
        return;
    }
    #[cfg(feature = "dawn")]
    {
        use wgpu_abi::*;
        let slice_in = slice::from_raw_parts(copies, count);
        for c in slice_in {
            let src = WGPUTexelCopyBufferInfo {
                layout: WGPUTexelCopyBufferLayout {
                    offset: c.buffer_offset,
                    bytes_per_row: c.buffer_row_bytes,
                    rows_per_image: WGPU_COPY_STRIDE_UNDEFINED,
                },
                buffer,
            };
            let dst = WGPUTexelCopyTextureInfo {
                texture,
                mip_level: c.mip_level,
                origin: WGPUOrigin3D {
                    x: c.x,
                    y: c.y,
                    z: 0,
                },
                aspect: 0,
            };
            let extent = WGPUExtent3D {
                width: c.width,
                height: c.height,
                depth_or_array_layers: 1,
            };
            wgpuCommandEncoderCopyBufferToTexture(encoder, &src, &dst, &extent);
        }
    }
    #[cfg(not(feature = "dawn"))]
    {
        let _ = (buffer, texture);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_copy_texture_to_texture(
    encoder: *mut c_void,
    src_tex: *mut c_void,
    src_x: u32,
    src_y: u32,
    dst_tex: *mut c_void,
    dst_x: u32,
    dst_y: u32,
    dst_mip_level: u32,
    width: u32,
    height: u32,
) {
    if encoder.is_null() {
        return;
    }
    #[cfg(feature = "dawn")]
    {
        use wgpu_abi::*;
        let src = WGPUTexelCopyTextureInfo {
            texture: src_tex,
            mip_level: 0,
            origin: WGPUOrigin3D {
                x: src_x,
                y: src_y,
                z: 0,
            },
            aspect: 0,
        };
        let dst = WGPUTexelCopyTextureInfo {
            texture: dst_tex,
            mip_level: dst_mip_level,
            origin: WGPUOrigin3D {
                x: dst_x,
                y: dst_y,
                z: 0,
            },
            aspect: 0,
        };
        let extent = WGPUExtent3D {
            width,
            height,
            depth_or_array_layers: 1,
        };
        wgpuCommandEncoderCopyTextureToTexture(encoder, &src, &dst, &extent);
    }
    #[cfg(not(feature = "dawn"))]
    {
        let _ = (src_tex, src_x, src_y, dst_tex, dst_x, dst_y, dst_mip_level, width, height);
    }
}
