//! Exact Vulkan and Ganesh scalar constants, enums, and bitmasks matching
//! `include/third_party/vulkan/vulkan/vulkan_core.h`, `include/private/gpu/ganesh/GrTypesPriv.h`,
//! `src/core/SkSLTypeShared.h`, and `src/gpu/ganesh/vk/*.h`.

pub use skia_rs_gpu_vk_shared::vk_types::{
    VK_FALSE, VK_FILTER_LINEAR, VK_FILTER_NEAREST, VK_FORMAT_R16G16B16A16_SFLOAT,
    VK_FORMAT_R16G16B16A16_UNORM, VK_FORMAT_R16G16_SFLOAT, VK_FORMAT_R16G16_UNORM,
    VK_FORMAT_R16_SFLOAT, VK_FORMAT_R16_UNORM, VK_FORMAT_R8G8B8A8_UNORM, VK_FORMAT_R8G8_UNORM,
    VK_FORMAT_R8_UNORM, VK_FORMAT_UNDEFINED, VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT, VK_SUCCESS,
    VK_TRUE,
};

// ============================================================================
// Additional VkFormat constants for vertex attributes
// ============================================================================

pub const VK_FORMAT_R8_UINT: u32 = 13;
pub const VK_FORMAT_R8_SINT: u32 = 14;
pub const VK_FORMAT_R8G8_UINT: u32 = 20;
pub const VK_FORMAT_R8G8_SINT: u32 = 21;
pub const VK_FORMAT_R8G8B8A8_UINT: u32 = 41;
pub const VK_FORMAT_R8G8B8A8_SINT: u32 = 42;
pub const VK_FORMAT_R16G16_UINT: u32 = 81;
pub const VK_FORMAT_R16G16_SINT: u32 = 82;
pub const VK_FORMAT_R16G16B16A16_SINT: u32 = 96;
pub const VK_FORMAT_R32_UINT: u32 = 98;
pub const VK_FORMAT_R32_SINT: u32 = 99;
pub const VK_FORMAT_R32_SFLOAT: u32 = 100;
pub const VK_FORMAT_R32G32_SINT: u32 = 102;
pub const VK_FORMAT_R32G32_SFLOAT: u32 = 103;
pub const VK_FORMAT_R32G32B32_SINT: u32 = 105;
pub const VK_FORMAT_R32G32B32_SFLOAT: u32 = 106;
pub const VK_FORMAT_R32G32B32A32_SINT: u32 = 108;
pub const VK_FORMAT_R32G32B32A32_SFLOAT: u32 = 109;

// ============================================================================
// VkResult
// ============================================================================

pub const VK_NOT_READY: i32 = 1;
pub const VK_TIMEOUT: i32 = 2;
pub const VK_INCOMPLETE: i32 = 5;
pub const VK_ERROR_OUT_OF_HOST_MEMORY: i32 = -1;
pub const VK_ERROR_OUT_OF_DEVICE_MEMORY: i32 = -2;
pub const VK_ERROR_DEVICE_LOST: i32 = -4;
pub const VK_ERROR_UNKNOWN: i32 = -13;
pub const VK_PIPELINE_COMPILE_REQUIRED: i32 = 1_000_297_000;

// ============================================================================
// Queue family sentinels
// ============================================================================

pub const VK_QUEUE_FAMILY_IGNORED: u32 = !0u32;
pub const VK_QUEUE_FAMILY_EXTERNAL: u32 = !1u32;
pub const VK_QUEUE_FAMILY_FOREIGN_EXT: u32 = !2u32;

// ============================================================================
// VkImageLayout
// ============================================================================

pub const VK_IMAGE_LAYOUT_UNDEFINED: u32 = 0;
pub const VK_IMAGE_LAYOUT_GENERAL: u32 = 1;
pub const VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL: u32 = 2;
pub const VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL: u32 = 3;
pub const VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL: u32 = 5;
pub const VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL: u32 = 6;
pub const VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL: u32 = 7;
pub const VK_IMAGE_LAYOUT_PREINITIALIZED: u32 = 8;
pub const VK_IMAGE_LAYOUT_PRESENT_SRC_KHR: u32 = 1_000_001_002;

// ============================================================================
// VkAccessFlagBits
// ============================================================================

