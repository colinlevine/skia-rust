//! Safe Rust implementation of `GrVkBackendSurface.cpp` and `GrVkBackendSemaphore.cpp` logic.
//!
//! Covers Vulkan backend format compression queries, texture type derivation,
//! default image usage flag resolution, `makeTexture2D()` format normalization,
//! and render target sample-count clamping.

use skia_rs_ganesh_core::types::{GrTextureType, TextureCompressionType};
use skia_rs_gpu_vk_shared::vk_types::{
    VK_FORMAT_BC1_RGBA_UNORM_BLOCK, VK_FORMAT_BC1_RGB_UNORM_BLOCK,
    VK_FORMAT_ETC2_R8G8B8_UNORM_BLOCK, VK_FORMAT_R8G8B8A8_UNORM,
};

use crate::vk_constants::{
    VK_IMAGE_TILING_DRM_FORMAT_MODIFIER_EXT, VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT,
    VK_IMAGE_USAGE_SAMPLED_BIT, VK_IMAGE_USAGE_TRANSFER_DST_BIT, VK_IMAGE_USAGE_TRANSFER_SRC_BIT,
};

/// Default usage flags shared by wrapped Vulkan surfaces.
pub const DEFAULT_USAGE_FLAGS: u32 =
    VK_IMAGE_USAGE_TRANSFER_DST_BIT | VK_IMAGE_USAGE_TRANSFER_SRC_BIT;

/// Default usage flags for wrapped Vulkan render targets.
pub const DEFAULT_RT_USAGE_FLAGS: u32 =
    DEFAULT_USAGE_FLAGS | VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT;

/// Default usage flags for wrapped Vulkan textures (also renderable by default).
pub const DEFAULT_TEX_RT_USAGE_FLAGS: u32 =
    DEFAULT_USAGE_FLAGS | VK_IMAGE_USAGE_SAMPLED_BIT | VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT;

/// Maps `VkFormat` to `SkTextureCompressionType`, matching `GrVkBackendFormatData::compressionType`.
#[inline]
pub const fn vk_format_to_compression_type(vk_format: u32) -> TextureCompressionType {
    match vk_format {
        VK_FORMAT_ETC2_R8G8B8_UNORM_BLOCK => TextureCompressionType::Etc2Rgb8Unorm,
        VK_FORMAT_BC1_RGB_UNORM_BLOCK => TextureCompressionType::Bc1Rgb8Unorm,
        VK_FORMAT_BC1_RGBA_UNORM_BLOCK => TextureCompressionType::Bc1Rgba8Unorm,
        _ => TextureCompressionType::None,
    }
}

/// Computes the `GrTextureType` for `GrBackendFormats::MakeVk(ycbcrInfo, willUseDRMFormatModifiers)`.
#[inline]
pub const fn ycbcr_backend_format_texture_type(
    ycbcr_is_valid: bool,
    ycbcr_has_external_format: bool,
    will_use_drm_format_modifiers: bool,
) -> GrTextureType {
    if (ycbcr_is_valid && ycbcr_has_external_format) || will_use_drm_format_modifiers {
        GrTextureType::External
    } else {
        GrTextureType::Texture2D
    }
}

/// Computes the `GrTextureType` for a `GrVkImageInfo`, matching `vk_image_info_to_texture_type`.
#[inline]
pub const fn image_info_to_texture_type(
    ycbcr_is_valid: bool,
    ycbcr_has_external_format: bool,
    image_tiling: u32,
) -> GrTextureType {
    if (ycbcr_is_valid && ycbcr_has_external_format)
        || image_tiling == VK_IMAGE_TILING_DRM_FORMAT_MODIFIER_EXT
    {
        GrTextureType::External
    } else {
        GrTextureType::Texture2D
    }
}

/// Applies default image usage flags when `image_usage_flags == 0`, matching
/// `apply_default_usage_flags`.
#[inline]
pub const fn apply_default_usage_flags(image_usage_flags: u32, default_flags: u32) -> u32 {
    if image_usage_flags == 0 {
        default_flags
    } else {
        image_usage_flags
    }
}

/// Applies `DEFAULT_TEX_RT_USAGE_FLAGS` if zero.
#[inline]
pub const fn apply_default_tex_rt_usage_flags(image_usage_flags: u32) -> u32 {
    apply_default_usage_flags(image_usage_flags, DEFAULT_TEX_RT_USAGE_FLAGS)
}

