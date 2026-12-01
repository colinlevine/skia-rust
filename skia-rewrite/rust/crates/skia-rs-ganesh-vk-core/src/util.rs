//! Safe Rust implementation of `GrVkUtil.cpp` and `GrVkTypesPriv.cpp`.
//!
//! Covers supported VkFormat checks, color format descriptors, SPIR-V shader stage
//! mapping, shader module create info validation/planning, and `GrVkImageSpec` /
//! `GrVkSurfaceInfo` / `GrVkImageInfo` mutable-state transformations.

use skia_rs_ganesh_core::types::{GrColorFormatDesc, GrColorTypeEncoding};
use skia_rs_gpu_vk_shared::vk_types::{
    VK_FORMAT_A2B10G10R10_UNORM_PACK32, VK_FORMAT_A2R10G10B10_UNORM_PACK32,
    VK_FORMAT_B4G4R4A4_UNORM_PACK16, VK_FORMAT_B5G6R5_UNORM_PACK16, VK_FORMAT_B8G8R8A8_UNORM,
    VK_FORMAT_BC1_RGBA_UNORM_BLOCK, VK_FORMAT_BC1_RGB_UNORM_BLOCK, VK_FORMAT_D24_UNORM_S8_UINT,
    VK_FORMAT_D32_SFLOAT_S8_UINT, VK_FORMAT_ETC2_R8G8B8_UNORM_BLOCK,
    VK_FORMAT_G10X6_B10X6R10X6_2PLANE_420_UNORM_3PACK16, VK_FORMAT_G8_B8R8_2PLANE_420_UNORM,
    VK_FORMAT_G8_B8_R8_3PLANE_420_UNORM, VK_FORMAT_R16G16B16A16_SFLOAT,
    VK_FORMAT_R16G16B16A16_UNORM, VK_FORMAT_R16G16_SFLOAT, VK_FORMAT_R16G16_UNORM,
    VK_FORMAT_R16_SFLOAT, VK_FORMAT_R16_UNORM, VK_FORMAT_R4G4B4A4_UNORM_PACK16,
    VK_FORMAT_R5G6B5_UNORM_PACK16, VK_FORMAT_R8G8B8A8_SRGB, VK_FORMAT_R8G8B8A8_UNORM,
    VK_FORMAT_R8G8B8_UNORM, VK_FORMAT_R8G8_UNORM, VK_FORMAT_R8_UNORM, VK_FORMAT_S8_UINT,
};

use crate::vk_constants::{
    SKSL_PROGRAM_KIND_FRAGMENT, SKSL_PROGRAM_KIND_VERTEX, VK_SHADER_STAGE_FRAGMENT_BIT,
    VK_SHADER_STAGE_VERTEX_BIT,
};

/// Returns true if `vk_format` is in the Ganesh Vulkan supported format table,
/// matching `GrVkFormatIsSupported(VkFormat)`.
#[inline]
pub const fn gr_vk_format_is_supported(vk_format: u32) -> bool {
    matches!(
        vk_format,
        VK_FORMAT_R8G8B8A8_UNORM
            | VK_FORMAT_B8G8R8A8_UNORM
            | VK_FORMAT_R8G8B8A8_SRGB
            | VK_FORMAT_R8G8B8_UNORM
            | VK_FORMAT_R8G8_UNORM
            | VK_FORMAT_A2B10G10R10_UNORM_PACK32
            | VK_FORMAT_A2R10G10B10_UNORM_PACK32
            | VK_FORMAT_R5G6B5_UNORM_PACK16
            | VK_FORMAT_B5G6R5_UNORM_PACK16
            | VK_FORMAT_B4G4R4A4_UNORM_PACK16
            | VK_FORMAT_R4G4B4A4_UNORM_PACK16
            | VK_FORMAT_R8_UNORM
            | VK_FORMAT_ETC2_R8G8B8_UNORM_BLOCK
            | VK_FORMAT_BC1_RGB_UNORM_BLOCK
            | VK_FORMAT_BC1_RGBA_UNORM_BLOCK
            | VK_FORMAT_R16G16B16A16_SFLOAT
            | VK_FORMAT_R16_SFLOAT
            | VK_FORMAT_R16_UNORM
            | VK_FORMAT_R16G16_UNORM
            | VK_FORMAT_G8_B8_R8_3PLANE_420_UNORM
            | VK_FORMAT_G8_B8R8_2PLANE_420_UNORM
            | VK_FORMAT_G10X6_B10X6R10X6_2PLANE_420_UNORM_3PACK16
            | VK_FORMAT_R16G16B16A16_UNORM
            | VK_FORMAT_R16G16_SFLOAT
            | VK_FORMAT_S8_UINT
            | VK_FORMAT_D24_UNORM_S8_UINT
            | VK_FORMAT_D32_SFLOAT_S8_UINT
    )
}

