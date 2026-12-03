//! Verified Vulkan scalar constants matching `include/third_party/vulkan/vulkan/vulkan_core.h`.

// ============================================================================
// VkResult
// ============================================================================

pub const VK_SUCCESS: i32 = 0;
pub const VK_NOT_READY: i32 = 1;
pub const VK_TIMEOUT: i32 = 2;
pub const VK_ERROR_OUT_OF_HOST_MEMORY: i32 = -1;
pub const VK_ERROR_OUT_OF_DEVICE_MEMORY: i32 = -2;
pub const VK_ERROR_DEVICE_LOST: i32 = -4;
pub const VK_PIPELINE_COMPILE_REQUIRED: i32 = 1_000_297_000;

// ============================================================================
// VkFormat (vertex attribute formats)
// ============================================================================

pub const VK_FORMAT_R8_UNORM: u32 = 9;
pub const VK_FORMAT_R8_UINT: u32 = 13;
pub const VK_FORMAT_R8_SINT: u32 = 14;
pub const VK_FORMAT_R8G8_UINT: u32 = 20;
pub const VK_FORMAT_R8G8_SINT: u32 = 21;
pub const VK_FORMAT_R8G8B8A8_UNORM: u32 = 37;
pub const VK_FORMAT_R8G8B8A8_UINT: u32 = 41;
pub const VK_FORMAT_R8G8B8A8_SINT: u32 = 42;
pub const VK_FORMAT_R16_UNORM: u32 = 70;
pub const VK_FORMAT_R16_SFLOAT: u32 = 76;
pub const VK_FORMAT_R16G16_UNORM: u32 = 77;
pub const VK_FORMAT_R16G16_UINT: u32 = 81;
pub const VK_FORMAT_R16G16_SINT: u32 = 82;
pub const VK_FORMAT_R16G16_SFLOAT: u32 = 83;
pub const VK_FORMAT_R16G16B16A16_UNORM: u32 = 91;
pub const VK_FORMAT_R16G16B16A16_SINT: u32 = 96;
pub const VK_FORMAT_R16G16B16A16_SFLOAT: u32 = 97;
pub const VK_FORMAT_R32_UINT: u32 = 98;
pub const VK_FORMAT_R32_SINT: u32 = 99;
pub const VK_FORMAT_R32_SFLOAT: u32 = 100;
pub const VK_FORMAT_R32G32_UINT: u32 = 101;
pub const VK_FORMAT_R32G32_SINT: u32 = 102;
pub const VK_FORMAT_R32G32_SFLOAT: u32 = 103;
pub const VK_FORMAT_R32G32B32_SINT: u32 = 105;
pub const VK_FORMAT_R32G32B32_SFLOAT: u32 = 106;
pub const VK_FORMAT_R32G32B32A32_SINT: u32 = 108;
pub const VK_FORMAT_R32G32B32A32_SFLOAT: u32 = 109;

// ============================================================================
// VkPrimitiveTopology
// ============================================================================

pub const VK_PRIMITIVE_TOPOLOGY_POINT_LIST: u32 = 0;
pub const VK_PRIMITIVE_TOPOLOGY_TRIANGLE_LIST: u32 = 3;
pub const VK_PRIMITIVE_TOPOLOGY_TRIANGLE_STRIP: u32 = 4;

// ============================================================================
// VkStencilOp
// ============================================================================

pub const VK_STENCIL_OP_KEEP: u32 = 0;
pub const VK_STENCIL_OP_ZERO: u32 = 1;
pub const VK_STENCIL_OP_REPLACE: u32 = 2;
pub const VK_STENCIL_OP_INCREMENT_AND_CLAMP: u32 = 3;
pub const VK_STENCIL_OP_DECREMENT_AND_CLAMP: u32 = 4;
pub const VK_STENCIL_OP_INVERT: u32 = 5;
pub const VK_STENCIL_OP_INCREMENT_AND_WRAP: u32 = 6;
pub const VK_STENCIL_OP_DECREMENT_AND_WRAP: u32 = 7;

// ============================================================================
// VkCompareOp
// ============================================================================

pub const VK_COMPARE_OP_NEVER: u32 = 0;
pub const VK_COMPARE_OP_LESS: u32 = 1;
pub const VK_COMPARE_OP_EQUAL: u32 = 2;
pub const VK_COMPARE_OP_LESS_OR_EQUAL: u32 = 3;
pub const VK_COMPARE_OP_GREATER: u32 = 4;
pub const VK_COMPARE_OP_NOT_EQUAL: u32 = 5;
pub const VK_COMPARE_OP_GREATER_OR_EQUAL: u32 = 6;
pub const VK_COMPARE_OP_ALWAYS: u32 = 7;

