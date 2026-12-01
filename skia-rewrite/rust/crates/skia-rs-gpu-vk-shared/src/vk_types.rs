//! Core Vulkan and VMA scalar constants, bitmasks, and extension names matching
//! `include/third_party/vulkan/vulkan/vulkan_core.h`, `vulkan_android.h`, and
//! `third_party/externals/vulkanmemoryallocator/include/vk_mem_alloc.h`.

// ============================================================================
// Vulkan API versions
// ============================================================================

#[inline]
pub const fn vk_make_api_version(variant: u32, major: u32, minor: u32, patch: u32) -> u32 {
    (variant << 29) | (major << 22) | (minor << 12) | patch
}

#[inline]
pub const fn vk_api_version_variant(version: u32) -> u32 {
    version >> 29
}

#[inline]
pub const fn vk_api_version_major(version: u32) -> u32 {
    (version >> 22) & 0x7F
}

#[inline]
pub const fn vk_api_version_minor(version: u32) -> u32 {
    (version >> 12) & 0x3FF
}

#[inline]
pub const fn vk_api_version_patch(version: u32) -> u32 {
    version & 0xFFF
}

pub const VK_API_VERSION_1_0: u32 = vk_make_api_version(0, 1, 0, 0);
pub const VK_API_VERSION_1_1: u32 = vk_make_api_version(0, 1, 1, 0);
pub const VK_API_VERSION_1_2: u32 = vk_make_api_version(0, 1, 2, 0);
pub const VK_API_VERSION_1_3: u32 = vk_make_api_version(0, 1, 3, 0);
pub const VK_API_VERSION_1_4: u32 = vk_make_api_version(0, 1, 4, 0);

// ============================================================================
// VkBool32 / VkResult
// ============================================================================

pub const VK_FALSE: u32 = 0;
pub const VK_TRUE: u32 = 1;
pub const VK_SUCCESS: i32 = 0;

// ============================================================================
// VkDriverId
// ============================================================================

pub const VK_DRIVER_ID_NVIDIA_PROPRIETARY: u32 = 4;
pub const VK_DRIVER_ID_INTEL_PROPRIETARY_WINDOWS: u32 = 5;
pub const VK_DRIVER_ID_QUALCOMM_PROPRIETARY: u32 = 8;
pub const VK_DRIVER_ID_MOLTENVK: u32 = 14;

// ============================================================================
// VkMemoryPropertyFlagBits
// ============================================================================

pub const VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT: u32 = 0x0000_0001;
pub const VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT: u32 = 0x0000_0002;
pub const VK_MEMORY_PROPERTY_HOST_COHERENT_BIT: u32 = 0x0000_0004;
pub const VK_MEMORY_PROPERTY_HOST_CACHED_BIT: u32 = 0x0000_0008;
pub const VK_MEMORY_PROPERTY_LAZILY_ALLOCATED_BIT: u32 = 0x0000_0010;
pub const VK_MEMORY_PROPERTY_PROTECTED_BIT: u32 = 0x0000_0020;

// ============================================================================
// VkFormatFeatureFlagBits
// ============================================================================

pub const VK_FORMAT_FEATURE_SAMPLED_IMAGE_FILTER_LINEAR_BIT: u32 = 0x0000_1000;
pub const VK_FORMAT_FEATURE_MIDPOINT_CHROMA_SAMPLES_BIT: u32 = 0x0002_0000;
pub const VK_FORMAT_FEATURE_SAMPLED_IMAGE_YCBCR_CONVERSION_LINEAR_FILTER_BIT: u32 = 0x0004_0000;
pub const VK_FORMAT_FEATURE_SAMPLED_IMAGE_YCBCR_CONVERSION_SEPARATE_RECONSTRUCTION_FILTER_BIT:
    u32 = 0x0008_0000;
pub const VK_FORMAT_FEATURE_SAMPLED_IMAGE_YCBCR_CONVERSION_CHROMA_RECONSTRUCTION_EXPLICIT_FORCEABLE_BIT:
    u32 = 0x0020_0000;
pub const VK_FORMAT_FEATURE_COSITED_CHROMA_SAMPLES_BIT: u32 = 0x0080_0000;

// ============================================================================
// VkFilter / VkChromaLocation / YCbCr / Swizzle
// ============================================================================