pub const VK_ACCESS_INDEX_READ_BIT: u32 = 0x0000_0002;
pub const VK_ACCESS_VERTEX_ATTRIBUTE_READ_BIT: u32 = 0x0000_0004;
pub const VK_ACCESS_INPUT_ATTACHMENT_READ_BIT: u32 = 0x0000_0010;
pub const VK_ACCESS_SHADER_READ_BIT: u32 = 0x0000_0020;
pub const VK_ACCESS_COLOR_ATTACHMENT_READ_BIT: u32 = 0x0000_0080;
pub const VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT: u32 = 0x0000_0100;
pub const VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_READ_BIT: u32 = 0x0000_0200;
pub const VK_ACCESS_DEPTH_STENCIL_ATTACHMENT_WRITE_BIT: u32 = 0x0000_0400;
pub const VK_ACCESS_TRANSFER_READ_BIT: u32 = 0x0000_0800;
pub const VK_ACCESS_TRANSFER_WRITE_BIT: u32 = 0x0000_1000;
pub const VK_ACCESS_HOST_READ_BIT: u32 = 0x0000_2000;
pub const VK_ACCESS_HOST_WRITE_BIT: u32 = 0x0000_4000;
pub const VK_ACCESS_COLOR_ATTACHMENT_READ_NONCOHERENT_BIT_EXT: u32 = 0x0008_0000;

// ============================================================================
// VkPipelineStageFlagBits
// ============================================================================

pub const VK_PIPELINE_STAGE_VERTEX_INPUT_BIT: u32 = 0x0000_0004;
pub const VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT: u32 = 0x0000_0080;
pub const VK_PIPELINE_STAGE_EARLY_FRAGMENT_TESTS_BIT: u32 = 0x0000_0100;
pub const VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT: u32 = 0x0000_0400;
pub const VK_PIPELINE_STAGE_TRANSFER_BIT: u32 = 0x0000_1000;
pub const VK_PIPELINE_STAGE_HOST_BIT: u32 = 0x0000_4000;

// ============================================================================
// VkDependencyFlagBits / VkImageAspectFlagBits / VkColorComponentFlagBits
// ============================================================================

pub const VK_DEPENDENCY_BY_REGION_BIT: u32 = 0x0000_0001;
pub const VK_IMAGE_ASPECT_COLOR_BIT: u32 = 0x0000_0001;
pub const VK_IMAGE_ASPECT_STENCIL_BIT: u32 = 0x0000_0004;

pub const VK_COLOR_COMPONENT_R_BIT: u32 = 0x0000_0001;
pub const VK_COLOR_COMPONENT_G_BIT: u32 = 0x0000_0002;
pub const VK_COLOR_COMPONENT_B_BIT: u32 = 0x0000_0004;
pub const VK_COLOR_COMPONENT_A_BIT: u32 = 0x0000_0008;
pub const VK_COLOR_COMPONENT_ALL_RGBA: u32 = VK_COLOR_COMPONENT_R_BIT
    | VK_COLOR_COMPONENT_G_BIT
    | VK_COLOR_COMPONENT_B_BIT
    | VK_COLOR_COMPONENT_A_BIT;

// ============================================================================
// Command pool / buffer / subpass / pipeline flags
// ============================================================================

pub const VK_COMMAND_POOL_CREATE_TRANSIENT_BIT: u32 = 0x0000_0001;
pub const VK_COMMAND_POOL_CREATE_PROTECTED_BIT: u32 = 0x0000_0004;

pub const VK_COMMAND_BUFFER_USAGE_ONE_TIME_SUBMIT_BIT: u32 = 0x0000_0001;
pub const VK_COMMAND_BUFFER_USAGE_RENDER_PASS_CONTINUE_BIT: u32 = 0x0000_0002;

pub const VK_SUBPASS_CONTENTS_INLINE: u32 = 0;
pub const VK_SUBPASS_CONTENTS_SECONDARY_COMMAND_BUFFERS: u32 = 1;

pub const VK_FRAME_BOUNDARY_FRAME_END_BIT_EXT: u32 = 0x0000_0001;
pub const VK_PIPELINE_CREATE_FAIL_ON_PIPELINE_COMPILE_REQUIRED_BIT_EXT: u32 = 0x0000_0100;

// ============================================================================
// VkAttachmentLoadOp / VkAttachmentStoreOp
// ============================================================================

