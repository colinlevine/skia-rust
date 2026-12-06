//! C++/Rust FFI exports for Phase 4A Module P4.3 (`skia-rs-gpu-vk-shared`)
//! plus shared zero-copy direct `VulkanInterface::fFunctions` dispatch (`vk_abi`).
//!
//! All `unsafe` FFI and raw `PFN_vk*` calls live strictly in `skia-rs-ffi`;
//! logic crate `skia_rs_gpu_vk_shared` remains `#![forbid(unsafe_code)]`.

use core::ffi::{c_char, c_void, CStr};
use core::ptr;
use core::slice;

use skia_rs_gpu_vk_shared::extensions::{self, VulkanExtensionInfo, VulkanExtensions};
use skia_rs_gpu_vk_shared::interface::{self, VkInterfaceExtFlags, VK_PROC_SLOT_COUNT};
use skia_rs_gpu_vk_shared::memory;
use skia_rs_gpu_vk_shared::mutable_texture_state::VulkanMutableTextureState;
use skia_rs_gpu_vk_shared::preferred_features::{
    self, AppFeatureNode, DestructorWarnings, PreferredFeaturesBuildConfig, SavedExtSelections,
    SkiaOwnedFeatureBools, EXT_MEMBER_COUNT, FEATURE_MEMBER_COUNT,
};
use skia_rs_gpu_vk_shared::utils::{
    self, DriverVersion, ResolvedApiVersions, ResolvedYcbcrFlags, DEVICE_LOST_NO_EXT_MSG,
    DEVICE_LOST_UNKNOWN_ERROR_MSG,
};
use skia_rs_gpu_vk_shared::vk_types::{
    BufferUsage, VK_ARM_RASTERIZATION_ORDER_ATTACHMENT_ACCESS_EXT_CSTR,
    VK_ARM_RASTERIZATION_ORDER_ATTACHMENT_ACCESS_EXT_NAME, VK_EXT_LOAD_STORE_OP_NONE_EXT_CSTR,
    VK_EXT_LOAD_STORE_OP_NONE_EXT_NAME, VK_EXT_RASTERIZATION_ORDER_ATTACHMENT_ACCESS_EXT_CSTR,
    VK_EXT_RASTERIZATION_ORDER_ATTACHMENT_ACCESS_EXT_NAME, VK_KHR_LOAD_STORE_OP_NONE_EXT_CSTR,
    VK_KHR_LOAD_STORE_OP_NONE_EXT_NAME,
};
use skia_rs_gpu_vk_shared::vma::{self, VmaAllocationPolicy, VmaAllocatorCreateConfig};

// ============================================================================
// Public C ABI Aliases (prefixed to avoid collisions with Skia/Vulkan C++ names)
// ============================================================================

pub type SkiaRsVkInterfaceExtFlags = VkInterfaceExtFlags;
pub type SkiaRsVkMutableTextureState = VulkanMutableTextureState;
pub type SkiaRsVkDriverVersion = DriverVersion;
pub type SkiaRsVkResolvedApiVersions = ResolvedApiVersions;
pub type SkiaRsVkResolvedYcbcrFlags = ResolvedYcbcrFlags;
pub type SkiaRsVkDestructorWarnings = DestructorWarnings;
pub type SkiaRsVkPreferredFeaturesBuildConfig = PreferredFeaturesBuildConfig;
pub type SkiaRsVkVmaAllocatorCreateConfig = VmaAllocatorCreateConfig;
pub type SkiaRsVkVmaAllocationPolicy = VmaAllocationPolicy;
pub type SkiaRsVkCStr = *const c_char;
pub type SkiaRsVkVoidPtr = *const c_void;
pub type SkiaRsVkMutVoidPtr = *mut c_void;

pub type SkiaRsVkExtEmitCb =
    extern "C" fn(ctx: *mut c_void, name: *const c_char, name_len: usize, spec_version: u32);

pub type SkiaRsVkGetProcCb = unsafe extern "C" fn(
    ctx: *mut c_void,
    name: *const c_char,
    instance: *mut c_void,
    device: *mut c_void,
) -> *const c_void;

pub type SkiaRsVkCheckResultCb = Option<
    unsafe extern "C" fn(
        gpu_ctx: *mut c_void,
        vk_result: i32,
        op_name: *const c_char,
        log_on_err: bool,
    ) -> bool,
>;

/// Lightweight 4-pointer Vulkan device execution context pointing directly at
/// `skgpu::VulkanInterface::fFunctions` (zero-copy, verified by C++ `static_assert`).
#[repr(C)]
#[derive(Copy, Clone)]
pub struct SkiaRsVkDeviceCtx {
    pub fns: *const c_void,
    pub device: *mut c_void,
    pub gpu_ctx: *mut c_void,
    pub check_result_cb: SkiaRsVkCheckResultCb,
}

// ============================================================================
// Internal Raw Vulkan C ABI & Direct Function-Pointer Dispatch (`vk_abi`)
// (Skipped by `gen-ffi-headers`; shared across gpu_vk_shared / ganesh_vk_*)
// ============================================================================

#[allow(dead_code)]
pub(crate) mod vk_abi {
    use core::ffi::{c_char, c_void};
    use core::mem;

    use skia_rs_gpu_vk_shared::interface::VkProcSlot;

    use super::SkiaRsVkDeviceCtx;

    pub const VK_SUCCESS: i32 = 0;
    pub const VK_PIPELINE_COMPILE_REQUIRED: i32 = 1000297000;
    pub const VK_PIPELINE_CREATE_FAIL_ON_PIPELINE_COMPILE_REQUIRED_BIT: u32 = 0x0000_0100;

    // StructureType constants verified from include/third_party/vulkan/vulkan/vulkan_core.h
    pub const VK_STRUCTURE_TYPE_SUBMIT_INFO: u32 = 4;
    pub const VK_STRUCTURE_TYPE_FENCE_CREATE_INFO: u32 = 8;
    pub const VK_STRUCTURE_TYPE_SEMAPHORE_CREATE_INFO: u32 = 9;
    pub const VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO: u32 = 12;
    pub const VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO: u32 = 14;
    pub const VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO: u32 = 15;
    pub const VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO: u32 = 16;
    pub const VK_STRUCTURE_TYPE_PIPELINE_CACHE_CREATE_INFO: u32 = 17;
    pub const VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO: u32 = 18;
    pub const VK_STRUCTURE_TYPE_PIPELINE_VERTEX_INPUT_STATE_CREATE_INFO: u32 = 19;
    pub const VK_STRUCTURE_TYPE_PIPELINE_INPUT_ASSEMBLY_STATE_CREATE_INFO: u32 = 20;
    pub const VK_STRUCTURE_TYPE_PIPELINE_VIEWPORT_STATE_CREATE_INFO: u32 = 22;
    pub const VK_STRUCTURE_TYPE_PIPELINE_RASTERIZATION_STATE_CREATE_INFO: u32 = 23;
    pub const VK_STRUCTURE_TYPE_PIPELINE_MULTISAMPLE_STATE_CREATE_INFO: u32 = 24;
    pub const VK_STRUCTURE_TYPE_PIPELINE_DEPTH_STENCIL_STATE_CREATE_INFO: u32 = 25;
    pub const VK_STRUCTURE_TYPE_PIPELINE_COLOR_BLEND_STATE_CREATE_INFO: u32 = 26;
    pub const VK_STRUCTURE_TYPE_PIPELINE_DYNAMIC_STATE_CREATE_INFO: u32 = 27;
    pub const VK_STRUCTURE_TYPE_GRAPHICS_PIPELINE_CREATE_INFO: u32 = 28;
    pub const VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO: u32 = 30;
    pub const VK_STRUCTURE_TYPE_SAMPLER_CREATE_INFO: u32 = 31;
    pub const VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO: u32 = 32;
    pub const VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO: u32 = 33;
    pub const VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO: u32 = 34;
    pub const VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET: u32 = 35;
    pub const VK_STRUCTURE_TYPE_FRAMEBUFFER_CREATE_INFO: u32 = 37;
    pub const VK_STRUCTURE_TYPE_RENDER_PASS_CREATE_INFO: u32 = 38;
    pub const VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO: u32 = 39;
    pub const VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO: u32 = 40;
    pub const VK_STRUCTURE_TYPE_COMMAND_BUFFER_INHERITANCE_INFO: u32 = 41;
    pub const VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO: u32 = 42;
    pub const VK_STRUCTURE_TYPE_RENDER_PASS_BEGIN_INFO: u32 = 43;
    pub const VK_STRUCTURE_TYPE_BUFFER_MEMORY_BARRIER: u32 = 44;
    pub const VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER: u32 = 45;
    pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_1_FEATURES: u32 = 49;
    pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_3_FEATURES: u32 = 53;
    pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PROPERTIES_2: u32 = 1000059001;
    pub const VK_STRUCTURE_TYPE_PIPELINE_RASTERIZATION_CONSERVATIVE_STATE_CREATE_INFO_EXT: u32 =
        1000101001;
    pub const VK_STRUCTURE_TYPE_PROTECTED_SUBMIT_INFO: u32 = 1000145000;
    pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_BLEND_OPERATION_ADVANCED_FEATURES_EXT: u32 =
        1000148000;
    pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_BLEND_OPERATION_ADVANCED_PROPERTIES_EXT: u32 =
        1000148001;
    pub const VK_STRUCTURE_TYPE_SAMPLER_YCBCR_CONVERSION_INFO: u32 = 1000156001;
    pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SAMPLER_YCBCR_CONVERSION_FEATURES: u32 =
        1000156004;
    pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PIPELINE_CREATION_CACHE_CONTROL_FEATURES: u32 =
        1000297000;
    pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_FAULT_FEATURES_EXT: u32 = 1000341000;
    pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_RGBA10X6_FORMATS_FEATURES_EXT: u32 = 1000344000;
    pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_FRAME_BOUNDARY_FEATURES_EXT: u32 = 1000375000;
    pub const VK_STRUCTURE_TYPE_FRAME_BOUNDARY_EXT: u32 = 1000375001;

