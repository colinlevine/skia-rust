//! Safe Rust implementation of `src/gpu/ganesh/vk/GrVkCaps.cpp`.
//!
//! Ports all Ganesh Vulkan capability resolution, physical device feature/limit
//! translation, shader caps, vendor/driver-bug workarounds, Intel GPU identification,
//! format flag/sample-count/color-type tables, copy/blit/resolve compatibility,
//! pixel read/write transfer queries, swizzles, DMSAA policy, and testing combinations.

use skia_rs_ganesh_core::types::{GrColorType, TextureCompressionType, GR_COLOR_TYPE_COUNT};
use skia_rs_gpu_shared::swizzle::Swizzle;
use skia_rs_gpu_vk_shared::utils::{
    parse_vulkan_driver_version, vk_format_bytes_per_block, vk_format_is_compressed,
    vk_format_needs_ycbcr_sampler, DriverVersion,
};
use skia_rs_gpu_vk_shared::vk_types::{
    VK_FORMAT_A2B10G10R10_UNORM_PACK32, VK_FORMAT_A2R10G10B10_UNORM_PACK32,
    VK_FORMAT_B4G4R4A4_UNORM_PACK16, VK_FORMAT_B5G6R5_UNORM_PACK16, VK_FORMAT_B8G8R8A8_UNORM,
    VK_FORMAT_BC1_RGBA_UNORM_BLOCK, VK_FORMAT_BC1_RGB_UNORM_BLOCK, VK_FORMAT_D24_UNORM_S8_UINT,
    VK_FORMAT_D32_SFLOAT_S8_UINT, VK_FORMAT_ETC2_R8G8B8_UNORM_BLOCK,
    VK_FORMAT_FEATURE_SAMPLED_IMAGE_FILTER_LINEAR_BIT,
    VK_FORMAT_G10X6_B10X6R10X6_2PLANE_420_UNORM_3PACK16, VK_FORMAT_G8_B8R8_2PLANE_420_UNORM,
    VK_FORMAT_G8_B8_R8_3PLANE_420_UNORM, VK_FORMAT_R10X6G10X6B10X6A10X6_UNORM_4PACK16,
    VK_FORMAT_R16G16B16A16_SFLOAT, VK_FORMAT_R16G16B16A16_UNORM, VK_FORMAT_R16G16_SFLOAT,
    VK_FORMAT_R16G16_UNORM, VK_FORMAT_R16_SFLOAT, VK_FORMAT_R16_UNORM,
    VK_FORMAT_R4G4B4A4_UNORM_PACK16, VK_FORMAT_R5G6B5_UNORM_PACK16, VK_FORMAT_R8G8B8A8_SRGB,
    VK_FORMAT_R8G8B8A8_UNORM, VK_FORMAT_R8G8B8_UNORM, VK_FORMAT_R8G8_UNORM, VK_FORMAT_R8_UNORM,
    VK_FORMAT_S8_UINT, VK_FORMAT_UNDEFINED, VK_MEMORY_PROPERTY_LAZILY_ALLOCATED_BIT,
    VK_MEMORY_PROPERTY_PROTECTED_BIT,
};

use crate::render_pass::{
    LoadFromResolve, SELF_DEP_FOR_INPUT_ATTACHMENT, SELF_DEP_FOR_NON_COHERENT_ADV_BLEND,
    SELF_DEP_NONE,
};
use crate::vk_constants::{
    GR_CAPS_BLEND_EQUATION_ADVANCED, GR_CAPS_BLEND_EQUATION_ADVANCED_COHERENT,
    GR_CAPS_BLEND_EQUATION_BASIC, GR_CAPS_MAP_ASYNC_READ, GR_CAPS_MAP_CAN_MAP,
    GR_CAPS_MAP_SUBSET, GR_DST_SAMPLE_FLAG_AS_INPUT_ATTACHMENT, GR_DST_SAMPLE_FLAG_NONE,
    GR_DST_SAMPLE_FLAG_REQUIRES_TEXTURE_BARRIER, GR_LOAD_OP_LOAD,
    GR_PROGRAM_DESC_OVERRIDE_VK_HAS_RESOLVE_LOAD_SUBPASS, GR_SHADER_CAPS_ADV_BLEND_AUTOMATIC,
    GR_SHADER_CAPS_ADV_BLEND_NOT_SUPPORTED, GR_VK_UNIFORM_BINDING, GR_VK_UNIFORM_BUFFER_DESC_SET,
    GR_XFER_BARRIER_BLEND, GR_XFER_BARRIER_TEXTURE, K_AMD_VK_VENDOR, K_ARM_VK_VENDOR,
    K_GOOGLE_VK_VENDOR, K_IMAGINATION_VK_VENDOR, K_INTEL_VK_VENDOR, K_NVIDIA_VK_VENDOR,
    K_QUALCOMM_VK_VENDOR, K_SWIFTSHADER_DEVICE_ID, VK_DRIVER_ID_ARM_PROPRIETARY,
    VK_FORMAT_FEATURE_BLIT_DST_BIT, VK_FORMAT_FEATURE_BLIT_SRC_BIT,
    VK_FORMAT_FEATURE_COLOR_ATTACHMENT_BLEND_BIT, VK_FORMAT_FEATURE_DEPTH_STENCIL_ATTACHMENT_BIT,
    VK_FORMAT_FEATURE_SAMPLED_IMAGE_BIT, VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT,
    VK_IMAGE_USAGE_SAMPLED_BIT, VK_IMAGE_USAGE_TRANSFER_DST_BIT, VK_IMAGE_USAGE_TRANSFER_SRC_BIT,
    VK_SAMPLE_COUNT_16_BIT, VK_SAMPLE_COUNT_1_BIT, VK_SAMPLE_COUNT_2_BIT, VK_SAMPLE_COUNT_4_BIT,
    VK_SAMPLE_COUNT_8_BIT, VK_SHADER_STAGE_FRAGMENT_BIT, VK_SHADER_STAGE_VERTEX_BIT,
};

// ============================================================================
// Constants & Enums matching GrVkCaps.h
// ============================================================================

pub const NUM_VK_FORMATS: usize = 25;

pub const FORMAT_FLAG_TEXTURABLE: u16 = 0x1;
pub const FORMAT_FLAG_RENDERABLE: u16 = 0x2;
pub const FORMAT_FLAG_BLIT_SRC: u16 = 0x4;
pub const FORMAT_FLAG_BLIT_DST: u16 = 0x8;

pub const COLOR_TYPE_FLAG_UPLOAD_DATA: u32 = 0x1;
pub const COLOR_TYPE_FLAG_RENDERABLE: u32 = 0x2;
pub const COLOR_TYPE_FLAG_WRAPPED_ONLY: u32 = 0x4;

/// Usage flags used when querying `vkGetPhysicalDeviceImageFormatProperties` for sample counts.
pub const SAMPLE_COUNT_QUERY_USAGE: u32 = VK_IMAGE_USAGE_TRANSFER_SRC_BIT
    | VK_IMAGE_USAGE_TRANSFER_DST_BIT
    | VK_IMAGE_USAGE_SAMPLED_BIT
    | VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT;

/// The 25 `VkFormat`s tracked in `GrVkCaps::fFormatTable` (exact order preserved).
pub const K_VK_FORMATS: [u32; NUM_VK_FORMATS] = [
    VK_FORMAT_R8G8B8A8_UNORM,
    VK_FORMAT_R8_UNORM,
    VK_FORMAT_B8G8R8A8_UNORM,
    VK_FORMAT_R5G6B5_UNORM_PACK16,
    VK_FORMAT_B5G6R5_UNORM_PACK16,
    VK_FORMAT_R16G16B16A16_SFLOAT,
    VK_FORMAT_R16_SFLOAT,
    VK_FORMAT_R8G8B8_UNORM,
    VK_FORMAT_R8G8_UNORM,
    VK_FORMAT_A2B10G10R10_UNORM_PACK32,
    VK_FORMAT_A2R10G10B10_UNORM_PACK32,
    VK_FORMAT_R10X6G10X6B10X6A10X6_UNORM_4PACK16,
    VK_FORMAT_B4G4R4A4_UNORM_PACK16,
    VK_FORMAT_R4G4B4A4_UNORM_PACK16,
    VK_FORMAT_R8G8B8A8_SRGB,
    VK_FORMAT_ETC2_R8G8B8_UNORM_BLOCK,
    VK_FORMAT_BC1_RGB_UNORM_BLOCK,
    VK_FORMAT_BC1_RGBA_UNORM_BLOCK,
    VK_FORMAT_R16_UNORM,
    VK_FORMAT_R16G16_UNORM,
    VK_FORMAT_G8_B8_R8_3PLANE_420_UNORM,
    VK_FORMAT_G8_B8R8_2PLANE_420_UNORM,
    VK_FORMAT_G10X6_B10X6R10X6_2PLANE_420_UNORM_3PACK16,
    VK_FORMAT_R16G16B16A16_UNORM,
    VK_FORMAT_R16G16_SFLOAT,
];

/// Returns the index in `K_VK_FORMATS`, or `None` if unsupported.
#[inline]
pub fn vk_format_table_index(vk_format: u32) -> Option<usize> {
    K_VK_FORMATS.iter().position(|&f| f == vk_format)
}

/// Mirrors `GrVkCaps::IntelGPUType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum IntelGpuType {
    SkyLake = 0,
    IceLake = 1,
    JasperLake = 2,
    RocketLake = 3,
    TigerLake = 4,
    AlderLake = 5,
    RaptorLake = 6,
    Alchemist = 7,
    LunarLake = 8,
    MeteorLake = 9,
    ArrowLake = 10,
    Battlemage = 11,
    PantherLake = 12,
    Other = 13,
}

/// Identifies Intel GPU architecture from PCI device ID, matching `GrVkCaps::GetIntelGPUType`.
#[inline]
pub const fn get_intel_gpu_type(device_id: u32) -> IntelGpuType {
    match device_id & 0xFF00 {
        0x1900 => IntelGpuType::SkyLake,
        0x8A00 => IntelGpuType::IceLake,
        0x4E00 => IntelGpuType::JasperLake,
        0x4C00 => IntelGpuType::RocketLake,
        0x9A00 => IntelGpuType::TigerLake,
        0x4600 => IntelGpuType::AlderLake,
        0xA700 => IntelGpuType::RaptorLake,
        0xB600 => IntelGpuType::ArrowLake,
        0x5600 => IntelGpuType::Alchemist,
        0x6400 => IntelGpuType::LunarLake,
        0xE200 => IntelGpuType::Battlemage,
        0xB000 => IntelGpuType::PantherLake,
        0x7D00 => {
            if device_id == 0x7D41
                || device_id == 0x7D51
                || device_id == 0x7D67
                || device_id == 0x7DD1
            {
                IntelGpuType::ArrowLake
            } else {
                IntelGpuType::MeteorLake
            }
        }
        _ => IntelGpuType::Other,
    }
}