pub const VK_ATTACHMENT_LOAD_OP_LOAD: u32 = 0;
pub const VK_ATTACHMENT_LOAD_OP_CLEAR: u32 = 1;
pub const VK_ATTACHMENT_LOAD_OP_DONT_CARE: u32 = 2;

pub const VK_ATTACHMENT_STORE_OP_STORE: u32 = 0;
pub const VK_ATTACHMENT_STORE_OP_DONT_CARE: u32 = 1;

// ============================================================================
// Graphics pipeline enums
// ============================================================================

pub const VK_VERTEX_INPUT_RATE_VERTEX: u32 = 0;
pub const VK_VERTEX_INPUT_RATE_INSTANCE: u32 = 1;

pub const VK_PRIMITIVE_TOPOLOGY_POINT_LIST: u32 = 0;
pub const VK_PRIMITIVE_TOPOLOGY_LINE_LIST: u32 = 1;
pub const VK_PRIMITIVE_TOPOLOGY_LINE_STRIP: u32 = 2;
pub const VK_PRIMITIVE_TOPOLOGY_TRIANGLE_LIST: u32 = 3;
pub const VK_PRIMITIVE_TOPOLOGY_TRIANGLE_STRIP: u32 = 4;

pub const VK_POLYGON_MODE_FILL: u32 = 0;
pub const VK_POLYGON_MODE_LINE: u32 = 1;

pub const VK_CULL_MODE_NONE: u32 = 0;
pub const VK_FRONT_FACE_COUNTER_CLOCKWISE: u32 = 0;

pub const VK_CONSERVATIVE_RASTERIZATION_MODE_OVERESTIMATE_EXT: u32 = 1;

pub const VK_COMPARE_OP_NEVER: u32 = 0;
pub const VK_COMPARE_OP_LESS: u32 = 1;
pub const VK_COMPARE_OP_EQUAL: u32 = 2;
pub const VK_COMPARE_OP_LESS_OR_EQUAL: u32 = 3;
pub const VK_COMPARE_OP_GREATER: u32 = 4;
pub const VK_COMPARE_OP_NOT_EQUAL: u32 = 5;
pub const VK_COMPARE_OP_GREATER_OR_EQUAL: u32 = 6;
pub const VK_COMPARE_OP_ALWAYS: u32 = 7;

pub const VK_STENCIL_OP_KEEP: u32 = 0;
pub const VK_STENCIL_OP_ZERO: u32 = 1;
pub const VK_STENCIL_OP_REPLACE: u32 = 2;
pub const VK_STENCIL_OP_INCREMENT_AND_CLAMP: u32 = 3;
pub const VK_STENCIL_OP_DECREMENT_AND_CLAMP: u32 = 4;
pub const VK_STENCIL_OP_INVERT: u32 = 5;
pub const VK_STENCIL_OP_INCREMENT_AND_WRAP: u32 = 6;
pub const VK_STENCIL_OP_DECREMENT_AND_WRAP: u32 = 7;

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

pub const VK_DYNAMIC_STATE_VIEWPORT: u32 = 0;
pub const VK_DYNAMIC_STATE_SCISSOR: u32 = 1;
pub const VK_DYNAMIC_STATE_BLEND_CONSTANTS: u32 = 4;

// ============================================================================
// Image usage, tiling, sharing, pipeline cache
// ============================================================================

pub const VK_IMAGE_USAGE_TRANSFER_SRC_BIT: u32 = 0x0000_0001;
pub const VK_IMAGE_USAGE_TRANSFER_DST_BIT: u32 = 0x0000_0002;
pub const VK_IMAGE_USAGE_SAMPLED_BIT: u32 = 0x0000_0004;
pub const VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT: u32 = 0x0000_0010;
pub const VK_IMAGE_USAGE_INPUT_ATTACHMENT_BIT: u32 = 0x0000_0080;

pub const VK_IMAGE_TILING_OPTIMAL: u32 = 0;
pub const VK_IMAGE_TILING_LINEAR: u32 = 1;
pub const VK_IMAGE_TILING_DRM_FORMAT_MODIFIER_EXT: u32 = 1_000_158_000;

pub const VK_SHARING_MODE_EXCLUSIVE: u32 = 0;
pub const VK_SHARING_MODE_CONCURRENT: u32 = 1;