/// Returns the color format descriptor for `vk_format`, matching `GrVkFormatDesc(VkFormat)`.
#[inline]
pub const fn gr_vk_format_desc(vk_format: u32) -> GrColorFormatDesc {
    match vk_format {
        VK_FORMAT_R8G8B8A8_UNORM | VK_FORMAT_B8G8R8A8_UNORM => {
            GrColorFormatDesc::rgba(8, GrColorTypeEncoding::Unorm)
        }
        VK_FORMAT_R8_UNORM => GrColorFormatDesc::r(8, GrColorTypeEncoding::Unorm),
        VK_FORMAT_R5G6B5_UNORM_PACK16 | VK_FORMAT_B5G6R5_UNORM_PACK16 => {
            GrColorFormatDesc::rgb_split(5, 6, 5, GrColorTypeEncoding::Unorm)
        }
        VK_FORMAT_R16G16B16A16_SFLOAT => GrColorFormatDesc::rgba(16, GrColorTypeEncoding::Float),
        VK_FORMAT_R16_SFLOAT => GrColorFormatDesc::r(16, GrColorTypeEncoding::Float),
        VK_FORMAT_R8G8B8_UNORM => GrColorFormatDesc::rgb(8, GrColorTypeEncoding::Unorm),
        VK_FORMAT_R8G8_UNORM => GrColorFormatDesc::rg(8, GrColorTypeEncoding::Unorm),
        VK_FORMAT_A2B10G10R10_UNORM_PACK32 | VK_FORMAT_A2R10G10B10_UNORM_PACK32 => {
            GrColorFormatDesc::rgba_split(10, 2, GrColorTypeEncoding::Unorm)
        }
        VK_FORMAT_B4G4R4A4_UNORM_PACK16 | VK_FORMAT_R4G4B4A4_UNORM_PACK16 => {
            GrColorFormatDesc::rgba(4, GrColorTypeEncoding::Unorm)
        }
        VK_FORMAT_R8G8B8A8_SRGB => GrColorFormatDesc::rgba(8, GrColorTypeEncoding::SrgbUnorm),
        VK_FORMAT_R16_UNORM => GrColorFormatDesc::r(16, GrColorTypeEncoding::Unorm),
        VK_FORMAT_R16G16_UNORM => GrColorFormatDesc::rg(16, GrColorTypeEncoding::Unorm),
        VK_FORMAT_R16G16B16A16_UNORM => GrColorFormatDesc::rgba(16, GrColorTypeEncoding::Unorm),
        VK_FORMAT_R16G16_SFLOAT => GrColorFormatDesc::rg(16, GrColorTypeEncoding::Float),
        _ => GrColorFormatDesc::invalid(),
    }
}

/// Maps `VkShaderStageFlagBits` to `SkSL::ProgramKind` (`int8_t`),
/// matching `vk_shader_stage_to_skiasl_kind`.
#[inline]
pub const fn vk_shader_stage_to_sksl_kind(stage: u32) -> i8 {
    if stage == VK_SHADER_STAGE_VERTEX_BIT {
        SKSL_PROGRAM_KIND_VERTEX
    } else {
        debug_assert!(stage == VK_SHADER_STAGE_FRAGMENT_BIT);
        SKSL_PROGRAM_KIND_FRAGMENT
    }
}

/// Computes SPIR-V byte size for `VkShaderModuleCreateInfo::codeSize`.
#[inline]
pub const fn spirv_word_count_to_byte_size(word_count: usize) -> usize {
    word_count.saturating_mul(core::mem::size_of::<u32>())
}

/// Pure scalar fields of `GrVkImageSpec` (excluding opaque YCbCr struct copied verbatim).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct VkImageSpecFields {
    pub image_tiling: u32,
    pub format: u32,
    pub image_usage_flags: u32,
    pub sharing_mode: u32,
}

/// Pure scalar fields of `GrVkSurfaceInfo` produced by `GrVkImageSpecToSurfaceInfo`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct VkSurfaceInfoFields {
    pub sample_count: u32,
    pub level_count: u32,
    pub is_protected: bool,
    pub image_tiling: u32,
    pub format: u32,
    pub image_usage_flags: u32,
    pub sharing_mode: u32,
}