pub const VK_FILTER_NEAREST: u32 = 0;
pub const VK_FILTER_LINEAR: u32 = 1;

pub const VK_CHROMA_LOCATION_COSITED_EVEN: u32 = 0;
pub const VK_CHROMA_LOCATION_MIDPOINT: u32 = 1;

pub const VK_SAMPLER_YCBCR_MODEL_CONVERSION_RGB_IDENTITY: u32 = 0;
pub const VK_SAMPLER_YCBCR_MODEL_CONVERSION_YCBCR_IDENTITY: u32 = 1;
pub const VK_SAMPLER_YCBCR_MODEL_CONVERSION_YCBCR_709: u32 = 2;
pub const VK_SAMPLER_YCBCR_MODEL_CONVERSION_YCBCR_601: u32 = 3;
pub const VK_SAMPLER_YCBCR_MODEL_CONVERSION_YCBCR_2020: u32 = 4;

pub const VK_SAMPLER_YCBCR_RANGE_ITU_FULL: u32 = 0;
pub const VK_SAMPLER_YCBCR_RANGE_ITU_NARROW: u32 = 1;

pub const VK_COMPONENT_SWIZZLE_IDENTITY: u32 = 0;
pub const VK_COMPONENT_SWIZZLE_ZERO: u32 = 1;
pub const VK_COMPONENT_SWIZZLE_ONE: u32 = 2;
pub const VK_COMPONENT_SWIZZLE_R: u32 = 3;
pub const VK_COMPONENT_SWIZZLE_G: u32 = 4;
pub const VK_COMPONENT_SWIZZLE_B: u32 = 5;
pub const VK_COMPONENT_SWIZZLE_A: u32 = 6;

// ============================================================================
// VkFormat constants
// ============================================================================

pub const VK_FORMAT_UNDEFINED: u32 = 0;
pub const VK_FORMAT_R4G4B4A4_UNORM_PACK16: u32 = 2;
pub const VK_FORMAT_B4G4R4A4_UNORM_PACK16: u32 = 3;
pub const VK_FORMAT_R5G6B5_UNORM_PACK16: u32 = 4;
pub const VK_FORMAT_B5G6R5_UNORM_PACK16: u32 = 5;
pub const VK_FORMAT_R8_UNORM: u32 = 9;
pub const VK_FORMAT_R8G8_UNORM: u32 = 16;
pub const VK_FORMAT_R8G8B8_UNORM: u32 = 23;
pub const VK_FORMAT_R8G8B8A8_UNORM: u32 = 37;
pub const VK_FORMAT_R8G8B8A8_SRGB: u32 = 43;
pub const VK_FORMAT_B8G8R8A8_UNORM: u32 = 44;
pub const VK_FORMAT_A2R10G10B10_UNORM_PACK32: u32 = 58;
pub const VK_FORMAT_A2B10G10R10_UNORM_PACK32: u32 = 64;
pub const VK_FORMAT_R16_UNORM: u32 = 70;
pub const VK_FORMAT_R16_SFLOAT: u32 = 76;
pub const VK_FORMAT_R16G16_UNORM: u32 = 77;
pub const VK_FORMAT_R16G16_SFLOAT: u32 = 83;
pub const VK_FORMAT_R16G16B16A16_UNORM: u32 = 91;
pub const VK_FORMAT_R16G16B16A16_SFLOAT: u32 = 97;
pub const VK_FORMAT_R32G32B32A32_SFLOAT: u32 = 109;
pub const VK_FORMAT_D16_UNORM: u32 = 124;
pub const VK_FORMAT_D32_SFLOAT: u32 = 126;
pub const VK_FORMAT_S8_UINT: u32 = 127;
pub const VK_FORMAT_D24_UNORM_S8_UINT: u32 = 129;
pub const VK_FORMAT_D32_SFLOAT_S8_UINT: u32 = 130;
pub const VK_FORMAT_BC1_RGB_UNORM_BLOCK: u32 = 131;
pub const VK_FORMAT_BC1_RGBA_UNORM_BLOCK: u32 = 133;
pub const VK_FORMAT_ETC2_R8G8B8_UNORM_BLOCK: u32 = 147;
pub const VK_FORMAT_G8_B8_R8_3PLANE_420_UNORM: u32 = 1_000_156_002;
pub const VK_FORMAT_G8_B8R8_2PLANE_420_UNORM: u32 = 1_000_156_003;
pub const VK_FORMAT_R10X6G10X6B10X6A10X6_UNORM_4PACK16: u32 = 1_000_156_009;
pub const VK_FORMAT_G10X6_B10X6R10X6_2PLANE_420_UNORM_3PACK16: u32 = 1_000_156_013;