pub const VK_PIPELINE_CACHE_HEADER_VERSION_ONE: u32 = 1;
pub const VK_UUID_SIZE: usize = 16;

// ============================================================================
// Ganesh enum / bitfield constants matching C++ headers
// ============================================================================

pub const GR_SURFACE_ORIGIN_TOP_LEFT: i32 = 0;
pub const GR_SURFACE_ORIGIN_BOTTOM_LEFT: i32 = 1;

pub const GR_LOAD_OP_LOAD: u32 = 0;
pub const GR_LOAD_OP_CLEAR: u32 = 1;
pub const GR_LOAD_OP_DISCARD: u32 = 2;

pub const GR_STORE_OP_STORE: u32 = 0;
pub const GR_STORE_OP_DISCARD: u32 = 1;

pub const GR_XFER_BARRIER_FLAG_NONE: u32 = 0;
pub const GR_XFER_BARRIER_FLAG_TEXTURE: u32 = 1 << 0;
pub const GR_XFER_BARRIER_FLAG_BLEND: u32 = 1 << 1;

pub const GR_XFER_BARRIER_TYPE_NONE: u32 = 0;
pub const GR_XFER_BARRIER_TYPE_TEXTURE: u32 = 1;
pub const GR_XFER_BARRIER_TYPE_BLEND: u32 = 2;

pub const SELF_DEP_FLAG_NONE: u32 = 0;
pub const SELF_DEP_FLAG_FOR_INPUT_ATTACHMENT: u32 = 1 << 0;
pub const SELF_DEP_FLAG_FOR_NON_COHERENT_ADV_BLEND: u32 = 1 << 1;

pub const LOAD_FROM_RESOLVE_NO: u32 = 0;
pub const LOAD_FROM_RESOLVE_LOAD: u32 = 1;

pub const GR_GPU_BUFFER_TYPE_VERTEX: u32 = 0;
pub const GR_GPU_BUFFER_TYPE_INDEX: u32 = 1;
pub const GR_GPU_BUFFER_TYPE_DRAW_INDIRECT: u32 = 2;
pub const GR_GPU_BUFFER_TYPE_XFER_CPU_TO_GPU: u32 = 3;
pub const GR_GPU_BUFFER_TYPE_XFER_GPU_TO_CPU: u32 = 4;
pub const GR_GPU_BUFFER_TYPE_UNIFORM: u32 = 5;

pub const GR_ACCESS_PATTERN_DYNAMIC: u32 = 0;
pub const GR_ACCESS_PATTERN_STATIC: u32 = 1;
pub const GR_ACCESS_PATTERN_STREAM: u32 = 2;

/// Descriptor set indices matching `GrVkUniformHandler`.
pub const VK_UNIFORM_BUFFER_DESC_SET: u32 = 0;
pub const VK_SAMPLER_DESC_SET: u32 = 1;
pub const VK_INPUT_DESC_SET: u32 = 2;
pub const VK_DESC_SET_COUNT: u32 = 3;
pub const VK_UNIFORM_BINDING: u32 = 0;
pub const VK_INPUT_BINDING: u32 = 0;
pub const VK_DST_INPUT_ATTACHMENT_INDEX: u32 = 0;

/// Uniform memory layouts matching `GrVkUniformHandler::Layout`.
pub const VK_LAYOUT_STD140: u32 = 0;
pub const VK_LAYOUT_STD430: u32 = 1;
pub const VK_LAYOUT_COUNT: usize = 2;

/// Persistent cache 4-byte tags matching `SkSetFourByteTag`.
#[inline]
pub const fn four_byte_tag(a: u8, b: u8, c: u8, d: u8) -> u32 {
    ((a as u32) << 24) | ((b as u32) << 16) | ((c as u32) << 8) | (d as u32)
}

pub const SPIRV_CACHE_TAG: u32 = four_byte_tag(b'S', b'P', b'R', b'V');
pub const SKSL_CACHE_TAG: u32 = four_byte_tag(b'S', b'K', b'S', b'L');

/// `GrCaps::ProgramDescOverrideFlags` bits.
pub const PROGRAM_DESC_OVERRIDE_NONE: u32 = 0;
pub const PROGRAM_DESC_OVERRIDE_VULKAN_RESOLVE_LOAD_SUBPASS: u32 = 1 << 0;