/// Maps `IntelGpuType` to Intel generation number, matching `GrVkCaps::GetIntelGen`.
#[inline]
pub const fn get_intel_gen(gpu_type: IntelGpuType) -> i32 {
    match gpu_type {
        IntelGpuType::SkyLake => 9,
        IntelGpuType::IceLake | IntelGpuType::JasperLake => 11,
        IntelGpuType::RocketLake
        | IntelGpuType::TigerLake
        | IntelGpuType::AlderLake
        | IntelGpuType::RaptorLake
        | IntelGpuType::Alchemist
        | IntelGpuType::LunarLake
        | IntelGpuType::MeteorLake
        | IntelGpuType::ArrowLake
        | IntelGpuType::Battlemage
        | IntelGpuType::PantherLake => 12,
        IntelGpuType::Other => 0,
    }
}

/// Returns true for ARM, Qualcomm, and Imagination tiler GPUs (`is_tiler_gpu`).
#[inline]
pub const fn is_tiler_gpu(vendor_id: u32) -> bool {
    vendor_id == K_ARM_VK_VENDOR
        || vendor_id == K_QUALCOMM_VK_VENDOR
        || vendor_id == K_IMAGINATION_VK_VENDOR
}

// ============================================================================
// Format compatibility classes & Copy/Blit/Resolve rules
// ============================================================================

/// Mirrors `FormatCompatibilityClass` in `GrVkCaps.cpp`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum FormatCompatibilityClass {
    K8_1_1 = 0,
    K16_2_1 = 1,
    K24_3_1 = 2,
    K32_4_1 = 3,
    K64_8_1 = 4,
    K10x6_64_6_1 = 5,
    KBC1Rgb8_16_1 = 6,
    KBC1Rgba8_16 = 7,
    KETC2Rgb8_16 = 8,
}

/// Returns Vulkan format compatibility class (section 37.1.6 of Vulkan spec).
#[inline]
pub const fn format_compatibility_class(vk_format: u32) -> Option<FormatCompatibilityClass> {
    match vk_format {
        VK_FORMAT_B8G8R8A8_UNORM
        | VK_FORMAT_R8G8B8A8_UNORM
        | VK_FORMAT_A2B10G10R10_UNORM_PACK32
        | VK_FORMAT_A2R10G10B10_UNORM_PACK32
        | VK_FORMAT_R8G8B8A8_SRGB
        | VK_FORMAT_R16G16_UNORM
        | VK_FORMAT_R16G16_SFLOAT => Some(FormatCompatibilityClass::K32_4_1),

        VK_FORMAT_R8_UNORM => Some(FormatCompatibilityClass::K8_1_1),

        VK_FORMAT_R5G6B5_UNORM_PACK16
        | VK_FORMAT_B5G6R5_UNORM_PACK16
        | VK_FORMAT_R16_SFLOAT
        | VK_FORMAT_R8G8_UNORM
        | VK_FORMAT_B4G4R4A4_UNORM_PACK16
        | VK_FORMAT_R4G4B4A4_UNORM_PACK16
        | VK_FORMAT_R16_UNORM => Some(FormatCompatibilityClass::K16_2_1),

        VK_FORMAT_R16G16B16A16_SFLOAT | VK_FORMAT_R16G16B16A16_UNORM => {
            Some(FormatCompatibilityClass::K64_8_1)
        }

        VK_FORMAT_R8G8B8_UNORM => Some(FormatCompatibilityClass::K24_3_1),

        VK_FORMAT_R10X6G10X6B10X6A10X6_UNORM_4PACK16 => {
            Some(FormatCompatibilityClass::K10x6_64_6_1)
        }

        VK_FORMAT_ETC2_R8G8B8_UNORM_BLOCK => Some(FormatCompatibilityClass::KETC2Rgb8_16),
        VK_FORMAT_BC1_RGB_UNORM_BLOCK => Some(FormatCompatibilityClass::KBC1Rgb8_16_1),
        VK_FORMAT_BC1_RGBA_UNORM_BLOCK => Some(FormatCompatibilityClass::KBC1Rgba8_16),
        _ => None,
    }
}

/// Evaluates `GrVkCaps::canCopyImage`.
#[inline]
pub const fn can_copy_image(
    dst_format: u32,
    dst_sample_cnt: i32,
    dst_has_ycbcr: bool,
    src_format: u32,
    src_sample_cnt: i32,
    src_has_ycbcr: bool,
) -> bool {
    if (dst_sample_cnt > 1 || src_sample_cnt > 1) && dst_sample_cnt != src_sample_cnt {
        return false;
    }
    if dst_has_ycbcr || src_has_ycbcr {
        return false;
    }
    match (
        format_compatibility_class(src_format),
        format_compatibility_class(dst_format),
    ) {
        (Some(a), Some(b)) => (a as u32) == (b as u32),
        _ => false,
    }
}

/// Evaluates `GrVkCaps::canCopyAsBlit`.
#[inline]
pub const fn can_copy_as_blit(
    dst_can_be_blit_dst: bool,
    src_can_be_blit_src: bool,
    dst_sample_cnt: i32,
    dst_has_ycbcr: bool,
    src_sample_cnt: i32,
    src_has_ycbcr: bool,
) -> bool {
    if !dst_can_be_blit_dst || !src_can_be_blit_src {
        return false;
    }
    if dst_sample_cnt > 1 || src_sample_cnt > 1 {
        return false;
    }
    if dst_has_ycbcr || src_has_ycbcr {
        return false;
    }
    true
}

/// Evaluates `GrVkCaps::canCopyAsResolve`.
#[inline]
pub const fn can_copy_as_resolve(
    dst_format: u32,
    dst_sample_cnt: i32,
    dst_has_ycbcr: bool,
    src_format: u32,
    src_sample_cnt: i32,
    src_has_ycbcr: bool,
) -> bool {
    if src_sample_cnt <= 1 {
        return false;
    }
    if dst_sample_cnt > 1 {
        return false;
    }
    if src_format != dst_format {
        return false;
    }
    if dst_has_ycbcr || src_has_ycbcr {
        return false;
    }
    true
}

/// Evaluates `GrVkCaps::onCanCopySurface` decision given extracted proxy properties.
#[derive(Debug, Clone, Copy, Default)]
#[repr(C)]
pub struct CanCopySurfaceInput {
    pub dst_is_protected: bool,
    pub src_is_protected: bool,
    pub dst_is_rt: bool,
    pub dst_wraps_secondary_cb: bool,
    pub dst_is_texture: bool,
    pub dst_supports_vk_input_attachment: bool,
    pub dst_num_samples: i32,
    pub dst_has_ycbcr: bool,
    pub dst_format: u32,
    pub dst_can_be_blit_dst: bool,
    pub src_is_rt: bool,
    pub src_wraps_secondary_cb: bool,
    pub src_is_texture: bool,
    pub src_supports_vk_input_attachment: bool,
    pub src_num_samples: i32,
    pub src_has_ycbcr: bool,
    pub src_format: u32,
    pub src_can_be_blit_src: bool,
    pub copy_scales: bool,
    pub prefer_discardable_msaa_attachment: bool,
}

pub const fn can_copy_surface(input: &CanCopySurfaceInput) -> bool {
    if input.src_is_protected && !input.dst_is_protected {
        return false;
    }

    let dst_sample_cnt = if input.dst_is_rt {
        if input.dst_wraps_secondary_cb {
            return false;
        }
        if input.prefer_discardable_msaa_attachment
            && input.dst_is_texture
            && input.dst_supports_vk_input_attachment
        {
            1
        } else {
            input.dst_num_samples
        }
    } else {
        0
    };

    let src_sample_cnt = if input.src_is_rt {
        if input.src_wraps_secondary_cb {
            return false;
        }
        if input.prefer_discardable_msaa_attachment
            && input.src_is_texture
            && input.src_supports_vk_input_attachment
        {
            1
        } else {
            input.src_num_samples
        }
    } else {
        0
    };

    if !input.copy_scales
        && (can_copy_image(
            input.dst_format,
            dst_sample_cnt,
            input.dst_has_ycbcr,
            input.src_format,
            src_sample_cnt,
            input.src_has_ycbcr,
        ) || can_copy_as_resolve(
            input.dst_format,
            dst_sample_cnt,
            input.dst_has_ycbcr,
            input.src_format,
            src_sample_cnt,
            input.src_has_ycbcr,
        ))
    {
        return true;
    }

    can_copy_as_blit(
        input.dst_can_be_blit_dst,
        input.src_can_be_blit_src,
        dst_sample_cnt,
        input.dst_has_ycbcr,
        src_sample_cnt,
        input.src_has_ycbcr,
    )
}

// ============================================================================
// FormatInfo flags, sample counts, stencil format, and color type specs
// ============================================================================

/// Computes `FormatInfo` optimal/linear flag bits from `VkFormatFeatureFlags`,
/// matching `GrVkCaps::FormatInfo::InitFormatFlags`.
#[inline]
pub const fn init_format_flags(vk_flags: u32) -> u16 {
    let mut flags = 0u16;
    if (VK_FORMAT_FEATURE_SAMPLED_IMAGE_BIT & vk_flags) != 0
        && (VK_FORMAT_FEATURE_SAMPLED_IMAGE_FILTER_LINEAR_BIT & vk_flags) != 0
    {
        flags |= FORMAT_FLAG_TEXTURABLE;
        if (VK_FORMAT_FEATURE_COLOR_ATTACHMENT_BLEND_BIT & vk_flags) != 0 {
            flags |= FORMAT_FLAG_RENDERABLE;
        }
    }
    if (VK_FORMAT_FEATURE_BLIT_SRC_BIT & vk_flags) != 0 {
        flags |= FORMAT_FLAG_BLIT_SRC;
    }
    if (VK_FORMAT_FEATURE_BLIT_DST_BIT & vk_flags) != 0 {
        flags |= FORMAT_FLAG_BLIT_DST;
    }
    flags
}

/// Result of `filter_sample_counts` (up to 5 values: 1, 2, 4, 8, 16).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[repr(C)]
pub struct SampleCountsResult {
    pub counts: [i32; 5],
    pub len: u32,
}

/// Computes supported color sample counts from `VkSampleCountFlags` and vendor/option policy,
/// matching `GrVkCaps::FormatInfo::initSampleCounts`.
pub const fn filter_sample_counts(
    vk_sample_count_flags: u32,
    vendor_id: u32,
    device_id: u32,
    allow_msaa_on_imagination: bool,
    allow_msaa_on_new_intel: bool,
) -> SampleCountsResult {
    let mut res = SampleCountsResult {
        counts: [0; 5],
        len: 0,
    };
    if (vk_sample_count_flags & VK_SAMPLE_COUNT_1_BIT) != 0 {
        res.counts[res.len as usize] = 1;
        res.len += 1;
    }
    if vendor_id == K_IMAGINATION_VK_VENDOR && !allow_msaa_on_imagination {
        return res;
    }
    if vendor_id == K_INTEL_VK_VENDOR {
        if get_intel_gen(get_intel_gpu_type(device_id)) < 12 || !allow_msaa_on_new_intel {
            return res;
        }
    }
    if (vk_sample_count_flags & VK_SAMPLE_COUNT_2_BIT) != 0 {
        res.counts[res.len as usize] = 2;
        res.len += 1;
    }
    if (vk_sample_count_flags & VK_SAMPLE_COUNT_4_BIT) != 0 {
        res.counts[res.len as usize] = 4;
        res.len += 1;
    }
    if (vk_sample_count_flags & VK_SAMPLE_COUNT_8_BIT) != 0 {
        res.counts[res.len as usize] = 8;
        res.len += 1;
    }
    if (vk_sample_count_flags & VK_SAMPLE_COUNT_16_BIT) != 0 {
        res.counts[res.len as usize] = 16;
        res.len += 1;
    }
    res
}