// SkColorChannelFlag equivalents (from include/core/SkColor.h)
pub const SK_COLOR_CHANNEL_FLAG_RED: u32 = 1 << 0;
pub const SK_COLOR_CHANNEL_FLAG_GREEN: u32 = 1 << 1;
pub const SK_COLOR_CHANNEL_FLAG_BLUE: u32 = 1 << 2;
pub const SK_COLOR_CHANNEL_FLAG_ALPHA: u32 = 1 << 3;
pub const SK_COLOR_CHANNEL_FLAGS_RG: u32 = SK_COLOR_CHANNEL_FLAG_RED | SK_COLOR_CHANNEL_FLAG_GREEN;
pub const SK_COLOR_CHANNEL_FLAGS_RGB: u32 =
    SK_COLOR_CHANNEL_FLAG_RED | SK_COLOR_CHANNEL_FLAG_GREEN | SK_COLOR_CHANNEL_FLAG_BLUE;
pub const SK_COLOR_CHANNEL_FLAGS_RGBA: u32 =
    SK_COLOR_CHANNEL_FLAGS_RGB | SK_COLOR_CHANNEL_FLAG_ALPHA;

// ============================================================================
// Skia VulkanAlloc & VulkanMemoryAllocator flags
// ============================================================================

pub const VULKAN_ALLOC_NONCOHERENT_FLAG: u32 = 0x1;
pub const VULKAN_ALLOC_MAPPABLE_FLAG: u32 = 0x2;
pub const VULKAN_ALLOC_LAZILY_ALLOCATED_FLAG: u32 = 0x4;

pub const ALLOC_PROP_NONE: u32 = 0b0000;
pub const ALLOC_PROP_DEDICATED_ALLOCATION: u32 = 0b0001;
pub const ALLOC_PROP_LAZY_ALLOCATION: u32 = 0b0010;
pub const ALLOC_PROP_PERSISTENTLY_MAPPED: u32 = 0b0100;
pub const ALLOC_PROP_PROTECTED: u32 = 0b1000;

/// Mirrors `skgpu::VulkanMemoryAllocator::BufferUsage`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum BufferUsage {
    GpuOnly = 0,
    CpuWritesGpuReads = 1,
    TransfersFromCpuToGpu = 2,
    TransfersFromGpuToCpu = 3,
}

impl BufferUsage {
    #[inline]
    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::GpuOnly),
            1 => Some(Self::CpuWritesGpuReads),
            2 => Some(Self::TransfersFromCpuToGpu),
            3 => Some(Self::TransfersFromGpuToCpu),
            _ => None,
        }
    }
}

// ============================================================================
// VMA constants
// ============================================================================

pub const VMA_ALLOCATOR_CREATE_EXTERNALLY_SYNCHRONIZED_BIT: u32 = 0x0000_0001;
pub const VMA_ALLOCATOR_CREATE_KHR_DEDICATED_ALLOCATION_BIT: u32 = 0x0000_0002;
pub const VMA_ALLOCATION_CREATE_DEDICATED_MEMORY_BIT: u32 = 0x0000_0001;
pub const VMA_ALLOCATION_CREATE_MAPPED_BIT: u32 = 0x0000_0004;
pub const VMA_MEMORY_USAGE_UNKNOWN: u32 = 0;
pub const VMA_PREFERRED_LARGE_HEAP_BLOCK_SIZE: usize = 4 * 1024 * 1024;

// ============================================================================
// VkStructureType constants
// ============================================================================