// ============================================================================
// VkBlendFactor
// ============================================================================

pub const VK_BLEND_FACTOR_ZERO: u32 = 0;
pub const VK_BLEND_FACTOR_ONE: u32 = 1;
pub const VK_BLEND_FACTOR_SRC_COLOR: u32 = 2;
pub const VK_BLEND_FACTOR_ONE_MINUS_SRC_COLOR: u32 = 3;
pub const VK_BLEND_FACTOR_DST_COLOR: u32 = 4;
pub const VK_BLEND_FACTOR_ONE_MINUS_DST_COLOR: u32 = 5;
pub const VK_BLEND_FACTOR_SRC_ALPHA: u32 = 6;
pub const VK_BLEND_FACTOR_ONE_MINUS_SRC_ALPHA: u32 = 7;
pub const VK_BLEND_FACTOR_DST_ALPHA: u32 = 8;
pub const VK_BLEND_FACTOR_ONE_MINUS_DST_ALPHA: u32 = 9;
pub const VK_BLEND_FACTOR_CONSTANT_COLOR: u32 = 10;
pub const VK_BLEND_FACTOR_ONE_MINUS_CONSTANT_COLOR: u32 = 11;
pub const VK_BLEND_FACTOR_SRC1_COLOR: u32 = 15;
pub const VK_BLEND_FACTOR_ONE_MINUS_SRC1_COLOR: u32 = 16;
pub const VK_BLEND_FACTOR_SRC1_ALPHA: u32 = 17;
pub const VK_BLEND_FACTOR_ONE_MINUS_SRC1_ALPHA: u32 = 18;

// ============================================================================
// VkBlendOp
// ============================================================================

pub const VK_BLEND_OP_ADD: u32 = 0;
pub const VK_BLEND_OP_SUBTRACT: u32 = 1;
pub const VK_BLEND_OP_REVERSE_SUBTRACT: u32 = 2;
pub const VK_BLEND_OP_MULTIPLY_EXT: u32 = 1_000_148_012;
pub const VK_BLEND_OP_SCREEN_EXT: u32 = 1_000_148_013;
pub const VK_BLEND_OP_OVERLAY_EXT: u32 = 1_000_148_014;
pub const VK_BLEND_OP_DARKEN_EXT: u32 = 1_000_148_015;
pub const VK_BLEND_OP_LIGHTEN_EXT: u32 = 1_000_148_016;
pub const VK_BLEND_OP_COLORDODGE_EXT: u32 = 1_000_148_017;
pub const VK_BLEND_OP_COLORBURN_EXT: u32 = 1_000_148_018;
pub const VK_BLEND_OP_HARDLIGHT_EXT: u32 = 1_000_148_019;
pub const VK_BLEND_OP_SOFTLIGHT_EXT: u32 = 1_000_148_020;
pub const VK_BLEND_OP_DIFFERENCE_EXT: u32 = 1_000_148_021;
pub const VK_BLEND_OP_EXCLUSION_EXT: u32 = 1_000_148_022;
pub const VK_BLEND_OP_HSL_HUE_EXT: u32 = 1_000_148_031;
pub const VK_BLEND_OP_HSL_SATURATION_EXT: u32 = 1_000_148_032;
pub const VK_BLEND_OP_HSL_COLOR_EXT: u32 = 1_000_148_033;
pub const VK_BLEND_OP_HSL_LUMINOSITY_EXT: u32 = 1_000_148_034;

// ============================================================================
// VkDynamicState
// ============================================================================

