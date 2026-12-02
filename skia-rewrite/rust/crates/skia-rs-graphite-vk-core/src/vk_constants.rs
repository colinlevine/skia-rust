//! Vulkan and Graphite-Vulkan scalar constants, bitmasks, vendor IDs, and driver IDs
//! matching `include/third_party/vulkan/vulkan/vulkan_core.h`,
//! `src/gpu/vk/VulkanUtilsPriv.h`, and `src/gpu/graphite/vk/*.h`.

// Re-export shared Vulkan constants where convenient.
pub use skia_rs_gpu_vk_shared::vk_types::{
    VK_API_VERSION_1_0, VK_API_VERSION_1_1, VK_API_VERSION_1_2, VK_API_VERSION_1_3,
    VK_API_VERSION_1_4, VK_CHROMA_LOCATION_COSITED_EVEN, VK_CHROMA_LOCATION_MIDPOINT,
    VK_COMPONENT_SWIZZLE_A, VK_COMPONENT_SWIZZLE_B, VK_COMPONENT_SWIZZLE_G,
    VK_COMPONENT_SWIZZLE_IDENTITY, VK_COMPONENT_SWIZZLE_ONE, VK_COMPONENT_SWIZZLE_R,
    VK_COMPONENT_SWIZZLE_ZERO, VK_DRIVER_ID_INTEL_PROPRIETARY_WINDOWS,
    VK_DRIVER_ID_NVIDIA_PROPRIETARY, VK_DRIVER_ID_QUALCOMM_PROPRIETARY, VK_FALSE, VK_FILTER_LINEAR,
    VK_FILTER_NEAREST, VK_FORMAT_FEATURE_SAMPLED_IMAGE_FILTER_LINEAR_BIT,
    VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT, VK_MEMORY_PROPERTY_HOST_CACHED_BIT,
    VK_MEMORY_PROPERTY_HOST_COHERENT_BIT, VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT,
    VK_MEMORY_PROPERTY_LAZILY_ALLOCATED_BIT, VK_MEMORY_PROPERTY_PROTECTED_BIT,
    VK_SAMPLER_YCBCR_MODEL_CONVERSION_RGB_IDENTITY, VK_SAMPLER_YCBCR_MODEL_CONVERSION_YCBCR_2020,
    VK_SAMPLER_YCBCR_MODEL_CONVERSION_YCBCR_601, VK_SAMPLER_YCBCR_MODEL_CONVERSION_YCBCR_709,
    VK_SAMPLER_YCBCR_MODEL_CONVERSION_YCBCR_IDENTITY, VK_SAMPLER_YCBCR_RANGE_ITU_FULL,
    VK_SAMPLER_YCBCR_RANGE_ITU_NARROW, VK_SUCCESS, VK_TRUE,
};

// ============================================================================
// Vulkan Vendor / Device / Driver IDs (`src/gpu/vk/VulkanUtilsPriv.h`)
// ============================================================================

pub const K_AMD_VK_VENDOR: u32 = 0x1002;
pub const K_ARM_VK_VENDOR: u32 = 0x13B5;
pub const K_BROADCOM_VK_VENDOR: u32 = 0x14E4;
pub const K_GOOGLE_VK_VENDOR: u32 = 0x1AE0;
pub const K_IMAGINATION_VK_VENDOR: u32 = 0x1010;
pub const K_INTEL_VK_VENDOR: u32 = 0x8086;
pub const K_NVIDIA_VK_VENDOR: u32 = 0x10DE;
pub const K_QUALCOMM_VK_VENDOR: u32 = 0x5143;
pub const K_SAMSUNG_VK_VENDOR: u32 = 0x144D;
pub const K_VERISILICON_VK_VENDOR: u32 = 0x10002;

pub const K_SWIFTSHADER_DEVICE_ID: u32 = 0xC0DE;

