//! Safe Rust implementation of `src/gpu/vk/VulkanPreferredFeatures.cpp` (~2,032 lines).
//!
//! Performs all Vulkan extension detection, API-version promotion rules (1.1–1.4),
//! feature-query planning, extension enabling, feature struct aggregation (`DUP_INTO`),
//! mutual-exclusion pruning, and `pNext` chain restructuring in 100% safe Rust.

use crate::vk_types::{
    VK_ANDROID_EXTERNAL_MEMORY_AHB_EXT_CSTR, VK_ANDROID_EXTERNAL_MEMORY_AHB_EXT_NAME,
    VK_API_VERSION_1_1, VK_API_VERSION_1_2, VK_API_VERSION_1_3, VK_API_VERSION_1_4,
    VK_ARM_RASTERIZATION_ORDER_ATTACHMENT_ACCESS_EXT_CSTR,
    VK_ARM_RASTERIZATION_ORDER_ATTACHMENT_ACCESS_EXT_NAME,
    VK_EXT_BLEND_OPERATION_ADVANCED_EXT_CSTR, VK_EXT_BLEND_OPERATION_ADVANCED_EXT_NAME,
    VK_EXT_CONSERVATIVE_RASTERIZATION_EXT_CSTR, VK_EXT_CONSERVATIVE_RASTERIZATION_EXT_NAME,
    VK_EXT_DESCRIPTOR_INDEXING_EXT_NAME, VK_EXT_EXTENDED_DYNAMIC_STATE_2_EXT_CSTR,
    VK_EXT_EXTENDED_DYNAMIC_STATE_2_EXT_NAME, VK_EXT_EXTENDED_DYNAMIC_STATE_EXT_CSTR,
    VK_EXT_EXTENDED_DYNAMIC_STATE_EXT_NAME, VK_EXT_FRAME_BOUNDARY_EXT_CSTR,
    VK_EXT_FRAME_BOUNDARY_EXT_NAME, VK_EXT_GRAPHICS_PIPELINE_LIBRARY_EXT_CSTR,
    VK_EXT_GRAPHICS_PIPELINE_LIBRARY_EXT_NAME, VK_EXT_HOST_IMAGE_COPY_EXT_CSTR,
    VK_EXT_HOST_IMAGE_COPY_EXT_NAME, VK_EXT_LOAD_STORE_OP_NONE_EXT_CSTR,
    VK_EXT_LOAD_STORE_OP_NONE_EXT_NAME, VK_EXT_MULTISAMPLED_RENDER_TO_SINGLE_SAMPLED_EXT_CSTR,
    VK_EXT_MULTISAMPLED_RENDER_TO_SINGLE_SAMPLED_EXT_NAME,
    VK_EXT_PIPELINE_CREATION_CACHE_CONTROL_EXT_CSTR,
    VK_EXT_PIPELINE_CREATION_CACHE_CONTROL_EXT_NAME, VK_EXT_PIPELINE_PROTECTED_ACCESS_EXT_CSTR,
    VK_EXT_PIPELINE_PROTECTED_ACCESS_EXT_NAME, VK_EXT_QUEUE_FAMILY_FOREIGN_EXT_CSTR,
    VK_EXT_QUEUE_FAMILY_FOREIGN_EXT_NAME, VK_EXT_RASTERIZATION_ORDER_ATTACHMENT_ACCESS_EXT_CSTR,
    VK_EXT_RASTERIZATION_ORDER_ATTACHMENT_ACCESS_EXT_NAME, VK_EXT_RGBA10X6_FORMATS_EXT_CSTR,
    VK_EXT_RGBA10X6_FORMATS_EXT_NAME, VK_EXT_SAMPLER_FILTER_MINMAX_EXT_NAME,
    VK_EXT_SHADER_VIEWPORT_INDEX_LAYER_EXT_NAME, VK_EXT_SUBGROUP_SIZE_CONTROL_EXT_CSTR,
    VK_EXT_SUBGROUP_SIZE_CONTROL_EXT_NAME, VK_EXT_VERTEX_INPUT_DYNAMIC_STATE_EXT_CSTR,
    VK_EXT_VERTEX_INPUT_DYNAMIC_STATE_EXT_NAME, VK_FALSE, VK_KHR_COPY_COMMANDS_2_EXT_CSTR,
    VK_KHR_COPY_COMMANDS_2_EXT_NAME, VK_KHR_CREATE_RENDERPASS_2_EXT_CSTR,
    VK_KHR_CREATE_RENDERPASS_2_EXT_NAME, VK_KHR_DEPTH_STENCIL_RESOLVE_EXT_CSTR,
    VK_KHR_DEPTH_STENCIL_RESOLVE_EXT_NAME, VK_KHR_DRAW_INDIRECT_COUNT_EXT_NAME,
    VK_KHR_DRIVER_PROPERTIES_EXT_CSTR, VK_KHR_DRIVER_PROPERTIES_EXT_NAME,
    VK_KHR_DYNAMIC_RENDERING_EXT_CSTR, VK_KHR_DYNAMIC_RENDERING_EXT_NAME,
    VK_KHR_DYNAMIC_RENDERING_LOCAL_READ_EXT_CSTR, VK_KHR_DYNAMIC_RENDERING_LOCAL_READ_EXT_NAME,
    VK_KHR_FORMAT_FEATURE_FLAGS_2_EXT_CSTR, VK_KHR_FORMAT_FEATURE_FLAGS_2_EXT_NAME,
    VK_KHR_LOAD_STORE_OP_NONE_EXT_CSTR, VK_KHR_LOAD_STORE_OP_NONE_EXT_NAME,
    VK_KHR_PIPELINE_LIBRARY_EXT_CSTR, VK_KHR_PIPELINE_LIBRARY_EXT_NAME,
    VK_KHR_PUSH_DESCRIPTOR_EXT_NAME, VK_KHR_SAMPLER_MIRROR_CLAMP_TO_EDGE_EXT_NAME,
    VK_KHR_SHADER_DRAW_PARAMETERS_EXT_NAME, VK_KHR_SHADER_MAXIMAL_RECONVERGENCE_EXT_CSTR,
    VK_KHR_SHADER_MAXIMAL_RECONVERGENCE_EXT_NAME, VK_KHR_SYNCHRONIZATION_2_EXT_CSTR,
    VK_KHR_SYNCHRONIZATION_2_EXT_NAME,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_16BIT_STORAGE_FEATURES,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_8BIT_STORAGE_FEATURES,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_BLEND_OPERATION_ADVANCED_FEATURES_EXT,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_BUFFER_DEVICE_ADDRESS_FEATURES,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_DESCRIPTOR_INDEXING_FEATURES,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_DYNAMIC_RENDERING_FEATURES,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_DYNAMIC_RENDERING_LOCAL_READ_FEATURES,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_EXTENDED_DYNAMIC_STATE_2_FEATURES_EXT,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_EXTENDED_DYNAMIC_STATE_FEATURES_EXT,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_FRAME_BOUNDARY_FEATURES_EXT,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_GLOBAL_PRIORITY_QUERY_FEATURES,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_GRAPHICS_PIPELINE_LIBRARY_FEATURES_EXT,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_HOST_IMAGE_COPY_FEATURES,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_HOST_QUERY_RESET_FEATURES,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_IMAGELESS_FRAMEBUFFER_FEATURES,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_IMAGE_ROBUSTNESS_FEATURES,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_INDEX_TYPE_UINT8_FEATURES,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_INLINE_UNIFORM_BLOCK_FEATURES,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_LINE_RASTERIZATION_FEATURES,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_MAINTENANCE_4_FEATURES,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_MAINTENANCE_5_FEATURES,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_MAINTENANCE_6_FEATURES,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_MULTISAMPLED_RENDER_TO_SINGLE_SAMPLED_FEATURES_EXT,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_MULTIVIEW_FEATURES,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PIPELINE_CREATION_CACHE_CONTROL_FEATURES,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PIPELINE_PROTECTED_ACCESS_FEATURES,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PIPELINE_ROBUSTNESS_FEATURES,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PRIVATE_DATA_FEATURES,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PROTECTED_MEMORY_FEATURES,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_RASTERIZATION_ORDER_ATTACHMENT_ACCESS_FEATURES_ARM,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_RASTERIZATION_ORDER_ATTACHMENT_ACCESS_FEATURES_EXT,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_RGBA10X6_FORMATS_FEATURES_EXT,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SAMPLER_YCBCR_CONVERSION_FEATURES,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SCALAR_BLOCK_LAYOUT_FEATURES,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SEPARATE_DEPTH_STENCIL_LAYOUTS_FEATURES,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_ATOMIC_INT64_FEATURES,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_DEMOTE_TO_HELPER_INVOCATION_FEATURES,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_DRAW_PARAMETERS_FEATURES,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_EXPECT_ASSUME_FEATURES,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_FLOAT16_INT8_FEATURES,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_FLOAT_CONTROLS_2_FEATURES,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_INTEGER_DOT_PRODUCT_FEATURES,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_MAXIMAL_RECONVERGENCE_FEATURES_KHR,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_SUBGROUP_EXTENDED_TYPES_FEATURES,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_SUBGROUP_ROTATE_FEATURES,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_TERMINATE_INVOCATION_FEATURES,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SUBGROUP_SIZE_CONTROL_FEATURES,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SYNCHRONIZATION_2_FEATURES,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_TEXTURE_COMPRESSION_ASTC_HDR_FEATURES,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_TIMELINE_SEMAPHORE_FEATURES,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_UNIFORM_BUFFER_STANDARD_LAYOUT_FEATURES,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VARIABLE_POINTERS_FEATURES,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VERTEX_ATTRIBUTE_DIVISOR_FEATURES,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VERTEX_INPUT_DYNAMIC_STATE_FEATURES_EXT,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_1_FEATURES,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_2_FEATURES,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_3_FEATURES,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_4_FEATURES,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_MEMORY_MODEL_FEATURES,
    VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_ZERO_INITIALIZE_WORKGROUP_MEMORY_FEATURES, VK_TRUE,
};

/// Number of `VkPhysicalDevice*Features` member structs stored in `VulkanPreferredFeatures`.
pub const FEATURE_MEMBER_COUNT: usize = 22;

/// Number of `const char* f*Extension` member pointers in `VulkanPreferredFeatures`
/// (including the 2 Android-only slots).
pub const EXT_MEMBER_COUNT: usize = 11;