    pub const VK_QUEUE_FAMILY_IGNORED: u32 = !0u32;

    #[repr(C)]
    pub struct VkBaseOutStructure {
        pub s_type: u32,
        pub p_next: *mut VkBaseOutStructure,
    }

    #[repr(C)]
    pub struct VkBaseInStructure {
        pub s_type: u32,
        pub p_next: *const VkBaseInStructure,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct VkExtensionProperties {
        pub extension_name: [u8; 256],
        pub spec_version: u32,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct VkOffset2D {
        pub x: i32,
        pub y: i32,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct VkOffset3D {
        pub x: i32,
        pub y: i32,
        pub z: i32,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct VkExtent2D {
        pub width: u32,
        pub height: u32,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct VkExtent3D {
        pub width: u32,
        pub height: u32,
        pub depth: u32,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct VkRect2D {
        pub offset: VkOffset2D,
        pub extent: VkExtent2D,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct VkViewport {
        pub x: f32,
        pub y: f32,
        pub width: f32,
        pub height: f32,
        pub min_depth: f32,
        pub max_depth: f32,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct VkComponentMapping {
        pub r: u32,
        pub g: u32,
        pub b: u32,
        pub a: u32,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct VkImageSubresource {
        pub aspect_mask: u32,
        pub mip_level: u32,
        pub array_layer: u32,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct VkSubresourceLayout {
        pub offset: u64,
        pub size: u64,
        pub row_pitch: u64,
        pub array_pitch: u64,
        pub depth_pitch: u64,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct VkMemoryRequirements {
        pub size: u64,
        pub alignment: u64,
        pub memory_type_bits: u32,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct VkFormatProperties {
        pub linear_tiling_features: u32,
        pub optimal_tiling_features: u32,
        pub buffer_features: u32,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct VkImageFormatProperties {
        pub max_extent: VkExtent3D,
        pub max_mip_levels: u32,
        pub max_array_layers: u32,
        pub sample_counts: u32,
        pub max_resource_size: u64,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct VkImageSubresourceRange {
        pub aspect_mask: u32,
        pub base_mip_level: u32,
        pub level_count: u32,
        pub base_array_layer: u32,
        pub layer_count: u32,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct VkImageSubresourceLayers {
        pub aspect_mask: u32,
        pub mip_level: u32,
        pub base_array_layer: u32,
        pub layer_count: u32,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct VkShaderModuleCreateInfo {
        pub s_type: u32,
        pub p_next: *const c_void,
        pub flags: u32,
        pub code_size: usize,
        pub p_code: *const u32,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct VkPipelineShaderStageCreateInfo {
        pub s_type: u32,
        pub p_next: *const c_void,
        pub flags: u32,
        pub stage: u32,
        pub module: u64,
        pub p_name: *const c_char,
        pub p_specialization_info: *const c_void,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct VkAttachmentDescription {
        pub flags: u32,
        pub format: u32,
        pub samples: u32,
        pub load_op: u32,
        pub store_op: u32,
        pub stencil_load_op: u32,
        pub stencil_store_op: u32,
        pub initial_layout: u32,
        pub final_layout: u32,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct VkAttachmentReference {
        pub attachment: u32,
        pub layout: u32,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct VkSubpassDescription {
        pub flags: u32,
        pub pipeline_bind_point: u32,
        pub input_attachment_count: u32,
        pub p_input_attachments: *const VkAttachmentReference,
        pub color_attachment_count: u32,
        pub p_color_attachments: *const VkAttachmentReference,
        pub p_resolve_attachments: *const VkAttachmentReference,
        pub p_depth_stencil_attachment: *const VkAttachmentReference,
        pub preserve_attachment_count: u32,
        pub p_preserve_attachments: *const u32,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct VkSubpassDependency {
        pub src_subpass: u32,
        pub dst_subpass: u32,
        pub src_stage_mask: u32,
        pub dst_stage_mask: u32,
        pub src_access_mask: u32,
        pub dst_access_mask: u32,
        pub dependency_flags: u32,
    }

    #[repr(C)]
    pub struct VkRenderPassCreateInfo {
        pub s_type: u32,
        pub p_next: *const c_void,
        pub flags: u32,
        pub attachment_count: u32,
        pub p_attachments: *const VkAttachmentDescription,
        pub subpass_count: u32,
        pub p_subpasses: *const VkSubpassDescription,
        pub dependency_count: u32,
        pub p_dependencies: *const VkSubpassDependency,
    }

    #[repr(C)]
    pub struct VkFramebufferCreateInfo {
        pub s_type: u32,
        pub p_next: *const c_void,
        pub flags: u32,
        pub render_pass: u64,
        pub attachment_count: u32,
        pub p_attachments: *const u64,
        pub width: u32,
        pub height: u32,
        pub layers: u32,
    }

    #[repr(C)]
    pub struct VkSamplerYcbcrConversionInfo {
        pub s_type: u32,
        pub p_next: *const c_void,
        pub conversion: u64,
    }

    #[repr(C)]
    pub struct VkSamplerCreateInfo {
        pub s_type: u32,
        pub p_next: *const c_void,
        pub flags: u32,
        pub mag_filter: u32,
        pub min_filter: u32,
        pub mipmap_mode: u32,
        pub address_mode_u: u32,
        pub address_mode_v: u32,
        pub address_mode_w: u32,
        pub mip_lod_bias: f32,
        pub anisotropy_enable: u32,
        pub max_anisotropy: f32,
        pub compare_enable: u32,
        pub compare_op: u32,
        pub min_lod: f32,
        pub max_lod: f32,
        pub border_color: u32,
        pub unnormalized_coordinates: u32,
    }

    #[repr(C)]
    pub struct VkSemaphoreCreateInfo {
        pub s_type: u32,
        pub p_next: *const c_void,
        pub flags: u32,
    }

    #[repr(C)]
    pub struct VkFenceCreateInfo {
        pub s_type: u32,
        pub p_next: *const c_void,
        pub flags: u32,
    }

    #[repr(C)]
    pub struct VkDescriptorPoolSize {
        pub desc_type: u32,
        pub descriptor_count: u32,
    }

    #[repr(C)]
    pub struct VkDescriptorPoolCreateInfo {
        pub s_type: u32,
        pub p_next: *const c_void,
        pub flags: u32,
        pub max_sets: u32,
        pub pool_size_count: u32,
        pub p_pool_sizes: *const VkDescriptorPoolSize,
    }

    #[repr(C)]
    pub struct VkDescriptorSetLayoutBinding {
        pub binding: u32,
        pub descriptor_type: u32,
        pub descriptor_count: u32,
        pub stage_flags: u32,
        pub p_immutable_samplers: *const u64,
    }

    #[repr(C)]
    pub struct VkDescriptorSetLayoutCreateInfo {
        pub s_type: u32,
        pub p_next: *const c_void,
        pub flags: u32,
        pub binding_count: u32,
        pub p_bindings: *const VkDescriptorSetLayoutBinding,
    }

    #[repr(C)]
    pub struct VkDescriptorSetAllocateInfo {
        pub s_type: u32,
        pub p_next: *const c_void,
        pub descriptor_pool: u64,
        pub descriptor_set_count: u32,
        pub p_set_layouts: *const u64,
    }

    #[repr(C)]
    pub struct VkDescriptorBufferInfo {
        pub buffer: u64,
        pub offset: u64,
        pub range: u64,
    }

    #[repr(C)]
    pub struct VkDescriptorImageInfo {
        pub sampler: u64,
        pub image_view: u64,
        pub image_layout: u32,
    }

    #[repr(C)]
    pub struct VkWriteDescriptorSet {
        pub s_type: u32,
        pub p_next: *const c_void,
        pub dst_set: u64,
        pub dst_binding: u32,
        pub dst_array_element: u32,
        pub descriptor_count: u32,
        pub descriptor_type: u32,
        pub p_image_info: *const VkDescriptorImageInfo,
        pub p_buffer_info: *const VkDescriptorBufferInfo,
        pub p_texel_buffer_view: *const u64,
    }

    #[repr(C)]
    pub struct VkBufferCreateInfo {
        pub s_type: u32,
        pub p_next: *const c_void,
        pub flags: u32,
        pub size: u64,
        pub usage: u32,
        pub sharing_mode: u32,
        pub queue_family_index_count: u32,
        pub p_queue_family_indices: *const u32,
    }

    #[repr(C)]
    pub struct VkImageCreateInfo {
        pub s_type: u32,
        pub p_next: *const c_void,
        pub flags: u32,
        pub image_type: u32,
        pub format: u32,
        pub extent: VkExtent3D,
        pub mip_levels: u32,
        pub array_layers: u32,
        pub samples: u32,
        pub tiling: u32,
        pub usage: u32,
        pub sharing_mode: u32,
        pub queue_family_index_count: u32,
        pub p_queue_family_indices: *const u32,
        pub initial_layout: u32,
    }

    #[repr(C)]
    pub struct VkImageViewCreateInfo {
        pub s_type: u32,
        pub p_next: *const c_void,
        pub flags: u32,
        pub image: u64,
        pub view_type: u32,
        pub format: u32,
        pub components: VkComponentMapping,
        pub subresource_range: VkImageSubresourceRange,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct VkBufferMemoryBarrier {
        pub s_type: u32,
        pub p_next: *const c_void,
        pub src_access_mask: u32,
        pub dst_access_mask: u32,
        pub src_queue_family_index: u32,
        pub dst_queue_family_index: u32,
        pub buffer: u64,
        pub offset: u64,
        pub size: u64,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct VkImageMemoryBarrier {
        pub s_type: u32,
        pub p_next: *const c_void,
        pub src_access_mask: u32,
        pub dst_access_mask: u32,
        pub old_layout: u32,
        pub new_layout: u32,
        pub src_queue_family_index: u32,
        pub dst_queue_family_index: u32,
        pub image: u64,
        pub subresource_range: VkImageSubresourceRange,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct VkVertexInputBindingDescription {
        pub binding: u32,
        pub stride: u32,
        pub input_rate: u32,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct VkVertexInputAttributeDescription {
        pub location: u32,
        pub binding: u32,
        pub format: u32,
        pub offset: u32,
    }

    #[repr(C)]
    pub struct VkPipelineVertexInputStateCreateInfo {
        pub s_type: u32,
        pub p_next: *const c_void,
        pub flags: u32,
        pub vertex_binding_description_count: u32,
        pub p_vertex_binding_descriptions: *const VkVertexInputBindingDescription,
        pub vertex_attribute_description_count: u32,
        pub p_vertex_attribute_descriptions: *const VkVertexInputAttributeDescription,
    }

    #[repr(C)]
    pub struct VkPipelineInputAssemblyStateCreateInfo {
        pub s_type: u32,
        pub p_next: *const c_void,
        pub flags: u32,
        pub topology: u32,
        pub primitive_restart_enable: u32,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct VkStencilOpState {
        pub fail_op: u32,
        pub pass_op: u32,
        pub depth_fail_op: u32,
        pub compare_op: u32,
        pub compare_mask: u32,
        pub write_mask: u32,
        pub reference: u32,
    }

    #[repr(C)]
    pub struct VkPipelineDepthStencilStateCreateInfo {
        pub s_type: u32,
        pub p_next: *const c_void,
        pub flags: u32,
        pub depth_test_enable: u32,
        pub depth_write_enable: u32,
        pub depth_compare_op: u32,
        pub depth_bounds_test_enable: u32,
        pub stencil_test_enable: u32,
        pub front: VkStencilOpState,
        pub back: VkStencilOpState,
        pub min_depth_bounds: f32,
        pub max_depth_bounds: f32,
    }

    #[repr(C)]
    pub struct VkPipelineViewportStateCreateInfo {
        pub s_type: u32,
        pub p_next: *const c_void,
        pub flags: u32,
        pub viewport_count: u32,
        pub p_viewports: *const VkViewport,
        pub scissor_count: u32,
        pub p_scissors: *const VkRect2D,
    }

    #[repr(C)]
    pub struct VkPipelineMultisampleStateCreateInfo {
        pub s_type: u32,
        pub p_next: *const c_void,
        pub flags: u32,
        pub rasterization_samples: u32,
        pub sample_shading_enable: u32,
        pub min_sample_shading: f32,
        pub p_sample_mask: *const u32,
        pub alpha_to_coverage_enable: u32,
        pub alpha_to_one_enable: u32,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct VkPipelineColorBlendAttachmentState {
        pub blend_enable: u32,
        pub src_color_blend_factor: u32,
        pub dst_color_blend_factor: u32,
        pub color_blend_op: u32,
        pub src_alpha_blend_factor: u32,
        pub dst_alpha_blend_factor: u32,
        pub alpha_blend_op: u32,
        pub color_write_mask: u32,
    }

    #[repr(C)]
    pub struct VkPipelineColorBlendStateCreateInfo {
        pub s_type: u32,
        pub p_next: *const c_void,
        pub flags: u32,
        pub logic_op_enable: u32,
        pub logic_op: u32,
        pub attachment_count: u32,
        pub p_attachments: *const VkPipelineColorBlendAttachmentState,
        pub blend_constants: [f32; 4],
    }

    #[repr(C)]
    pub struct VkPipelineRasterizationStateCreateInfo {
        pub s_type: u32,
        pub p_next: *const c_void,
        pub flags: u32,
        pub depth_clamp_enable: u32,
        pub rasterizer_discard_enable: u32,
        pub polygon_mode: u32,
        pub cull_mode: u32,
        pub front_face: u32,
        pub depth_bias_enable: u32,
        pub depth_bias_constant_factor: f32,
        pub depth_bias_clamp: f32,
        pub depth_bias_slope_factor: f32,
        pub line_width: f32,
    }

    #[repr(C)]
    pub struct VkPipelineRasterizationConservativeStateCreateInfoEXT {
        pub s_type: u32,
        pub p_next: *const c_void,
        pub flags: u32,
        pub conservative_rasterization_mode: u32,
        pub extra_primitive_overestimation_size: f32,
    }

    #[repr(C)]
    pub struct VkPipelineDynamicStateCreateInfo {
        pub s_type: u32,
        pub p_next: *const c_void,
        pub flags: u32,
        pub dynamic_state_count: u32,
        pub p_dynamic_states: *const u32,
    }

    #[repr(C)]
    pub struct VkGraphicsPipelineCreateInfo {
        pub s_type: u32,
        pub p_next: *const c_void,
        pub flags: u32,
        pub stage_count: u32,
        pub p_stages: *const c_void,
        pub p_vertex_input_state: *const VkPipelineVertexInputStateCreateInfo,
        pub p_input_assembly_state: *const VkPipelineInputAssemblyStateCreateInfo,
        pub p_tessellation_state: *const c_void,
        pub p_viewport_state: *const VkPipelineViewportStateCreateInfo,
        pub p_rasterization_state: *const VkPipelineRasterizationStateCreateInfo,
        pub p_multisample_state: *const VkPipelineMultisampleStateCreateInfo,
        pub p_depth_stencil_state: *const VkPipelineDepthStencilStateCreateInfo,
        pub p_color_blend_state: *const VkPipelineColorBlendStateCreateInfo,
        pub p_dynamic_state: *const VkPipelineDynamicStateCreateInfo,
        pub layout: u64,
        pub render_pass: u64,
        pub subpass: u32,
        pub base_pipeline_handle: u64,
        pub base_pipeline_index: i32,
    }

    #[repr(C)]
    pub struct VkPushConstantRange {
        pub stage_flags: u32,
        pub offset: u32,
        pub size: u32,
    }

    #[repr(C)]
    pub struct VkPipelineLayoutCreateInfo {
        pub s_type: u32,
        pub p_next: *const c_void,
        pub flags: u32,
        pub set_layout_count: u32,
        pub p_set_layouts: *const u64,
        pub push_constant_range_count: u32,
        pub p_push_constant_ranges: *const VkPushConstantRange,
    }

    #[repr(C)]
    pub struct VkPipelineCacheCreateInfo {
        pub s_type: u32,
        pub p_next: *const c_void,
        pub flags: u32,
        pub initial_data_size: usize,
        pub p_initial_data: *const c_void,
    }

    #[repr(C)]
    pub struct VkCommandPoolCreateInfo {
        pub s_type: u32,
        pub p_next: *const c_void,
        pub flags: u32,
        pub queue_family_index: u32,
    }

    #[repr(C)]
    pub struct VkCommandBufferAllocateInfo {
        pub s_type: u32,
        pub p_next: *const c_void,
        pub command_pool: u64,
        pub level: u32,
        pub command_buffer_count: u32,
    }

    #[repr(C)]
    pub struct VkCommandBufferInheritanceInfo {
        pub s_type: u32,
        pub p_next: *const c_void,
        pub render_pass: u64,
        pub subpass: u32,
        pub framebuffer: u64,
        pub occlusion_query_enable: u32,
        pub query_flags: u32,
        pub pipeline_statistics: u32,
    }

    #[repr(C)]
    pub struct VkCommandBufferBeginInfo {
        pub s_type: u32,
        pub p_next: *const c_void,
        pub flags: u32,
        pub p_inheritance_info: *const VkCommandBufferInheritanceInfo,
    }

    #[repr(C)]
    pub struct VkRenderPassBeginInfo {
        pub s_type: u32,
        pub p_next: *const c_void,
        pub render_pass: u64,
        pub framebuffer: u64,
        pub render_area: VkRect2D,
        pub clear_value_count: u32,
        pub p_clear_values: *const c_void,
    }

    #[repr(C)]
    pub struct VkProtectedSubmitInfo {
        pub s_type: u32,
        pub p_next: *const c_void,
        pub protected_submit: u32,
    }

    #[repr(C)]
    pub struct VkFrameBoundaryEXT {
        pub s_type: u32,
        pub p_next: *const c_void,
        pub flags: u32,
        pub frame_id: u64,
        pub image_count: u32,
        pub p_images: *const u64,
        pub buffer_count: u32,
        pub p_buffers: *const u64,
        pub tag_name: u64,
        pub tag_size: usize,
        pub p_tag: *const c_void,
    }

    #[repr(C)]
    pub struct VkSubmitInfo {
        pub s_type: u32,
        pub p_next: *const c_void,
        pub wait_semaphore_count: u32,
        pub p_wait_semaphores: *const u64,
        pub p_wait_dst_stage_mask: *const u32,
        pub command_buffer_count: u32,
        pub p_command_buffers: *const *mut c_void,
        pub signal_semaphore_count: u32,
        pub p_signal_semaphores: *const u64,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub union VkClearValue {
        pub color: [f32; 4],
        pub depth_stencil: VkClearDepthStencilValue,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct VkClearDepthStencilValue {
        pub depth: f32,
        pub stencil: u32,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct VkClearAttachment {
        pub aspect_mask: u32,
        pub color_attachment: u32,
        pub clear_value: VkClearValue,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct VkClearRect {
        pub rect: VkRect2D,
        pub base_array_layer: u32,
        pub layer_count: u32,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct VkBufferCopy {
        pub src_offset: u64,
        pub dst_offset: u64,
        pub size: u64,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct VkBufferImageCopy {
        pub buffer_offset: u64,
        pub buffer_row_length: u32,
        pub buffer_image_height: u32,
        pub image_subresource: VkImageSubresourceLayers,
        pub image_offset: VkOffset3D,
        pub image_extent: VkExtent3D,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct VkImageCopy {
        pub src_subresource: VkImageSubresourceLayers,
        pub src_offset: VkOffset3D,
        pub dst_subresource: VkImageSubresourceLayers,
        pub dst_offset: VkOffset3D,
        pub extent: VkExtent3D,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct VkImageBlit {
        pub src_subresource: VkImageSubresourceLayers,
        pub src_offsets: [VkOffset3D; 2],
        pub dst_subresource: VkImageSubresourceLayers,
        pub dst_offsets: [VkOffset3D; 2],
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct VkImageResolve {
        pub src_subresource: VkImageSubresourceLayers,
        pub src_offset: VkOffset3D,
        pub dst_subresource: VkImageSubresourceLayers,
        pub dst_offset: VkOffset3D,
        pub extent: VkExtent3D,
    }

    #[repr(C)]
    pub struct VkPhysicalDeviceBlendOperationAdvancedPropertiesEXT {
        pub s_type: u32,
        pub p_next: *mut c_void,
        pub advanced_blend_max_color_attachments: u32,
        pub advanced_blend_independent_blend: u32,
        pub advanced_blend_non_premultiplied_src_color: u32,
        pub advanced_blend_non_premultiplied_dst_color: u32,
        pub advanced_blend_correlated_overlap: u32,
        pub advanced_blend_all_operations: u32,
    }

    #[repr(C)]
    pub struct VkPhysicalDeviceBlendOperationAdvancedFeaturesEXT {
        pub s_type: u32,
        pub p_next: *mut c_void,
        pub advanced_blend_coherent_operations: u32,
    }

    /// Reads a raw Vulkan function pointer directly from `skgpu::VulkanInterface::fFunctions`.
    #[inline]
    pub unsafe fn load_fn<F: Copy>(fns: *const c_void, slot: VkProcSlot) -> Option<F> {
        if fns.is_null() {
            return None;
        }
        let table = fns as *const *const c_void;
        let ptr = *table.add(slot.functions_field_index());
        if ptr.is_null() {
            return None;
        }
        Some(mem::transmute_copy::<*const c_void, F>(&ptr))
    }

    /// Invokes `GrVkGpu::checkVkResult` (and optional debug log/assert) only on non-`VK_SUCCESS`.
    #[inline]
    pub unsafe fn check_vk_result(
        ctx: &SkiaRsVkDeviceCtx,
        result: i32,
        op_name: &'static [u8],
        log_on_err: bool,
    ) {
        if result != VK_SUCCESS {
            if let Some(cb) = ctx.check_result_cb {
                cb(ctx.gpu_ctx, result, op_name.as_ptr() as *const c_char, log_on_err);
            }
        }
    }
}

#[inline]
unsafe fn cstr_to_str<'a>(p: *const c_char) -> &'a str {
    if p.is_null() {
        ""
    } else {
        CStr::from_ptr(p).to_str().unwrap_or("")
    }
}

#[inline]
unsafe fn cstr_to_bytes<'a>(p: *const c_char) -> &'a [u8] {
    if p.is_null() {
        &[]
    } else {
        CStr::from_ptr(p).to_bytes()
    }
}

#[inline]
unsafe fn write_bytes_to_buf(bytes: &[u8], out_buf: *mut u8, out_cap: usize) -> usize {
    if !out_buf.is_null() && out_cap > 0 {
        let to_copy = bytes.len().min(out_cap);
        ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, to_copy);
    }
    bytes.len()
}

// ============================================================================
// 1. VulkanExtensions (`src/gpu/vk/VulkanExtensions.cpp`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_vk_extensions_merge(
    existing_names: *const SkiaRsVkCStr,
    existing_versions: *const u32,
    existing_count: usize,
    inst_names: *const SkiaRsVkCStr,
    inst_count: usize,
    dev_names: *const SkiaRsVkCStr,
    dev_count: usize,
    emit_cb: Option<SkiaRsVkExtEmitCb>,
    emit_ctx: *mut c_void,
) {
    let mut existing_entries = Vec::with_capacity(existing_count);
    if existing_count > 0 && !existing_names.is_null() && !existing_versions.is_null() {
        let names = slice::from_raw_parts(existing_names, existing_count);
        let versions = slice::from_raw_parts(existing_versions, existing_count);
        for i in 0..existing_count {
            existing_entries.push(VulkanExtensionInfo::with_version(
                cstr_to_str(names[i]),
                versions[i],
            ));
        }
    }

    let mut table = VulkanExtensions::from_entries(existing_entries);
    let inst_slice: &[*const c_char] = if inst_count > 0 && !inst_names.is_null() {
        slice::from_raw_parts(inst_names, inst_count)
    } else {
        &[]
    };
    let dev_slice: &[*const c_char] = if dev_count > 0 && !dev_names.is_null() {
        slice::from_raw_parts(dev_names, dev_count)
    } else {
        &[]
    };
    table.merge_extension_names(
        inst_slice.iter().map(|&p| cstr_to_str(p)),
        dev_slice.iter().map(|&p| cstr_to_str(p)),
    );

    if let Some(cb) = emit_cb {
        for entry in table.entries() {
            cb(
                emit_ctx,
                entry.name.as_ptr() as *const c_char,
                entry.name.len(),
                entry.spec_version,
            );
        }
    }
}

/// Directly invokes `vkEnumerateInstanceExtensionProperties` and
/// `vkEnumerateDeviceExtensionProperties` via `get_proc_cb` and updates `versions_io`.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_vk_extensions_query_spec_versions(
    get_proc_cb: Option<SkiaRsVkGetProcCb>,
    get_proc_ctx: *mut c_void,
    instance: *mut c_void,
    phys_device: *mut c_void,
    sorted_names: *const SkiaRsVkCStr,
    versions_io: *mut u32,
    count: usize,
) {
    let Some(get_proc) = get_proc_cb else {
        return;
    };
    if instance.is_null() {
        return;
    }

    type PfnEnumInst = unsafe extern "system" fn(
        *const c_char,
        *mut u32,
        *mut vk_abi::VkExtensionProperties,
    ) -> i32;
    type PfnEnumDev = unsafe extern "system" fn(
        *mut c_void,
        *const c_char,
        *mut u32,
        *mut vk_abi::VkExtensionProperties,
    ) -> i32;

    let sorted_bytes: Vec<&[u8]> = if count > 0 && !sorted_names.is_null() {
        slice::from_raw_parts(sorted_names, count)
            .iter()
            .map(|&p| cstr_to_bytes(p))
            .collect()
    } else {
        Vec::new()
    };
    let versions_out: &mut [u32] = if count > 0 && !versions_io.is_null() {
        slice::from_raw_parts_mut(versions_io, count)
    } else {
        &mut []
    };

    let apply_props = |props: &[vk_abi::VkExtensionProperties], versions: &mut [u32]| {
        if props.is_empty() || sorted_bytes.is_empty() {
            return;
        }
        for prop in props {
            let len = prop.extension_name.iter().position(|&b| b == 0).unwrap_or(256);
            if let Some(idx) = extensions::find_sorted_extension(&sorted_bytes, &prop.extension_name[..len]) {
                versions[idx] = prop.spec_version;
            }
        }
    };

    let raw_inst_fn = get_proc(
        get_proc_ctx,
        b"vkEnumerateInstanceExtensionProperties\0".as_ptr() as *const c_char,
        ptr::null_mut(),
        ptr::null_mut(),
    );
    if raw_inst_fn.is_null() {
        return;
    }
    let enum_inst: PfnEnumInst = core::mem::transmute(raw_inst_fn);
    let mut ext_count = 0u32;
    if enum_inst(ptr::null(), &mut ext_count, ptr::null_mut()) != vk_abi::VK_SUCCESS {
        return;
    }
    let mut props = vec![
        vk_abi::VkExtensionProperties {
            extension_name: [0u8; 256],
            spec_version: 0,
        };
        ext_count as usize
    ];
    if enum_inst(ptr::null(), &mut ext_count, props.as_mut_ptr()) != vk_abi::VK_SUCCESS {
        return;
    }
    apply_props(&props[..ext_count as usize], versions_out);

    if phys_device.is_null() {
        return;
    }
    let raw_dev_fn = get_proc(
        get_proc_ctx,
        b"vkEnumerateDeviceExtensionProperties\0".as_ptr() as *const c_char,
        instance,
        ptr::null_mut(),
    );
    if raw_dev_fn.is_null() {
        return;
    }
    let enum_dev: PfnEnumDev = core::mem::transmute(raw_dev_fn);
    ext_count = 0;
    if enum_dev(phys_device, ptr::null(), &mut ext_count, ptr::null_mut()) != vk_abi::VK_SUCCESS {
        return;
    }
    props.resize(
        ext_count as usize,
        vk_abi::VkExtensionProperties {
            extension_name: [0u8; 256],
            spec_version: 0,
        },
    );
    if enum_dev(phys_device, ptr::null(), &mut ext_count, props.as_mut_ptr()) != vk_abi::VK_SUCCESS {
        return;
    }
    apply_props(&props[..ext_count as usize], versions_out);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_vk_extensions_has_extension(
    sorted_names: *const SkiaRsVkCStr,
    sorted_versions: *const u32,
    count: usize,
    ext_name: *const c_char,
    min_version: u32,
) -> bool {
    if count == 0 || sorted_names.is_null() || sorted_versions.is_null() || ext_name.is_null() {
        return false;
    }
    let name_ptrs = slice::from_raw_parts(sorted_names, count);
    let versions = slice::from_raw_parts(sorted_versions, count);
    let entries: Vec<(&[u8], u32)> = name_ptrs
        .iter()
        .zip(versions.iter())
        .map(|(&p, &v)| (cstr_to_bytes(p), v))
        .collect();
    extensions::has_sorted_extension(&entries, cstr_to_bytes(ext_name), min_version)
}

// ============================================================================
// 2. VulkanInterface (`src/gpu/vk/VulkanInterface.cpp`)
// ============================================================================

/// Populates `skgpu::VulkanInterface::fFunctions` directly in-place via `get_proc_cb`.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_vk_interface_init(
    get_proc_cb: Option<SkiaRsVkGetProcCb>,
    get_proc_ctx: *mut c_void,
    instance: *mut c_void,
    device: *mut c_void,
    instance_version: u32,
    physical_device_version: u32,
    ext_flags: *const SkiaRsVkInterfaceExtFlags,
    is_android: bool,
    out_fns: *mut SkiaRsVkVoidPtr,
    out_fns_count: usize,
) {
    let Some(get_proc) = get_proc_cb else {
        return;
    };
    if out_fns.is_null() {
        return;
    }
    let flags = if ext_flags.is_null() {
        VkInterfaceExtFlags::default()
    } else {
        *ext_flags
    };
    let plan = interface::build_proc_load_plan(
        instance_version,
        physical_device_version,
        flags,
        is_android,
    );
    let table = slice::from_raw_parts_mut(out_fns, out_fns_count);
    for req in plan {
        let idx = req.slot.functions_field_index();
        if idx < table.len() {
            let req_inst = if req.scope as u8 == 1 { instance } else { ptr::null_mut() };
            let req_dev = if req.scope as u8 == 2 { device } else { ptr::null_mut() };
            table[idx] = get_proc(
                get_proc_ctx,
                req.name_cstr.as_ptr() as *const c_char,
                req_inst,
                req_dev,
            );
        }
    }
}

/// Validates `skgpu::VulkanInterface::fFunctions` directly in-place.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_vk_interface_validate_fns(
    instance_version: u32,
    physical_device_version: u32,
    ext_flags: *const SkiaRsVkInterfaceExtFlags,
    is_android: bool,
    fns: *const SkiaRsVkVoidPtr,
    fns_count: usize,
    out_missing_slot: *mut i32,
) -> bool {
    let flags = if ext_flags.is_null() {
        VkInterfaceExtFlags::default()
    } else {
        *ext_flags
    };
    let mut slots = [false; VK_PROC_SLOT_COUNT];
    if !fns.is_null() {
        let table = slice::from_raw_parts(fns, fns_count);
        for slot in 0..VK_PROC_SLOT_COUNT {
            let idx = interface::slot_to_functions_index(slot);
            if idx < table.len() {
                slots[slot] = !table[idx].is_null();
            }
        }
    }
    match interface::validate_interface(
        instance_version,
        physical_device_version,
        flags,
        is_android,
        &slots,
    ) {
        Ok(()) => {
            if !out_missing_slot.is_null() {
                *out_missing_slot = -1;
            }
            true
        }
        Err(slot) => {
            if !out_missing_slot.is_null() {
                *out_missing_slot = slot as i32;
            }
            false
        }
    }
}

// ============================================================================
// 3. VulkanMemory (`src/gpu/vk/VulkanMemory.cpp`)
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_vk_memory_alloc_buffer_flags(
    usage: u32,
    is_protected: bool,
    should_persistently_map_cpu_to_gpu: bool,
) -> u32 {
    let usage = BufferUsage::from_u32(usage).unwrap_or(BufferUsage::GpuOnly);
    memory::alloc_buffer_memory_flags(usage, is_protected, should_persistently_map_cpu_to_gpu)
}

#[no_mangle]
pub extern "C" fn skia_rs_vk_memory_alloc_image_flags(
    is_protected: bool,
    force_dedicated_memory: bool,
    use_lazy_allocation: bool,
) -> u32 {
    memory::alloc_image_memory_flags(is_protected, force_dedicated_memory, use_lazy_allocation)
}

#[no_mangle]
pub extern "C" fn skia_rs_vk_memory_is_mappable(alloc_flags: u32) -> bool {
    memory::is_alloc_mappable(alloc_flags)
}

#[no_mangle]
pub extern "C" fn skia_rs_vk_memory_is_noncoherent(alloc_flags: u32) -> bool {
    memory::is_alloc_noncoherent(alloc_flags)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_vk_memory_non_coherent_range(
    alloc_offset: u64,
    alloc_size: u64,
    alloc_flags: u32,
    offset: u64,
    size: u64,
    alignment: u64,
    out_offset: *mut u64,
    out_size: *mut u64,
) {
    let range = memory::compute_non_coherent_mapped_memory_range(
        alloc_offset,
        alloc_size,
        alloc_flags,
        offset,
        size,
        alignment,
    );
    if !out_offset.is_null() {
        *out_offset = range.offset;
    }
    if !out_size.is_null() {
        *out_size = range.size;
    }
}

// ============================================================================
// 4. VulkanMutableTextureState (`src/gpu/vk/VulkanMutableTextureState.cpp`)
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_vk_mutable_texture_state_init(
    image_layout: i32,
    queue_family_index: u32,
) -> SkiaRsVkMutableTextureState {
    VulkanMutableTextureState::new(image_layout, queue_family_index)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_vk_mutable_texture_state_get_layout(
    state: *const SkiaRsVkMutableTextureState,
) -> i32 {
    if state.is_null() { 0 } else { (*state).image_layout() }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_vk_mutable_texture_state_set_layout(
    state: *mut SkiaRsVkMutableTextureState,
    layout: i32,
) {
    if !state.is_null() {
        (*state).set_image_layout(layout);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_vk_mutable_texture_state_get_queue_family(
    state: *const SkiaRsVkMutableTextureState,
) -> u32 {
    if state.is_null() { 0 } else { (*state).queue_family_index() }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_vk_mutable_texture_state_set_queue_family(
    state: *mut SkiaRsVkMutableTextureState,
    queue_family_index: u32,
) {
    if !state.is_null() {
        (*state).set_queue_family_index(queue_family_index);
    }
}

// ============================================================================
// 5. VulkanUtilsPriv (`src/gpu/vk/VulkanUtilsPriv.cpp`)
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_vk_parse_driver_version(
    driver_id: u32,
    driver_version: u32,
) -> SkiaRsVkDriverVersion {
    utils::parse_vulkan_driver_version(driver_id, driver_version)
}

#[no_mangle]
pub extern "C" fn skia_rs_vk_resolve_make_interface_versions(
    raw_instance_version: u32,
    raw_phys_dev_version: u32,
    max_api_version: u32,
) -> SkiaRsVkResolvedApiVersions {
    utils::resolve_make_interface_versions(
        raw_instance_version,
        raw_phys_dev_version,
        max_api_version,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_vk_resolve_ycbcr_conversion_flags(
    format: u32,
    x_chroma_offset: u32,
    y_chroma_offset: u32,
    chroma_filter: u32,
    force_explicit_reconstruction: u32,
    format_features: u32,
) -> SkiaRsVkResolvedYcbcrFlags {
    utils::resolve_ycbcr_conversion_flags(
        format,
        x_chroma_offset,
        y_chroma_offset,
        chroma_filter,
        force_explicit_reconstruction,
        format_features,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_vk_ycbcr_required_sampler_filter(
    chroma_filter: u32,
    sampler_filter_must_match_chroma_filter: bool,
    supports_linear_filter: bool,
    out_filter: *mut u32,
) -> bool {
    match utils::ycbcr_required_sampler_filter(
        chroma_filter,
        sampler_filter_must_match_chroma_filter,
        supports_linear_filter,
    ) {
        Some(f) => {
            if !out_filter.is_null() {
                *out_filter = f;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_vk_ahb_ycbcr_chroma_filter(format_features: u32) -> u32 {
    utils::ahb_ycbcr_chroma_filter(format_features)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_vk_ahb_select_memory_type(
    memory_type_bits: u32,
    memory_type_property_flags: *const u32,
    memory_type_count: usize,
    out_type_index: *mut u32,
) -> bool {
    let props = if !memory_type_property_flags.is_null() && memory_type_count > 0 {
        slice::from_raw_parts(memory_type_property_flags, memory_type_count)
    } else {
        &[]
    };
    match utils::select_ahb_memory_type_index(memory_type_bits, props) {
        Some(idx) => {
            if !out_type_index.is_null() {
                *out_type_index = idx;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_vk_device_lost_message(
    kind: u32,
    vk_result: i32,
    out_buf: *mut u8,
    out_cap: usize,
) -> usize {
    match kind {
        0 => write_bytes_to_buf(DEVICE_LOST_UNKNOWN_ERROR_MSG.as_bytes(), out_buf, out_cap),
        1 => write_bytes_to_buf(DEVICE_LOST_NO_EXT_MSG.as_bytes(), out_buf, out_cap),
        2 => {
            let msg = utils::format_device_fault_count_error(vk_result);
            write_bytes_to_buf(msg.as_bytes(), out_buf, out_cap)
        }
        3 => {
            let msg = utils::format_device_fault_info_error(vk_result);
            write_bytes_to_buf(msg.as_bytes(), out_buf, out_cap)
        }
        _ => 0,
    }
}

// ============================================================================
// 6. VulkanPreferredFeatures (`src/gpu/vk/VulkanPreferredFeatures.cpp`)
// ============================================================================

#[repr(C)]
pub struct SkiaRsVkSavedExtSelections {
    pub rasterization_order_ext: *const c_char,
    pub driver_properties_ext: bool,
    pub create_renderpass2_ext: bool,
    pub load_store_op_none_ext: *const c_char,
    pub conservative_rasterization_ext: bool,
    pub external_memory_ahardware_buffer_ext: bool,
    pub pipeline_library_ext: bool,
    pub copy_commands2_ext: bool,
    pub format_feature_flags2_ext: bool,
    pub depth_stencil_resolve_ext: bool,
    pub queue_family_foreign_ext: bool,
}

#[inline]
unsafe fn vk_struct_bools_mut(node: *mut vk_abi::VkBaseOutStructure) -> *mut u32 {
    node.add(1) as *mut u32
}

#[inline]
unsafe fn vk_struct_bools_const(node: *const vk_abi::VkBaseOutStructure) -> *const u32 {
    node.add(1) as *const u32
}

#[no_mangle]
pub extern "C" fn skia_rs_vk_preferred_features_is_valid_api_version(api_version: u32) -> bool {
    preferred_features::is_valid_api_version(api_version)
}

#[no_mangle]
pub extern "C" fn skia_rs_vk_preferred_features_check_destructor(
    has_added_inst: bool,
    has_added_query: bool,
    has_added_enable: bool,
) -> SkiaRsVkDestructorWarnings {
    preferred_features::check_destructor_warnings(has_added_inst, has_added_query, has_added_enable)
}

/// Directly inspects `VkExtensionProperties[]` and `app_features->pNext`, sets member
/// `sType` fields, writes selected extension C-strings, and chains members onto `app_features->pNext`.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_vk_preferred_features_apply_query(
    api_version: u32,
    device_extensions: *const c_void,
    device_extension_count: usize,
    app_features: *mut c_void,
    members: *const SkiaRsVkMutVoidPtr,
    cfg: *const SkiaRsVkPreferredFeaturesBuildConfig,
    out_ext_cstrs: *mut SkiaRsVkCStr,
) {
    if app_features.is_null() || members.is_null() {
        return;
    }
    let build_cfg = if cfg.is_null() {
        PreferredFeaturesBuildConfig::default()
    } else {
        *cfg
    };

    let ext_props = if device_extension_count > 0 && !device_extensions.is_null() {
        slice::from_raw_parts(
            device_extensions as *const vk_abi::VkExtensionProperties,
            device_extension_count,
        )
    } else {
        &[]
    };
    let avail_names = ext_props.iter().map(|e| {
        let len = e.extension_name.iter().position(|&b| b == 0).unwrap_or(256);
        core::str::from_utf8(&e.extension_name[..len]).unwrap_or("")
    });

    let app_head = app_features as *mut vk_abi::VkBaseOutStructure;
    let mut existing_stypes = Vec::new();
    let mut cur = (*app_head).p_next;
    while !cur.is_null() {
        existing_stypes.push((*cur).s_type);
        cur = (*cur).p_next;
    }

    let plan = preferred_features::plan_features_to_query(
        api_version,
        avail_names,
        &existing_stypes,
        build_cfg,
    );

    let member_ptrs = slice::from_raw_parts(
        members as *const *mut vk_abi::VkBaseOutStructure,
        FEATURE_MEMBER_COUNT,
    );
    for i in 0..FEATURE_MEMBER_COUNT {
        if plan.set_stypes[i] != 0 {
            (*member_ptrs[i]).s_type = plan.set_stypes[i];
        }
    }

    if !out_ext_cstrs.is_null() {
        let out_exts = slice::from_raw_parts_mut(out_ext_cstrs, EXT_MEMBER_COUNT);
        for i in 0..EXT_MEMBER_COUNT {
            out_exts[i] = match plan.set_ext_cstrs[i] {
                Some(cstr) => cstr.as_ptr() as *const c_char,
                None => ptr::null(),
            };
        }
    }

    // Prepend each chained member right after app_head (identical to Skia's AddToPNextChain).
    for i in 0..FEATURE_MEMBER_COUNT {
        if plan.chain_to_query[i] {
            let node = member_ptrs[i];
            (*node).p_next = (*app_head).p_next;
            (*app_head).p_next = node;
        }
    }
}

unsafe fn match_saved_raster_ext(p: *const c_char) -> Option<&'static [u8]> {
    if p.is_null() {
        return None;
    }
    match cstr_to_str(p) {
        VK_ARM_RASTERIZATION_ORDER_ATTACHMENT_ACCESS_EXT_NAME => {
            Some(VK_ARM_RASTERIZATION_ORDER_ATTACHMENT_ACCESS_EXT_CSTR)
        }
        VK_EXT_RASTERIZATION_ORDER_ATTACHMENT_ACCESS_EXT_NAME => {
            Some(VK_EXT_RASTERIZATION_ORDER_ATTACHMENT_ACCESS_EXT_CSTR)
        }
        _ => None,
    }
}

unsafe fn match_saved_load_store_ext(p: *const c_char) -> Option<&'static [u8]> {
    if p.is_null() {
        return None;
    }
    match cstr_to_str(p) {
        VK_KHR_LOAD_STORE_OP_NONE_EXT_NAME => Some(VK_KHR_LOAD_STORE_OP_NONE_EXT_CSTR),
        VK_EXT_LOAD_STORE_OP_NONE_EXT_NAME => Some(VK_EXT_LOAD_STORE_OP_NONE_EXT_CSTR),
        _ => None,
    }
}

/// Directly reads & mutates the 22 Skia-owned feature structs and rebuilds `app_features->pNext`
/// in-place, returning newly enabled extension C-strings in `out_ext_cstrs`.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_vk_preferred_features_apply_enable(
    api_version: u32,
    saved_exts: *const SkiaRsVkSavedExtSelections,
    existing_app_exts: *const SkiaRsVkCStr,
    existing_app_ext_count: usize,
    app_features: *mut c_void,
    members: *const SkiaRsVkMutVoidPtr,
    is_android: bool,
    out_ext_cstrs: *mut SkiaRsVkCStr,
    out_ext_cap: usize,
    out_ext_count: *mut usize,
) {
    if saved_exts.is_null() || app_features.is_null() || members.is_null() {
        return;
    }

    let member_ptrs = slice::from_raw_parts(
        members as *const *mut vk_abi::VkBaseOutStructure,
        FEATURE_MEMBER_COUNT,
    );
    let mut member_stypes = [0u32; FEATURE_MEMBER_COUNT];
    for i in 0..FEATURE_MEMBER_COUNT {
        member_stypes[i] = (*member_ptrs[i]).s_type;
    }

    let ffi_saved = &*saved_exts;
    let saved = SavedExtSelections {
        rasterization_order_ext: match_saved_raster_ext(ffi_saved.rasterization_order_ext),
        driver_properties_ext: ffi_saved.driver_properties_ext,
        create_renderpass2_ext: ffi_saved.create_renderpass2_ext,
        load_store_op_none_ext: match_saved_load_store_ext(ffi_saved.load_store_op_none_ext),
        conservative_rasterization_ext: ffi_saved.conservative_rasterization_ext,
        external_memory_ahardware_buffer_ext: ffi_saved.external_memory_ahardware_buffer_ext,
        pipeline_library_ext: ffi_saved.pipeline_library_ext,
        copy_commands2_ext: ffi_saved.copy_commands2_ext,
        format_feature_flags2_ext: ffi_saved.format_feature_flags2_ext,
        depth_stencil_resolve_ext: ffi_saved.depth_stencil_resolve_ext,
        queue_family_foreign_ext: ffi_saved.queue_family_foreign_ext,
    };

    let app_ext_ptrs = if existing_app_ext_count > 0 && !existing_app_exts.is_null() {
        slice::from_raw_parts(existing_app_exts, existing_app_ext_count)
    } else {
        &[]
    };

    let app_head = app_features as *mut vk_abi::VkBaseOutStructure;
    let mut raw_nodes: Vec<*mut vk_abi::VkBaseOutStructure> = Vec::new();
    let mut rust_nodes: Vec<AppFeatureNode<'_>> = Vec::new();
    let mut cur = (*app_head).p_next;
    while !cur.is_null() {
        let stype = (*cur).s_type;
        let bool_count = preferred_features::stype_bool_count(stype);
        let is_skia_owned = cur == member_ptrs[0]
            || cur == member_ptrs[1]
            || cur == member_ptrs[2]
            || cur == member_ptrs[3]
            || cur == member_ptrs[7]
            || cur == member_ptrs[19];
        let bools = if bool_count > 0 {
            slice::from_raw_parts(vk_struct_bools_const(cur), bool_count)
        } else {
            &[]
        };
        raw_nodes.push(cur);
        rust_nodes.push(AppFeatureNode {
            stype,
            is_skia_owned_vulkan_struct: is_skia_owned,
            bools,
        });
        cur = (*cur).p_next;
    }

    let mut skia_bools = SkiaOwnedFeatureBools::default();
    skia_bools
        .vulkan11
        .copy_from_slice(slice::from_raw_parts(vk_struct_bools_const(member_ptrs[0]), 12));
    skia_bools
        .vulkan12
        .copy_from_slice(slice::from_raw_parts(vk_struct_bools_const(member_ptrs[1]), 47));
    skia_bools
        .vulkan13
        .copy_from_slice(slice::from_raw_parts(vk_struct_bools_const(member_ptrs[2]), 15));
    skia_bools
        .vulkan14
        .copy_from_slice(slice::from_raw_parts(vk_struct_bools_const(member_ptrs[3]), 21));
    skia_bools
        .rasterization_order
        .copy_from_slice(slice::from_raw_parts(vk_struct_bools_const(member_ptrs[4]), 3));
    skia_bools
        .extended_dynamic_state2
        .copy_from_slice(slice::from_raw_parts(vk_struct_bools_const(member_ptrs[7]), 3));
    skia_bools
        .subgroup_size_control
        .copy_from_slice(slice::from_raw_parts(vk_struct_bools_const(member_ptrs[19]), 2));

    let plan = preferred_features::plan_features_to_enable(
        api_version,
        &member_stypes,
        &saved,
        app_ext_ptrs.iter().map(|&p| cstr_to_str(p)),
        &rust_nodes,
        &mut skia_bools,
        is_android,
    );

    slice::from_raw_parts_mut(vk_struct_bools_mut(member_ptrs[0]), 12)
        .copy_from_slice(&skia_bools.vulkan11);
    slice::from_raw_parts_mut(vk_struct_bools_mut(member_ptrs[1]), 47)
        .copy_from_slice(&skia_bools.vulkan12);
    slice::from_raw_parts_mut(vk_struct_bools_mut(member_ptrs[2]), 15)
        .copy_from_slice(&skia_bools.vulkan13);
    slice::from_raw_parts_mut(vk_struct_bools_mut(member_ptrs[3]), 21)
        .copy_from_slice(&skia_bools.vulkan14);
    slice::from_raw_parts_mut(vk_struct_bools_mut(member_ptrs[4]), 3)
        .copy_from_slice(&skia_bools.rasterization_order);
    slice::from_raw_parts_mut(vk_struct_bools_mut(member_ptrs[7]), 3)
        .copy_from_slice(&skia_bools.extended_dynamic_state2);
    slice::from_raw_parts_mut(vk_struct_bools_mut(member_ptrs[19]), 2)
        .copy_from_slice(&skia_bools.subgroup_size_control);

    if !out_ext_count.is_null() {
        *out_ext_count = plan.extensions_to_append.len();
    }
    if !out_ext_cstrs.is_null() && out_ext_cap > 0 {
        let n = plan.extensions_to_append.len().min(out_ext_cap);
        let dst = slice::from_raw_parts_mut(out_ext_cstrs, n);
        for (slot, cstr) in dst.iter_mut().zip(plan.extensions_to_append.iter()) {
            *slot = cstr.as_ptr() as *const c_char;
        }
    }

    // Rebuild app_features.pNext chain in-place.
    let mut new_head: *mut vk_abi::VkBaseOutStructure = ptr::null_mut();
    let mut chain_end: *mut *mut vk_abi::VkBaseOutStructure = &mut new_head;
    for (i, &node) in raw_nodes.iter().enumerate() {
        if i < plan.node_actions.len() && plan.node_actions[i].keep_in_chain {
            if plan.node_actions[i].force_enable_field0 {
                *vk_struct_bools_mut(node) = 1; // VK_TRUE
            }
            *chain_end = node;
            chain_end = &mut (*node).p_next;
        }
    }
    for i in 0..FEATURE_MEMBER_COUNT {
        if plan.append_skia_members[i] {
            let node = member_ptrs[i];
            *chain_end = node;
            chain_end = &mut (*node).p_next;
        }
    }
    *chain_end = ptr::null_mut();
    (*app_head).p_next = new_head;
}

// ============================================================================
// 7. VulkanAMDMemoryAllocator (`src/gpu/vk/vulkanmemoryallocator/VulkanAMDMemoryAllocator.cpp`)
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_vk_vma_allocator_create_config(
    thread_safe: bool,
) -> SkiaRsVkVmaAllocatorCreateConfig {
    vma::compute_allocator_create_config(thread_safe)
}

#[no_mangle]
pub extern "C" fn skia_rs_vk_vma_image_alloc_policy(
    allocation_property_flags: u32,
) -> SkiaRsVkVmaAllocationPolicy {
    vma::compute_image_allocation_policy(allocation_property_flags)
}

#[no_mangle]
pub extern "C" fn skia_rs_vk_vma_buffer_alloc_policy(
    usage: u32,
    allocation_property_flags: u32,
) -> SkiaRsVkVmaAllocationPolicy {
    let usage = BufferUsage::from_u32(usage).unwrap_or(BufferUsage::GpuOnly);
    vma::compute_buffer_allocation_policy(usage, allocation_property_flags)
}

#[no_mangle]
pub extern "C" fn skia_rs_vk_vma_vulkan_alloc_flags(vk_mem_property_flags: u32) -> u32 {
    vma::compute_vulkan_alloc_flags(vk_mem_property_flags)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_vk_vma_total_allocated_and_used(
    heap_block_bytes: *const u64,
    heap_allocation_bytes: *const u64,
    heap_count: usize,
    out_total_alloc: *mut u64,
    out_total_used: *mut u64,
) {
    let (blocks, allocs) =
        if heap_count > 0 && !heap_block_bytes.is_null() && !heap_allocation_bytes.is_null() {
            (
                slice::from_raw_parts(heap_block_bytes, heap_count),
                slice::from_raw_parts(heap_allocation_bytes, heap_count),
            )
        } else {
            (&[][..], &[][..])
        };
    let (total_alloc, total_used) = vma::compute_total_allocated_and_used_memory(blocks, allocs);
    if !out_total_alloc.is_null() {
        *out_total_alloc = total_alloc;
    }
    if !out_total_used.is_null() {
        *out_total_used = total_used;
    }
}