pub const VK_DRIVER_ID_AMD_PROPRIETARY: u32 = 1;
pub const VK_DRIVER_ID_INTEL_OPEN_SOURCE_MESA: u32 = 6;
pub const VK_DRIVER_ID_IMAGINATION_PROPRIETARY: u32 = 7;
pub const VK_DRIVER_ID_ARM_PROPRIETARY: u32 = 9;
pub const VK_DRIVER_ID_GOOGLE_SWIFTSHADER: u32 = 10;
pub const VK_DRIVER_ID_BROADCOM_PROPRIETARY: u32 = 12;
pub const VK_DRIVER_ID_VERISILICON_PROPRIETARY: u32 = 17;
pub const VK_DRIVER_ID_SAMSUNG_PROPRIETARY: u32 = 21;

// ============================================================================
// VkResult codes
// ============================================================================

pub const VK_INCOMPLETE: i32 = 5;
pub const VK_ERROR_OUT_OF_HOST_MEMORY: i32 = -1;
pub const VK_ERROR_OUT_OF_DEVICE_MEMORY: i32 = -2;
pub const VK_ERROR_DEVICE_LOST: i32 = -4;
pub const VK_ERROR_FORMAT_NOT_SUPPORTED: i32 = -11;
pub const VK_ERROR_UNKNOWN: i32 = -13;

// ============================================================================
// Queue family / Attachment / Mip / UUID / Pipeline cache constants
// ============================================================================

pub const VK_QUEUE_FAMILY_IGNORED: u32 = !0u32;
pub const VK_QUEUE_FAMILY_EXTERNAL: u32 = !1u32;
pub const VK_QUEUE_FAMILY_FOREIGN_EXT: u32 = !2u32;
pub const VK_ATTACHMENT_UNUSED: u32 = !0u32;
pub const VK_REMAINING_MIP_LEVELS: u32 = !0u32;
pub const VK_LOD_CLAMP_NONE: f32 = 1000.0;
pub const VK_UUID_SIZE: usize = 16;
pub const VK_PIPELINE_CACHE_HEADER_VERSION_ONE: u32 = 1;
pub const VK_PIPELINE_CACHE_V1_HEADER_SIZE: usize = 4 * 4 + VK_UUID_SIZE; // 32 bytes

// ============================================================================
// VkFormat constants (all 44 formats in VK_FORMAT_MAPPING + UNDEFINED)
// ============================================================================

