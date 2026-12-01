//! Vulkan and Ganesh-Vulkan scalar constants, bitmasks, and vendor IDs
//! matching `include/third_party/vulkan/vulkan/vulkan_core.h`,
//! `src/gpu/vk/VulkanUtilsPriv.h`, and `include/private/gpu/ganesh/GrTypesPriv.h`.

// ============================================================================
// Vulkan Vendor / Device / Driver IDs
// ============================================================================

pub const K_AMD_VK_VENDOR: u32 = 0x1002;
pub const K_ARM_VK_VENDOR: u32 = 0x13B5;
pub const K_GOOGLE_VK_VENDOR: u32 = 0x1AE0;
pub const K_IMAGINATION_VK_VENDOR: u32 = 0x1010;
pub const K_INTEL_VK_VENDOR: u32 = 0x8086;
pub const K_NVIDIA_VK_VENDOR: u32 = 0x10DE;
pub const K_QUALCOMM_VK_VENDOR: u32 = 0x5143;

pub const K_SWIFTSHADER_DEVICE_ID: u32 = 0xC0DE;

pub const VK_DRIVER_ID_ARM_PROPRIETARY: u32 = 9;

// ============================================================================
// VkResult error codes
// ============================================================================

pub const VK_ERROR_OUT_OF_HOST_MEMORY: i32 = -1;
pub const VK_ERROR_OUT_OF_DEVICE_MEMORY: i32 = -2;

// ============================================================================
// Queue family & attachment sentinels
// ============================================================================

pub const VK_QUEUE_FAMILY_IGNORED: u32 = !0u32;
pub const VK_QUEUE_FAMILY_EXTERNAL: u32 = !1u32;
pub const VK_QUEUE_FAMILY_FOREIGN_EXT: u32 = !2u32;
pub const VK_ATTACHMENT_UNUSED: u32 = !0u32;

// ============================================================================
// VkImageTiling & VkSharingMode
// ============================================================================

pub const VK_IMAGE_TILING_OPTIMAL: u32 = 0;
pub const VK_IMAGE_TILING_LINEAR: u32 = 1;
pub const VK_IMAGE_TILING_DRM_FORMAT_MODIFIER_EXT: u32 = 1_000_158_000;

pub const VK_SHARING_MODE_EXCLUSIVE: u32 = 0;
pub const VK_SHARING_MODE_CONCURRENT: u32 = 1;

// ============================================================================
// VkImageLayout
// ============================================================================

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
// VkImageUsageFlagBits & VkImageCreateFlagBits & VkImageAspectFlagBits
// ============================================================================

pub const VK_IMAGE_USAGE_TRANSFER_SRC_BIT: u32 = 0x0000_0001;
pub const VK_IMAGE_USAGE_TRANSFER_DST_BIT: u32 = 0x0000_0002;
pub const VK_IMAGE_USAGE_SAMPLED_BIT: u32 = 0x0000_0004;
pub const VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT: u32 = 0x0000_0010;
pub const VK_IMAGE_USAGE_DEPTH_STENCIL_ATTACHMENT_BIT: u32 = 0x0000_0020;
pub const VK_IMAGE_USAGE_TRANSIENT_ATTACHMENT_BIT: u32 = 0x0000_0040;
pub const VK_IMAGE_USAGE_INPUT_ATTACHMENT_BIT: u32 = 0x0000_0080;

pub const VK_IMAGE_CREATE_PROTECTED_BIT: u32 = 0x0000_0800;

pub const VK_IMAGE_ASPECT_COLOR_BIT: u32 = 0x0000_0001;
pub const VK_IMAGE_ASPECT_DEPTH_BIT: u32 = 0x0000_0002;
pub const VK_IMAGE_ASPECT_STENCIL_BIT: u32 = 0x0000_0004;

// ============================================================================
// VkFormatFeatureFlagBits & VkSampleCountFlagBits
// ============================================================================