/// Checks if `optimal_tiling_features` supports depth/stencil attachment usage
/// (`stencil_format_supported`).
#[inline]
pub const fn stencil_format_features_supported(optimal_tiling_features: u32) -> bool {
    (VK_FORMAT_FEATURE_DEPTH_STENCIL_ATTACHMENT_BIT & optimal_tiling_features) != 0
}

/// Selects the preferred stencil format (`GrVkCaps::initStencilFormat`).
#[inline]
pub const fn select_preferred_stencil_format(
    s8_supported: bool,
    d24s8_supported: bool,
) -> u32 {
    if s8_supported {
        VK_FORMAT_S8_UINT
    } else if d24s8_supported {
        VK_FORMAT_D24_UNORM_S8_UINT
    } else {
        VK_FORMAT_D32_SFLOAT_S8_UINT
    }
}

/// Returns whether a `VkFormat` is sRGB (`format_is_srgb`).
#[inline]
pub const fn format_is_srgb(vk_format: u32) -> bool {
    vk_format == VK_FORMAT_R8G8B8A8_SRGB
}

/// Computes `GrVkCaps::getRenderTargetSampleCount` from a sorted sample-count slice.
pub fn resolve_render_target_sample_count(requested_count: i32, sample_counts: &[i32]) -> i32 {
    let req = requested_count.max(1);
    if sample_counts.is_empty() {
        return 0;
    }
    if req == 1 {
        debug_assert!(sample_counts[0] == 1);
        return 1;
    }
    for &c in sample_counts {
        if c >= req {
            return c;
        }
    }
    0
}

/// Computes `GrVkCaps::maxRenderTargetSampleCount` from a sorted sample-count slice.
#[inline]
pub fn max_render_target_sample_count(sample_counts: &[i32]) -> i32 {
    sample_counts.last().copied().unwrap_or(0)
}

/// Computes the lowest multiple of both `v` and 4 (`align_to_4` in `GrVkCaps.cpp`).
#[inline]
pub const fn align_to_4(v: usize) -> usize {
    match v & 0b11 {
        0 => v,
        2 => 2 * v,
        _ => 4 * v,
    }
}

// ============================================================================
// ColorTypeInfo table definitions for all 25 Vulkan formats
// ============================================================================

/// Descriptor of a single `GrVkCaps::ColorTypeInfo` entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct VkColorTypeInfoSpec {
    pub color_type: u32,
    pub transfer_color_type: u32,
    pub flags: u32,
    pub read_swizzle_key: u16,
    pub write_swizzle_key: u16,
}

impl VkColorTypeInfoSpec {
    pub const fn new(
        color_type: GrColorType,
        transfer_color_type: GrColorType,
        flags: u32,
        read_swizzle: Swizzle,
        write_swizzle: Swizzle,
    ) -> Self {
        Self {
            color_type: color_type as u32,
            transfer_color_type: transfer_color_type as u32,
            flags,
            read_swizzle_key: read_swizzle.as_key(),
            write_swizzle_key: write_swizzle.as_key(),
        }
    }
}

const SWIZZLE_RGBA: Swizzle = Swizzle::RGBA();
const SWIZZLE_RGB1: Swizzle = Swizzle::RGB1();
const SWIZZLE_BGRA: Swizzle = Swizzle::BGRA();
const SWIZZLE_000R: Swizzle = Swizzle::from_bytes(*b"000r");
const SWIZZLE_A000: Swizzle = Swizzle::from_bytes(*b"a000");
const SWIZZLE_RRR1: Swizzle = Swizzle::from_bytes(*b"rrr1");

const UPLOAD_AND_RENDER: u32 = COLOR_TYPE_FLAG_UPLOAD_DATA | COLOR_TYPE_FLAG_RENDERABLE;
const UPLOAD_ONLY: u32 = COLOR_TYPE_FLAG_UPLOAD_DATA;
const UPLOAD_WRAPPED_ONLY: u32 = COLOR_TYPE_FLAG_UPLOAD_DATA | COLOR_TYPE_FLAG_WRAPPED_ONLY;

/// Returns whether a format in `K_VK_FORMATS` should be initialized given extension/feature support.
#[inline]
pub const fn format_should_init(
    vk_format: u32,
    supports_ycbcr_conversion: bool,
    supports_rgba10x6_without_ycbcr: bool,
) -> bool {
    match vk_format {
        VK_FORMAT_R10X6G10X6B10X6A10X6_UNORM_4PACK16 => supports_rgba10x6_without_ycbcr,
        VK_FORMAT_G8_B8_R8_3PLANE_420_UNORM
        | VK_FORMAT_G8_B8R8_2PLANE_420_UNORM
        | VK_FORMAT_G10X6_B10X6R10X6_2PLANE_420_UNORM_3PACK16 => supports_ycbcr_conversion,
        _ => true,
    }
}

/// Returns the static `ColorTypeInfo` entries for a texturable `VkFormat` (matching
/// `GrVkCaps::initFormatTable`). Returns an empty slice for compressed/unsupported formats.
pub fn format_color_type_infos(vk_format: u32) -> &'static [VkColorTypeInfoSpec] {
    match vk_format {
        VK_FORMAT_R8G8B8A8_UNORM => {
            const INFOS: [VkColorTypeInfoSpec; 2] = [
                VkColorTypeInfoSpec::new(
                    GrColorType::Rgba8888,
                    GrColorType::Rgba8888,
                    UPLOAD_AND_RENDER,
                    SWIZZLE_RGBA,
                    SWIZZLE_RGBA,
                ),
                VkColorTypeInfoSpec::new(
                    GrColorType::Rgb888x,
                    GrColorType::Rgb888x,
                    UPLOAD_ONLY,
                    SWIZZLE_RGB1,
                    SWIZZLE_RGBA,
                ),
            ];
            &INFOS
        }
        VK_FORMAT_R8_UNORM => {
            const INFOS: [VkColorTypeInfoSpec; 3] = [
                VkColorTypeInfoSpec::new(
                    GrColorType::R8,
                    GrColorType::R8,
                    UPLOAD_AND_RENDER,
                    SWIZZLE_RGBA,
                    SWIZZLE_RGBA,
                ),
                VkColorTypeInfoSpec::new(
                    GrColorType::Alpha8,
                    GrColorType::Alpha8,
                    UPLOAD_AND_RENDER,
                    SWIZZLE_000R,
                    SWIZZLE_A000,
                ),
                VkColorTypeInfoSpec::new(
                    GrColorType::Gray8,
                    GrColorType::Gray8,
                    UPLOAD_ONLY,
                    SWIZZLE_RRR1,
                    SWIZZLE_RGBA,
                ),
            ];
            &INFOS
        }
        VK_FORMAT_B8G8R8A8_UNORM => {
            const INFOS: [VkColorTypeInfoSpec; 3] = [
                VkColorTypeInfoSpec::new(
                    GrColorType::Bgra8888,
                    GrColorType::Bgra8888,
                    UPLOAD_AND_RENDER,
                    SWIZZLE_RGBA,
                    SWIZZLE_RGBA,
                ),
                VkColorTypeInfoSpec::new(
                    GrColorType::Bgr888x,
                    GrColorType::Bgr888x,
                    UPLOAD_ONLY,
                    SWIZZLE_RGB1,
                    SWIZZLE_RGBA,
                ),
                VkColorTypeInfoSpec::new(
                    GrColorType::Rgb888x,
                    GrColorType::Bgr888x,
                    UPLOAD_ONLY,
                    SWIZZLE_RGB1,
                    SWIZZLE_RGBA,
                ),
            ];
            &INFOS
        }
        VK_FORMAT_R5G6B5_UNORM_PACK16 => {
            const INFOS: [VkColorTypeInfoSpec; 1] = [VkColorTypeInfoSpec::new(
                GrColorType::Bgr565,
                GrColorType::Bgr565,
                UPLOAD_AND_RENDER,
                SWIZZLE_RGBA,
                SWIZZLE_RGBA,
            )];
            &INFOS
        }
        VK_FORMAT_B5G6R5_UNORM_PACK16 => {
            const INFOS: [VkColorTypeInfoSpec; 2] = [
                VkColorTypeInfoSpec::new(
                    GrColorType::Rgb565,
                    GrColorType::Rgb565,
                    UPLOAD_AND_RENDER,
                    SWIZZLE_RGBA,
                    SWIZZLE_RGBA,
                ),
                VkColorTypeInfoSpec::new(
                    GrColorType::Bgr565,
                    GrColorType::Rgb565,
                    UPLOAD_ONLY,
                    SWIZZLE_RGBA,
                    SWIZZLE_RGBA,
                ),
            ];
            &INFOS
        }
        VK_FORMAT_R16G16B16A16_SFLOAT => {
            const INFOS: [VkColorTypeInfoSpec; 3] = [
                VkColorTypeInfoSpec::new(
                    GrColorType::RgbaF16,
                    GrColorType::RgbaF16,
                    UPLOAD_AND_RENDER,
                    SWIZZLE_RGBA,
                    SWIZZLE_RGBA,
                ),
                VkColorTypeInfoSpec::new(
                    GrColorType::RgbaF16Clamped,
                    GrColorType::RgbaF16Clamped,
                    UPLOAD_AND_RENDER,
                    SWIZZLE_RGBA,
                    SWIZZLE_RGBA,
                ),
                VkColorTypeInfoSpec::new(
                    GrColorType::RgbF16F16F16x,
                    GrColorType::RgbF16F16F16x,
                    UPLOAD_ONLY,
                    SWIZZLE_RGB1,
                    SWIZZLE_RGBA,
                ),
            ];
            &INFOS
        }
        VK_FORMAT_R16_SFLOAT => {
            const INFOS: [VkColorTypeInfoSpec; 2] = [
                VkColorTypeInfoSpec::new(
                    GrColorType::AlphaF16,
                    GrColorType::AlphaF16,
                    UPLOAD_AND_RENDER,
                    SWIZZLE_000R,
                    SWIZZLE_A000,
                ),
                VkColorTypeInfoSpec::new(
                    GrColorType::RF16,
                    GrColorType::RF16,
                    UPLOAD_AND_RENDER,
                    SWIZZLE_RGBA,
                    SWIZZLE_RGBA,
                ),
            ];
            &INFOS
        }
        VK_FORMAT_R8G8B8_UNORM => {
            const INFOS: [VkColorTypeInfoSpec; 1] = [VkColorTypeInfoSpec::new(
                GrColorType::Rgb888x,
                GrColorType::Rgb888,
                UPLOAD_AND_RENDER,
                SWIZZLE_RGBA,
                SWIZZLE_RGBA,
            )];
            &INFOS
        }
        VK_FORMAT_R8G8_UNORM => {
            const INFOS: [VkColorTypeInfoSpec; 1] = [VkColorTypeInfoSpec::new(
                GrColorType::Rg88,
                GrColorType::Rg88,
                UPLOAD_AND_RENDER,
                SWIZZLE_RGBA,
                SWIZZLE_RGBA,
            )];
            &INFOS
        }
        VK_FORMAT_A2B10G10R10_UNORM_PACK32 => {
            const INFOS: [VkColorTypeInfoSpec; 2] = [
                VkColorTypeInfoSpec::new(
                    GrColorType::Rgba1010102,
                    GrColorType::Rgba1010102,
                    UPLOAD_AND_RENDER,
                    SWIZZLE_RGBA,
                    SWIZZLE_RGBA,
                ),
                VkColorTypeInfoSpec::new(
                    GrColorType::Rgb101010x,
                    GrColorType::Rgb101010x,
                    UPLOAD_ONLY,
                    SWIZZLE_RGB1,
                    SWIZZLE_RGBA,
                ),
            ];
            &INFOS
        }
        VK_FORMAT_A2R10G10B10_UNORM_PACK32 => {
            const INFOS: [VkColorTypeInfoSpec; 1] = [VkColorTypeInfoSpec::new(
                GrColorType::Bgra1010102,
                GrColorType::Bgra1010102,
                UPLOAD_AND_RENDER,
                SWIZZLE_RGBA,
                SWIZZLE_RGBA,
            )];
            &INFOS
        }
        VK_FORMAT_R10X6G10X6B10X6A10X6_UNORM_4PACK16 => {
            const INFOS: [VkColorTypeInfoSpec; 1] = [VkColorTypeInfoSpec::new(
                GrColorType::Rgba10x6,
                GrColorType::Rgba10x6,
                UPLOAD_AND_RENDER,
                SWIZZLE_RGBA,
                SWIZZLE_RGBA,
            )];
            &INFOS
        }
        VK_FORMAT_B4G4R4A4_UNORM_PACK16 => {
            const INFOS: [VkColorTypeInfoSpec; 1] = [VkColorTypeInfoSpec::new(
                GrColorType::Abgr4444,
                GrColorType::Abgr4444,
                UPLOAD_AND_RENDER,
                SWIZZLE_BGRA,
                SWIZZLE_BGRA,
            )];
            &INFOS
        }
        VK_FORMAT_R4G4B4A4_UNORM_PACK16 => {
            const INFOS: [VkColorTypeInfoSpec; 1] = [VkColorTypeInfoSpec::new(
                GrColorType::Abgr4444,
                GrColorType::Abgr4444,
                UPLOAD_AND_RENDER,
                SWIZZLE_RGBA,
                SWIZZLE_RGBA,
            )];
            &INFOS
        }
        VK_FORMAT_R8G8B8A8_SRGB => {
            const INFOS: [VkColorTypeInfoSpec; 1] = [VkColorTypeInfoSpec::new(
                GrColorType::Rgba8888Srgb,
                GrColorType::Rgba8888Srgb,
                UPLOAD_AND_RENDER,
                SWIZZLE_RGBA,
                SWIZZLE_RGBA,
            )];
            &INFOS
        }
        VK_FORMAT_R16_UNORM => {
            const INFOS: [VkColorTypeInfoSpec; 2] = [
                VkColorTypeInfoSpec::new(
                    GrColorType::Alpha16,
                    GrColorType::Alpha16,
                    UPLOAD_AND_RENDER,
                    SWIZZLE_000R,
                    SWIZZLE_A000,
                ),
                VkColorTypeInfoSpec::new(
                    GrColorType::R16,
                    GrColorType::R16,
                    UPLOAD_AND_RENDER,
                    SWIZZLE_RGBA,
                    SWIZZLE_RGBA,
                ),
            ];
            &INFOS
        }
        VK_FORMAT_R16G16_UNORM => {
            const INFOS: [VkColorTypeInfoSpec; 1] = [VkColorTypeInfoSpec::new(
                GrColorType::Rg1616,
                GrColorType::Rg1616,
                UPLOAD_AND_RENDER,
                SWIZZLE_RGBA,
                SWIZZLE_RGBA,
            )];
            &INFOS
        }
        VK_FORMAT_R16G16B16A16_UNORM => {
            const INFOS: [VkColorTypeInfoSpec; 1] = [VkColorTypeInfoSpec::new(
                GrColorType::Rgba16161616,
                GrColorType::Rgba16161616,
                UPLOAD_AND_RENDER,
                SWIZZLE_RGBA,
                SWIZZLE_RGBA,
            )];
            &INFOS
        }
        VK_FORMAT_R16G16_SFLOAT => {
            const INFOS: [VkColorTypeInfoSpec; 1] = [VkColorTypeInfoSpec::new(
                GrColorType::RgF16,
                GrColorType::RgF16,
                UPLOAD_AND_RENDER,
                SWIZZLE_RGBA,
                SWIZZLE_RGBA,
            )];
            &INFOS
        }
        VK_FORMAT_G8_B8_R8_3PLANE_420_UNORM | VK_FORMAT_G8_B8R8_2PLANE_420_UNORM => {
            const INFOS: [VkColorTypeInfoSpec; 1] = [VkColorTypeInfoSpec::new(
                GrColorType::Rgb888x,
                GrColorType::Rgb888x,
                UPLOAD_WRAPPED_ONLY,
                SWIZZLE_RGBA,
                SWIZZLE_RGBA,
            )];
            &INFOS
        }
        VK_FORMAT_G10X6_B10X6R10X6_2PLANE_420_UNORM_3PACK16 => {
            const INFOS: [VkColorTypeInfoSpec; 1] = [VkColorTypeInfoSpec::new(
                GrColorType::Rgba1010102,
                GrColorType::Rgba1010102,
                UPLOAD_WRAPPED_ONLY,
                SWIZZLE_RGBA,
                SWIZZLE_RGBA,
            )];
            &INFOS
        }
        _ => &[],
    }
}