pub const VK_FORMAT_UNDEFINED: u32 = 0;
pub const VK_FORMAT_R4G4B4A4_UNORM_PACK16: u32 = 2;
pub const VK_FORMAT_B4G4R4A4_UNORM_PACK16: u32 = 3;
pub const VK_FORMAT_R5G6B5_UNORM_PACK16: u32 = 4;
pub const VK_FORMAT_B5G6R5_UNORM_PACK16: u32 = 5;
pub const VK_FORMAT_R8_UNORM: u32 = 9;
pub const VK_FORMAT_R8G8_UNORM: u32 = 16;
pub const VK_FORMAT_R8G8B8_UNORM: u32 = 23;
pub const VK_FORMAT_R8G8B8_SRGB: u32 = 29;
pub const VK_FORMAT_B8G8R8_UNORM: u32 = 30;
pub const VK_FORMAT_R8G8B8A8_UNORM: u32 = 37;
pub const VK_FORMAT_R8G8B8A8_SRGB: u32 = 43;
pub const VK_FORMAT_B8G8R8A8_UNORM: u32 = 44;
pub const VK_FORMAT_B8G8R8A8_SRGB: u32 = 50;
pub const VK_FORMAT_A2R10G10B10_UNORM_PACK32: u32 = 58;
pub const VK_FORMAT_A2B10G10R10_UNORM_PACK32: u32 = 64;
pub const VK_FORMAT_R16_UNORM: u32 = 70;
pub const VK_FORMAT_R16_SFLOAT: u32 = 76;
pub const VK_FORMAT_R16G16_UNORM: u32 = 77;
pub const VK_FORMAT_R16G16_SFLOAT: u32 = 83;
pub const VK_FORMAT_R16G16B16_UNORM: u32 = 84;
pub const VK_FORMAT_R16G16B16_SFLOAT: u32 = 90;
pub const VK_FORMAT_R16G16B16A16_UNORM: u32 = 91;
pub const VK_FORMAT_R16G16B16A16_SFLOAT: u32 = 97;
pub const VK_FORMAT_R32_SFLOAT: u32 = 100;
pub const VK_FORMAT_R32G32_SFLOAT: u32 = 103;
pub const VK_FORMAT_R32G32B32_SFLOAT: u32 = 106;
pub const VK_FORMAT_R32G32B32A32_SFLOAT: u32 = 109;
pub const VK_FORMAT_D16_UNORM: u32 = 124;
pub const VK_FORMAT_D32_SFLOAT: u32 = 126;
pub const VK_FORMAT_S8_UINT: u32 = 127;
pub const VK_FORMAT_D24_UNORM_S8_UINT: u32 = 129;
pub const VK_FORMAT_D32_SFLOAT_S8_UINT: u32 = 130;
pub const VK_FORMAT_BC1_RGB_UNORM_BLOCK: u32 = 131;
pub const VK_FORMAT_BC1_RGBA_UNORM_BLOCK: u32 = 133;
pub const VK_FORMAT_BC1_RGBA_SRGB_BLOCK: u32 = 134;
pub const VK_FORMAT_ETC2_R8G8B8_UNORM_BLOCK: u32 = 147;
pub const VK_FORMAT_ETC2_R8G8B8_SRGB_BLOCK: u32 = 148;
pub const VK_FORMAT_G8_B8_R8_3PLANE_420_UNORM: u32 = 1_000_156_002;
pub const VK_FORMAT_G8_B8R8_2PLANE_420_UNORM: u32 = 1_000_156_003;
pub const VK_FORMAT_G8_B8_R8_3PLANE_422_UNORM: u32 = 1_000_156_004;
pub const VK_FORMAT_G8_B8R8_2PLANE_422_UNORM: u32 = 1_000_156_005;
pub const VK_FORMAT_G8_B8_R8_3PLANE_444_UNORM: u32 = 1_000_156_006;
pub const VK_FORMAT_R10X6G10X6B10X6A10X6_UNORM_4PACK16: u32 = 1_000_156_009;
pub const VK_FORMAT_G10X6_B10X6R10X6_2PLANE_420_UNORM_3PACK16: u32 = 1_000_156_013;
pub const VK_FORMAT_G10X6_B10X6R10X6_2PLANE_422_UNORM_3PACK16: u32 = 1_000_156_015;
pub const VK_FORMAT_G8_B8R8_2PLANE_444_UNORM: u32 = 1_000_330_000;
pub const VK_FORMAT_G10X6_B10X6R10X6_2PLANE_444_UNORM_3PACK16: u32 = 1_000_330_001;

// ============================================================================
// VkImageTiling / VkSharingMode / VkImageLayout
// ============================================================================

pub const VK_IMAGE_TILING_OPTIMAL: u32 = 0;
pub const VK_IMAGE_TILING_LINEAR: u32 = 1;

pub const VK_SHARING_MODE_EXCLUSIVE: u32 = 0;
pub const VK_SHARING_MODE_CONCURRENT: u32 = 1;

pub const VK_IMAGE_LAYOUT_UNDEFINED: u32 = 0;
pub const VK_IMAGE_LAYOUT_GENERAL: u32 = 1;
pub const VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL: u32 = 2;
pub const VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL: u32 = 3;
pub const VK_IMAGE_LAYOUT_DEPTH_STENCIL_READ_ONLY_OPTIMAL: u32 = 4;
pub const VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL: u32 = 5;
pub const VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL: u32 = 6;
pub const VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL: u32 = 7;
pub const VK_IMAGE_LAYOUT_PREINITIALIZED: u32 = 8;
pub const VK_IMAGE_LAYOUT_PRESENT_SRC_KHR: u32 = 1_000_001_002;

// ============================================================================
// VkImageUsageFlagBits / VkImageCreateFlagBits / VkImageAspectFlagBits
// ============================================================================

pub const VK_IMAGE_USAGE_TRANSFER_SRC_BIT: u32 = 0x0000_0001;
pub const VK_IMAGE_USAGE_TRANSFER_DST_BIT: u32 = 0x0000_0002;
pub const VK_IMAGE_USAGE_SAMPLED_BIT: u32 = 0x0000_0004;
pub const VK_IMAGE_USAGE_STORAGE_BIT: u32 = 0x0000_0008;
pub const VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT: u32 = 0x0000_0010;
pub const VK_IMAGE_USAGE_DEPTH_STENCIL_ATTACHMENT_BIT: u32 = 0x0000_0020;
pub const VK_IMAGE_USAGE_TRANSIENT_ATTACHMENT_BIT: u32 = 0x0000_0040;
pub const VK_IMAGE_USAGE_INPUT_ATTACHMENT_BIT: u32 = 0x0000_0080;
pub const VK_IMAGE_USAGE_HOST_TRANSFER_BIT: u32 = 0x0040_0000;