pub const VK_FORMAT_FEATURE_SAMPLED_IMAGE_BIT: u32 = 0x0000_0001;
pub const VK_FORMAT_FEATURE_COLOR_ATTACHMENT_BLEND_BIT: u32 = 0x0000_0100;
pub const VK_FORMAT_FEATURE_DEPTH_STENCIL_ATTACHMENT_BIT: u32 = 0x0000_0200;
pub const VK_FORMAT_FEATURE_BLIT_SRC_BIT: u32 = 0x0000_0400;
pub const VK_FORMAT_FEATURE_BLIT_DST_BIT: u32 = 0x0000_0800;

pub const VK_SAMPLE_COUNT_1_BIT: u32 = 0x0000_0001;
pub const VK_SAMPLE_COUNT_2_BIT: u32 = 0x0000_0002;
pub const VK_SAMPLE_COUNT_4_BIT: u32 = 0x0000_0004;
pub const VK_SAMPLE_COUNT_8_BIT: u32 = 0x0000_0008;
pub const VK_SAMPLE_COUNT_16_BIT: u32 = 0x0000_0010;

// ============================================================================
// VkPipelineStageFlagBits & VkAccessFlagBits & VkDependencyFlagBits
// ============================================================================

pub const VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT: u32 = 0x0000_0001;
pub const VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT: u32 = 0x0000_0080;
pub const VK_PIPELINE_STAGE_LATE_FRAGMENT_TESTS_BIT: u32 = 0x0000_0200;
pub const VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT: u32 = 0x0000_0400;
pub const VK_PIPELINE_STAGE_TRANSFER_BIT: u32 = 0x0000_1000;
pub const VK_PIPELINE_STAGE_BOTTOM_OF_PIPE_BIT: u32 = 0x0000_2000;
pub const VK_PIPELINE_STAGE_HOST_BIT: u32 = 0x0000_4000;
pub const VK_PIPELINE_STAGE_ALL_COMMANDS_BIT: u32 = 0x0001_0000;

pub const VK_ACCESS_INPUT_ATTACHMENT_READ_BIT: u32 = 0x0000_0010;
pub const VK_ACCESS_COLOR_ATTACHMENT_READ_BIT: u32 = 0x0000_0080;
pub const VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT: u32 = 0x0000_0100;
pub const VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT: u32 = 0x0000_0400;
pub const VK_ACCESS_TRANSFER_WRITE_BIT: u32 = 0x0000_1000;
pub const VK_ACCESS_COLOR_ATTACHMENT_READ_NONCOHERENT_BIT_EXT: u32 = 0x0008_0000;

pub const VK_DEPENDENCY_BY_REGION_BIT: u32 = 0x0000_0001;

// ============================================================================
// VkBufferUsageFlagBits & VkBufferCreateFlagBits
// ============================================================================

pub const VK_BUFFER_CREATE_PROTECTED_BIT: u32 = 0x0000_0008;

pub const VK_BUFFER_USAGE_TRANSFER_SRC_BIT: u32 = 0x0000_0001;
pub const VK_BUFFER_USAGE_TRANSFER_DST_BIT: u32 = 0x0000_0002;
pub const VK_BUFFER_USAGE_UNIFORM_BUFFER_BIT: u32 = 0x0000_0010;
pub const VK_BUFFER_USAGE_INDEX_BUFFER_BIT: u32 = 0x0000_0040;
pub const VK_BUFFER_USAGE_VERTEX_BUFFER_BIT: u32 = 0x0000_0080;
pub const VK_BUFFER_USAGE_INDIRECT_BUFFER_BIT: u32 = 0x0000_0100;

// ============================================================================
// VkShaderStageFlagBits & VkDescriptorType & VkPipelineBindPoint
// ============================================================================

pub const VK_SHADER_STAGE_VERTEX_BIT: u32 = 0x0000_0001;
pub const VK_SHADER_STAGE_FRAGMENT_BIT: u32 = 0x0000_0010;

pub const VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER: u32 = 1;
pub const VK_DESCRIPTOR_TYPE_UNIFORM_TEXEL_BUFFER: u32 = 4;
pub const VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER: u32 = 6;
pub const VK_DESCRIPTOR_TYPE_INPUT_ATTACHMENT: u32 = 10;

pub const VK_PIPELINE_BIND_POINT_GRAPHICS: u32 = 0;