/// Priority mapping from `GrColorType` to candidate `VkFormat`s, matching `GrVkCaps::setColorType` calls.
pub const COLOR_TYPE_FORMAT_PRIORITIES: &[(GrColorType, &[u32])] = &[
    (GrColorType::Alpha8, &[VK_FORMAT_R8_UNORM]),
    (
        GrColorType::Bgr565,
        &[VK_FORMAT_R5G6B5_UNORM_PACK16, VK_FORMAT_B5G6R5_UNORM_PACK16],
    ),
    (GrColorType::Rgb565, &[VK_FORMAT_B5G6R5_UNORM_PACK16]),
    (
        GrColorType::Abgr4444,
        &[
            VK_FORMAT_R4G4B4A4_UNORM_PACK16,
            VK_FORMAT_B4G4R4A4_UNORM_PACK16,
        ],
    ),
    (GrColorType::Rgba8888, &[VK_FORMAT_R8G8B8A8_UNORM]),
    (GrColorType::Rgba8888Srgb, &[VK_FORMAT_R8G8B8A8_SRGB]),
    (
        GrColorType::Rgb888x,
        &[
            VK_FORMAT_R8G8B8_UNORM,
            VK_FORMAT_R8G8B8A8_UNORM,
            VK_FORMAT_B8G8R8A8_UNORM,
        ],
    ),
    (GrColorType::R8, &[VK_FORMAT_R8_UNORM]),
    (GrColorType::Rg88, &[VK_FORMAT_R8G8_UNORM]),
    (GrColorType::Bgra8888, &[VK_FORMAT_B8G8R8A8_UNORM]),
    (GrColorType::Bgr888x, &[VK_FORMAT_B8G8R8A8_UNORM]),
    (
        GrColorType::Rgba1010102,
        &[VK_FORMAT_A2B10G10R10_UNORM_PACK32],
    ),
    (
        GrColorType::Bgra1010102,
        &[VK_FORMAT_A2R10G10B10_UNORM_PACK32],
    ),
    (
        GrColorType::Rgb101010x,
        &[VK_FORMAT_A2B10G10R10_UNORM_PACK32],
    ),
    (GrColorType::Gray8, &[VK_FORMAT_R8_UNORM]),
    (GrColorType::AlphaF16, &[VK_FORMAT_R16_SFLOAT]),
    (GrColorType::RF16, &[VK_FORMAT_R16_SFLOAT]),
    (GrColorType::RgbaF16, &[VK_FORMAT_R16G16B16A16_SFLOAT]),
    (
        GrColorType::RgbaF16Clamped,
        &[VK_FORMAT_R16G16B16A16_SFLOAT],
    ),
    (GrColorType::RgbF16F16F16x, &[VK_FORMAT_R16G16B16A16_SFLOAT]),
    (GrColorType::Alpha16, &[VK_FORMAT_R16_UNORM]),
    (GrColorType::R16, &[VK_FORMAT_R16_UNORM]),
    (GrColorType::Rg1616, &[VK_FORMAT_R16G16_UNORM]),
    (GrColorType::Rgba16161616, &[VK_FORMAT_R16G16B16A16_UNORM]),
    (GrColorType::RgF16, &[VK_FORMAT_R16G16_SFLOAT]),
    (
        GrColorType::Rgba10x6,
        &[VK_FORMAT_R10X6G10X6B10X6A10X6_UNORM_4PACK16],
    ),
];

/// Builds `fColorTypeToFormatTable[kGrColorTypeCnt]` given which of the 25 formats are texturable.
pub fn build_color_type_to_format_table(
    format_is_texturable: &[bool; NUM_VK_FORMATS],
) -> [u32; GR_COLOR_TYPE_COUNT] {
    let mut table = [VK_FORMAT_UNDEFINED; GR_COLOR_TYPE_COUNT];
    for &(ct, candidates) in COLOR_TYPE_FORMAT_PRIORITIES {
        let ct_u32 = ct as u32;
        for &fmt in candidates {
            if let Some(idx) = vk_format_table_index(fmt) {
                if format_is_texturable[idx] {
                    let infos = format_color_type_infos(fmt);
                    if infos.iter().any(|info| info.color_type == ct_u32) {
                        table[ct as usize] = fmt;
                        break;
                    }
                }
            }
        }
    }
    table
}

// ============================================================================
// Caps initialization & Driver correctness workarounds
// ============================================================================

/// All inputs required to compute `GrVkCaps`, `GrCaps`, and `GrShaderCaps` fields.
#[derive(Debug, Clone, Copy, Default)]
#[repr(C)]
pub struct VkCapsInitInput {
    // Physical device properties
    pub vendor_id: u32,
    pub device_id: u32,
    pub driver_version: u32,
    pub max_vertex_input_attributes: u32,
    pub standard_sample_locations: bool,
    pub max_image_dimension_2d: u32,
    pub max_push_constants_size: u32,
    pub optimal_buffer_copy_row_pitch_alignment: u64,
    pub max_descriptor_set_input_attachments: u32,
    pub max_sampler_anisotropy: f32,
    pub max_draw_indirect_count: u32,
    pub max_per_stage_descriptor_sampled_images: u32,
    pub max_per_stage_descriptor_samplers: u32,

    // Physical device features & extension features
    pub feature_dual_src_blend: bool,
    pub feature_draw_indirect_first_instance: bool,
    pub feature_multi_draw_indirect: bool,
    pub has_swapchain_ext: bool,
    pub has_android_ahb_ext: bool,
    pub has_ycbcr_conversion_feature: bool,
    pub has_drm_format_modifier_ext: bool,
    pub has_device_fault_feature: bool,
    pub has_frame_boundary_feature: bool,
    pub has_pipeline_cache_control_feature: bool,
    pub has_conservative_raster_ext: bool,
    pub has_blend_op_advanced_ext: bool,
    pub blend_op_advanced_all_operations: bool,
    pub blend_op_advanced_coherent_operations: bool,