pub const VK_IMAGE_CREATE_PROTECTED_BIT: u32 = 0x0000_0800;
pub const VK_IMAGE_CREATE_MULTISAMPLED_RENDER_TO_SINGLE_SAMPLED_BIT_EXT: u32 = 0x0004_0000;

pub const VK_IMAGE_ASPECT_COLOR_BIT: u32 = 0x0000_0001;
pub const VK_IMAGE_ASPECT_DEPTH_BIT: u32 = 0x0000_0002;
pub const VK_IMAGE_ASPECT_STENCIL_BIT: u32 = 0x0000_0004;

// ============================================================================
// VkFormatFeatureFlagBits / VkSampleCountFlagBits
// ============================================================================

pub const VK_FORMAT_FEATURE_SAMPLED_IMAGE_BIT: u32 = 0x0000_0001;
pub const VK_FORMAT_FEATURE_STORAGE_IMAGE_BIT: u32 = 0x0000_0002;
pub const VK_FORMAT_FEATURE_COLOR_ATTACHMENT_BIT: u32 = 0x0000_0080;
pub const VK_FORMAT_FEATURE_COLOR_ATTACHMENT_BLEND_BIT: u32 = 0x0000_0100;
pub const VK_FORMAT_FEATURE_DEPTH_STENCIL_ATTACHMENT_BIT: u32 = 0x0000_0200;
pub const VK_FORMAT_FEATURE_TRANSFER_SRC_BIT: u32 = 0x0000_4000;
pub const VK_FORMAT_FEATURE_TRANSFER_DST_BIT: u32 = 0x0000_8000;

pub const VK_SAMPLE_COUNT_1_BIT: u32 = 0x0000_0001;
pub const VK_SAMPLE_COUNT_2_BIT: u32 = 0x0000_0002;
pub const VK_SAMPLE_COUNT_4_BIT: u32 = 0x0000_0004;
pub const VK_SAMPLE_COUNT_8_BIT: u32 = 0x0000_0008;
pub const VK_SAMPLE_COUNT_16_BIT: u32 = 0x0000_0010;
pub const VK_SAMPLE_COUNTS_UP_TO_16: u32 = VK_SAMPLE_COUNT_1_BIT
    | VK_SAMPLE_COUNT_2_BIT
    | VK_SAMPLE_COUNT_4_BIT
    | VK_SAMPLE_COUNT_8_BIT
    | VK_SAMPLE_COUNT_16_BIT;

// ============================================================================
// VkPipelineStageFlagBits / VkShaderStageFlagBits / VkAccessFlagBits
// ============================================================================

pub const VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT: u32 = 0x0000_0001;
pub const VK_PIPELINE_STAGE_DRAW_INDIRECT_BIT: u32 = 0x0000_0002;
pub const VK_PIPELINE_STAGE_VERTEX_INPUT_BIT: u32 = 0x0000_0004;
pub const VK_PIPELINE_STAGE_VERTEX_SHADER_BIT: u32 = 0x0000_0008;
pub const VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT: u32 = 0x0000_0080;
pub const VK_PIPELINE_STAGE_LATE_FRAGMENT_TESTS_BIT: u32 = 0x0000_0200;
pub const VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT: u32 = 0x0000_0400;
pub const VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT: u32 = 0x0000_0800;
pub const VK_PIPELINE_STAGE_TRANSFER_BIT: u32 = 0x0000_1000;
pub const VK_PIPELINE_STAGE_HOST_BIT: u32 = 0x0000_4000;
pub const VK_PIPELINE_STAGE_ALL_COMMANDS_BIT: u32 = 0x0001_0000;