/// Indices of the 22 `VkPhysicalDevice*Features` member structs on `VulkanPreferredFeatures`,
/// matching the exact chaining order of both `addFeaturesToQuery` and `addFeaturesToEnable`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub enum FeatureMemberSlot {
    Vulkan11 = 0,
    Vulkan12 = 1,
    Vulkan13 = 2,
    Vulkan14 = 3,
    RasterizationOrderAttachmentAccess = 4,
    BlendOperationAdvanced = 5,
    ExtendedDynamicState = 6,
    ExtendedDynamicState2 = 7,
    VertexInputDynamicState = 8,
    GraphicsPipelineLibrary = 9,
    SamplerYcbcrConversion = 10,
    RGBA10x6Formats = 11,
    Synchronization2 = 12,
    DynamicRendering = 13,
    DynamicRenderingLocalRead = 14,
    MultisampledRenderToSingleSampled = 15,
    HostImageCopy = 16,
    PipelineCreationCacheControl = 17,
    PipelineProtectedAccess = 18,
    SubgroupSizeControl = 19,
    ShaderMaximalReconvergence = 20,
    FrameBoundary = 21,
}

/// Indices of the `const char* f*Extension` member pointers on `VulkanPreferredFeatures`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub enum ExtMemberSlot {
    RasterizationOrderAttachmentAccess = 0,
    DriverProperties = 1,
    CreateRenderpass2 = 2,
    LoadStoreOpNone = 3,
    ConservativeRasterization = 4,
    ExternalMemoryAHardwareBuffer = 5,
    PipelineLibrary = 6,
    CopyCommands2 = 7,
    FormatFeatureFlags2 = 8,
    DepthStencilResolve = 9,
    QueueFamilyForeign = 10,
}

/// Compile-time preprocessor flags controlling `VulkanPreferredFeatures` behavior.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[repr(C)]
pub struct PreferredFeaturesBuildConfig {
    pub is_android: bool,
    pub disable_graphics_pipeline_library: bool,
    pub disable_host_image_copy: bool,
}

/// Destructor warning flags matching `VulkanPreferredFeatures::~VulkanPreferredFeatures`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[repr(C)]
pub struct DestructorWarnings {
    pub warn_no_query: bool,
    pub warn_no_enable: bool,
}

/// Checks whether `VulkanPreferredFeatures::init` received a valid API version
/// (`VK_API_VERSION_1_1 <= api_version <= VK_API_VERSION_1_4`).
#[inline]
pub const fn is_valid_api_version(api_version: u32) -> bool {
    api_version >= VK_API_VERSION_1_1 && api_version <= VK_API_VERSION_1_4
}

/// Computes destructor warnings, matching `VulkanPreferredFeatures::~VulkanPreferredFeatures`.
#[inline]
pub const fn check_destructor_warnings(
    has_added_to_instance_extensions: bool,
    has_added_features_to_query: bool,
    has_added_features_to_enable: bool,
) -> DestructorWarnings {
    DestructorWarnings {
        warn_no_query: has_added_to_instance_extensions && !has_added_features_to_query,
        warn_no_enable: has_added_to_instance_extensions && !has_added_features_to_enable,
    }
}

/// Returns the number of `VkBool32` fields immediately following `{ sType, pNext }`
/// for every Vulkan feature struct inspected by `VulkanPreferredFeatures::addFeaturesToEnable`,
/// or `0` if the `sType` is unknown / passed through unmodified.
#[inline]
pub const fn stype_bool_count(stype: u32) -> usize {
    match stype {
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_1_FEATURES => 12,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_2_FEATURES => 47,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_3_FEATURES => 15,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_4_FEATURES => 21,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_RASTERIZATION_ORDER_ATTACHMENT_ACCESS_FEATURES_EXT => 3,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_BLEND_OPERATION_ADVANCED_FEATURES_EXT => 1,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_EXTENDED_DYNAMIC_STATE_FEATURES_EXT => 1,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_EXTENDED_DYNAMIC_STATE_2_FEATURES_EXT => 3,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VERTEX_INPUT_DYNAMIC_STATE_FEATURES_EXT => 1,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_GRAPHICS_PIPELINE_LIBRARY_FEATURES_EXT => 1,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SAMPLER_YCBCR_CONVERSION_FEATURES => 1,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_RGBA10X6_FORMATS_FEATURES_EXT => 1,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SYNCHRONIZATION_2_FEATURES => 1,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_DYNAMIC_RENDERING_FEATURES => 1,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_DYNAMIC_RENDERING_LOCAL_READ_FEATURES => 1,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_MULTISAMPLED_RENDER_TO_SINGLE_SAMPLED_FEATURES_EXT => 1,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_HOST_IMAGE_COPY_FEATURES => 1,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PIPELINE_CREATION_CACHE_CONTROL_FEATURES => 1,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PIPELINE_PROTECTED_ACCESS_FEATURES => 1,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SUBGROUP_SIZE_CONTROL_FEATURES => 2,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_MAXIMAL_RECONVERGENCE_FEATURES_KHR => 1,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_FRAME_BOUNDARY_FEATURES_EXT => 1,
        // Promoted to Vulkan 1.1
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_16BIT_STORAGE_FEATURES => 4,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_MULTIVIEW_FEATURES => 3,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VARIABLE_POINTERS_FEATURES => 2,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PROTECTED_MEMORY_FEATURES => 1,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_DRAW_PARAMETERS_FEATURES => 1,
        // Promoted to Vulkan 1.2
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_8BIT_STORAGE_FEATURES => 3,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_ATOMIC_INT64_FEATURES => 2,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_FLOAT16_INT8_FEATURES => 2,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_DESCRIPTOR_INDEXING_FEATURES => 20,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SCALAR_BLOCK_LAYOUT_FEATURES => 1,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_IMAGELESS_FRAMEBUFFER_FEATURES => 1,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_UNIFORM_BUFFER_STANDARD_LAYOUT_FEATURES => 1,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_SUBGROUP_EXTENDED_TYPES_FEATURES => 1,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SEPARATE_DEPTH_STENCIL_LAYOUTS_FEATURES => 1,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_HOST_QUERY_RESET_FEATURES => 1,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_TIMELINE_SEMAPHORE_FEATURES => 1,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_BUFFER_DEVICE_ADDRESS_FEATURES => 3,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_MEMORY_MODEL_FEATURES => 3,
        // Promoted to Vulkan 1.3
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_IMAGE_ROBUSTNESS_FEATURES => 1,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_INLINE_UNIFORM_BLOCK_FEATURES => 2,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_MAINTENANCE_4_FEATURES => 1,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PRIVATE_DATA_FEATURES => 1,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_DEMOTE_TO_HELPER_INVOCATION_FEATURES => 1,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_INTEGER_DOT_PRODUCT_FEATURES => 1,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_TERMINATE_INVOCATION_FEATURES => 1,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_TEXTURE_COMPRESSION_ASTC_HDR_FEATURES => 1,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_ZERO_INITIALIZE_WORKGROUP_MEMORY_FEATURES => 1,
        // Promoted to Vulkan 1.4
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_GLOBAL_PRIORITY_QUERY_FEATURES => 1,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_SUBGROUP_ROTATE_FEATURES => 2,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_FLOAT_CONTROLS_2_FEATURES => 1,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_EXPECT_ASSUME_FEATURES => 1,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_LINE_RASTERIZATION_FEATURES => 6,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VERTEX_ATTRIBUTE_DIVISOR_FEATURES => 2,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_INDEX_TYPE_UINT8_FEATURES => 1,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_MAINTENANCE_5_FEATURES => 1,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_MAINTENANCE_6_FEATURES => 1,
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PIPELINE_ROBUSTNESS_FEATURES => 1,
        _ => 0,
    }
}

/// Bitfield of all device extensions recognized by `VulkanPreferredFeatures`.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct DeviceExtensions {
    pub rasterization_order_attachment_access_arm: bool,
    pub rasterization_order_attachment_access_ext: bool,
    pub blend_operation_advanced_ext: bool,
    pub extended_dynamic_state_ext: bool,
    pub extended_dynamic_state2_ext: bool,
    pub vertex_input_dynamic_state_ext: bool,
    pub graphics_pipeline_library_ext: bool,
    pub rgba10x6_formats_ext: bool,
    pub synchronization2_khr: bool,
    pub dynamic_rendering_khr: bool,
    pub dynamic_rendering_local_read_khr: bool,
    pub multisampled_render_to_single_sampled_ext: bool,
    pub host_image_copy_ext: bool,
    pub pipeline_creation_cache_control_ext: bool,
    pub pipeline_protected_access_ext: bool,
    pub subgroup_size_control_ext: bool,
    pub shader_maximal_reconvergence_khr: bool,
    pub driver_properties_khr: bool,
    pub create_renderpass2_khr: bool,
    pub load_store_op_none_ext: bool,
    pub load_store_op_none_khr: bool,
    pub conservative_rasterization_ext: bool,
    pub external_memory_ahardware_buffer_ext: bool,
    pub pipeline_library_khr: bool,
    pub copy_commands2_khr: bool,
    pub format_feature_flags2_khr: bool,
    pub depth_stencil_resolve_khr: bool,
    pub queue_family_foreign_ext: bool,
    // Featureless extensions promoted to core
    pub shader_draw_parameters_khr: bool,
    pub draw_indirect_count_khr: bool,
    pub sampler_mirror_clamp_to_edge_khr: bool,
    pub descriptor_indexing_ext: bool,
    pub sampler_filter_minmax_ext: bool,
    pub shader_viewport_index_layer_ext: bool,
    pub push_descriptor_khr: bool,
    pub frame_boundary_ext: bool,
}