    // Memory properties (summary: whether any memory type satisfies required lazy flags)
    pub has_lazy_memory: bool,
    pub has_lazy_protected_memory: bool,

    // Context options & platform info
    pub is_protected: bool,
    pub allow_msaa_on_imagination: bool,
    pub allow_discardable_msaa_on_imagination: bool,
    pub max_cached_vulkan_secondary_command_buffers: i32,
    pub disable_driver_correctness_workarounds: bool,
    pub is_win: bool,
    pub is_android: bool,
    pub is_unix: bool,
    pub android_api_version: i32,
}

/// Complete resolved capabilities output for `GrVkCaps`, `GrCaps`, and `GrShaderCaps`.
#[derive(Debug, Clone, Copy, PartialEq)]
#[repr(C)]
pub struct VkCapsResolved {
    // GrCaps fields
    pub mipmap_support: bool,
    pub aniso_support: bool,
    pub npot_texture_tile_support: bool,
    pub reuse_scratch_textures: bool,
    pub reuse_scratch_buffers: bool,
    pub gpu_tracing_support: bool,
    pub oversized_stencil_support: bool,
    pub draw_instanced_support: bool,
    pub semaphore_support: bool,
    pub backend_semaphore_support: bool,
    pub finished_proc_async_callback_support: bool,
    pub cross_context_texture_support: bool,
    pub half_float_vertex_attribute_support: bool,
    pub read_pixels_row_bytes_support: bool,
    pub write_pixels_row_bytes_support: bool,
    pub transfer_from_buffer_to_texture_support: bool,
    pub transfer_from_surface_to_buffer_support: bool,
    pub transfer_from_buffer_to_buffer_support: bool,
    pub dynamic_state_array_gp_texture_support: bool,
    pub texture_barrier_support: bool,
    pub supports_ahardware_buffer_images: bool,
    pub supports_protected_content: bool,
    pub prefer_discardable_msaa_attachment: bool,
    pub prefer_fullscreen_clears: bool,
    pub discard_stencil_values_after_render_pass: bool,
    pub clears_are_faster_than_loads: bool,
    pub native_draw_indirect_support: bool,
    pub max_vertex_attributes: i32,
    pub sample_locations_support: bool,
    pub conservative_raster_support: bool,
    pub wireframe_support: bool,
    pub max_render_target_size: i32,
    pub max_texture_size: i32,
    pub max_preferred_render_target_size: i32,
    pub max_push_constants_size: i32,
    pub transfer_buffer_row_bytes_alignment: usize,
    pub buffer_map_threshold: usize,
    pub map_buffer_flags: u32,
    pub blend_equation_support: u32,
    pub should_collapse_src_over_to_src_when_able: bool,
    pub enforce_image_footprint_fits_in_32_bits: bool,
    pub avoid_write_pixels_fast_path: bool,

    // GrShaderCaps fields
    pub shader_must_declare_fragment_front_facing: bool,
    pub shader_flat_interpolation_support: bool,
    pub shader_prefer_flat_interpolation: bool,
    pub shader_sample_mask_support: bool,
    pub shader_derivative_support: bool,
    pub shader_explicit_texture_lod_support: bool,
    pub shader_dual_source_blending_support: bool,
    pub shader_integer_support: bool,
    pub shader_nonsquare_matrix_support: bool,
    pub shader_inverse_hyperbolic_support: bool,
    pub shader_vertex_id_support: bool,
    pub shader_infinity_support: bool,
    pub shader_nonconstant_array_index_support: bool,
    pub shader_bit_manipulation_support: bool,
    pub shader_float_is_32_bits: bool,
    pub shader_half_is_32_bits: bool,
    pub shader_max_fragment_samplers: i32,
    pub shader_adv_blend_eq_interaction: u32,
    pub shader_perlin_noise_rounding_fix: bool,
    pub shader_atan2_implemented_as_atan_y_over_x: bool,
    pub shader_rewrite_matrix_vector_multiply: bool,
    pub shader_cannot_use_relaxed_precision_on_image_sample: bool,

    // GrVkCaps fields
    pub must_sync_command_buffers_with_queue: bool,
    pub sleep_after_lost_device_wait: bool,
    pub should_always_use_dedicated_image_memory: bool,
    pub avoid_update_buffers: bool,
    pub supports_swapchain: bool,
    pub supports_android_hwb_external_memory: bool,
    pub supports_ycbcr_conversion: bool,
    pub supports_drm_format_modifiers: bool,
    pub supports_device_fault_info: bool,
    pub supports_frame_boundary: bool,
    pub supports_pipeline_creation_cache_control: bool,
    pub prefer_primary_over_secondary_command_buffers: bool,
    pub must_invalidate_primary_cmd_buffer_state_after_clear_attachments: bool,
    pub gpu_only_buffers_more_performant: bool,
    pub should_persistently_map_cpu_to_gpu_buffers: bool,
    pub max_per_pool_cached_secondary_command_buffers: i32,
    pub max_input_attachment_descriptors: u32,
    pub max_sampler_anisotropy: f32,
    pub must_load_full_image_with_discardable_msaa: bool,
    pub supports_discardable_msaa_for_dmsaa: bool,
    pub supports_memoryless_attachments: bool,
    pub must_leak_descriptor_pool_on_error: bool,
    pub max_draw_indirect_draw_count: u32,
}

/// Scans `VkPhysicalDeviceMemoryProperties::memoryTypes` flags for lazy & lazy+protected heaps.
pub fn scan_memory_type_lazy_support(property_flags: &[u32]) -> (bool, bool) {
    let mut has_lazy = false;
    let mut has_lazy_protected = false;
    let lazy_prot = VK_MEMORY_PROPERTY_LAZILY_ALLOCATED_BIT | VK_MEMORY_PROPERTY_PROTECTED_BIT;
    for &flags in property_flags {
        if (flags & VK_MEMORY_PROPERTY_LAZILY_ALLOCATED_BIT)
            == VK_MEMORY_PROPERTY_LAZILY_ALLOCATED_BIT
        {
            has_lazy = true;
        }
        if (flags & lazy_prot) == lazy_prot {
            has_lazy_protected = true;
        }
    }
    (has_lazy, has_lazy_protected)
}

/// Resolves all `GrVkCaps`, `GrCaps`, and `GrShaderCaps` settings from physical device properties,
/// features, extensions, memory properties, context options, and platform/driver workarounds.
pub fn resolve_vk_caps(input: &VkCapsInitInput) -> VkCapsResolved {
    let mut c = VkCapsResolved {
        // Constructor defaults
        mipmap_support: true,
        aniso_support: true,
        npot_texture_tile_support: true,
        reuse_scratch_textures: true,
        reuse_scratch_buffers: true,
        gpu_tracing_support: false,
        oversized_stencil_support: true, // set in initGrCaps
        draw_instanced_support: true,
        semaphore_support: true,
        backend_semaphore_support: true,
        finished_proc_async_callback_support: true,
        cross_context_texture_support: true,
        half_float_vertex_attribute_support: true,
        read_pixels_row_bytes_support: true,
        write_pixels_row_bytes_support: true,
        transfer_from_buffer_to_texture_support: true,
        transfer_from_surface_to_buffer_support: true,
        transfer_from_buffer_to_buffer_support: true,
        dynamic_state_array_gp_texture_support: true,
        texture_barrier_support: true,
        supports_ahardware_buffer_images: false,
        supports_protected_content: false,
        prefer_discardable_msaa_attachment: false,
        prefer_fullscreen_clears: false,
        discard_stencil_values_after_render_pass: false,
        clears_are_faster_than_loads: false,
        native_draw_indirect_support: false,
        max_vertex_attributes: 0,
        sample_locations_support: false,
        conservative_raster_support: false,
        wireframe_support: true,
        max_render_target_size: 4096,
        max_texture_size: 4096,
        max_preferred_render_target_size: 4096,
        max_push_constants_size: 0,
        transfer_buffer_row_bytes_alignment: 4,
        buffer_map_threshold: 0,
        map_buffer_flags: GR_CAPS_MAP_CAN_MAP | GR_CAPS_MAP_SUBSET | GR_CAPS_MAP_ASYNC_READ,
        blend_equation_support: GR_CAPS_BLEND_EQUATION_BASIC,
        should_collapse_src_over_to_src_when_able: false,
        enforce_image_footprint_fits_in_32_bits: false,
        avoid_write_pixels_fast_path: false,

        // ShaderCaps defaults
        shader_must_declare_fragment_front_facing: true,
        shader_flat_interpolation_support: true,
        shader_prefer_flat_interpolation: input.vendor_id != K_QUALCOMM_VK_VENDOR,
        shader_sample_mask_support: true,
        shader_derivative_support: true,
        shader_explicit_texture_lod_support: true,
        shader_dual_source_blending_support: input.feature_dual_src_blend,
        shader_integer_support: true,
        shader_nonsquare_matrix_support: true,
        shader_inverse_hyperbolic_support: true,
        shader_vertex_id_support: true,
        shader_infinity_support: true,
        shader_nonconstant_array_index_support: true,
        shader_bit_manipulation_support: true,
        shader_float_is_32_bits: true,
        shader_half_is_32_bits: false,
        shader_max_fragment_samplers: input
            .max_per_stage_descriptor_sampled_images
            .min(input.max_per_stage_descriptor_samplers)
            .min(i32::MAX as u32) as i32,
        shader_adv_blend_eq_interaction: GR_SHADER_CAPS_ADV_BLEND_NOT_SUPPORTED,
        shader_perlin_noise_rounding_fix: false,
        shader_atan2_implemented_as_atan_y_over_x: false,
        shader_rewrite_matrix_vector_multiply: false,
        shader_cannot_use_relaxed_precision_on_image_sample: false,

        // GrVkCaps defaults
        must_sync_command_buffers_with_queue: false,
        sleep_after_lost_device_wait: false,
        should_always_use_dedicated_image_memory: false,
        avoid_update_buffers: false,
        supports_swapchain: input.has_swapchain_ext,
        supports_android_hwb_external_memory: false,
        supports_ycbcr_conversion: input.has_ycbcr_conversion_feature,
        supports_drm_format_modifiers: input.has_drm_format_modifier_ext,
        supports_device_fault_info: input.has_device_fault_feature,
        supports_frame_boundary: input.has_frame_boundary_feature,
        supports_pipeline_creation_cache_control: input.has_pipeline_cache_control_feature,
        prefer_primary_over_secondary_command_buffers: true,
        must_invalidate_primary_cmd_buffer_state_after_clear_attachments: false,
        gpu_only_buffers_more_performant: false,
        should_persistently_map_cpu_to_gpu_buffers: true,
        max_per_pool_cached_secondary_command_buffers: 100,
        max_input_attachment_descriptors: input.max_descriptor_set_input_attachments,
        max_sampler_anisotropy: input.max_sampler_anisotropy,
        must_load_full_image_with_discardable_msaa: false,
        supports_discardable_msaa_for_dmsaa: true,
        supports_memoryless_attachments: false,
        must_leak_descriptor_pool_on_error: false,
        max_draw_indirect_draw_count: 0,
    };

    if input.is_android && input.has_android_ahb_ext {
        c.supports_android_hwb_external_memory = true;
        c.supports_ahardware_buffer_images = true;
    }

    if input.is_protected {
        c.supports_protected_content = true;
        c.avoid_update_buffers = true;
        c.should_always_use_dedicated_image_memory = true;
    }

    // Memoryless / discardable MSAA attachment policy
    if input.vendor_id == K_ARM_VK_VENDOR
        || (input.vendor_id == K_IMAGINATION_VK_VENDOR
            && input.allow_msaa_on_imagination
            && input.allow_discardable_msaa_on_imagination)
    {
        let lazy_ok = if c.supports_protected_content {
            input.has_lazy_protected_memory
        } else {
            input.has_lazy_memory
        };
        if lazy_ok {
            c.prefer_discardable_msaa_attachment = true;
            c.supports_memoryless_attachments = true;
        }
    }

    // initGrCaps
    const K_MAX_VERTEX_ATTRIBUTES: u32 = 64;
    c.max_vertex_attributes = input
        .max_vertex_input_attributes
        .min(K_MAX_VERTEX_ATTRIBUTES) as i32;
    c.sample_locations_support = input.standard_sample_locations;
    c.conservative_raster_support = input.has_conservative_raster_ext;
    let max_dim = input.max_image_dimension_2d.min(i32::MAX as u32) as i32;
    c.max_render_target_size = max_dim;
    c.max_texture_size = max_dim;
    c.max_preferred_render_target_size = max_dim;
    c.max_push_constants_size = input.max_push_constants_size.min(i32::MAX as u32) as i32;
    c.transfer_buffer_row_bytes_alignment =
        4usize.max(input.optimal_buffer_copy_row_pitch_alignment as usize);

    if input.has_blend_op_advanced_ext && input.blend_op_advanced_all_operations {
        c.shader_adv_blend_eq_interaction = GR_SHADER_CAPS_ADV_BLEND_AUTOMATIC;
        if input.blend_op_advanced_coherent_operations {
            c.blend_equation_support = GR_CAPS_BLEND_EQUATION_ADVANCED_COHERENT;
        } else {
            c.blend_equation_support = GR_CAPS_BLEND_EQUATION_ADVANCED;
        }
    }

    if input.vendor_id == K_ARM_VK_VENDOR {
        c.should_collapse_src_over_to_src_when_able = true;
    }

    // Post-initGrCaps / initShaderCaps vendor tuning
    if is_tiler_gpu(input.vendor_id) {
        c.prefer_fullscreen_clears = true;
        c.discard_stencil_values_after_render_pass = true;
        c.clears_are_faster_than_loads = true;
    }

    if input.vendor_id == K_NVIDIA_VK_VENDOR || input.vendor_id == K_AMD_VK_VENDOR {
        c.gpu_only_buffers_more_performant = true;
        c.should_persistently_map_cpu_to_gpu_buffers = false;
    }

    if input.vendor_id == K_QUALCOMM_VK_VENDOR {
        c.avoid_update_buffers = true;
    }

    c.native_draw_indirect_support = input.feature_draw_indirect_first_instance;
    if input.vendor_id == K_QUALCOMM_VK_VENDOR {
        c.native_draw_indirect_support = false;
    }
    if c.native_draw_indirect_support {
        c.max_draw_indirect_draw_count = input.max_draw_indirect_count;
    }

    if input.is_unix && input.vendor_id == K_NVIDIA_VK_VENDOR {
        c.should_always_use_dedicated_image_memory = true;
    }

    if input.max_cached_vulkan_secondary_command_buffers >= 0 {
        c.max_per_pool_cached_secondary_command_buffers =
            input.max_cached_vulkan_secondary_command_buffers;
    }

    if !input.disable_driver_correctness_workarounds {
        apply_driver_correctness_workarounds(&mut c, input);
    }

    c
}