pub const VK_STRUCTURE_TYPE_MAPPED_MEMORY_RANGE: u32 = 6;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_1_FEATURES: u32 = 49;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_2_FEATURES: u32 = 51;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_3_FEATURES: u32 = 53;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_4_FEATURES: u32 = 55;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_DYNAMIC_RENDERING_FEATURES: u32 = 1_000_044_003;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_MULTIVIEW_FEATURES: u32 = 1_000_053_001;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_DRAW_PARAMETERS_FEATURES: u32 = 1_000_063_000;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_TEXTURE_COMPRESSION_ASTC_HDR_FEATURES: u32 =
    1_000_066_000;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PIPELINE_ROBUSTNESS_FEATURES: u32 = 1_000_068_001;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_FLOAT16_INT8_FEATURES: u32 = 1_000_082_000;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_16BIT_STORAGE_FEATURES: u32 = 1_000_083_000;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_IMAGELESS_FRAMEBUFFER_FEATURES: u32 = 1_000_108_000;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VARIABLE_POINTERS_FEATURES: u32 = 1_000_120_000;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_INLINE_UNIFORM_BLOCK_FEATURES: u32 = 1_000_138_000;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PROTECTED_MEMORY_FEATURES: u32 = 1_000_145_001;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_BLEND_OPERATION_ADVANCED_FEATURES_EXT: u32 =
    1_000_148_000;
pub const VK_STRUCTURE_TYPE_SAMPLER_YCBCR_CONVERSION_CREATE_INFO: u32 = 1_000_156_000;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SAMPLER_YCBCR_CONVERSION_FEATURES: u32 = 1_000_156_004;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_DESCRIPTOR_INDEXING_FEATURES: u32 = 1_000_161_001;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_SUBGROUP_EXTENDED_TYPES_FEATURES: u32 =
    1_000_175_000;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_8BIT_STORAGE_FEATURES: u32 = 1_000_177_000;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_ATOMIC_INT64_FEATURES: u32 = 1_000_180_000;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VERTEX_ATTRIBUTE_DIVISOR_FEATURES: u32 = 1_000_190_002;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_TIMELINE_SEMAPHORE_FEATURES: u32 = 1_000_207_000;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_MEMORY_MODEL_FEATURES: u32 = 1_000_211_000;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_TERMINATE_INVOCATION_FEATURES: u32 =
    1_000_215_000;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SCALAR_BLOCK_LAYOUT_FEATURES: u32 = 1_000_221_000;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SUBGROUP_SIZE_CONTROL_FEATURES: u32 = 1_000_225_002;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_DYNAMIC_RENDERING_LOCAL_READ_FEATURES: u32 =
    1_000_232_000;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SEPARATE_DEPTH_STENCIL_LAYOUTS_FEATURES: u32 =
    1_000_241_000;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_UNIFORM_BUFFER_STANDARD_LAYOUT_FEATURES: u32 =
    1_000_253_000;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_BUFFER_DEVICE_ADDRESS_FEATURES: u32 = 1_000_257_000;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_LINE_RASTERIZATION_FEATURES: u32 = 1_000_259_000;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_HOST_QUERY_RESET_FEATURES: u32 = 1_000_261_000;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_INDEX_TYPE_UINT8_FEATURES: u32 = 1_000_265_000;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_EXTENDED_DYNAMIC_STATE_FEATURES_EXT: u32 =
    1_000_267_000;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_HOST_IMAGE_COPY_FEATURES: u32 = 1_000_270_000;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_DEMOTE_TO_HELPER_INVOCATION_FEATURES: u32 =
    1_000_276_000;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_INTEGER_DOT_PRODUCT_FEATURES: u32 =
    1_000_280_000;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PRIVATE_DATA_FEATURES: u32 = 1_000_295_000;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PIPELINE_CREATION_CACHE_CONTROL_FEATURES: u32 =
    1_000_297_000;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SYNCHRONIZATION_2_FEATURES: u32 = 1_000_314_007;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_GRAPHICS_PIPELINE_LIBRARY_FEATURES_EXT: u32 =
    1_000_320_000;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_ZERO_INITIALIZE_WORKGROUP_MEMORY_FEATURES: u32 =
    1_000_325_000;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_IMAGE_ROBUSTNESS_FEATURES: u32 = 1_000_335_000;