pub const VK_SHADER_STAGE_VERTEX_BIT: u32 = 0x0000_0001;
pub const VK_SHADER_STAGE_FRAGMENT_BIT: u32 = 0x0000_0010;
pub const VK_SHADER_STAGE_COMPUTE_BIT: u32 = 0x0000_0020;

pub const VK_ACCESS_INDIRECT_COMMAND_READ_BIT: u32 = 0x0000_0001;
pub const VK_ACCESS_INDEX_READ_BIT: u32 = 0x0000_0002;
pub const VK_ACCESS_VERTEX_ATTRIBUTE_READ_BIT: u32 = 0x0000_0004;
pub const VK_ACCESS_UNIFORM_READ_BIT: u32 = 0x0000_0008;
pub const VK_ACCESS_INPUT_ATTACHMENT_READ_BIT: u32 = 0x0000_0010;
pub const VK_ACCESS_SHADER_READ_BIT: u32 = 0x0000_0020;
pub const VK_ACCESS_SHADER_WRITE_BIT: u32 = 0x0000_0040;
pub const VK_ACCESS_COLOR_ATTACHMENT_READ_BIT: u32 = 0x0000_0080;
pub const VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT: u32 = 0x0000_0100;
pub const VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT: u32 = 0x0000_0400;
pub const VK_ACCESS_TRANSFER_READ_BIT: u32 = 0x0000_0800;
pub const VK_ACCESS_TRANSFER_WRITE_BIT: u32 = 0x0000_1000;
pub const VK_ACCESS_HOST_READ_BIT: u32 = 0x0000_2000;
pub const VK_ACCESS_HOST_WRITE_BIT: u32 = 0x0000_4000;
pub const VK_ACCESS_COLOR_ATTACHMENT_READ_NONCOHERENT_BIT_EXT: u32 = 0x0008_0000;

pub const VK_DEPENDENCY_BY_REGION_BIT: u32 = 0x0000_0001;

// ============================================================================
// VkDescriptorType / VkBufferUsageFlagBits / VkBufferCreateFlagBits
// ============================================================================

pub const VK_DESCRIPTOR_TYPE_SAMPLER: u32 = 0;
pub const VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER: u32 = 1;
pub const VK_DESCRIPTOR_TYPE_SAMPLED_IMAGE: u32 = 2;
pub const VK_DESCRIPTOR_TYPE_STORAGE_IMAGE: u32 = 3;
pub const VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER: u32 = 6;
pub const VK_DESCRIPTOR_TYPE_STORAGE_BUFFER: u32 = 7;
pub const VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER_DYNAMIC: u32 = 8;
pub const VK_DESCRIPTOR_TYPE_STORAGE_BUFFER_DYNAMIC: u32 = 9;
pub const VK_DESCRIPTOR_TYPE_INPUT_ATTACHMENT: u32 = 10;

pub const VK_BUFFER_CREATE_PROTECTED_BIT: u32 = 0x0000_0008;

pub const VK_BUFFER_USAGE_TRANSFER_SRC_BIT: u32 = 0x0000_0001;
pub const VK_BUFFER_USAGE_TRANSFER_DST_BIT: u32 = 0x0000_0002;
pub const VK_BUFFER_USAGE_UNIFORM_BUFFER_BIT: u32 = 0x0000_0010;
pub const VK_BUFFER_USAGE_STORAGE_BUFFER_BIT: u32 = 0x0000_0020;
pub const VK_BUFFER_USAGE_INDEX_BUFFER_BIT: u32 = 0x0000_0040;
pub const VK_BUFFER_USAGE_VERTEX_BUFFER_BIT: u32 = 0x0000_0080;
pub const VK_BUFFER_USAGE_INDIRECT_BUFFER_BIT: u32 = 0x0000_0100;

// ============================================================================
// VkSampler / VkFilter / VkRenderPass / VkSubgroup constants
// ============================================================================

pub const VK_FILTER_CUBIC_EXT: u32 = 1_000_015_000;

pub const VK_SAMPLER_ADDRESS_MODE_REPEAT: u32 = 0;
pub const VK_SAMPLER_ADDRESS_MODE_MIRRORED_REPEAT: u32 = 1;
pub const VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE: u32 = 2;
pub const VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_BORDER: u32 = 3;