/// Applies `DEFAULT_RT_USAGE_FLAGS` if zero.
#[inline]
pub const fn apply_default_rt_usage_flags(image_usage_flags: u32) -> u32 {
    apply_default_usage_flags(image_usage_flags, DEFAULT_RT_USAGE_FLAGS)
}

/// Computes normalized format and whether to clear YCbCr info for
/// `GrVkBackendFormatData::makeTexture2D`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct MakeTexture2DResult {
    pub vk_format: u32,
    pub clear_ycbcr: bool,
}

#[inline]
pub const fn backend_format_make_texture_2d(
    vk_format: u32,
    ycbcr_is_valid: bool,
) -> MakeTexture2DResult {
    if ycbcr_is_valid {
        MakeTexture2DResult {
            vk_format: VK_FORMAT_R8G8B8A8_UNORM,
            clear_ycbcr: true,
        }
    } else {
        MakeTexture2DResult {
            vk_format,
            clear_ycbcr: false,
        }
    }
}

/// Computes clamped render target sample count (`max(1, sample_count)`),
/// matching `GrBackendRenderTargets::MakeVk`.
#[inline]
pub const fn backend_rt_sample_count(sample_count: u32) -> u32 {
    if sample_count < 1 {
        1
    } else {
        sample_count
    }
}

/// Returns whether a backend image tiling uses DRM format modifiers.
#[inline]
pub const fn image_tiling_uses_drm_modifier(image_tiling: u32) -> bool {
    image_tiling == VK_IMAGE_TILING_DRM_FORMAT_MODIFIER_EXT
}

#[cfg(test)]
mod tests {
    use super::*;
    use skia_rs_gpu_vk_shared::vk_types::VK_FORMAT_B8G8R8A8_UNORM;

    #[test]
    fn compression_type_mapping() {
        assert_eq!(
            vk_format_to_compression_type(VK_FORMAT_ETC2_R8G8B8_UNORM_BLOCK),
            TextureCompressionType::Etc2Rgb8Unorm
        );
        assert_eq!(
            vk_format_to_compression_type(VK_FORMAT_BC1_RGB_UNORM_BLOCK),
            TextureCompressionType::Bc1Rgb8Unorm
        );
        assert_eq!(
            vk_format_to_compression_type(VK_FORMAT_BC1_RGBA_UNORM_BLOCK),
            TextureCompressionType::Bc1Rgba8Unorm
        );
        assert_eq!(
            vk_format_to_compression_type(VK_FORMAT_R8G8B8A8_UNORM),
            TextureCompressionType::None
        );
    }

    #[test]
    fn texture_type_rules() {
        assert_eq!(
            ycbcr_backend_format_texture_type(true, true, false),
            GrTextureType::External
        );
        assert_eq!(
            ycbcr_backend_format_texture_type(true, false, true),
            GrTextureType::External
        );
        assert_eq!(
            ycbcr_backend_format_texture_type(true, false, false),
            GrTextureType::Texture2D
        );
        assert_eq!(
            image_info_to_texture_type(false, false, VK_IMAGE_TILING_DRM_FORMAT_MODIFIER_EXT),
            GrTextureType::External
        );
        assert_eq!(
            image_info_to_texture_type(false, false, 0),
            GrTextureType::Texture2D
        );
    }

    #[test]
    fn default_usage_flags_and_make_texture_2d() {
        assert_eq!(apply_default_tex_rt_usage_flags(0), DEFAULT_TEX_RT_USAGE_FLAGS);
        assert_eq!(apply_default_tex_rt_usage_flags(0x4), 0x4);
        assert_eq!(apply_default_rt_usage_flags(0), DEFAULT_RT_USAGE_FLAGS);
        assert_eq!(backend_rt_sample_count(0), 1);
        assert_eq!(backend_rt_sample_count(4), 4);

        let keep = backend_format_make_texture_2d(VK_FORMAT_B8G8R8A8_UNORM, false);
        assert_eq!(keep.vk_format, VK_FORMAT_B8G8R8A8_UNORM);
        assert!(!keep.clear_ycbcr);

        let reset = backend_format_make_texture_2d(0, true);
        assert_eq!(reset.vk_format, VK_FORMAT_R8G8B8A8_UNORM);
        assert!(reset.clear_ycbcr);
    }
}