/// Applies all driver correctness workarounds matching `GrVkCaps::applyDriverCorrectnessWorkarounds`.
fn apply_driver_correctness_workarounds(c: &mut VkCapsResolved, input: &VkCapsInitInput) {
    if input.is_win {
        if input.vendor_id == K_NVIDIA_VK_VENDOR || input.vendor_id == K_INTEL_VK_VENDOR {
            c.must_sync_command_buffers_with_queue = true;
        }
    } else if input.is_android && input.vendor_id == K_IMAGINATION_VK_VENDOR {
        c.must_sync_command_buffers_with_queue = true;
    }

    let android_api = if input.is_android {
        input.android_api_version
    } else {
        0
    };

    if c.supports_protected_content && input.vendor_id == K_QUALCOMM_VK_VENDOR && android_api <= 28
    {
        c.supports_protected_content = false;
    }

    if input.vendor_id == K_ARM_VK_VENDOR && android_api <= 28 {
        c.should_always_use_dedicated_image_memory = true;
    }

    let driver_version =
        parse_vulkan_driver_version(VK_DRIVER_ID_ARM_PROPRIETARY, input.driver_version);
    if input.vendor_id == K_ARM_VK_VENDOR
        && driver_version >= DriverVersion::new(42, 0)
        && driver_version < DriverVersion::new(56, 0)
    {
        c.sleep_after_lost_device_wait = true;
    }

    if input.vendor_id == K_ARM_VK_VENDOR && android_api <= 28 {
        c.prefer_primary_over_secondary_command_buffers = false;
        c.texture_barrier_support = false;
        c.blend_equation_support = GR_CAPS_BLEND_EQUATION_BASIC;
    }

    if input.vendor_id == K_QUALCOMM_VK_VENDOR && android_api <= 28 {
        c.prefer_discardable_msaa_attachment = false;
        c.supports_discardable_msaa_for_dmsaa = false;
    }

    if input.vendor_id == K_IMAGINATION_VK_VENDOR && input.allow_msaa_on_imagination {
        c.supports_discardable_msaa_for_dmsaa = false;
        if !input.allow_discardable_msaa_on_imagination {
            c.prefer_discardable_msaa_attachment = false;
        }
    }

    if input.vendor_id == K_ARM_VK_VENDOR {
        c.shader_perlin_noise_rounding_fix = true;
    }

    if input.vendor_id == K_QUALCOMM_VK_VENDOR
        || input.vendor_id == K_AMD_VK_VENDOR
        || (input.vendor_id == K_IMAGINATION_VK_VENDOR && input.allow_msaa_on_imagination)
    {
        c.must_invalidate_primary_cmd_buffer_state_after_clear_attachments = true;
    }

    if input.vendor_id == K_QUALCOMM_VK_VENDOR
        || input.vendor_id == K_ARM_VK_VENDOR
        || (input.vendor_id == K_IMAGINATION_VK_VENDOR && input.allow_msaa_on_imagination)
        || (input.vendor_id == K_GOOGLE_VK_VENDOR && input.device_id == K_SWIFTSHADER_DEVICE_ID)
    {
        c.must_load_full_image_with_discardable_msaa = true;
    }

    if input.vendor_id == K_GOOGLE_VK_VENDOR && input.device_id == K_SWIFTSHADER_DEVICE_ID {
        c.reuse_scratch_buffers = false;
    }

    if input.vendor_id == K_IMAGINATION_VK_VENDOR {
        c.must_leak_descriptor_pool_on_error = true;
    }

    // GrCaps workarounds
    if input.vendor_id == K_IMAGINATION_VK_VENDOR {
        c.enforce_image_footprint_fits_in_32_bits = true;
    }

    if input.vendor_id == K_ARM_VK_VENDOR {
        c.avoid_write_pixels_fast_path = true;
    }

    if input.vendor_id == K_AMD_VK_VENDOR {
        c.max_vertex_attributes = c.max_vertex_attributes.min(32);
    }

    if input.vendor_id == K_QUALCOMM_VK_VENDOR {
        c.texture_barrier_support = false;
    }

    if input.is_win
        && input.vendor_id == K_INTEL_VK_VENDOR
        && get_intel_gen(get_intel_gpu_type(input.device_id)) >= 9
    {
        c.texture_barrier_support = false;
    }

    if input.vendor_id == K_ARM_VK_VENDOR && android_api <= 28 {
        c.native_draw_indirect_support = false;
    }

    // GrShaderCaps workarounds
    if input.vendor_id == K_IMAGINATION_VK_VENDOR {
        c.shader_atan2_implemented_as_atan_y_over_x = true;
    }

    if input.vendor_id == K_ARM_VK_VENDOR {
        c.shader_rewrite_matrix_vector_multiply = true;
    }

    if input.vendor_id == K_NVIDIA_VK_VENDOR {
        c.shader_cannot_use_relaxed_precision_on_image_sample = true;
    }
}

// ============================================================================
// Runtime capability queries
// ============================================================================

/// Result of `supported_write_pixels_color_type` / `supported_read_pixels_color_type`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct SupportedTransferColorType {
    pub color_type: u32,
    pub offset_alignment: usize,
}

/// Evaluates `GrVkCaps::supportedWritePixelsColorType`.
pub fn supported_write_pixels_color_type(
    surface_color_type: u32,
    vk_format: u32,
    is_external: bool,
    format_is_texturable: bool,
) -> SupportedTransferColorType {
    if is_external || vk_format_needs_ycbcr_sampler(vk_format) || !format_is_texturable {
        return SupportedTransferColorType {
            color_type: GrColorType::Unknown as u32,
            offset_alignment: 0,
        };
    }

    let offset_alignment = align_to_4(vk_format_bytes_per_block(vk_format));
    for info in format_color_type_infos(vk_format) {
        if info.color_type == surface_color_type {
            return SupportedTransferColorType {
                color_type: info.transfer_color_type,
                offset_alignment,
            };
        }
    }

    SupportedTransferColorType {
        color_type: GrColorType::Unknown as u32,
        offset_alignment: 0,
    }
}

/// Evaluates `GrVkCaps::onSupportedReadPixelsColorType`.
pub fn supported_read_pixels_color_type(
    src_color_type: u32,
    vk_format: u32,
    compression: TextureCompressionType,
    format_is_texturable: bool,
) -> SupportedTransferColorType {
    if vk_format_needs_ycbcr_sampler(vk_format) {
        return SupportedTransferColorType {
            color_type: GrColorType::Unknown as u32,
            offset_alignment: 0,
        };
    }

    if compression != TextureCompressionType::None {
        let ct = if compression.is_opaque() {
            GrColorType::Rgb888x
        } else {
            GrColorType::Rgba8888
        };
        return SupportedTransferColorType {
            color_type: ct as u32,
            offset_alignment: 0,
        };
    }

    if !format_is_texturable {
        return SupportedTransferColorType {
            color_type: GrColorType::Unknown as u32,
            offset_alignment: 0,
        };
    }

    let offset_alignment = align_to_4(vk_format_bytes_per_block(vk_format));
    for info in format_color_type_infos(vk_format) {
        if info.color_type == src_color_type {
            return SupportedTransferColorType {
                color_type: info.transfer_color_type,
                offset_alignment,
            };
        }
    }

    SupportedTransferColorType {
        color_type: GrColorType::Unknown as u32,
        offset_alignment: 0,
    }
}

/// Mirrors `GrCaps::SurfaceReadPixelsSupport`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum SurfaceReadPixelsSupport {
    Supported = 0,
    CopyToTexture2D = 1,
    Unsupported = 2,
}