/// Converts `GrVkImageSpec` + shared parameters to `GrVkSurfaceInfo` fields,
/// matching `GrVkImageSpecToSurfaceInfo`.
#[inline]
pub const fn image_spec_to_surface_info(
    spec: VkImageSpecFields,
    sample_count: u32,
    level_count: u32,
    is_protected: bool,
) -> VkSurfaceInfoFields {
    VkSurfaceInfoFields {
        sample_count,
        level_count,
        is_protected,
        image_tiling: spec.image_tiling,
        format: spec.format,
        image_usage_flags: spec.image_usage_flags,
        sharing_mode: spec.sharing_mode,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use skia_rs_gpu_vk_shared::vk_types::{
        VK_FORMAT_D16_UNORM, VK_FORMAT_D32_SFLOAT, VK_FORMAT_R32G32B32A32_SFLOAT,
        VK_FORMAT_UNDEFINED,
    };

    #[test]
    fn format_is_supported_matches_skia() {
        assert!(gr_vk_format_is_supported(VK_FORMAT_R8G8B8A8_UNORM));
        assert!(gr_vk_format_is_supported(VK_FORMAT_B8G8R8A8_UNORM));
        assert!(gr_vk_format_is_supported(VK_FORMAT_S8_UINT));
        assert!(gr_vk_format_is_supported(VK_FORMAT_D24_UNORM_S8_UINT));
        assert!(gr_vk_format_is_supported(VK_FORMAT_D32_SFLOAT_S8_UINT));
        assert!(gr_vk_format_is_supported(VK_FORMAT_ETC2_R8G8B8_UNORM_BLOCK));
        assert!(gr_vk_format_is_supported(VK_FORMAT_G8_B8R8_2PLANE_420_UNORM));
        assert!(!gr_vk_format_is_supported(VK_FORMAT_UNDEFINED));
        assert!(!gr_vk_format_is_supported(VK_FORMAT_D16_UNORM));
        assert!(!gr_vk_format_is_supported(VK_FORMAT_D32_SFLOAT));
        assert!(!gr_vk_format_is_supported(VK_FORMAT_R32G32B32A32_SFLOAT));
    }

    #[test]
    fn format_desc_channels_and_encoding() {
        let rgba8 = gr_vk_format_desc(VK_FORMAT_R8G8B8A8_UNORM);
        assert_eq!(rgba8, GrColorFormatDesc::rgba(8, GrColorTypeEncoding::Unorm));

        let srgb = gr_vk_format_desc(VK_FORMAT_R8G8B8A8_SRGB);
        assert_eq!(srgb, GrColorFormatDesc::rgba(8, GrColorTypeEncoding::SrgbUnorm));

        let rgb565 = gr_vk_format_desc(VK_FORMAT_R5G6B5_UNORM_PACK16);
        assert_eq!(rgb565, GrColorFormatDesc::rgb_split(5, 6, 5, GrColorTypeEncoding::Unorm));

        let f16 = gr_vk_format_desc(VK_FORMAT_R16G16B16A16_SFLOAT);
        assert_eq!(f16, GrColorFormatDesc::rgba(16, GrColorTypeEncoding::Float));

        assert_eq!(gr_vk_format_desc(VK_FORMAT_ETC2_R8G8B8_UNORM_BLOCK), GrColorFormatDesc::invalid());
        assert_eq!(gr_vk_format_desc(VK_FORMAT_S8_UINT), GrColorFormatDesc::invalid());
    }

    #[test]
    fn shader_stage_mapping() {
        assert_eq!(vk_shader_stage_to_sksl_kind(VK_SHADER_STAGE_VERTEX_BIT), SKSL_PROGRAM_KIND_VERTEX);
        assert_eq!(vk_shader_stage_to_sksl_kind(VK_SHADER_STAGE_FRAGMENT_BIT), SKSL_PROGRAM_KIND_FRAGMENT);
        assert_eq!(spirv_word_count_to_byte_size(256), 1024);
    }

    #[test]
    fn image_spec_conversion() {
        let spec = VkImageSpecFields {
            image_tiling: 0,
            format: VK_FORMAT_R8G8B8A8_UNORM,
            image_usage_flags: 0x17,
            sharing_mode: 0,
        };
        let surf = image_spec_to_surface_info(spec, 4, 3, true);
        assert_eq!(surf.sample_count, 4);
        assert_eq!(surf.level_count, 3);
        assert!(surf.is_protected);
        assert_eq!(surf.format, VK_FORMAT_R8G8B8A8_UNORM);
        assert_eq!(surf.image_usage_flags, 0x17);
    }
}