pub const VK_SAMPLER_MIPMAP_MODE_NEAREST: u32 = 0;
pub const VK_SAMPLER_MIPMAP_MODE_LINEAR: u32 = 1;

pub const VK_COMPARE_OP_NEVER: u32 = 0;
pub const VK_BORDER_COLOR_FLOAT_TRANSPARENT_BLACK: u32 = 0;

pub const VK_ATTACHMENT_LOAD_OP_LOAD: u32 = 0;
pub const VK_ATTACHMENT_LOAD_OP_CLEAR: u32 = 1;
pub const VK_ATTACHMENT_LOAD_OP_DONT_CARE: u32 = 2;

pub const VK_ATTACHMENT_STORE_OP_STORE: u32 = 0;
pub const VK_ATTACHMENT_STORE_OP_DONT_CARE: u32 = 1;

pub const VK_PIPELINE_BIND_POINT_GRAPHICS: u32 = 0;
pub const VK_SUBPASS_DESCRIPTION_RASTERIZATION_ORDER_ATTACHMENT_COLOR_ACCESS_BIT_EXT: u32 =
    0x0000_0010;
pub const VK_RESOLVE_MODE_SAMPLE_ZERO_BIT: u32 = 0x0000_0001;

pub const VK_SUBGROUP_FEATURE_BASIC_BIT: u32 = 0x0000_0001;
pub const VK_SUBGROUP_FEATURE_VOTE_BIT: u32 = 0x0000_0002;
pub const VK_SUBGROUP_FEATURE_ARITHMETIC_BIT: u32 = 0x0000_0004;
pub const VK_SUBGROUP_FEATURE_BALLOT_BIT: u32 = 0x0000_0008;
pub const VK_SUBGROUP_FEATURE_SHUFFLE_BIT: u32 = 0x0000_0010;
pub const K_REQUIRED_SUBGROUP_OPS: u32 = VK_SUBGROUP_FEATURE_BASIC_BIT
    | VK_SUBGROUP_FEATURE_VOTE_BIT
    | VK_SUBGROUP_FEATURE_ARITHMETIC_BIT
    | VK_SUBGROUP_FEATURE_BALLOT_BIT
    | VK_SUBGROUP_FEATURE_SHUFFLE_BIT;

// ============================================================================
// Graphite Vulkan GraphicsPipeline binding/set indices & Caps defaults
// ============================================================================

pub const K_COMBINED_UNIFORM_INDEX: i32 = 0;
pub const K_STORAGE_BUFFER_INDEX: i32 = 1;
pub const K_DST_AS_INPUT_DESC_SET_INDEX: i32 = 0;
pub const K_UNIFORM_BUFFER_DESC_SET_INDEX: i32 = 1;
pub const K_TEXTURE_BIND_DESC_SET_INDEX: i32 = 2;

pub const K_DEFAULT_MAX_STORAGE_BUFFER_BYTES: u64 = 128 * 1024 * 1024;

// ============================================================================
// Graphite enum discriminants matching C++ headers
// ============================================================================

/// Matches `skgpu::graphite::LoadOp : uint8_t`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum LoadOp {
    Load = 0,
    Clear = 1,
    #[default]
    Discard = 2,
}

impl LoadOp {
    #[inline]
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Load),
            1 => Some(Self::Clear),
            2 => Some(Self::Discard),
            _ => None,
        }
    }
}

/// Matches `skgpu::graphite::StoreOp : uint8_t`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum StoreOp {
    Store = 0,
    #[default]
    Discard = 1,
}

impl StoreOp {
    #[inline]
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Store),
            1 => Some(Self::Discard),
            _ => None,
        }
    }
}

/// Matches `skgpu::graphite::DescriptorType : uint8_t`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum DescriptorType {
    UniformBuffer = 0,
    UniformBufferDynamic = 1,
    TextureSampler = 2,
    Texture = 3,
    CombinedTextureSampler = 4,
    StorageBuffer = 5,
    StorageBufferDynamic = 6,
    InputAttachment = 7,
    StorageTexture = 8,
}