/// Evaluates `GrVkCaps::surfaceSupportsReadPixels`.
#[inline]
pub const fn surface_supports_read_pixels(
    is_protected: bool,
    is_texture: bool,
    has_texture_image: bool,
    tex_has_valid_ycbcr: bool,
    tex_vk_format: u32,
    is_render_target: bool,
    rt_num_samples: i32,
) -> SurfaceReadPixelsSupport {
    if is_protected {
        return SurfaceReadPixelsSupport::Unsupported;
    }
    if is_texture {
        if !has_texture_image {
            return SurfaceReadPixelsSupport::Unsupported;
        }
        if tex_has_valid_ycbcr || vk_format_is_compressed(tex_vk_format) {
            return SurfaceReadPixelsSupport::CopyToTexture2D;
        }
        return SurfaceReadPixelsSupport::Supported;
    }
    if is_render_target {
        if rt_num_samples > 1 {
            return SurfaceReadPixelsSupport::CopyToTexture2D;
        }
        return SurfaceReadPixelsSupport::Supported;
    }
    SurfaceReadPixelsSupport::Unsupported
}

/// Evaluates `GrVkCaps::onSurfaceSupportsWritePixels`.
#[inline]
pub const fn surface_supports_write_pixels(
    is_render_target: bool,
    rt_num_samples: i32,
    is_texture: bool,
    has_texture_image: bool,
    tex_has_valid_ycbcr: bool,
) -> bool {
    if is_render_target {
        return rt_num_samples <= 1 && is_texture;
    }
    if is_texture {
        if !has_texture_image {
            return false;
        }
        if tex_has_valid_ycbcr {
            return false;
        }
    }
    true
}

/// Evaluates `GrVkCaps::onAreColorTypeAndFormatCompatible`.
pub fn are_color_type_and_format_compatible(
    color_type: u32,
    vk_format: u32,
    ycbcr_is_valid: bool,
    ycbcr_has_external_format: bool,
    format_is_texturable: bool,
) -> bool {
    if ycbcr_is_valid && !vk_format_needs_ycbcr_sampler(vk_format) {
        return vk_format == VK_FORMAT_UNDEFINED && ycbcr_has_external_format;
    }
    if !format_is_texturable {
        return false;
    }
    format_color_type_infos(vk_format)
        .iter()
        .any(|info| info.color_type == color_type)
}

/// Evaluates `GrVkCaps::getBackendFormatFromCompressionType` (returns `VK_FORMAT_UNDEFINED` if unsupported).
#[inline]
pub const fn compression_type_to_vk_format(
    compression: TextureCompressionType,
    etc2_texturable: bool,
    bc1_rgb_texturable: bool,
    bc1_rgba_texturable: bool,
) -> u32 {
    match compression {
        TextureCompressionType::None => VK_FORMAT_UNDEFINED,
        TextureCompressionType::Etc2Rgb8Unorm => {
            if etc2_texturable {
                VK_FORMAT_ETC2_R8G8B8_UNORM_BLOCK
            } else {
                VK_FORMAT_UNDEFINED
            }
        }
        TextureCompressionType::Bc1Rgb8Unorm => {
            if bc1_rgb_texturable {
                VK_FORMAT_BC1_RGB_UNORM_BLOCK
            } else {
                VK_FORMAT_UNDEFINED
            }
        }
        TextureCompressionType::Bc1Rgba8Unorm => {
            if bc1_rgba_texturable {
                VK_FORMAT_BC1_RGBA_UNORM_BLOCK
            } else {
                VK_FORMAT_UNDEFINED
            }
        }
    }
}

/// Evaluates `GrVkCaps::onGetDstSampleFlagsForProxy`.
#[inline]
pub const fn dst_sample_flags_for_proxy(
    num_samples: i32,
    is_texture_proxy: bool,
    supports_vk_input_attachment: bool,
) -> u32 {
    let is_msaa_with_resolve = num_samples > 1 && is_texture_proxy;
    if !is_msaa_with_resolve && supports_vk_input_attachment {
        GR_DST_SAMPLE_FLAG_REQUIRES_TEXTURE_BARRIER | GR_DST_SAMPLE_FLAG_AS_INPUT_ATTACHMENT
    } else {
        GR_DST_SAMPLE_FLAG_NONE
    }
}

/// Evaluates `GrVkCaps::onSupportsDynamicMSAA`.
#[inline]
pub const fn supports_dynamic_msaa(
    supports_discardable_msaa_for_dmsaa: bool,
    supports_vk_input_attachment: bool,
    num_samples: i32,
) -> bool {
    supports_discardable_msaa_for_dmsaa && supports_vk_input_attachment && num_samples == 1
}

/// Evaluates `GrVkCaps::renderTargetSupportsDiscardableMSAA`.
#[inline]
pub const fn render_target_supports_discardable_msaa(
    has_resolve_attachment: bool,
    resolve_supports_input_attachment: bool,
    rt_num_samples: i32,
    prefer_discardable_msaa: bool,
    supports_discardable_msaa_for_dmsaa: bool,
) -> bool {
    has_resolve_attachment
        && resolve_supports_input_attachment
        && ((rt_num_samples > 1 && prefer_discardable_msaa)
            || (rt_num_samples == 1 && supports_discardable_msaa_for_dmsaa))
}

/// Evaluates `GrVkCaps::programInfoWillUseDiscardableMSAA`.
#[inline]
pub const fn program_info_will_use_discardable_msaa(
    target_has_vk_resolve_with_input: bool,
    program_num_samples: i32,
    target_num_samples: i32,
    prefer_discardable_msaa: bool,
    supports_discardable_msaa_for_dmsaa: bool,
) -> bool {
    target_has_vk_resolve_with_input
        && program_num_samples > 1
        && ((target_num_samples > 1 && prefer_discardable_msaa)
            || (target_num_samples == 1 && supports_discardable_msaa_for_dmsaa))
}

/// Resolved render-pass flags for `GrVkCaps::makeDesc`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct ProgramDescRenderPassPlan {
    pub self_dep_flags: u32,
    pub needs_resolve: bool,
    pub load_from_resolve: u32,
}

/// Plans `selfDepFlags`, `needsResolve`, and `loadFromResolve` for `GrVkCaps::makeDesc`.
#[inline]
pub const fn plan_program_desc_render_pass(
    render_pass_barriers: u32,
    target_has_vk_resolve_with_input: bool,
    program_num_samples: i32,
    target_num_samples: i32,
    color_load_op: u32,
    override_flags: u32,
    prefer_discardable_msaa: bool,
    supports_discardable_msaa_for_dmsaa: bool,
) -> ProgramDescRenderPassPlan {
    let mut self_dep_flags = SELF_DEP_NONE;
    if (render_pass_barriers & GR_XFER_BARRIER_BLEND) != 0 {
        self_dep_flags |= SELF_DEP_FOR_NON_COHERENT_ADV_BLEND;
    }
    if (render_pass_barriers & GR_XFER_BARRIER_TEXTURE) != 0 {
        self_dep_flags |= SELF_DEP_FOR_INPUT_ATTACHMENT;
    }

    let needs_resolve = program_info_will_use_discardable_msaa(
        target_has_vk_resolve_with_input,
        program_num_samples,
        target_num_samples,
        prefer_discardable_msaa,
        supports_discardable_msaa_for_dmsaa,
    );

    let force_load_from_resolve =
        (override_flags & GR_PROGRAM_DESC_OVERRIDE_VK_HAS_RESOLVE_LOAD_SUBPASS) != 0;

    let load_from_resolve = if needs_resolve
        && (color_load_op == GR_LOAD_OP_LOAD || force_load_from_resolve)
    {
        LoadFromResolve::Load as u32
    } else {
        LoadFromResolve::No as u32
    };

    ProgramDescRenderPassPlan {
        self_dep_flags,
        needs_resolve,
        load_from_resolve,
    }
}

/// Returns `GrVkCaps::getFragmentUniformBinding`.
#[inline]
pub const fn fragment_uniform_binding() -> i32 {
    GR_VK_UNIFORM_BINDING
}

/// Returns `GrVkCaps::getFragmentUniformSet`.
#[inline]
pub const fn fragment_uniform_set() -> i32 {
    GR_VK_UNIFORM_BUFFER_DESC_SET
}

/// Returns `GrVkCaps::getPushConstantStageFlags`.
#[inline]
pub const fn push_constant_stage_flags() -> u32 {
    VK_SHADER_STAGE_VERTEX_BIT | VK_SHADER_STAGE_FRAGMENT_BIT
}

/// Entry for `GrVkCaps::getTestingCombinations`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct TestingCombination {
    pub color_type: u32,
    pub vk_format: u32,
}

/// All 32 testing combinations matching `GrVkCaps::getTestingCombinations`.
pub const TESTING_COMBINATIONS: [TestingCombination; 32] = [
    TestingCombination { color_type: GrColorType::Alpha8 as u32, vk_format: VK_FORMAT_R8_UNORM },
    TestingCombination { color_type: GrColorType::Bgr565 as u32, vk_format: VK_FORMAT_R5G6B5_UNORM_PACK16 },
    TestingCombination { color_type: GrColorType::Rgb565 as u32, vk_format: VK_FORMAT_B5G6R5_UNORM_PACK16 },
    TestingCombination { color_type: GrColorType::Abgr4444 as u32, vk_format: VK_FORMAT_R4G4B4A4_UNORM_PACK16 },
    TestingCombination { color_type: GrColorType::Abgr4444 as u32, vk_format: VK_FORMAT_B4G4R4A4_UNORM_PACK16 },
    TestingCombination { color_type: GrColorType::Rgba8888 as u32, vk_format: VK_FORMAT_R8G8B8A8_UNORM },
    TestingCombination { color_type: GrColorType::Rgba8888Srgb as u32, vk_format: VK_FORMAT_R8G8B8A8_SRGB },
    TestingCombination { color_type: GrColorType::Rgb888x as u32, vk_format: VK_FORMAT_R8G8B8A8_UNORM },
    TestingCombination { color_type: GrColorType::Rgb888x as u32, vk_format: VK_FORMAT_B8G8R8A8_UNORM },
    TestingCombination { color_type: GrColorType::Rgb888x as u32, vk_format: VK_FORMAT_R8G8B8_UNORM },
    TestingCombination { color_type: GrColorType::R8 as u32, vk_format: VK_FORMAT_R8_UNORM },
    TestingCombination { color_type: GrColorType::Rg88 as u32, vk_format: VK_FORMAT_R8G8_UNORM },
    TestingCombination { color_type: GrColorType::Bgra8888 as u32, vk_format: VK_FORMAT_B8G8R8A8_UNORM },
    TestingCombination { color_type: GrColorType::Bgr888x as u32, vk_format: VK_FORMAT_B8G8R8A8_UNORM },
    TestingCombination { color_type: GrColorType::Rgba1010102 as u32, vk_format: VK_FORMAT_A2B10G10R10_UNORM_PACK32 },
    TestingCombination { color_type: GrColorType::Bgra1010102 as u32, vk_format: VK_FORMAT_A2R10G10B10_UNORM_PACK32 },
    TestingCombination { color_type: GrColorType::Rgb101010x as u32, vk_format: VK_FORMAT_A2B10G10R10_UNORM_PACK32 },
    TestingCombination { color_type: GrColorType::Rgba10x6 as u32, vk_format: VK_FORMAT_R10X6G10X6B10X6A10X6_UNORM_4PACK16 },
    TestingCombination { color_type: GrColorType::Gray8 as u32, vk_format: VK_FORMAT_R8_UNORM },
    TestingCombination { color_type: GrColorType::AlphaF16 as u32, vk_format: VK_FORMAT_R16_SFLOAT },
    TestingCombination { color_type: GrColorType::RF16 as u32, vk_format: VK_FORMAT_R16_SFLOAT },
    TestingCombination { color_type: GrColorType::RgbaF16 as u32, vk_format: VK_FORMAT_R16G16B16A16_SFLOAT },
    TestingCombination { color_type: GrColorType::RgbaF16Clamped as u32, vk_format: VK_FORMAT_R16G16B16A16_SFLOAT },
    TestingCombination { color_type: GrColorType::RgbF16F16F16x as u32, vk_format: VK_FORMAT_R16G16B16A16_SFLOAT },
    TestingCombination { color_type: GrColorType::Alpha16 as u32, vk_format: VK_FORMAT_R16_UNORM },
    TestingCombination { color_type: GrColorType::R16 as u32, vk_format: VK_FORMAT_R16_UNORM },
    TestingCombination { color_type: GrColorType::Rg1616 as u32, vk_format: VK_FORMAT_R16G16_UNORM },
    TestingCombination { color_type: GrColorType::Rgba16161616 as u32, vk_format: VK_FORMAT_R16G16B16A16_UNORM },
    TestingCombination { color_type: GrColorType::RgF16 as u32, vk_format: VK_FORMAT_R16G16_SFLOAT },
    TestingCombination { color_type: GrColorType::Rgb888x as u32, vk_format: VK_FORMAT_ETC2_R8G8B8_UNORM_BLOCK },
    TestingCombination { color_type: GrColorType::Rgb888x as u32, vk_format: VK_FORMAT_BC1_RGB_UNORM_BLOCK },
    TestingCombination { color_type: GrColorType::Rgba8888 as u32, vk_format: VK_FORMAT_BC1_RGBA_UNORM_BLOCK },
];