pub const VK_STRUCTURE_TYPE_DEVICE_FAULT_COUNTS_EXT: u32 = 1_000_341_001;
pub const VK_STRUCTURE_TYPE_DEVICE_FAULT_INFO_EXT: u32 = 1_000_341_002;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_RASTERIZATION_ORDER_ATTACHMENT_ACCESS_FEATURES_EXT:
    u32 = 1_000_342_000;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_RASTERIZATION_ORDER_ATTACHMENT_ACCESS_FEATURES_ARM:
    u32 = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_RASTERIZATION_ORDER_ATTACHMENT_ACCESS_FEATURES_EXT;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_RGBA10X6_FORMATS_FEATURES_EXT: u32 = 1_000_344_000;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VERTEX_INPUT_DYNAMIC_STATE_FEATURES_EXT: u32 =
    1_000_352_000;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_FRAME_BOUNDARY_FEATURES_EXT: u32 = 1_000_375_000;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_MULTISAMPLED_RENDER_TO_SINGLE_SAMPLED_FEATURES_EXT:
    u32 = 1_000_376_000;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_EXTENDED_DYNAMIC_STATE_2_FEATURES_EXT: u32 =
    1_000_377_000;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_GLOBAL_PRIORITY_QUERY_FEATURES: u32 = 1_000_388_000;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_MAINTENANCE_4_FEATURES: u32 = 1_000_413_000;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_SUBGROUP_ROTATE_FEATURES: u32 = 1_000_416_000;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_MAXIMAL_RECONVERGENCE_FEATURES_KHR: u32 =
    1_000_434_000;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PIPELINE_PROTECTED_ACCESS_FEATURES: u32 = 1_000_466_000;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_MAINTENANCE_5_FEATURES: u32 = 1_000_470_000;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_FLOAT_CONTROLS_2_FEATURES: u32 = 1_000_528_000;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_EXPECT_ASSUME_FEATURES: u32 = 1_000_544_000;
pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_MAINTENANCE_6_FEATURES: u32 = 1_000_545_000;

// ============================================================================
// Extension name constants (both &str and NUL-terminated &[u8] for zero-copy FFI)
// ============================================================================

macro_rules! def_vk_ext {
    ($name:ident, $cstr_name:ident, $lit:literal) => {
        pub const $name: &str = $lit;
        pub const $cstr_name: &[u8] = concat!($lit, "\0").as_bytes();
    };
}