impl DeviceExtensions {
    /// Marks the corresponding flag if `name` is a recognized Vulkan device extension.
    pub fn mark(&mut self, name: &str, is_android: bool) {
        match name {
            VK_ARM_RASTERIZATION_ORDER_ATTACHMENT_ACCESS_EXT_NAME => {
                self.rasterization_order_attachment_access_arm = true;
            }
            VK_EXT_RASTERIZATION_ORDER_ATTACHMENT_ACCESS_EXT_NAME => {
                self.rasterization_order_attachment_access_ext = true;
            }
            VK_EXT_BLEND_OPERATION_ADVANCED_EXT_NAME => {
                self.blend_operation_advanced_ext = true;
            }
            VK_EXT_EXTENDED_DYNAMIC_STATE_EXT_NAME => {
                self.extended_dynamic_state_ext = true;
            }
            VK_EXT_EXTENDED_DYNAMIC_STATE_2_EXT_NAME => {
                self.extended_dynamic_state2_ext = true;
            }
            VK_EXT_VERTEX_INPUT_DYNAMIC_STATE_EXT_NAME => {
                self.vertex_input_dynamic_state_ext = true;
            }
            VK_EXT_GRAPHICS_PIPELINE_LIBRARY_EXT_NAME => {
                self.graphics_pipeline_library_ext = true;
            }
            VK_EXT_RGBA10X6_FORMATS_EXT_NAME => {
                self.rgba10x6_formats_ext = true;
            }
            VK_KHR_SYNCHRONIZATION_2_EXT_NAME => {
                self.synchronization2_khr = true;
            }
            VK_KHR_DYNAMIC_RENDERING_EXT_NAME => {
                self.dynamic_rendering_khr = true;
            }
            VK_KHR_DYNAMIC_RENDERING_LOCAL_READ_EXT_NAME => {
                self.dynamic_rendering_local_read_khr = true;
            }
            VK_EXT_MULTISAMPLED_RENDER_TO_SINGLE_SAMPLED_EXT_NAME => {
                self.multisampled_render_to_single_sampled_ext = true;
            }
            VK_EXT_HOST_IMAGE_COPY_EXT_NAME => {
                self.host_image_copy_ext = true;
            }
            VK_EXT_PIPELINE_CREATION_CACHE_CONTROL_EXT_NAME => {
                self.pipeline_creation_cache_control_ext = true;
            }
            VK_EXT_PIPELINE_PROTECTED_ACCESS_EXT_NAME => {
                self.pipeline_protected_access_ext = true;
            }
            VK_EXT_SUBGROUP_SIZE_CONTROL_EXT_NAME => {
                self.subgroup_size_control_ext = true;
            }
            VK_KHR_SHADER_MAXIMAL_RECONVERGENCE_EXT_NAME => {
                self.shader_maximal_reconvergence_khr = true;
            }
            VK_KHR_DRIVER_PROPERTIES_EXT_NAME => {
                self.driver_properties_khr = true;
            }
            VK_KHR_CREATE_RENDERPASS_2_EXT_NAME => {
                self.create_renderpass2_khr = true;
            }
            VK_EXT_LOAD_STORE_OP_NONE_EXT_NAME => {
                self.load_store_op_none_ext = true;
            }
            VK_KHR_LOAD_STORE_OP_NONE_EXT_NAME => {
                self.load_store_op_none_khr = true;
            }
            VK_EXT_CONSERVATIVE_RASTERIZATION_EXT_NAME => {
                self.conservative_rasterization_ext = true;
            }
            VK_ANDROID_EXTERNAL_MEMORY_AHB_EXT_NAME if is_android => {
                self.external_memory_ahardware_buffer_ext = true;
            }
            VK_KHR_PIPELINE_LIBRARY_EXT_NAME => {
                self.pipeline_library_khr = true;
            }
            VK_KHR_COPY_COMMANDS_2_EXT_NAME => {
                self.copy_commands2_khr = true;
            }
            VK_KHR_FORMAT_FEATURE_FLAGS_2_EXT_NAME => {
                self.format_feature_flags2_khr = true;
            }
            VK_KHR_DEPTH_STENCIL_RESOLVE_EXT_NAME => {
                self.depth_stencil_resolve_khr = true;
            }
            VK_EXT_QUEUE_FAMILY_FOREIGN_EXT_NAME if is_android => {
                self.queue_family_foreign_ext = true;
            }
            VK_KHR_SHADER_DRAW_PARAMETERS_EXT_NAME => {
                self.shader_draw_parameters_khr = true;
            }
            VK_KHR_DRAW_INDIRECT_COUNT_EXT_NAME => {
                self.draw_indirect_count_khr = true;
            }
            VK_KHR_SAMPLER_MIRROR_CLAMP_TO_EDGE_EXT_NAME => {
                self.sampler_mirror_clamp_to_edge_khr = true;
            }
            VK_EXT_DESCRIPTOR_INDEXING_EXT_NAME => {
                self.descriptor_indexing_ext = true;
            }
            VK_EXT_SAMPLER_FILTER_MINMAX_EXT_NAME => {
                self.sampler_filter_minmax_ext = true;
            }
            VK_EXT_SHADER_VIEWPORT_INDEX_LAYER_EXT_NAME => {
                self.shader_viewport_index_layer_ext = true;
            }
            VK_KHR_PUSH_DESCRIPTOR_EXT_NAME => {
                self.push_descriptor_khr = true;
            }
            VK_EXT_FRAME_BOUNDARY_EXT_NAME => {
                self.frame_boundary_ext = true;
            }
            _ => {}
        }
    }

    pub fn from_names<'a>(names: impl IntoIterator<Item = &'a str>, is_android: bool) -> Self {
        let mut exts = Self::default();
        for name in names {
            exts.mark(name, is_android);
        }
        exts
    }
}

/// Complete output of `plan_features_to_query`, telling the C++ bridge exact `sType`s
/// to write, exact static extension strings to record, and exact member structs to prepend
/// to `appFeatures.pNext`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueryFeaturesPlan {
    /// Non-zero `VkStructureType` to set on each of the 22 member structs (0 = leave untouched).
    pub set_stypes: [u32; FEATURE_MEMBER_COUNT],
    /// Static NUL-terminated extension name to assign to each `f*Extension` slot (`None` = leave untouched).
    pub set_ext_cstrs: [Option<&'static [u8]>; EXT_MEMBER_COUNT],
    /// Whether each of the 22 member structs should be prepended via `AddToPNextChain(&appFeatures, &member)`
    /// in ascending slot order `0..FEATURE_MEMBER_COUNT`.
    pub chain_to_query: [bool; FEATURE_MEMBER_COUNT],
}