impl DescriptorType {
    #[inline]
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::UniformBuffer),
            1 => Some(Self::UniformBufferDynamic),
            2 => Some(Self::TextureSampler),
            3 => Some(Self::Texture),
            4 => Some(Self::CombinedTextureSampler),
            5 => Some(Self::StorageBuffer),
            6 => Some(Self::StorageBufferDynamic),
            7 => Some(Self::InputAttachment),
            8 => Some(Self::StorageTexture),
            _ => None,
        }
    }
}

/// Bitmask flags matching `skgpu::graphite::PipelineStageFlags : uint8_t`.
pub mod pipeline_stage_flags {
    pub const VERTEX_SHADER: u8 = 0b001;
    pub const FRAGMENT_SHADER: u8 = 0b010;
    pub const COMPUTE: u8 = 0b100;
}

/// Matches `skgpu::graphite::BufferType : int`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum BufferType {
    Vertex = 0,
    Index = 1,
    XferCpuToGpu = 2,
    XferGpuToCpu = 3,
    Uniform = 4,
    Storage = 5,
    Query = 6,
    Indirect = 7,
    VertexStorage = 8,
    IndexStorage = 9,
}

impl BufferType {
    #[inline]
    pub const fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::Vertex),
            1 => Some(Self::Index),
            2 => Some(Self::XferCpuToGpu),
            3 => Some(Self::XferGpuToCpu),
            4 => Some(Self::Uniform),
            5 => Some(Self::Storage),
            6 => Some(Self::Query),
            7 => Some(Self::Indirect),
            8 => Some(Self::VertexStorage),
            9 => Some(Self::IndexStorage),
            _ => None,
        }
    }
}

/// Matches `skgpu::graphite::AccessPattern : uint8_t`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum AccessPattern {
    GpuOnly = 0,
    HostVisible = 1,
    GpuOnlyCopySrc = 2,
}

impl AccessPattern {
    #[inline]
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::GpuOnly),
            1 => Some(Self::HostVisible),
            2 => Some(Self::GpuOnlyCopySrc),
            _ => None,
        }
    }
}

/// Matches `skgpu::VulkanMemoryAllocator::BufferUsage`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum AllocBufferUsage {
    GpuOnly = 0,
    CpuWritesGpuReads = 1,
    TransfersFromCpuToGpu = 2,
    TransfersFromGpuToCpu = 3,
}

/// Matches `skgpu::graphite::Caps::BlendEquationSupport : uint8_t`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum BlendEquationSupport {
    #[default]
    Basic = 0,
    AdvancedNoncoherent = 1,
    AdvancedCoherent = 2,
}

/// Matches `skgpu::graphite::Caps::AttachmentSizePolicy : uint8_t`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum AttachmentSizePolicy {
    #[default]
    Exact = 0,
    Approx = 1,
    MsaaRenderArea = 2,
}

/// Matches `skgpu::GpuStatsFlags : uint32_t`.
pub mod gpu_stats_flags {
    pub const NONE: u32 = 0b00;
    pub const ELAPSED_TIME: u32 = 0b01;
    pub const OCCLUSION_PASS_SAMPLES: u32 = 0b10;
}

/// Matches `SkTileMode`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum TileMode {
    Clamp = 0,
    Repeat = 1,
    Mirror = 2,
    Decal = 3,
}

impl TileMode {
    #[inline]
    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::Clamp),
            1 => Some(Self::Repeat),
            2 => Some(Self::Mirror),
            3 => Some(Self::Decal),
            _ => None,
        }
    }
}

/// Matches `SkFilterMode`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum FilterMode {
    Nearest = 0,
    Linear = 1,
}

impl FilterMode {
    #[inline]
    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::Nearest),
            1 => Some(Self::Linear),
            _ => None,
        }
    }
}

/// Matches `SkMipmapMode`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum MipmapMode {
    None = 0,
    Nearest = 1,
    Linear = 2,
}

impl MipmapMode {
    #[inline]
    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::None),
            1 => Some(Self::Nearest),
            2 => Some(Self::Linear),
            _ => None,
        }
    }
}

/// Matches `skgpu::graphite::VulkanImageView::Usage`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum ImageViewUsage {
    ShaderInput = 0,
    Attachment = 1,
}

impl ImageViewUsage {
    #[inline]
    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::ShaderInput),
            1 => Some(Self::Attachment),
            _ => None,
        }
    }
}