def_vk_ext!(
    VK_KHR_CREATE_RENDERPASS_2_EXT_NAME,
    VK_KHR_CREATE_RENDERPASS_2_EXT_CSTR,
    "VK_KHR_create_renderpass2"
);
def_vk_ext!(
    VK_EXT_EXTENDED_DYNAMIC_STATE_EXT_NAME,
    VK_EXT_EXTENDED_DYNAMIC_STATE_EXT_CSTR,
    "VK_EXT_extended_dynamic_state"
);
def_vk_ext!(
    VK_EXT_EXTENDED_DYNAMIC_STATE_2_EXT_NAME,
    VK_EXT_EXTENDED_DYNAMIC_STATE_2_EXT_CSTR,
    "VK_EXT_extended_dynamic_state2"
);
def_vk_ext!(
    VK_EXT_VERTEX_INPUT_DYNAMIC_STATE_EXT_NAME,
    VK_EXT_VERTEX_INPUT_DYNAMIC_STATE_EXT_CSTR,
    "VK_EXT_vertex_input_dynamic_state"
);
def_vk_ext!(
    VK_EXT_DEVICE_FAULT_EXT_NAME,
    VK_EXT_DEVICE_FAULT_EXT_CSTR,
    "VK_EXT_device_fault"
);
def_vk_ext!(
    VK_EXT_HOST_IMAGE_COPY_EXT_NAME,
    VK_EXT_HOST_IMAGE_COPY_EXT_CSTR,
    "VK_EXT_host_image_copy"
);
def_vk_ext!(
    VK_ANDROID_EXTERNAL_MEMORY_AHB_EXT_NAME,
    VK_ANDROID_EXTERNAL_MEMORY_AHB_EXT_CSTR,
    "VK_ANDROID_external_memory_android_hardware_buffer"
);
def_vk_ext!(
    VK_ARM_RASTERIZATION_ORDER_ATTACHMENT_ACCESS_EXT_NAME,
    VK_ARM_RASTERIZATION_ORDER_ATTACHMENT_ACCESS_EXT_CSTR,
    "VK_ARM_rasterization_order_attachment_access"
);
def_vk_ext!(
    VK_EXT_RASTERIZATION_ORDER_ATTACHMENT_ACCESS_EXT_NAME,
    VK_EXT_RASTERIZATION_ORDER_ATTACHMENT_ACCESS_EXT_CSTR,
    "VK_EXT_rasterization_order_attachment_access"
);
def_vk_ext!(
    VK_EXT_BLEND_OPERATION_ADVANCED_EXT_NAME,
    VK_EXT_BLEND_OPERATION_ADVANCED_EXT_CSTR,
    "VK_EXT_blend_operation_advanced"
);
def_vk_ext!(
    VK_EXT_GRAPHICS_PIPELINE_LIBRARY_EXT_NAME,
    VK_EXT_GRAPHICS_PIPELINE_LIBRARY_EXT_CSTR,
    "VK_EXT_graphics_pipeline_library"
);
def_vk_ext!(
    VK_EXT_RGBA10X6_FORMATS_EXT_NAME,
    VK_EXT_RGBA10X6_FORMATS_EXT_CSTR,
    "VK_EXT_rgba10x6_formats"
);
def_vk_ext!(
    VK_KHR_SYNCHRONIZATION_2_EXT_NAME,
    VK_KHR_SYNCHRONIZATION_2_EXT_CSTR,
    "VK_KHR_synchronization2"
);
def_vk_ext!(
    VK_KHR_DYNAMIC_RENDERING_EXT_NAME,
    VK_KHR_DYNAMIC_RENDERING_EXT_CSTR,
    "VK_KHR_dynamic_rendering"
);
def_vk_ext!(
    VK_KHR_DYNAMIC_RENDERING_LOCAL_READ_EXT_NAME,
    VK_KHR_DYNAMIC_RENDERING_LOCAL_READ_EXT_CSTR,
    "VK_KHR_dynamic_rendering_local_read"
);
def_vk_ext!(
    VK_EXT_MULTISAMPLED_RENDER_TO_SINGLE_SAMPLED_EXT_NAME,
    VK_EXT_MULTISAMPLED_RENDER_TO_SINGLE_SAMPLED_EXT_CSTR,
    "VK_EXT_multisampled_render_to_single_sampled"
);
def_vk_ext!(
    VK_EXT_PIPELINE_CREATION_CACHE_CONTROL_EXT_NAME,
    VK_EXT_PIPELINE_CREATION_CACHE_CONTROL_EXT_CSTR,
    "VK_EXT_pipeline_creation_cache_control"
);
def_vk_ext!(
    VK_EXT_PIPELINE_PROTECTED_ACCESS_EXT_NAME,
    VK_EXT_PIPELINE_PROTECTED_ACCESS_EXT_CSTR,
    "VK_EXT_pipeline_protected_access"
);
def_vk_ext!(
    VK_EXT_SUBGROUP_SIZE_CONTROL_EXT_NAME,
    VK_EXT_SUBGROUP_SIZE_CONTROL_EXT_CSTR,
    "VK_EXT_subgroup_size_control"
);
def_vk_ext!(
    VK_KHR_SHADER_MAXIMAL_RECONVERGENCE_EXT_NAME,
    VK_KHR_SHADER_MAXIMAL_RECONVERGENCE_EXT_CSTR,
    "VK_KHR_shader_maximal_reconvergence"
);
def_vk_ext!(
    VK_KHR_DRIVER_PROPERTIES_EXT_NAME,
    VK_KHR_DRIVER_PROPERTIES_EXT_CSTR,
    "VK_KHR_driver_properties"
);
def_vk_ext!(
    VK_EXT_LOAD_STORE_OP_NONE_EXT_NAME,
    VK_EXT_LOAD_STORE_OP_NONE_EXT_CSTR,
    "VK_EXT_load_store_op_none"
);
def_vk_ext!(
    VK_KHR_LOAD_STORE_OP_NONE_EXT_NAME,
    VK_KHR_LOAD_STORE_OP_NONE_EXT_CSTR,
    "VK_KHR_load_store_op_none"
);
def_vk_ext!(
    VK_EXT_CONSERVATIVE_RASTERIZATION_EXT_NAME,
    VK_EXT_CONSERVATIVE_RASTERIZATION_EXT_CSTR,
    "VK_EXT_conservative_rasterization"
);
def_vk_ext!(
    VK_KHR_PIPELINE_LIBRARY_EXT_NAME,
    VK_KHR_PIPELINE_LIBRARY_EXT_CSTR,
    "VK_KHR_pipeline_library"
);
def_vk_ext!(
    VK_KHR_COPY_COMMANDS_2_EXT_NAME,
    VK_KHR_COPY_COMMANDS_2_EXT_CSTR,
    "VK_KHR_copy_commands2"
);
def_vk_ext!(
    VK_KHR_FORMAT_FEATURE_FLAGS_2_EXT_NAME,
    VK_KHR_FORMAT_FEATURE_FLAGS_2_EXT_CSTR,
    "VK_KHR_format_feature_flags2"
);
def_vk_ext!(
    VK_KHR_DEPTH_STENCIL_RESOLVE_EXT_NAME,
    VK_KHR_DEPTH_STENCIL_RESOLVE_EXT_CSTR,
    "VK_KHR_depth_stencil_resolve"
);
def_vk_ext!(
    VK_EXT_QUEUE_FAMILY_FOREIGN_EXT_NAME,
    VK_EXT_QUEUE_FAMILY_FOREIGN_EXT_CSTR,
    "VK_EXT_queue_family_foreign"
);
def_vk_ext!(
    VK_KHR_SHADER_DRAW_PARAMETERS_EXT_NAME,
    VK_KHR_SHADER_DRAW_PARAMETERS_EXT_CSTR,
    "VK_KHR_shader_draw_parameters"
);
def_vk_ext!(
    VK_KHR_DRAW_INDIRECT_COUNT_EXT_NAME,
    VK_KHR_DRAW_INDIRECT_COUNT_EXT_CSTR,
    "VK_KHR_draw_indirect_count"
);
def_vk_ext!(
    VK_KHR_SAMPLER_MIRROR_CLAMP_TO_EDGE_EXT_NAME,
    VK_KHR_SAMPLER_MIRROR_CLAMP_TO_EDGE_EXT_CSTR,
    "VK_KHR_sampler_mirror_clamp_to_edge"
);
def_vk_ext!(
    VK_EXT_DESCRIPTOR_INDEXING_EXT_NAME,
    VK_EXT_DESCRIPTOR_INDEXING_EXT_CSTR,
    "VK_EXT_descriptor_indexing"
);
def_vk_ext!(
    VK_EXT_SAMPLER_FILTER_MINMAX_EXT_NAME,
    VK_EXT_SAMPLER_FILTER_MINMAX_EXT_CSTR,
    "VK_EXT_sampler_filter_minmax"
);
def_vk_ext!(
    VK_EXT_SHADER_VIEWPORT_INDEX_LAYER_EXT_NAME,
    VK_EXT_SHADER_VIEWPORT_INDEX_LAYER_EXT_CSTR,
    "VK_EXT_shader_viewport_index_layer"
);
def_vk_ext!(
    VK_KHR_PUSH_DESCRIPTOR_EXT_NAME,
    VK_KHR_PUSH_DESCRIPTOR_EXT_CSTR,
    "VK_KHR_push_descriptor"
);
def_vk_ext!(
    VK_EXT_FRAME_BOUNDARY_EXT_NAME,
    VK_EXT_FRAME_BOUNDARY_EXT_CSTR,
    "VK_EXT_frame_boundary"
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn api_version_macros_match_vulkan_spec() {
        assert_eq!(VK_API_VERSION_1_0, (1 << 22));
        assert_eq!(VK_API_VERSION_1_1, (1 << 22) | (1 << 12));
        assert_eq!(VK_API_VERSION_1_2, (1 << 22) | (2 << 12));
        assert_eq!(VK_API_VERSION_1_3, (1 << 22) | (3 << 12));
        assert_eq!(VK_API_VERSION_1_4, (1 << 22) | (4 << 12));

        let v = vk_make_api_version(2, 1, 3, 275);
        assert_eq!(vk_api_version_variant(v), 2);
        assert_eq!(vk_api_version_major(v), 1);
        assert_eq!(vk_api_version_minor(v), 3);
        assert_eq!(vk_api_version_patch(v), 275);
    }

    #[test]
    fn buffer_usage_roundtrip() {
        assert_eq!(BufferUsage::from_u32(0), Some(BufferUsage::GpuOnly));
        assert_eq!(BufferUsage::from_u32(1), Some(BufferUsage::CpuWritesGpuReads));
        assert_eq!(BufferUsage::from_u32(2), Some(BufferUsage::TransfersFromCpuToGpu));
        assert_eq!(BufferUsage::from_u32(3), Some(BufferUsage::TransfersFromGpuToCpu));
        assert_eq!(BufferUsage::from_u32(4), None);
    }
}