pub const VK_DYNAMIC_STATE_VIEWPORT: u32 = 0;
pub const VK_DYNAMIC_STATE_SCISSOR: u32 = 1;
pub const VK_DYNAMIC_STATE_LINE_WIDTH: u32 = 2;
pub const VK_DYNAMIC_STATE_DEPTH_BIAS: u32 = 3;
pub const VK_DYNAMIC_STATE_BLEND_CONSTANTS: u32 = 4;
pub const VK_DYNAMIC_STATE_DEPTH_BOUNDS: u32 = 5;
pub const VK_DYNAMIC_STATE_STENCIL_COMPARE_MASK: u32 = 6;
pub const VK_DYNAMIC_STATE_STENCIL_WRITE_MASK: u32 = 7;
pub const VK_DYNAMIC_STATE_STENCIL_REFERENCE: u32 = 8;
pub const VK_DYNAMIC_STATE_CULL_MODE: u32 = 1_000_267_000;
pub const VK_DYNAMIC_STATE_FRONT_FACE: u32 = 1_000_267_001;
pub const VK_DYNAMIC_STATE_PRIMITIVE_TOPOLOGY: u32 = 1_000_267_002;
pub const VK_DYNAMIC_STATE_DEPTH_TEST_ENABLE: u32 = 1_000_267_006;
pub const VK_DYNAMIC_STATE_DEPTH_WRITE_ENABLE: u32 = 1_000_267_007;
pub const VK_DYNAMIC_STATE_DEPTH_COMPARE_OP: u32 = 1_000_267_008;
pub const VK_DYNAMIC_STATE_DEPTH_BOUNDS_TEST_ENABLE: u32 = 1_000_267_009;
pub const VK_DYNAMIC_STATE_STENCIL_TEST_ENABLE: u32 = 1_000_267_010;
pub const VK_DYNAMIC_STATE_STENCIL_OP: u32 = 1_000_267_011;
pub const VK_DYNAMIC_STATE_VERTEX_INPUT_EXT: u32 = 1_000_352_000;
pub const VK_DYNAMIC_STATE_RASTERIZER_DISCARD_ENABLE: u32 = 1_000_377_001;
pub const VK_DYNAMIC_STATE_DEPTH_BIAS_ENABLE: u32 = 1_000_377_002;
pub const VK_DYNAMIC_STATE_PRIMITIVE_RESTART_ENABLE: u32 = 1_000_377_004;

// ============================================================================
// VkDescriptorType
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

// ============================================================================
// VkAccessFlagBits
// ============================================================================

pub const VK_ACCESS_INDIRECT_COMMAND_READ_BIT: u32 = 0x0000_0001;
pub const VK_ACCESS_INDEX_READ_BIT: u32 = 0x0000_0002;
pub const VK_ACCESS_VERTEX_ATTRIBUTE_READ_BIT: u32 = 0x0000_0004;
pub const VK_ACCESS_UNIFORM_READ_BIT: u32 = 0x0000_0008;
pub const VK_ACCESS_INPUT_ATTACHMENT_READ_BIT: u32 = 0x0000_0010;
pub const VK_ACCESS_SHADER_READ_BIT: u32 = 0x0000_0020;
pub const VK_ACCESS_SHADER_WRITE_BIT: u32 = 0x0000_0040;
pub const VK_ACCESS_COLOR_ATTACHMENT_READ_BIT: u32 = 0x0000_0080;
pub const VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT: u32 = 0x0000_0100;
pub const VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_READ_BIT: u32 = 0x0000_0200;
pub const VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT: u32 = 0x0000_0400;
pub const VK_ACCESS_TRANSFER_READ_BIT: u32 = 0x0000_0800;
pub const VK_ACCESS_TRANSFER_WRITE_BIT: u32 = 0x0000_1000;
pub const VK_ACCESS_HOST_READ_BIT: u32 = 0x0000_2000;
pub const VK_ACCESS_COLOR_ATTACHMENT_READ_NONCOHERENT_BIT_EXT: u32 = 0x0008_0000;

// ============================================================================
// VkPipelineStageFlagBits
// ============================================================================

pub const VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT: u32 = 0x0000_0001;
pub const VK_PIPELINE_STAGE_DRAW_INDIRECT_BIT: u32 = 0x0000_0002;
pub const VK_PIPELINE_STAGE_VERTEX_INPUT_BIT: u32 = 0x0000_0004;
pub const VK_PIPELINE_STAGE_VERTEX_SHADER_BIT: u32 = 0x0000_0008;
pub const VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT: u32 = 0x0000_0080;
pub const VK_PIPELINE_STAGE_EARLY_FRAGMENT_TESTS_BIT: u32 = 0x0000_0100;
pub const VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT: u32 = 0x0000_0400;
pub const VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT: u32 = 0x0000_0800;
pub const VK_PIPELINE_STAGE_TRANSFER_BIT: u32 = 0x0000_1000;
pub const VK_PIPELINE_STAGE_BOTTOM_OF_PIPE_BIT: u32 = 0x0000_2000;
pub const VK_PIPELINE_STAGE_HOST_BIT: u32 = 0x0000_4000;

// ============================================================================
// VkShaderStageFlagBits
// ============================================================================

pub const VK_SHADER_STAGE_VERTEX_BIT: u32 = 0x0000_0001;
pub const VK_SHADER_STAGE_FRAGMENT_BIT: u32 = 0x0000_0010;
pub const VK_SHADER_STAGE_COMPUTE_BIT: u32 = 0x0000_0020;