// ============================================================================
// VkAttachmentLoadOp & VkAttachmentStoreOp
// ============================================================================

pub const VK_ATTACHMENT_LOAD_OP_LOAD: u32 = 0;
pub const VK_ATTACHMENT_LOAD_OP_CLEAR: u32 = 1;
pub const VK_ATTACHMENT_LOAD_OP_DONT_CARE: u32 = 2;

pub const VK_ATTACHMENT_STORE_OP_STORE: u32 = 0;
pub const VK_ATTACHMENT_STORE_OP_DONT_CARE: u32 = 1;

// ============================================================================
// VkSampler constants
// ============================================================================

pub const VK_SAMPLER_ADDRESS_MODE_REPEAT: u32 = 0;
pub const VK_SAMPLER_ADDRESS_MODE_MIRRORED_REPEAT: u32 = 1;
pub const VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE: u32 = 2;
pub const VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_BORDER: u32 = 3;

pub const VK_SAMPLER_MIPMAP_MODE_NEAREST: u32 = 0;
pub const VK_SAMPLER_MIPMAP_MODE_LINEAR: u32 = 1;

pub const VK_COMPARE_OP_NEVER: u32 = 0;
pub const VK_BORDER_COLOR_FLOAT_TRANSPARENT_BLACK: u32 = 0;

// ============================================================================
// Ganesh constants mirroring GrTypesPriv.h / GrCaps.h / GrVkUniformHandler.h
// ============================================================================

pub const GR_SHADER_FLAG_NONE: u32 = 0;
pub const GR_SHADER_FLAG_VERTEX: u32 = 1 << 0;
pub const GR_SHADER_FLAG_FRAGMENT: u32 = 1 << 1;

pub const GR_ATTACHMENT_USAGE_STENCIL: u8 = 0x1;
pub const GR_ATTACHMENT_USAGE_COLOR: u8 = 0x2;
pub const GR_ATTACHMENT_USAGE_TEXTURE: u8 = 0x4;

pub const GR_VK_UNIFORM_BUFFER_DESC_SET: i32 = 0;
pub const GR_VK_UNIFORM_BINDING: i32 = 0;
pub const GR_VK_INPUT_BINDING: i32 = 0;
pub const GR_VK_SHADER_PERSISTENT_CACHE_KEY_TYPE: u32 = 0;

pub const GR_CAPS_BLEND_EQUATION_BASIC: u32 = 0;
pub const GR_CAPS_BLEND_EQUATION_ADVANCED: u32 = 1;
pub const GR_CAPS_BLEND_EQUATION_ADVANCED_COHERENT: u32 = 2;

pub const GR_SHADER_CAPS_ADV_BLEND_NOT_SUPPORTED: u32 = 0;
pub const GR_SHADER_CAPS_ADV_BLEND_AUTOMATIC: u32 = 1;

pub const GR_CAPS_MAP_CAN_MAP: u32 = 0x1;
pub const GR_CAPS_MAP_SUBSET: u32 = 0x2;
pub const GR_CAPS_MAP_ASYNC_READ: u32 = 0x4;

pub const GR_DST_SAMPLE_FLAG_NONE: u32 = 0;
pub const GR_DST_SAMPLE_FLAG_REQUIRES_TEXTURE_BARRIER: u32 = 1 << 0;
pub const GR_DST_SAMPLE_FLAG_AS_INPUT_ATTACHMENT: u32 = 1 << 1;

pub const GR_XFER_BARRIER_NONE: u32 = 0;
pub const GR_XFER_BARRIER_TEXTURE: u32 = 1 << 0;
pub const GR_XFER_BARRIER_BLEND: u32 = 1 << 1;

pub const GR_LOAD_OP_LOAD: u32 = 0;
pub const GR_LOAD_OP_CLEAR: u32 = 1;
pub const GR_LOAD_OP_DISCARD: u32 = 2;

pub const GR_PROGRAM_DESC_OVERRIDE_VK_HAS_RESOLVE_LOAD_SUBPASS: u32 = 1 << 0;

pub const SKSL_PROGRAM_KIND_FRAGMENT: i8 = 0;
pub const SKSL_PROGRAM_KIND_VERTEX: i8 = 1;