/// `SkSLType` enum values matching `src/core/SkSLTypeShared.h`.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkSLTypeCode {
    Void = 0,
    Bool = 1,
    Bool2 = 2,
    Bool3 = 3,
    Bool4 = 4,
    Short = 5,
    Short2 = 6,
    Short3 = 7,
    Short4 = 8,
    UShort = 9,
    UShort2 = 10,
    UShort3 = 11,
    UShort4 = 12,
    Float = 13,
    Float2 = 14,
    Float3 = 15,
    Float4 = 16,
    Float2x2 = 17,
    Float3x3 = 18,
    Float4x4 = 19,
    Half = 20,
    Half2 = 21,
    Half3 = 22,
    Half4 = 23,
    Half2x2 = 24,
    Half3x3 = 25,
    Half4x4 = 26,
    Int = 27,
    Int2 = 28,
    Int3 = 29,
    Int4 = 30,
    UInt = 31,
    UInt2 = 32,
    UInt3 = 33,
    UInt4 = 34,
    Texture2DSampler = 35,
    TextureExternalSampler = 36,
    Texture2DRectSampler = 37,
    Texture2D = 38,
    Sampler = 39,
    Input = 40,
}

impl SkSLTypeCode {
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Void),
            1 => Some(Self::Bool),
            2 => Some(Self::Bool2),
            3 => Some(Self::Bool3),
            4 => Some(Self::Bool4),
            5 => Some(Self::Short),
            6 => Some(Self::Short2),
            7 => Some(Self::Short3),
            8 => Some(Self::Short4),
            9 => Some(Self::UShort),
            10 => Some(Self::UShort2),
            11 => Some(Self::UShort3),
            12 => Some(Self::UShort4),
            13 => Some(Self::Float),
            14 => Some(Self::Float2),
            15 => Some(Self::Float3),
            16 => Some(Self::Float4),
            17 => Some(Self::Float2x2),
            18 => Some(Self::Float3x3),
            19 => Some(Self::Float4x4),
            20 => Some(Self::Half),
            21 => Some(Self::Half2),
            22 => Some(Self::Half3),
            23 => Some(Self::Half4),
            24 => Some(Self::Half2x2),
            25 => Some(Self::Half3x3),
            26 => Some(Self::Half4x4),
            27 => Some(Self::Int),
            28 => Some(Self::Int2),
            29 => Some(Self::Int3),
            30 => Some(Self::Int4),
            31 => Some(Self::UInt),
            32 => Some(Self::UInt2),
            33 => Some(Self::UInt3),
            34 => Some(Self::UInt4),
            35 => Some(Self::Texture2DSampler),
            36 => Some(Self::TextureExternalSampler),
            37 => Some(Self::Texture2DRectSampler),
            38 => Some(Self::Texture2D),
            39 => Some(Self::Sampler),
            40 => Some(Self::Input),
            _ => None,
        }
    }
}

/// Simple integer rectangle matching Skia's `SkIRect` (`fLeft, fTop, fRight, fBottom`).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct IRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl IRect {
    #[inline]
    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    #[inline]
    pub const fn make_wh(w: i32, h: i32) -> Self {
        Self {
            left: 0,
            top: 0,
            right: w,
            bottom: h,
        }
    }

    #[inline]
    pub const fn width(&self) -> i32 {
        self.right - self.left
    }

    #[inline]
    pub const fn height(&self) -> i32 {
        self.bottom - self.top
    }

    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.left >= self.right || self.top >= self.bottom
    }

    #[inline]
    pub fn intersect(&self, other: &Self) -> Option<Self> {
        let l = self.left.max(other.left);
        let t = self.top.max(other.top);
        let r = self.right.min(other.right);
        let b = self.bottom.min(other.bottom);
        let out = Self::new(l, t, r, b);
        if out.is_empty() {
            None
        } else {
            Some(out)
        }
    }
}

/// FFI-friendly mirror of `VkRect2D`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VkRect2DData {
    pub offset_x: i32,
    pub offset_y: i32,
    pub extent_width: u32,
    pub extent_height: u32,
}

/// FFI-friendly mirror of `VkViewport`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct VkViewportData {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub min_depth: f32,
    pub max_depth: f32,
}