// ============================================================================
// VkImageLayout & Queue Families
// ============================================================================

pub const VK_IMAGE_LAYOUT_UNDEFINED: u32 = 0;
pub const VK_IMAGE_LAYOUT_GENERAL: u32 = 1;
pub const VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL: u32 = 2;
pub const VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL: u32 = 3;
pub const VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL: u32 = 5;
pub const VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL: u32 = 6;
pub const VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL: u32 = 7;

pub const VK_QUEUE_FAMILY_IGNORED: u32 = !0u32;
pub const VK_QUEUE_FAMILY_EXTERNAL: u32 = !1u32;
pub const VK_QUEUE_FAMILY_FOREIGN_EXT: u32 = !2u32;

// ============================================================================
// Pipeline / Buffer / CommandPool / Misc Flags
// ============================================================================

pub const VK_PIPELINE_CREATE_FAIL_ON_PIPELINE_COMPILE_REQUIRED_BIT_EXT: u32 = 0x0000_0100;
pub const VK_PIPELINE_CREATE_LIBRARY_BIT_KHR: u32 = 0x0000_0800;
pub const VK_PIPELINE_CREATE_NO_PROTECTED_ACCESS_BIT_EXT: u32 = 0x0800_0000;
pub const VK_PIPELINE_CREATE_PROTECTED_ACCESS_ONLY_BIT_EXT: u32 = 0x4000_0000;

pub const VK_PIPELINE_COLOR_BLEND_STATE_CREATE_RASTERIZATION_ORDER_ATTACHMENT_ACCESS_BIT_EXT: u32 =
    0x0000_0001;
pub const VK_PIPELINE_SHADER_STAGE_CREATE_ALLOW_VARYING_SUBGROUP_SIZE_BIT: u32 = 0x0000_0001;

pub const VK_COLOR_COMPONENT_R_BIT: u32 = 0x0000_0001;
pub const VK_COLOR_COMPONENT_G_BIT: u32 = 0x0000_0002;
pub const VK_COLOR_COMPONENT_B_BIT: u32 = 0x0000_0004;
pub const VK_COLOR_COMPONENT_A_BIT: u32 = 0x0000_0008;
pub const VK_COLOR_COMPONENT_RGBA_BITS: u32 = VK_COLOR_COMPONENT_R_BIT
    | VK_COLOR_COMPONENT_G_BIT
    | VK_COLOR_COMPONENT_B_BIT
    | VK_COLOR_COMPONENT_A_BIT;

pub const VK_POLYGON_MODE_FILL: u32 = 0;
pub const VK_POLYGON_MODE_LINE: u32 = 1;
pub const VK_CULL_MODE_NONE: u32 = 0;
pub const VK_FRONT_FACE_COUNTER_CLOCKWISE: u32 = 0;

pub const VK_VERTEX_INPUT_RATE_VERTEX: u32 = 0;
pub const VK_VERTEX_INPUT_RATE_INSTANCE: u32 = 1;

pub const VK_BUFFER_USAGE_TRANSFER_SRC_BIT: u32 = 0x0000_0001;
pub const VK_BUFFER_USAGE_TRANSFER_DST_BIT: u32 = 0x0000_0002;
pub const VK_BUFFER_USAGE_INDEX_BUFFER_BIT: u32 = 0x0000_0040;
pub const VK_BUFFER_USAGE_VERTEX_BUFFER_BIT: u32 = 0x0000_0080;

pub const VK_COMMAND_POOL_CREATE_TRANSIENT_BIT: u32 = 0x0000_0001;
pub const VK_COMMAND_POOL_CREATE_PROTECTED_BIT: u32 = 0x0000_0004;

pub const VK_DEPENDENCY_BY_REGION_BIT: u32 = 0x0000_0001;

pub const VK_GRAPHICS_PIPELINE_LIBRARY_VERTEX_INPUT_INTERFACE_BIT_EXT: u32 = 0x0000_0001;
pub const VK_GRAPHICS_PIPELINE_LIBRARY_PRE_RASTERIZATION_SHADERS_BIT_EXT: u32 = 0x0000_0002;
pub const VK_GRAPHICS_PIPELINE_LIBRARY_FRAGMENT_SHADER_BIT_EXT: u32 = 0x0000_0004;
pub const VK_GRAPHICS_PIPELINE_LIBRARY_FRAGMENT_OUTPUT_INTERFACE_BIT_EXT: u32 = 0x0000_0008;