#[cfg(test)]
mod tests {
    use super::*;
    use skia_rs_gpu_vk_shared::vk_types::vk_make_api_version;

    #[test]
    fn intel_gpu_type_and_gen() {
        assert_eq!(get_intel_gpu_type(0x1912), IntelGpuType::SkyLake);
        assert_eq!(get_intel_gen(IntelGpuType::SkyLake), 9);
        assert_eq!(get_intel_gpu_type(0x8A52), IntelGpuType::IceLake);
        assert_eq!(get_intel_gen(IntelGpuType::IceLake), 11);
        assert_eq!(get_intel_gpu_type(0x7D41), IntelGpuType::ArrowLake);
        assert_eq!(get_intel_gpu_type(0x7D55), IntelGpuType::MeteorLake);
        assert_eq!(get_intel_gen(IntelGpuType::ArrowLake), 12);
        assert_eq!(get_intel_gpu_type(0x1234), IntelGpuType::Other);
        assert_eq!(get_intel_gen(IntelGpuType::Other), 0);
    }

    #[test]
    fn format_flags_and_sample_counts() {
        let flags = init_format_flags(
            VK_FORMAT_FEATURE_SAMPLED_IMAGE_BIT
                | VK_FORMAT_FEATURE_SAMPLED_IMAGE_FILTER_LINEAR_BIT
                | VK_FORMAT_FEATURE_COLOR_ATTACHMENT_BLEND_BIT
                | VK_FORMAT_FEATURE_BLIT_SRC_BIT,
        );
        assert_eq!(
            flags,
            FORMAT_FLAG_TEXTURABLE | FORMAT_FLAG_RENDERABLE | FORMAT_FLAG_BLIT_SRC
        );

        // Renderable requires texturable
        let render_only = init_format_flags(VK_FORMAT_FEATURE_COLOR_ATTACHMENT_BLEND_BIT);
        assert_eq!(render_only, 0);

        // Sample counts filtering
        let all = VK_SAMPLE_COUNT_1_BIT
            | VK_SAMPLE_COUNT_2_BIT
            | VK_SAMPLE_COUNT_4_BIT
            | VK_SAMPLE_COUNT_8_BIT
            | VK_SAMPLE_COUNT_16_BIT;
        let nv = filter_sample_counts(all, K_NVIDIA_VK_VENDOR, 0, false, false);
        assert_eq!(&nv.counts[..nv.len as usize], &[1, 2, 4, 8, 16]);

        let img_no_msaa = filter_sample_counts(all, K_IMAGINATION_VK_VENDOR, 0, false, false);
        assert_eq!(&img_no_msaa.counts[..img_no_msaa.len as usize], &[1]);

        let intel_old = filter_sample_counts(all, K_INTEL_VK_VENDOR, 0x1912, false, true);
        assert_eq!(&intel_old.counts[..intel_old.len as usize], &[1]);

        let intel_gen12 = filter_sample_counts(all, K_INTEL_VK_VENDOR, 0x9A49, false, true);
        assert_eq!(&intel_gen12.counts[..intel_gen12.len as usize], &[1, 2, 4, 8, 16]);

        assert_eq!(resolve_render_target_sample_count(3, &[1, 2, 4, 8]), 4);
        assert_eq!(resolve_render_target_sample_count(16, &[1, 2, 4, 8]), 0);
        assert_eq!(max_render_target_sample_count(&[1, 2, 4, 8]), 8);
    }

    #[test]
    fn vendor_workarounds_and_caps_resolution() {
        // ARM Mali driver v48 on Android 28
        let mut inp = VkCapsInitInput::default();
        inp.vendor_id = K_ARM_VK_VENDOR;
        inp.driver_version = vk_make_api_version(0, 48, 0, 0);
        inp.max_vertex_input_attributes = 128;
        inp.max_image_dimension_2d = 8192;
        inp.has_lazy_memory = true;
        inp.is_android = true;
        inp.android_api_version = 28;
        inp.feature_draw_indirect_first_instance = true;
        inp.max_draw_indirect_count = 16;

        let caps = resolve_vk_caps(&inp);
        assert!(caps.prefer_discardable_msaa_attachment);
        assert!(caps.supports_memoryless_attachments);
        assert!(caps.prefer_fullscreen_clears);
        assert!(caps.discard_stencil_values_after_render_pass);
        assert!(caps.clears_are_faster_than_loads);
        assert!(caps.sleep_after_lost_device_wait);
        assert!(!caps.prefer_primary_over_secondary_command_buffers);
        assert!(!caps.texture_barrier_support);
        assert!(!caps.native_draw_indirect_support);
        assert!(caps.should_always_use_dedicated_image_memory);
        assert!(caps.shader_perlin_noise_rounding_fix);
        assert!(caps.shader_rewrite_matrix_vector_multiply);
        assert!(caps.avoid_write_pixels_fast_path);
        assert_eq!(caps.max_vertex_attributes, 64);

        // AMD caps vertex attributes at 32 and sets discrete buffer prefs
        let mut amd = VkCapsInitInput::default();
        amd.vendor_id = K_AMD_VK_VENDOR;
        amd.max_vertex_input_attributes = 64;
        amd.max_image_dimension_2d = 16384;
        let amd_caps = resolve_vk_caps(&amd);
        assert_eq!(amd_caps.max_vertex_attributes, 32);
        assert!(amd_caps.gpu_only_buffers_more_performant);
        assert!(!amd_caps.should_persistently_map_cpu_to_gpu_buffers);
        assert!(amd_caps.must_invalidate_primary_cmd_buffer_state_after_clear_attachments);

        // Swiftshader disables scratch buffer reuse & forces full image load with DMSAA
        let mut sw = VkCapsInitInput::default();
        sw.vendor_id = K_GOOGLE_VK_VENDOR;
        sw.device_id = K_SWIFTSHADER_DEVICE_ID;
        let sw_caps = resolve_vk_caps(&sw);
        assert!(!sw_caps.reuse_scratch_buffers);
        assert!(sw_caps.must_load_full_image_with_discardable_msaa);
    }

    #[test]
    fn color_type_table_priority_and_alignment() {
        let mut texturable = [false; NUM_VK_FORMATS];
        texturable[vk_format_table_index(VK_FORMAT_R8G8B8A8_UNORM).unwrap()] = true;
        texturable[vk_format_table_index(VK_FORMAT_B8G8R8A8_UNORM).unwrap()] = true;
        texturable[vk_format_table_index(VK_FORMAT_B5G6R5_UNORM_PACK16).unwrap()] = true;

        let table = build_color_type_to_format_table(&texturable);
        assert_eq!(table[GrColorType::Rgba8888 as usize], VK_FORMAT_R8G8B8A8_UNORM);
        // R8G8B8 not texturable, so Rgb888x falls back to R8G8B8A8
        assert_eq!(table[GrColorType::Rgb888x as usize], VK_FORMAT_R8G8B8A8_UNORM);
        // R5G6B5 not texturable, so Bgr565 falls back to B5G6R5
        assert_eq!(table[GrColorType::Bgr565 as usize], VK_FORMAT_B5G6R5_UNORM_PACK16);
        assert_eq!(table[GrColorType::Alpha8 as usize], VK_FORMAT_UNDEFINED);

        assert_eq!(align_to_4(1), 4);
        assert_eq!(align_to_4(2), 4);
        assert_eq!(align_to_4(3), 12);
        assert_eq!(align_to_4(4), 4);
        assert_eq!(align_to_4(6), 12);
        assert_eq!(align_to_4(8), 8);
    }

    #[test]
    fn copy_blit_resolve_and_transfer_queries() {
        assert!(can_copy_image(
            VK_FORMAT_R8G8B8A8_UNORM,
            1,
            false,
            VK_FORMAT_B8G8R8A8_UNORM,
            1,
            false
        ));
        assert!(!can_copy_image(
            VK_FORMAT_R8G8B8A8_UNORM,
            4,
            false,
            VK_FORMAT_R8G8B8A8_UNORM,
            1,
            false
        ));
        assert!(can_copy_as_resolve(
            VK_FORMAT_R8G8B8A8_UNORM,
            1,
            false,
            VK_FORMAT_R8G8B8A8_UNORM,
            4,
            false
        ));
        assert!(!can_copy_as_resolve(
            VK_FORMAT_R8G8B8A8_UNORM,
            1,
            false,
            VK_FORMAT_B8G8R8A8_UNORM,
            4,
            false
        ));

        let w = supported_write_pixels_color_type(
            GrColorType::Rgb888x as u32,
            VK_FORMAT_R8G8B8_UNORM,
            false,
            true,
        );
        assert_eq!(w.color_type, GrColorType::Rgb888 as u32);
        assert_eq!(w.offset_alignment, 12);

        let r_comp = supported_read_pixels_color_type(
            GrColorType::Rgb888x as u32,
            VK_FORMAT_ETC2_R8G8B8_UNORM_BLOCK,
            TextureCompressionType::Etc2Rgb8Unorm,
            true,
        );
        assert_eq!(r_comp.color_type, GrColorType::Rgb888x as u32);
        assert_eq!(r_comp.offset_alignment, 0);
    }
}