fn compute_features_to_query(
    api_version: u32,
    exts: &DeviceExtensions,
    existing_app_stypes: &[u32],
) -> [bool; FEATURE_MEMBER_COUNT] {
    let mut to_query = [true; FEATURE_MEMBER_COUNT];
    use FeatureMemberSlot as S;

    if api_version >= VK_API_VERSION_1_4 {
        to_query[S::DynamicRenderingLocalRead as usize] = false;
        to_query[S::HostImageCopy as usize] = false;
        to_query[S::PipelineProtectedAccess as usize] = false;
    } else {
        to_query[S::Vulkan14 as usize] = false;
        to_query[S::DynamicRenderingLocalRead as usize] = exts.dynamic_rendering_local_read_khr;
        to_query[S::HostImageCopy as usize] = exts.host_image_copy_ext;
        to_query[S::PipelineProtectedAccess as usize] = exts.pipeline_protected_access_ext;
    }

    if api_version >= VK_API_VERSION_1_3 {
        to_query[S::Synchronization2 as usize] = false;
        to_query[S::DynamicRendering as usize] = false;
        to_query[S::PipelineCreationCacheControl as usize] = false;
        to_query[S::SubgroupSizeControl as usize] = false;
        to_query[S::ExtendedDynamicState as usize] = false;
        to_query[S::ExtendedDynamicState2 as usize] = false;
    } else {
        to_query[S::Vulkan13 as usize] = false;
        to_query[S::Synchronization2 as usize] = exts.synchronization2_khr;
        to_query[S::DynamicRendering as usize] = exts.dynamic_rendering_khr;
        to_query[S::PipelineCreationCacheControl as usize] =
            exts.pipeline_creation_cache_control_ext;
        to_query[S::SubgroupSizeControl as usize] = exts.subgroup_size_control_ext;
        to_query[S::ExtendedDynamicState as usize] = exts.extended_dynamic_state_ext;
        to_query[S::ExtendedDynamicState2 as usize] = exts.extended_dynamic_state2_ext;
    }

    if api_version >= VK_API_VERSION_1_2 {
        to_query[S::SamplerYcbcrConversion as usize] = false;
    } else {
        to_query[S::Vulkan12 as usize] = false;
        to_query[S::Vulkan11 as usize] = false;
        to_query[S::SamplerYcbcrConversion as usize] = true;
    }

    to_query[S::RasterizationOrderAttachmentAccess as usize] =
        exts.rasterization_order_attachment_access_arm
            || exts.rasterization_order_attachment_access_ext;
    to_query[S::BlendOperationAdvanced as usize] = exts.blend_operation_advanced_ext;
    to_query[S::VertexInputDynamicState as usize] = exts.vertex_input_dynamic_state_ext;
    to_query[S::GraphicsPipelineLibrary as usize] = exts.graphics_pipeline_library_ext;
    to_query[S::RGBA10x6Formats as usize] = exts.rgba10x6_formats_ext;
    to_query[S::MultisampledRenderToSingleSampled as usize] =
        exts.multisampled_render_to_single_sampled_ext;
    to_query[S::ShaderMaximalReconvergence as usize] = exts.shader_maximal_reconvergence_khr;
    to_query[S::FrameBoundary as usize] = exts.frame_boundary_ext;

    for &stype in existing_app_stypes {
        match stype {
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_1_FEATURES => {
                to_query[S::Vulkan11 as usize] = false;
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_2_FEATURES => {
                to_query[S::Vulkan12 as usize] = false;
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_3_FEATURES => {
                to_query[S::Vulkan13 as usize] = false;
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_4_FEATURES => {
                to_query[S::Vulkan14 as usize] = false;
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_RASTERIZATION_ORDER_ATTACHMENT_ACCESS_FEATURES_EXT => {
                to_query[S::RasterizationOrderAttachmentAccess as usize] = false;
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_BLEND_OPERATION_ADVANCED_FEATURES_EXT => {
                to_query[S::BlendOperationAdvanced as usize] = false;
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_EXTENDED_DYNAMIC_STATE_FEATURES_EXT => {
                to_query[S::ExtendedDynamicState as usize] = false;
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_EXTENDED_DYNAMIC_STATE_2_FEATURES_EXT => {
                to_query[S::ExtendedDynamicState2 as usize] = false;
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VERTEX_INPUT_DYNAMIC_STATE_FEATURES_EXT => {
                to_query[S::VertexInputDynamicState as usize] = false;
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_GRAPHICS_PIPELINE_LIBRARY_FEATURES_EXT => {
                to_query[S::GraphicsPipelineLibrary as usize] = false;
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SAMPLER_YCBCR_CONVERSION_FEATURES => {
                to_query[S::SamplerYcbcrConversion as usize] = false;
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_RGBA10X6_FORMATS_FEATURES_EXT => {
                to_query[S::RGBA10x6Formats as usize] = false;
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SYNCHRONIZATION_2_FEATURES => {
                to_query[S::Synchronization2 as usize] = false;
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_DYNAMIC_RENDERING_FEATURES => {
                to_query[S::DynamicRendering as usize] = false;
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_DYNAMIC_RENDERING_LOCAL_READ_FEATURES => {
                to_query[S::DynamicRenderingLocalRead as usize] = false;
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_MULTISAMPLED_RENDER_TO_SINGLE_SAMPLED_FEATURES_EXT => {
                to_query[S::MultisampledRenderToSingleSampled as usize] = false;
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_HOST_IMAGE_COPY_FEATURES => {
                to_query[S::HostImageCopy as usize] = false;
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PIPELINE_CREATION_CACHE_CONTROL_FEATURES => {
                to_query[S::PipelineCreationCacheControl as usize] = false;
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PIPELINE_PROTECTED_ACCESS_FEATURES => {
                to_query[S::PipelineProtectedAccess as usize] = false;
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SUBGROUP_SIZE_CONTROL_FEATURES => {
                to_query[S::SubgroupSizeControl as usize] = false;
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_MAXIMAL_RECONVERGENCE_FEATURES_KHR => {
                to_query[S::ShaderMaximalReconvergence as usize] = false;
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_FRAME_BOUNDARY_FEATURES_EXT => {
                to_query[S::FrameBoundary as usize] = false;
            }
            _ => {}
        }
    }

    to_query
}

/// Computes the complete query plan for `VulkanPreferredFeatures::addFeaturesToQuery`.
pub fn plan_features_to_query<'a>(
    api_version: u32,
    available_device_extensions: impl IntoIterator<Item = &'a str>,
    existing_app_stypes: &[u32],
    cfg: PreferredFeaturesBuildConfig,
) -> QueryFeaturesPlan {
    let mut exts = DeviceExtensions::from_names(available_device_extensions, cfg.is_android);

    // Match upstream Skia's temporary extension masking in addFeaturesToQuery().
    if cfg.disable_graphics_pipeline_library {
        exts.pipeline_library_khr = false;
        exts.graphics_pipeline_library_ext = false;
    }
    exts.synchronization2_khr = false;
    exts.dynamic_rendering_khr = false;
    exts.dynamic_rendering_local_read_khr = false;
    if cfg.disable_host_image_copy {
        exts.host_image_copy_ext = false;
        exts.copy_commands2_khr = false;
    }
    exts.shader_draw_parameters_khr = false;
    exts.draw_indirect_count_khr = false;
    exts.sampler_mirror_clamp_to_edge_khr = false;
    exts.descriptor_indexing_ext = false;
    exts.sampler_filter_minmax_ext = false;
    exts.shader_viewport_index_layer_ext = false;
    exts.push_descriptor_khr = false;

    let mut set_stypes = [0u32; FEATURE_MEMBER_COUNT];
    let mut set_ext_cstrs: [Option<&'static [u8]>; EXT_MEMBER_COUNT] = [None; EXT_MEMBER_COUNT];
    use ExtMemberSlot as E;
    use FeatureMemberSlot as S;

    if api_version >= VK_API_VERSION_1_4 {
        set_stypes[S::Vulkan14 as usize] = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_4_FEATURES;
    } else {
        if exts.dynamic_rendering_local_read_khr {
            set_stypes[S::DynamicRenderingLocalRead as usize] =
                VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_DYNAMIC_RENDERING_LOCAL_READ_FEATURES;
        }
        if exts.host_image_copy_ext {
            set_stypes[S::HostImageCopy as usize] =
                VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_HOST_IMAGE_COPY_FEATURES;
        }
        if exts.pipeline_protected_access_ext {
            set_stypes[S::PipelineProtectedAccess as usize] =
                VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PIPELINE_PROTECTED_ACCESS_FEATURES;
        }
        if exts.load_store_op_none_khr {
            set_ext_cstrs[E::LoadStoreOpNone as usize] = Some(VK_KHR_LOAD_STORE_OP_NONE_EXT_CSTR);
        } else if exts.load_store_op_none_ext {
            set_ext_cstrs[E::LoadStoreOpNone as usize] = Some(VK_EXT_LOAD_STORE_OP_NONE_EXT_CSTR);
        }
    }

    if api_version >= VK_API_VERSION_1_3 {
        set_stypes[S::Vulkan13 as usize] = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_3_FEATURES;
    } else {
        if exts.synchronization2_khr {
            set_stypes[S::Synchronization2 as usize] =
                VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SYNCHRONIZATION_2_FEATURES;
        }
        if exts.dynamic_rendering_khr {
            set_stypes[S::DynamicRendering as usize] =
                VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_DYNAMIC_RENDERING_FEATURES;
        }
        if exts.pipeline_creation_cache_control_ext {
            set_stypes[S::PipelineCreationCacheControl as usize] =
                VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PIPELINE_CREATION_CACHE_CONTROL_FEATURES;
        }
        if exts.subgroup_size_control_ext {
            set_stypes[S::SubgroupSizeControl as usize] =
                VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SUBGROUP_SIZE_CONTROL_FEATURES;
        }
        if exts.extended_dynamic_state_ext {
            set_stypes[S::ExtendedDynamicState as usize] =
                VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_EXTENDED_DYNAMIC_STATE_FEATURES_EXT;
        }
        if exts.extended_dynamic_state2_ext {
            set_stypes[S::ExtendedDynamicState2 as usize] =
                VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_EXTENDED_DYNAMIC_STATE_2_FEATURES_EXT;
        }
        if exts.copy_commands2_khr {
            set_ext_cstrs[E::CopyCommands2 as usize] = Some(VK_KHR_COPY_COMMANDS_2_EXT_CSTR);
        }
        if exts.format_feature_flags2_khr {
            set_ext_cstrs[E::FormatFeatureFlags2 as usize] =
                Some(VK_KHR_FORMAT_FEATURE_FLAGS_2_EXT_CSTR);
        }
    }

    if api_version >= VK_API_VERSION_1_2 {
        set_stypes[S::Vulkan11 as usize] = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_1_FEATURES;
        set_stypes[S::Vulkan12 as usize] = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_2_FEATURES;
    } else {
        set_stypes[S::SamplerYcbcrConversion as usize] =
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SAMPLER_YCBCR_CONVERSION_FEATURES;
        if exts.driver_properties_khr {
            set_ext_cstrs[E::DriverProperties as usize] = Some(VK_KHR_DRIVER_PROPERTIES_EXT_CSTR);
        }
        if exts.create_renderpass2_khr {
            set_ext_cstrs[E::CreateRenderpass2 as usize] =
                Some(VK_KHR_CREATE_RENDERPASS_2_EXT_CSTR);
        }
        if exts.depth_stencil_resolve_khr {
            set_ext_cstrs[E::DepthStencilResolve as usize] =
                Some(VK_KHR_DEPTH_STENCIL_RESOLVE_EXT_CSTR);
        }
    }

    debug_assert!(api_version >= VK_API_VERSION_1_1);

    if exts.rasterization_order_attachment_access_arm {
        set_stypes[S::RasterizationOrderAttachmentAccess as usize] =
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_RASTERIZATION_ORDER_ATTACHMENT_ACCESS_FEATURES_ARM;
        set_ext_cstrs[E::RasterizationOrderAttachmentAccess as usize] =
            Some(VK_ARM_RASTERIZATION_ORDER_ATTACHMENT_ACCESS_EXT_CSTR);
    }
    if exts.rasterization_order_attachment_access_ext {
        set_stypes[S::RasterizationOrderAttachmentAccess as usize] =
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_RASTERIZATION_ORDER_ATTACHMENT_ACCESS_FEATURES_EXT;
        set_ext_cstrs[E::RasterizationOrderAttachmentAccess as usize] =
            Some(VK_EXT_RASTERIZATION_ORDER_ATTACHMENT_ACCESS_EXT_CSTR);
    }
    if exts.blend_operation_advanced_ext {
        set_stypes[S::BlendOperationAdvanced as usize] =
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_BLEND_OPERATION_ADVANCED_FEATURES_EXT;
    }
    if exts.vertex_input_dynamic_state_ext {
        set_stypes[S::VertexInputDynamicState as usize] =
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VERTEX_INPUT_DYNAMIC_STATE_FEATURES_EXT;
    }
    if exts.graphics_pipeline_library_ext {
        set_stypes[S::GraphicsPipelineLibrary as usize] =
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_GRAPHICS_PIPELINE_LIBRARY_FEATURES_EXT;
        set_ext_cstrs[E::PipelineLibrary as usize] = Some(VK_KHR_PIPELINE_LIBRARY_EXT_CSTR);
    }
    if exts.rgba10x6_formats_ext {
        set_stypes[S::RGBA10x6Formats as usize] =
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_RGBA10X6_FORMATS_FEATURES_EXT;
    }
    if exts.multisampled_render_to_single_sampled_ext {
        set_stypes[S::MultisampledRenderToSingleSampled as usize] =
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_MULTISAMPLED_RENDER_TO_SINGLE_SAMPLED_FEATURES_EXT;
    }
    if exts.conservative_rasterization_ext {
        set_ext_cstrs[E::ConservativeRasterization as usize] =
            Some(VK_EXT_CONSERVATIVE_RASTERIZATION_EXT_CSTR);
    }
    if cfg.is_android {
        if exts.external_memory_ahardware_buffer_ext {
            set_ext_cstrs[E::ExternalMemoryAHardwareBuffer as usize] =
                Some(VK_ANDROID_EXTERNAL_MEMORY_AHB_EXT_CSTR);
        }
        if exts.queue_family_foreign_ext {
            set_ext_cstrs[E::QueueFamilyForeign as usize] =
                Some(VK_EXT_QUEUE_FAMILY_FOREIGN_EXT_CSTR);
        }
    }
    if exts.shader_maximal_reconvergence_khr {
        set_stypes[S::ShaderMaximalReconvergence as usize] =
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_MAXIMAL_RECONVERGENCE_FEATURES_KHR;
    }
    if exts.frame_boundary_ext {
        set_stypes[S::FrameBoundary as usize] =
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_FRAME_BOUNDARY_FEATURES_EXT;
    }

    let chain_to_query = compute_features_to_query(api_version, &exts, existing_app_stypes);

    QueryFeaturesPlan {
        set_stypes,
        set_ext_cstrs,
        chain_to_query,
    }
}

/// Snapshot of a single node in `appFeatures.pNext` passed into `plan_features_to_enable`.
#[derive(Debug, Clone)]
pub struct AppFeatureNode<'a> {
    pub stype: u32,
    /// True if this node's pointer equals Skia's own member struct (`&fVulkan11`, etc.).
    pub is_skia_owned_vulkan_struct: bool,
    /// The `VkBool32` payload immediately after `{ sType, pNext }`, empty if unknown `sType`.
    pub bools: &'a [u32],
}

/// Per-node decision produced by `plan_features_to_enable` for each input node in `appFeatures.pNext`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[repr(C)]
pub struct AppNodeAction {
    /// True if this node should be chained into the rebuilt `pNext` chain.
    pub keep_in_chain: bool,
    /// True if field 0 (the main extension feature `VkBool32`) should be set to `VK_TRUE`.
    pub force_enable_field0: bool,
}

/// Mutable state of Skia's owned feature structs passed into and updated by `plan_features_to_enable`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkiaOwnedFeatureBools {
    pub vulkan11: [u32; 12],
    pub vulkan12: [u32; 47],
    pub vulkan13: [u32; 15],
    pub vulkan14: [u32; 21],
    pub rasterization_order: [u32; 3],
    pub extended_dynamic_state2: [u32; 3],
    pub subgroup_size_control: [u32; 2],
}

impl Default for SkiaOwnedFeatureBools {
    fn default() -> Self {
        Self {
            vulkan11: [0; 12],
            vulkan12: [0; 47],
            vulkan13: [0; 15],
            vulkan14: [0; 21],
            rasterization_order: [0; 3],
            extended_dynamic_state2: [0; 3],
            subgroup_size_control: [0; 2],
        }
    }
}

/// Stored extension choices from `addFeaturesToQuery` (corresponding to `f*Extension` members).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct SavedExtSelections {
    /// `None`, `Some(ARM)`, or `Some(EXT)`
    pub rasterization_order_ext: Option<&'static [u8]>,
    pub driver_properties_ext: bool,
    pub create_renderpass2_ext: bool,
    /// `None`, `Some(KHR)`, or `Some(EXT)`
    pub load_store_op_none_ext: Option<&'static [u8]>,
    pub conservative_rasterization_ext: bool,
    pub external_memory_ahardware_buffer_ext: bool,
    pub pipeline_library_ext: bool,
    pub copy_commands2_ext: bool,
    pub format_feature_flags2_ext: bool,
    pub depth_stencil_resolve_ext: bool,
    pub queue_family_foreign_ext: bool,
}

/// Complete output of `plan_features_to_enable`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnableFeaturesPlan {
    /// Extensions to append to `appExtensions` in exact order.
    pub extensions_to_append: Vec<&'static [u8]>,
    /// Per-node actions matching the input `app_nodes` slice 1-to-1.
    pub node_actions: Vec<AppNodeAction>,
    /// Which of Skia's 22 owned member structs to append at the end of the rebuilt `pNext` chain
    /// (in ascending slot order `0..FEATURE_MEMBER_COUNT`).
    pub append_skia_members: [bool; FEATURE_MEMBER_COUNT],
}

#[inline]
fn or_slice_into(dst: &mut [u32], dst_start: usize, src: &[u32], count: usize) {
    let n = count.min(src.len()).min(dst.len().saturating_sub(dst_start));
    for i in 0..n {
        dst[dst_start + i] |= src[i];
    }
}

/// Executes the full negotiation logic of `VulkanPreferredFeatures::addFeaturesToEnable`.
pub fn plan_features_to_enable<'a>(
    api_version: u32,
    member_stypes: &[u32; FEATURE_MEMBER_COUNT],
    saved_exts: &SavedExtSelections,
    existing_app_extensions: impl IntoIterator<Item = &'a str>,
    app_nodes: &[AppFeatureNode<'_>],
    skia_bools: &mut SkiaOwnedFeatureBools,
    is_android: bool,
) -> EnableFeaturesPlan {
    use FeatureMemberSlot as S;

    let mut to_enable = [false; FEATURE_MEMBER_COUNT];
    for i in 0..FEATURE_MEMBER_COUNT {
        to_enable[i] = member_stypes[i] != 0;
    }
    // Match upstream `FeaturesToAdd toEnable;` where `fSamplerYcbcrConversion` defaults to `true`
    // and is intentionally not overwritten by `fSamplerYcbcrConversion.sType != 0`.
    to_enable[S::SamplerYcbcrConversion as usize] = true;

    let mut app_enabled = DeviceExtensions::from_names(existing_app_extensions, is_android);
    let mut extensions_to_append: Vec<&'static [u8]> = Vec::new();

    // 1. Add extensions that are not already enabled by the app.
    if !app_enabled.rasterization_order_attachment_access_arm
        && !app_enabled.rasterization_order_attachment_access_ext
        && to_enable[S::RasterizationOrderAttachmentAccess as usize]
    {
        if let Some(ext) = saved_exts.rasterization_order_ext {
            extensions_to_append.push(ext);
            app_enabled.rasterization_order_attachment_access_ext = true;
        }
    }
    if !app_enabled.blend_operation_advanced_ext && to_enable[S::BlendOperationAdvanced as usize] {
        extensions_to_append.push(VK_EXT_BLEND_OPERATION_ADVANCED_EXT_CSTR);
        app_enabled.blend_operation_advanced_ext = true;
    }
    if !app_enabled.extended_dynamic_state_ext && to_enable[S::ExtendedDynamicState as usize] {
        extensions_to_append.push(VK_EXT_EXTENDED_DYNAMIC_STATE_EXT_CSTR);
        app_enabled.extended_dynamic_state_ext = true;
    }
    if !app_enabled.extended_dynamic_state2_ext && to_enable[S::ExtendedDynamicState2 as usize] {
        extensions_to_append.push(VK_EXT_EXTENDED_DYNAMIC_STATE_2_EXT_CSTR);
        app_enabled.extended_dynamic_state2_ext = true;
    }
    if !app_enabled.vertex_input_dynamic_state_ext && to_enable[S::VertexInputDynamicState as usize]
    {
        extensions_to_append.push(VK_EXT_VERTEX_INPUT_DYNAMIC_STATE_EXT_CSTR);
        app_enabled.vertex_input_dynamic_state_ext = true;
    }
    if !app_enabled.graphics_pipeline_library_ext && to_enable[S::GraphicsPipelineLibrary as usize]
    {
        extensions_to_append.push(VK_EXT_GRAPHICS_PIPELINE_LIBRARY_EXT_CSTR);
        app_enabled.graphics_pipeline_library_ext = true;
    }
    if !app_enabled.rgba10x6_formats_ext && to_enable[S::RGBA10x6Formats as usize] {
        extensions_to_append.push(VK_EXT_RGBA10X6_FORMATS_EXT_CSTR);
        app_enabled.rgba10x6_formats_ext = true;
    }
    if !app_enabled.synchronization2_khr && to_enable[S::Synchronization2 as usize] {
        extensions_to_append.push(VK_KHR_SYNCHRONIZATION_2_EXT_CSTR);
        app_enabled.synchronization2_khr = true;
    }
    if !app_enabled.dynamic_rendering_khr && to_enable[S::DynamicRendering as usize] {
        extensions_to_append.push(VK_KHR_DYNAMIC_RENDERING_EXT_CSTR);
        app_enabled.dynamic_rendering_khr = true;
    }
    if !app_enabled.dynamic_rendering_local_read_khr
        && to_enable[S::DynamicRenderingLocalRead as usize]
    {
        extensions_to_append.push(VK_KHR_DYNAMIC_RENDERING_LOCAL_READ_EXT_CSTR);
        app_enabled.dynamic_rendering_local_read_khr = true;
    }
    if !app_enabled.multisampled_render_to_single_sampled_ext
        && to_enable[S::MultisampledRenderToSingleSampled as usize]
    {
        extensions_to_append.push(VK_EXT_MULTISAMPLED_RENDER_TO_SINGLE_SAMPLED_EXT_CSTR);
        app_enabled.multisampled_render_to_single_sampled_ext = true;
    }
    if !app_enabled.host_image_copy_ext && to_enable[S::HostImageCopy as usize] {
        extensions_to_append.push(VK_EXT_HOST_IMAGE_COPY_EXT_CSTR);
        app_enabled.host_image_copy_ext = true;
    }
    if !app_enabled.pipeline_protected_access_ext && to_enable[S::PipelineProtectedAccess as usize]
    {
        extensions_to_append.push(VK_EXT_PIPELINE_PROTECTED_ACCESS_EXT_CSTR);
        app_enabled.pipeline_protected_access_ext = true;
    }
    if !app_enabled.pipeline_creation_cache_control_ext
        && to_enable[S::PipelineCreationCacheControl as usize]
    {
        extensions_to_append.push(VK_EXT_PIPELINE_CREATION_CACHE_CONTROL_EXT_CSTR);
        app_enabled.pipeline_creation_cache_control_ext = true;
    }
    if !app_enabled.subgroup_size_control_ext && to_enable[S::SubgroupSizeControl as usize] {
        extensions_to_append.push(VK_EXT_SUBGROUP_SIZE_CONTROL_EXT_CSTR);
        app_enabled.subgroup_size_control_ext = true;
    }
    if !app_enabled.shader_maximal_reconvergence_khr
        && to_enable[S::ShaderMaximalReconvergence as usize]
    {
        extensions_to_append.push(VK_KHR_SHADER_MAXIMAL_RECONVERGENCE_EXT_CSTR);
        app_enabled.shader_maximal_reconvergence_khr = true;
    }
    if !app_enabled.frame_boundary_ext && to_enable[S::FrameBoundary as usize] {
        extensions_to_append.push(VK_EXT_FRAME_BOUNDARY_EXT_CSTR);
        app_enabled.frame_boundary_ext = true;
    }
    if !app_enabled.driver_properties_khr && saved_exts.driver_properties_ext {
        extensions_to_append.push(VK_KHR_DRIVER_PROPERTIES_EXT_CSTR);
        app_enabled.driver_properties_khr = true;
    }
    if !app_enabled.create_renderpass2_khr && saved_exts.create_renderpass2_ext {
        extensions_to_append.push(VK_KHR_CREATE_RENDERPASS_2_EXT_CSTR);
        app_enabled.create_renderpass2_khr = true;
    }
    if !app_enabled.load_store_op_none_khr && !app_enabled.load_store_op_none_ext {
        if let Some(ext) = saved_exts.load_store_op_none_ext {
            extensions_to_append.push(ext);
            app_enabled.create_renderpass2_khr = true;
        }
    }
    if !app_enabled.conservative_rasterization_ext && saved_exts.conservative_rasterization_ext {
        extensions_to_append.push(VK_EXT_CONSERVATIVE_RASTERIZATION_EXT_CSTR);
        app_enabled.conservative_rasterization_ext = true;
    }
    if is_android
        && !app_enabled.external_memory_ahardware_buffer_ext
        && saved_exts.external_memory_ahardware_buffer_ext
    {
        extensions_to_append.push(VK_ANDROID_EXTERNAL_MEMORY_AHB_EXT_CSTR);
        app_enabled.external_memory_ahardware_buffer_ext = true;
    }
    if !app_enabled.pipeline_library_khr && saved_exts.pipeline_library_ext {
        extensions_to_append.push(VK_KHR_PIPELINE_LIBRARY_EXT_CSTR);
        app_enabled.pipeline_library_khr = true;
    }
    if !app_enabled.copy_commands2_khr && saved_exts.copy_commands2_ext {
        extensions_to_append.push(VK_KHR_COPY_COMMANDS_2_EXT_CSTR);
        app_enabled.copy_commands2_khr = true;
    }
    if !app_enabled.format_feature_flags2_khr && saved_exts.format_feature_flags2_ext {
        extensions_to_append.push(VK_KHR_FORMAT_FEATURE_FLAGS_2_EXT_CSTR);
        app_enabled.format_feature_flags2_khr = true;
    }
    if !app_enabled.depth_stencil_resolve_khr && saved_exts.depth_stencil_resolve_ext {
        extensions_to_append.push(VK_KHR_DEPTH_STENCIL_RESOLVE_EXT_CSTR);
        app_enabled.depth_stencil_resolve_khr = true;
    }
    if is_android && !app_enabled.queue_family_foreign_ext && saved_exts.queue_family_foreign_ext {
        extensions_to_append.push(VK_EXT_QUEUE_FAMILY_FOREIGN_EXT_CSTR);
        app_enabled.queue_family_foreign_ext = true;
    }

    // 2. Configure Skia's owned Vulkan 1.1..1.4 & extension structs.
    if to_enable[S::Vulkan11 as usize] {
        // Zero all except samplerYcbcrConversion (index 10).
        let saved_ycbcr = skia_bools.vulkan11[10];
        skia_bools.vulkan11 = [VK_FALSE; 12];
        skia_bools.vulkan11[10] = if api_version >= VK_API_VERSION_1_4 {
            VK_TRUE
        } else {
            saved_ycbcr
        };
        if app_enabled.shader_draw_parameters_khr {
            skia_bools.vulkan11[11] = VK_TRUE;
        }
    }
    if to_enable[S::Vulkan12 as usize] {
        skia_bools.vulkan12 = [VK_FALSE; 47];
        if app_enabled.draw_indirect_count_khr {
            skia_bools.vulkan12[1] = VK_TRUE;
        }
        if app_enabled.sampler_mirror_clamp_to_edge_khr {
            skia_bools.vulkan12[0] = VK_TRUE;
        }
        if app_enabled.descriptor_indexing_ext {
            skia_bools.vulkan12[9] = VK_TRUE;
        }
        if app_enabled.sampler_filter_minmax_ext {
            skia_bools.vulkan12[30] = VK_TRUE;
        }
        if app_enabled.shader_viewport_index_layer_ext {
            skia_bools.vulkan12[44] = VK_TRUE;
            skia_bools.vulkan12[45] = VK_TRUE;
        }
    }
    if to_enable[S::Vulkan13 as usize] {
        skia_bools.vulkan13 = [VK_FALSE; 15];
        skia_bools.vulkan13[9] = VK_TRUE; // synchronization2
        skia_bools.vulkan13[12] = VK_TRUE; // dynamicRendering
        skia_bools.vulkan13[3] = VK_TRUE; // pipelineCreationCacheControl
        skia_bools.vulkan13[7] = VK_TRUE; // subgroupSizeControl
    }
    if to_enable[S::Vulkan14 as usize] {
        // Zero all except hostImageCopy (index 19).
        let saved_hic = skia_bools.vulkan14[19];
        skia_bools.vulkan14 = [VK_FALSE; 21];
        skia_bools.vulkan14[19] = saved_hic;
        skia_bools.vulkan14[14] = VK_TRUE; // dynamicRenderingLocalRead
        if app_enabled.push_descriptor_khr {
            skia_bools.vulkan14[20] = VK_TRUE;
        }
    }

    let has_v11 = to_enable[S::Vulkan11 as usize];
    let has_v12 = to_enable[S::Vulkan12 as usize];
    let has_v13 = to_enable[S::Vulkan13 as usize];
    let has_v14 = to_enable[S::Vulkan14 as usize];

    // Disable optional features on Skia-owned extension structs.
    skia_bools.rasterization_order[1] = VK_FALSE;
    skia_bools.rasterization_order[2] = VK_FALSE;
    skia_bools.extended_dynamic_state2[1] = VK_FALSE;
    skia_bools.extended_dynamic_state2[2] = VK_FALSE;
    skia_bools.subgroup_size_control[1] = VK_FALSE;

    // 3. Process every node in appFeatures.pNext.
    let mut node_actions = Vec::with_capacity(app_nodes.len());
    for node in app_nodes {
        let mut action = AppNodeAction::default();
        let b = node.bools;

        match node.stype {
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_1_FEATURES => {
                if !node.is_skia_owned_vulkan_struct {
                    if skia_bools.vulkan11[9] != 0 && has_v14 {
                        skia_bools.vulkan14[17] = VK_TRUE;
                    }
                    or_slice_into(&mut skia_bools.vulkan11, 0, b, 12);
                }
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_2_FEATURES => {
                if !node.is_skia_owned_vulkan_struct {
                    or_slice_into(&mut skia_bools.vulkan12, 0, b, 47);
                }
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_3_FEATURES => {
                if !node.is_skia_owned_vulkan_struct {
                    or_slice_into(&mut skia_bools.vulkan13, 0, b, 15);
                }
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_4_FEATURES => {
                if !node.is_skia_owned_vulkan_struct {
                    or_slice_into(&mut skia_bools.vulkan14, 0, b, 21);
                }
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_RASTERIZATION_ORDER_ATTACHMENT_ACCESS_FEATURES_EXT => {
                action.keep_in_chain = true;
                to_enable[S::RasterizationOrderAttachmentAccess as usize] = false;
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_BLEND_OPERATION_ADVANCED_FEATURES_EXT => {
                action.keep_in_chain = true;
                to_enable[S::BlendOperationAdvanced as usize] = false;
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_EXTENDED_DYNAMIC_STATE_FEATURES_EXT => {
                if !has_v13 {
                    action.keep_in_chain = true;
                    if app_enabled.extended_dynamic_state_ext {
                        action.force_enable_field0 = true;
                    }
                }
                to_enable[S::ExtendedDynamicState as usize] = false;
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_EXTENDED_DYNAMIC_STATE_2_FEATURES_EXT => {
                let effective = if node.is_skia_owned_vulkan_struct {
                    &skia_bools.extended_dynamic_state2[..]
                } else {
                    b
                };
                let logic_op = effective.get(1).copied().unwrap_or(0);
                let patch_ctrl = effective.get(2).copied().unwrap_or(0);
                if !has_v13 && logic_op == 0 && patch_ctrl == 0 {
                    action.keep_in_chain = true;
                    if app_enabled.extended_dynamic_state2_ext {
                        action.force_enable_field0 = true;
                    }
                }
                to_enable[S::ExtendedDynamicState2 as usize] = false;
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VERTEX_INPUT_DYNAMIC_STATE_FEATURES_EXT => {
                action.keep_in_chain = true;
                if app_enabled.vertex_input_dynamic_state_ext {
                    action.force_enable_field0 = true;
                }
                to_enable[S::VertexInputDynamicState as usize] = false;
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_GRAPHICS_PIPELINE_LIBRARY_FEATURES_EXT => {
                action.keep_in_chain = true;
                if app_enabled.graphics_pipeline_library_ext {
                    action.force_enable_field0 = true;
                }
                to_enable[S::GraphicsPipelineLibrary as usize] = false;
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SAMPLER_YCBCR_CONVERSION_FEATURES => {
                if !has_v11 {
                    action.keep_in_chain = true;
                }
                to_enable[S::SamplerYcbcrConversion as usize] = false;
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_RGBA10X6_FORMATS_FEATURES_EXT => {
                action.keep_in_chain = true;
                to_enable[S::RGBA10x6Formats as usize] = false;
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SYNCHRONIZATION_2_FEATURES => {
                if !has_v13 {
                    action.keep_in_chain = true;
                    if app_enabled.synchronization2_khr {
                        action.force_enable_field0 = true;
                    }
                }
                to_enable[S::Synchronization2 as usize] = false;
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_DYNAMIC_RENDERING_FEATURES => {
                if !has_v13 {
                    action.keep_in_chain = true;
                    if app_enabled.dynamic_rendering_khr {
                        action.force_enable_field0 = true;
                    }
                }
                to_enable[S::DynamicRendering as usize] = false;
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_DYNAMIC_RENDERING_LOCAL_READ_FEATURES => {
                if !has_v14 {
                    action.keep_in_chain = true;
                    if app_enabled.dynamic_rendering_local_read_khr {
                        action.force_enable_field0 = true;
                    }
                    to_enable[S::DynamicRenderingLocalRead as usize] = false;
                }
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_MULTISAMPLED_RENDER_TO_SINGLE_SAMPLED_FEATURES_EXT => {
                action.keep_in_chain = true;
                if app_enabled.multisampled_render_to_single_sampled_ext {
                    action.force_enable_field0 = true;
                }
                to_enable[S::MultisampledRenderToSingleSampled as usize] = false;
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_HOST_IMAGE_COPY_FEATURES => {
                if !has_v14 {
                    action.keep_in_chain = true;
                    if app_enabled.host_image_copy_ext {
                        action.force_enable_field0 = true;
                    }
                }
                to_enable[S::HostImageCopy as usize] = false;
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PIPELINE_CREATION_CACHE_CONTROL_FEATURES => {
                if !has_v13 {
                    action.keep_in_chain = true;
                    if app_enabled.pipeline_creation_cache_control_ext {
                        action.force_enable_field0 = true;
                    }
                }
                to_enable[S::PipelineCreationCacheControl as usize] = false;
            }
            // Promoted to Vulkan 1.1
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_16BIT_STORAGE_FEATURES => {
                if has_v11 {
                    or_slice_into(&mut skia_bools.vulkan11, 0, b, 4);
                } else {
                    action.keep_in_chain = true;
                }
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_MULTIVIEW_FEATURES => {
                if has_v11 {
                    or_slice_into(&mut skia_bools.vulkan11, 4, b, 3);
                } else {
                    action.keep_in_chain = true;
                }
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VARIABLE_POINTERS_FEATURES => {
                if has_v11 {
                    or_slice_into(&mut skia_bools.vulkan11, 7, b, 2);
                } else {
                    action.keep_in_chain = true;
                }
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PROTECTED_MEMORY_FEATURES => {
                let protected_mem = b.first().copied().unwrap_or(0);
                if has_v14 && protected_mem != 0 {
                    skia_bools.vulkan14[17] = VK_TRUE;
                }
                if has_v11 {
                    skia_bools.vulkan11[9] |= protected_mem;
                } else {
                    action.keep_in_chain = true;
                }
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_DRAW_PARAMETERS_FEATURES => {
                if has_v11 {
                    or_slice_into(&mut skia_bools.vulkan11, 11, b, 1);
                } else {
                    action.keep_in_chain = true;
                }
            }
            // Promoted to Vulkan 1.2
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_8BIT_STORAGE_FEATURES => {
                if has_v12 {
                    or_slice_into(&mut skia_bools.vulkan12, 2, b, 3);
                } else {
                    action.keep_in_chain = true;
                }
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_ATOMIC_INT64_FEATURES => {
                if has_v12 {
                    or_slice_into(&mut skia_bools.vulkan12, 5, b, 2);
                } else {
                    action.keep_in_chain = true;
                }
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_FLOAT16_INT8_FEATURES => {
                if has_v12 {
                    or_slice_into(&mut skia_bools.vulkan12, 7, b, 2);
                } else {
                    action.keep_in_chain = true;
                }
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_DESCRIPTOR_INDEXING_FEATURES => {
                if has_v12 {
                    or_slice_into(&mut skia_bools.vulkan12, 10, b, 20);
                } else {
                    action.keep_in_chain = true;
                }
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SCALAR_BLOCK_LAYOUT_FEATURES => {
                if has_v12 {
                    or_slice_into(&mut skia_bools.vulkan12, 31, b, 1);
                } else {
                    action.keep_in_chain = true;
                }
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_IMAGELESS_FRAMEBUFFER_FEATURES => {
                if has_v12 {
                    or_slice_into(&mut skia_bools.vulkan12, 32, b, 1);
                } else {
                    action.keep_in_chain = true;
                }
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_UNIFORM_BUFFER_STANDARD_LAYOUT_FEATURES => {
                if has_v12 {
                    or_slice_into(&mut skia_bools.vulkan12, 33, b, 1);
                } else {
                    action.keep_in_chain = true;
                }
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_SUBGROUP_EXTENDED_TYPES_FEATURES => {
                if has_v12 {
                    or_slice_into(&mut skia_bools.vulkan12, 34, b, 1);
                } else {
                    action.keep_in_chain = true;
                }
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SEPARATE_DEPTH_STENCIL_LAYOUTS_FEATURES => {
                if has_v12 {
                    or_slice_into(&mut skia_bools.vulkan12, 35, b, 1);
                } else {
                    action.keep_in_chain = true;
                }
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_HOST_QUERY_RESET_FEATURES => {
                if has_v12 {
                    or_slice_into(&mut skia_bools.vulkan12, 36, b, 1);
                } else {
                    action.keep_in_chain = true;
                }
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_TIMELINE_SEMAPHORE_FEATURES => {
                if has_v12 {
                    or_slice_into(&mut skia_bools.vulkan12, 37, b, 1);
                } else {
                    action.keep_in_chain = true;
                }
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_BUFFER_DEVICE_ADDRESS_FEATURES => {
                if has_v12 {
                    or_slice_into(&mut skia_bools.vulkan12, 38, b, 3);
                } else {
                    action.keep_in_chain = true;
                }
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_MEMORY_MODEL_FEATURES => {
                if has_v12 {
                    or_slice_into(&mut skia_bools.vulkan12, 41, b, 3);
                } else {
                    action.keep_in_chain = true;
                }
            }
            // Promoted to Vulkan 1.3
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_IMAGE_ROBUSTNESS_FEATURES => {
                if has_v13 {
                    or_slice_into(&mut skia_bools.vulkan13, 0, b, 1);
                } else {
                    action.keep_in_chain = true;
                }
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_INLINE_UNIFORM_BLOCK_FEATURES => {
                if has_v13 {
                    or_slice_into(&mut skia_bools.vulkan13, 1, b, 2);
                } else {
                    action.keep_in_chain = true;
                }
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_MAINTENANCE_4_FEATURES => {
                if has_v13 {
                    or_slice_into(&mut skia_bools.vulkan13, 14, b, 1);
                } else {
                    action.keep_in_chain = true;
                }
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PRIVATE_DATA_FEATURES => {
                if has_v13 {
                    or_slice_into(&mut skia_bools.vulkan13, 4, b, 1);
                } else {
                    action.keep_in_chain = true;
                }
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_DEMOTE_TO_HELPER_INVOCATION_FEATURES => {
                if has_v13 {
                    or_slice_into(&mut skia_bools.vulkan13, 5, b, 1);
                } else {
                    action.keep_in_chain = true;
                }
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_INTEGER_DOT_PRODUCT_FEATURES => {
                if has_v13 {
                    or_slice_into(&mut skia_bools.vulkan13, 13, b, 1);
                } else {
                    action.keep_in_chain = true;
                }
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_TERMINATE_INVOCATION_FEATURES => {
                if has_v13 {
                    or_slice_into(&mut skia_bools.vulkan13, 6, b, 1);
                } else {
                    action.keep_in_chain = true;
                }
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SUBGROUP_SIZE_CONTROL_FEATURES => {
                let effective = if node.is_skia_owned_vulkan_struct {
                    &skia_bools.subgroup_size_control[..]
                } else {
                    b
                };
                if has_v13 {
                    or_slice_into(&mut skia_bools.vulkan13, 7, effective, 2);
                } else {
                    action.keep_in_chain = true;
                    if app_enabled.subgroup_size_control_ext {
                        action.force_enable_field0 = true;
                    }
                }
                to_enable[S::SubgroupSizeControl as usize] = false;
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_TEXTURE_COMPRESSION_ASTC_HDR_FEATURES => {
                if has_v13 {
                    or_slice_into(&mut skia_bools.vulkan13, 10, b, 1);
                } else {
                    action.keep_in_chain = true;
                }
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_ZERO_INITIALIZE_WORKGROUP_MEMORY_FEATURES => {
                if has_v13 {
                    or_slice_into(&mut skia_bools.vulkan13, 11, b, 1);
                } else {
                    action.keep_in_chain = true;
                }
            }
            // Promoted to Vulkan 1.4
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_GLOBAL_PRIORITY_QUERY_FEATURES => {
                if has_v14 {
                    or_slice_into(&mut skia_bools.vulkan14, 0, b, 1);
                } else {
                    action.keep_in_chain = true;
                }
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_SUBGROUP_ROTATE_FEATURES => {
                if has_v14 {
                    or_slice_into(&mut skia_bools.vulkan14, 1, b, 2);
                } else {
                    action.keep_in_chain = true;
                }
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_FLOAT_CONTROLS_2_FEATURES => {
                if has_v14 {
                    or_slice_into(&mut skia_bools.vulkan14, 3, b, 1);
                } else {
                    action.keep_in_chain = true;
                }
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_EXPECT_ASSUME_FEATURES => {
                if has_v14 {
                    or_slice_into(&mut skia_bools.vulkan14, 4, b, 1);
                } else {
                    action.keep_in_chain = true;
                }
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_LINE_RASTERIZATION_FEATURES => {
                if has_v14 {
                    or_slice_into(&mut skia_bools.vulkan14, 5, b, 6);
                } else {
                    action.keep_in_chain = true;
                }
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VERTEX_ATTRIBUTE_DIVISOR_FEATURES => {
                if has_v14 {
                    or_slice_into(&mut skia_bools.vulkan14, 11, b, 2);
                } else {
                    action.keep_in_chain = true;
                }
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_INDEX_TYPE_UINT8_FEATURES => {
                if has_v14 {
                    or_slice_into(&mut skia_bools.vulkan14, 13, b, 1);
                } else {
                    action.keep_in_chain = true;
                }
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_MAINTENANCE_5_FEATURES => {
                if has_v14 {
                    or_slice_into(&mut skia_bools.vulkan14, 15, b, 1);
                } else {
                    action.keep_in_chain = true;
                }
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_MAINTENANCE_6_FEATURES => {
                if has_v14 {
                    or_slice_into(&mut skia_bools.vulkan14, 16, b, 1);
                } else {
                    action.keep_in_chain = true;
                }
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PIPELINE_PROTECTED_ACCESS_FEATURES => {
                if has_v14 {
                    or_slice_into(&mut skia_bools.vulkan14, 17, b, 1);
                } else {
                    action.keep_in_chain = true;
                    if app_enabled.pipeline_protected_access_ext {
                        action.force_enable_field0 = true;
                    }
                }
                to_enable[S::PipelineProtectedAccess as usize] = false;
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PIPELINE_ROBUSTNESS_FEATURES => {
                if has_v14 {
                    or_slice_into(&mut skia_bools.vulkan14, 18, b, 1);
                } else {
                    action.keep_in_chain = true;
                }
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_MAXIMAL_RECONVERGENCE_FEATURES_KHR => {
                action.keep_in_chain = true;
                if app_enabled.shader_maximal_reconvergence_khr {
                    action.force_enable_field0 = true;
                }
                to_enable[S::ShaderMaximalReconvergence as usize] = false;
            }
            VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_FRAME_BOUNDARY_FEATURES_EXT => {
                action.keep_in_chain = true;
                if app_enabled.frame_boundary_ext {
                    action.force_enable_field0 = true;
                }
                to_enable[S::FrameBoundary as usize] = false;
            }
            _ => {
                // Retain everything else that's chained.
                action.keep_in_chain = true;
            }
        }

        node_actions.push(action);
    }

    // 4. Final list of Skia-owned member structs to append to the rebuilt chain.
    let mut append_skia_members = to_enable;
    append_skia_members[S::Vulkan11 as usize] = has_v11;
    append_skia_members[S::Vulkan12 as usize] = has_v12;
    append_skia_members[S::Vulkan13 as usize] = has_v13;
    append_skia_members[S::Vulkan14 as usize] = has_v14;

    EnableFeaturesPlan {
        extensions_to_append,
        node_actions,
        append_skia_members,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vk_types::VK_API_VERSION_1_0;

    fn all_common_exts() -> Vec<&'static str> {
        vec![
            VK_ARM_RASTERIZATION_ORDER_ATTACHMENT_ACCESS_EXT_NAME,
            VK_EXT_RASTERIZATION_ORDER_ATTACHMENT_ACCESS_EXT_NAME,
            VK_EXT_BLEND_OPERATION_ADVANCED_EXT_NAME,
            VK_EXT_EXTENDED_DYNAMIC_STATE_EXT_NAME,
            VK_EXT_EXTENDED_DYNAMIC_STATE_2_EXT_NAME,
            VK_EXT_VERTEX_INPUT_DYNAMIC_STATE_EXT_NAME,
            VK_EXT_GRAPHICS_PIPELINE_LIBRARY_EXT_NAME,
            VK_EXT_RGBA10X6_FORMATS_EXT_NAME,
            VK_KHR_SYNCHRONIZATION_2_EXT_NAME,
            VK_KHR_DYNAMIC_RENDERING_EXT_NAME,
            VK_KHR_DYNAMIC_RENDERING_LOCAL_READ_EXT_NAME,
            VK_EXT_MULTISAMPLED_RENDER_TO_SINGLE_SAMPLED_EXT_NAME,
            VK_EXT_HOST_IMAGE_COPY_EXT_NAME,
            VK_EXT_PIPELINE_CREATION_CACHE_CONTROL_EXT_NAME,
            VK_EXT_PIPELINE_PROTECTED_ACCESS_EXT_NAME,
            VK_EXT_SUBGROUP_SIZE_CONTROL_EXT_NAME,
            VK_KHR_SHADER_MAXIMAL_RECONVERGENCE_EXT_NAME,
            VK_KHR_DRIVER_PROPERTIES_EXT_NAME,
            VK_KHR_CREATE_RENDERPASS_2_EXT_NAME,
            VK_EXT_LOAD_STORE_OP_NONE_EXT_NAME,
            VK_KHR_LOAD_STORE_OP_NONE_EXT_NAME,
            VK_EXT_CONSERVATIVE_RASTERIZATION_EXT_NAME,
            VK_KHR_PIPELINE_LIBRARY_EXT_NAME,
            VK_KHR_COPY_COMMANDS_2_EXT_NAME,
            VK_KHR_FORMAT_FEATURE_FLAGS_2_EXT_NAME,
            VK_KHR_DEPTH_STENCIL_RESOLVE_EXT_NAME,
            VK_EXT_FRAME_BOUNDARY_EXT_NAME,
        ]
    }

    #[test]
    fn api_version_and_destructor_warnings() {
        assert!(!is_valid_api_version(VK_API_VERSION_1_0));
        assert!(is_valid_api_version(VK_API_VERSION_1_1));
        assert!(is_valid_api_version(VK_API_VERSION_1_4));
        assert_eq!(
            check_destructor_warnings(true, false, false),
            DestructorWarnings {
                warn_no_query: true,
                warn_no_enable: true
            }
        );
        assert_eq!(
            check_destructor_warnings(true, true, true),
            DestructorWarnings {
                warn_no_query: false,
                warn_no_enable: false
            }
        );
    }

    #[test]
    fn query_plan_vulkan_1_1_vs_1_4_promotions() {
        let exts = all_common_exts();
        let cfg = PreferredFeaturesBuildConfig::default();

        // Vulkan 1.1: individual extension feature structs, no Vulkan11..14 structs
        let q11 = plan_features_to_query(VK_API_VERSION_1_1, exts.iter().copied(), &[], cfg);
        assert_eq!(q11.set_stypes[FeatureMemberSlot::Vulkan11 as usize], 0);
        assert_eq!(q11.set_stypes[FeatureMemberSlot::Vulkan12 as usize], 0);
        assert_eq!(q11.set_stypes[FeatureMemberSlot::Vulkan13 as usize], 0);
        assert_eq!(q11.set_stypes[FeatureMemberSlot::Vulkan14 as usize], 0);
        assert!(q11.chain_to_query[FeatureMemberSlot::SamplerYcbcrConversion as usize]);
        assert!(q11.chain_to_query[FeatureMemberSlot::ExtendedDynamicState as usize]);
        assert!(q11.chain_to_query[FeatureMemberSlot::HostImageCopy as usize]);
        // EXT overrides ARM for rasterization order attachment access
        assert_eq!(
            q11.set_ext_cstrs[ExtMemberSlot::RasterizationOrderAttachmentAccess as usize],
            Some(VK_EXT_RASTERIZATION_ORDER_ATTACHMENT_ACCESS_EXT_CSTR)
        );
        // KHR preferred over EXT for load_store_op_none
        assert_eq!(
            q11.set_ext_cstrs[ExtMemberSlot::LoadStoreOpNone as usize],
            Some(VK_KHR_LOAD_STORE_OP_NONE_EXT_CSTR)
        );
        // Masked extensions stay disabled
        assert_eq!(q11.set_stypes[FeatureMemberSlot::Synchronization2 as usize], 0);
        assert_eq!(q11.set_stypes[FeatureMemberSlot::DynamicRendering as usize], 0);
        assert_eq!(
            q11.set_stypes[FeatureMemberSlot::DynamicRenderingLocalRead as usize],
            0
        );

        // Vulkan 1.4: Vulkan11..14 queried, promoted extension structs excluded
        let q14 = plan_features_to_query(VK_API_VERSION_1_4, exts.iter().copied(), &[], cfg);
        assert!(q14.chain_to_query[FeatureMemberSlot::Vulkan11 as usize]);
        assert!(q14.chain_to_query[FeatureMemberSlot::Vulkan12 as usize]);
        assert!(q14.chain_to_query[FeatureMemberSlot::Vulkan13 as usize]);
        assert!(q14.chain_to_query[FeatureMemberSlot::Vulkan14 as usize]);
        assert!(!q14.chain_to_query[FeatureMemberSlot::SamplerYcbcrConversion as usize]);
        assert!(!q14.chain_to_query[FeatureMemberSlot::ExtendedDynamicState as usize]);
        assert!(!q14.chain_to_query[FeatureMemberSlot::HostImageCopy as usize]);
        assert!(!q14.chain_to_query[FeatureMemberSlot::PipelineProtectedAccess as usize]);
        assert_eq!(q14.set_ext_cstrs[ExtMemberSlot::DriverProperties as usize], None);
        assert_eq!(q14.set_ext_cstrs[ExtMemberSlot::LoadStoreOpNone as usize], None);
    }

    #[test]
    fn enable_plan_aggregates_promoted_structs_into_vulkan_1x() {
        let exts = all_common_exts();
        let cfg = PreferredFeaturesBuildConfig::default();
        let q14 = plan_features_to_query(VK_API_VERSION_1_4, exts.iter().copied(), &[], cfg);
        let saved = SavedExtSelections {
            rasterization_order_ext: q14.set_ext_cstrs
                [ExtMemberSlot::RasterizationOrderAttachmentAccess as usize],
            driver_properties_ext: q14.set_ext_cstrs[ExtMemberSlot::DriverProperties as usize]
                .is_some(),
            create_renderpass2_ext: q14.set_ext_cstrs[ExtMemberSlot::CreateRenderpass2 as usize]
                .is_some(),
            load_store_op_none_ext: q14.set_ext_cstrs[ExtMemberSlot::LoadStoreOpNone as usize],
            conservative_rasterization_ext: q14.set_ext_cstrs
                [ExtMemberSlot::ConservativeRasterization as usize]
                .is_some(),
            external_memory_ahardware_buffer_ext: false,
            pipeline_library_ext: q14.set_ext_cstrs[ExtMemberSlot::PipelineLibrary as usize]
                .is_some(),
            copy_commands2_ext: q14.set_ext_cstrs[ExtMemberSlot::CopyCommands2 as usize].is_some(),
            format_feature_flags2_ext: q14.set_ext_cstrs
                [ExtMemberSlot::FormatFeatureFlags2 as usize]
                .is_some(),
            depth_stencil_resolve_ext: q14.set_ext_cstrs
                [ExtMemberSlot::DepthStencilResolve as usize]
                .is_some(),
            queue_family_foreign_ext: false,
        };

        let mut skia_bools = SkiaOwnedFeatureBools::default();
        skia_bools.vulkan14[19] = VK_TRUE; // hostImageCopy supported

        // App chains ProtectedMemory, TimelineSemaphore, Maintenance4, Maintenance5, plus an unknown struct
        let protected_b = [VK_TRUE];
        let timeline_b = [VK_TRUE];
        let maint4_b = [VK_TRUE];
        let maint5_b = [VK_TRUE];
        let app_nodes = [
            AppFeatureNode {
                stype: VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PROTECTED_MEMORY_FEATURES,
                is_skia_owned_vulkan_struct: false,
                bools: &protected_b,
            },
            AppFeatureNode {
                stype: VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_TIMELINE_SEMAPHORE_FEATURES,
                is_skia_owned_vulkan_struct: false,
                bools: &timeline_b,
            },
            AppFeatureNode {
                stype: VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_MAINTENANCE_4_FEATURES,
                is_skia_owned_vulkan_struct: false,
                bools: &maint4_b,
            },
            AppFeatureNode {
                stype: VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_MAINTENANCE_5_FEATURES,
                is_skia_owned_vulkan_struct: false,
                bools: &maint5_b,
            },
            AppFeatureNode {
                stype: 999_999, // unknown app extension struct
                is_skia_owned_vulkan_struct: false,
                bools: &[],
            },
        ];

        let plan = plan_features_to_enable(
            VK_API_VERSION_1_4,
            &q14.set_stypes,
            &saved,
            [VK_KHR_PUSH_DESCRIPTOR_EXT_NAME, VK_EXT_DESCRIPTOR_INDEXING_EXT_NAME],
            &app_nodes,
            &mut skia_bools,
            false,
        );

        // Promoted structs were dropped and folded into Vulkan11..14
        assert!(!plan.node_actions[0].keep_in_chain);
        assert!(!plan.node_actions[1].keep_in_chain);
        assert!(!plan.node_actions[2].keep_in_chain);
        assert!(!plan.node_actions[3].keep_in_chain);
        // Unknown struct retained
        assert!(plan.node_actions[4].keep_in_chain);

        // Folded feature bits verified
        assert_eq!(skia_bools.vulkan11[9], VK_TRUE); // protectedMemory
        assert_eq!(skia_bools.vulkan11[10], VK_TRUE); // samplerYcbcrConversion forced in 1.4
        assert_eq!(skia_bools.vulkan12[9], VK_TRUE); // descriptorIndexing alias
        assert_eq!(skia_bools.vulkan12[37], VK_TRUE); // timelineSemaphore
        assert_eq!(skia_bools.vulkan13[14], VK_TRUE); // maintenance4
        assert_eq!(skia_bools.vulkan13[9], VK_TRUE); // synchronization2
        assert_eq!(skia_bools.vulkan14[14], VK_TRUE); // dynamicRenderingLocalRead
        assert_eq!(skia_bools.vulkan14[15], VK_TRUE); // maintenance5
        assert_eq!(skia_bools.vulkan14[17], VK_TRUE); // pipelineProtectedAccess via protectedMemory!
        assert_eq!(skia_bools.vulkan14[19], VK_TRUE); // hostImageCopy preserved!
        assert_eq!(skia_bools.vulkan14[20], VK_TRUE); // pushDescriptor alias

        // Vulkan11..14 appended at end
        assert!(plan.append_skia_members[FeatureMemberSlot::Vulkan11 as usize]);
        assert!(plan.append_skia_members[FeatureMemberSlot::Vulkan12 as usize]);
        assert!(plan.append_skia_members[FeatureMemberSlot::Vulkan13 as usize]);
        assert!(plan.append_skia_members[FeatureMemberSlot::Vulkan14 as usize]);
    }

    #[test]
    fn stype_bool_counts_cover_all_structs() {
        assert_eq!(stype_bool_count(VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_1_FEATURES), 12);
        assert_eq!(stype_bool_count(VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_2_FEATURES), 47);
        assert_eq!(stype_bool_count(VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_3_FEATURES), 15);
        assert_eq!(stype_bool_count(VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_4_FEATURES), 21);
        assert_eq!(
            stype_bool_count(VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_DESCRIPTOR_INDEXING_FEATURES),
            20
        );
        assert_eq!(
            stype_bool_count(VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_LINE_RASTERIZATION_FEATURES),
            6
        );
        assert_eq!(stype_bool_count(0), 0);
        assert_eq!(stype_bool_count(123456), 0);
    }
}
