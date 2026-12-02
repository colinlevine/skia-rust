//! Safe Rust port of `src/gpu/graphite/vk/VulkanTextureInfo.cpp`,
//! `VulkanBackendTexture.cpp`, and `VulkanBackendSemaphore.cpp`.

use skia_rs_graphite_core::texture_format::TextureFormat;

use crate::utils::vk_format_to_texture_format;
use crate::vk_constants::*;
use crate::ycbcr::{info_to_string, YcbcrConversionInfo};

/// Plain-data mirror of `skgpu::graphite::VulkanTextureInfo`.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
#[repr(C)]
pub struct VulkanTextureInfoData {
    pub sample_count: u8,
    pub mipmapped: bool,
    pub flags: u32,
    pub format: u32,
    pub image_tiling: u32,
    pub image_usage_flags: u32,
    pub sharing_mode: u32,
    pub aspect_mask: u32,
    pub ycbcr: YcbcrConversionInfo,
}

impl VulkanTextureInfoData {
    #[inline]
    pub const fn is_protected(&self) -> bool {
        (self.flags & VK_IMAGE_CREATE_PROTECTED_BIT) != 0
    }

    /// Exact port of `VulkanTextureInfo::viewFormat`.
    #[inline]
    pub const fn view_format(&self) -> TextureFormat {
        if self.ycbcr.is_valid() {
            if self.ycbcr.format == VK_FORMAT_UNDEFINED {
                TextureFormat::External
            } else {
                vk_format_to_texture_format(self.ycbcr.format)
            }
        } else {
            vk_format_to_texture_format(self.format)
        }
    }

    /// Exact port of `VulkanTextureInfo::isCompatible`.
    #[inline]
    pub const fn is_compatible(&self, that: &Self, require_exact: bool) -> bool {
        let usage_mask = if require_exact {
            that.image_usage_flags
        } else {
            self.image_usage_flags
        };
        self.flags == that.flags
            && self.format == that.format
            && self.image_tiling == that.image_tiling
            && self.sharing_mode == that.sharing_mode
            && self.aspect_mask == that.aspect_mask
            && (usage_mask & that.image_usage_flags) == self.image_usage_flags
            && self.ycbcr.format == that.ycbcr.format
            && self.ycbcr.external_format == that.ycbcr.external_format
            && self.ycbcr.model == that.ycbcr.model
            && self.ycbcr.range == that.ycbcr.range
            && self.ycbcr.x_chroma_offset == that.ycbcr.x_chroma_offset
            && self.ycbcr.y_chroma_offset == that.ycbcr.y_chroma_offset
            && self.ycbcr.chroma_filter == that.ycbcr.chroma_filter
            && self.ycbcr.force_explicit_reconstruction == that.ycbcr.force_explicit_reconstruction
            && self.ycbcr.component_r == that.ycbcr.component_r
            && self.ycbcr.component_g == that.ycbcr.component_g
            && self.ycbcr.component_b == that.ycbcr.component_b
            && self.ycbcr.component_a == that.ycbcr.component_a
            && self.ycbcr.sampler_filter_must_match_chroma_filter
                == that.ycbcr.sampler_filter_must_match_chroma_filter
            && self.ycbcr.supports_linear_filter == that.ycbcr.supports_linear_filter
    }

    /// Exact port of `VulkanTextureInfo::toBackendString`.
    pub fn to_backend_string(&self) -> String {
        let sampler_str = if self.ycbcr.is_valid() {
            info_to_string(&self.ycbcr)
        } else {
            String::from("mutable")
        };
        format!(
            "flags=0x{:08X},imageTiling={},imageUsageFlags=0x{:08X},sharingMode={},aspectMask={},sampler=({})",
            self.flags,
            self.image_tiling as i32,
            self.image_usage_flags,
            self.sharing_mode as i32,
            self.aspect_mask,
            sampler_str
        )
    }
}

/// Validates whether a Graphite BackendTexture or BackendSemaphore is valid and uses the Vulkan
/// backend (`BackendApi::kVulkan == 2`).
#[inline]
pub const fn is_valid_vulkan_backend(is_valid: bool, backend_api: u32) -> bool {
    is_valid && backend_api == skia_rs_graphite_core::types::BackendApi::Vulkan as u32
}

/// Equality rule for `VulkanBackendTextureData::equal` (compares only the VkImage handle).
#[inline]
pub const fn backend_texture_handles_equal(lhs_image: u64, rhs_image: u64) -> bool {
    lhs_image == rhs_image
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_texture_info_backend_string_mutable() {
        let info = VulkanTextureInfoData {
            sample_count: 1,
            mipmapped: false,
            flags: VK_IMAGE_CREATE_PROTECTED_BIT,
            format: VK_FORMAT_R8G8B8A8_UNORM,
            image_tiling: VK_IMAGE_TILING_OPTIMAL,
            image_usage_flags: VK_IMAGE_USAGE_SAMPLED_BIT | VK_IMAGE_USAGE_TRANSFER_DST_BIT,
            sharing_mode: VK_SHARING_MODE_EXCLUSIVE,
            aspect_mask: VK_IMAGE_ASPECT_COLOR_BIT,
            ycbcr: YcbcrConversionInfo::default(),
        };
        assert!(info.is_protected());
        assert_eq!(info.view_format(), TextureFormat::RGBA8);
        assert_eq!(
            info.to_backend_string(),
            "flags=0x00000800,imageTiling=0,imageUsageFlags=0x00000006,sharingMode=0,aspectMask=1,sampler=(mutable)"
        );
    }

    #[test]
    fn test_texture_info_view_format_ycbcr() {
        let ext = VulkanTextureInfoData {
            ycbcr: YcbcrConversionInfo {
                format: VK_FORMAT_UNDEFINED,
                external_format: 99,
                ..Default::default()
            },
            ..Default::default()
        };
        assert_eq!(ext.view_format(), TextureFormat::External);

        let yuv = VulkanTextureInfoData {
            ycbcr: YcbcrConversionInfo {
                format: VK_FORMAT_G8_B8R8_2PLANE_420_UNORM,
                model: VK_SAMPLER_YCBCR_MODEL_CONVERSION_YCBCR_601,
                ..Default::default()
            },
            ..Default::default()
        };
        assert_eq!(yuv.view_format(), TextureFormat::YUV8P2_420);
    }

    #[test]
    fn test_texture_info_compatibility() {
        let base = VulkanTextureInfoData {
            format: VK_FORMAT_R8G8B8A8_UNORM,
            image_usage_flags: VK_IMAGE_USAGE_SAMPLED_BIT,
            aspect_mask: VK_IMAGE_ASPECT_COLOR_BIT,
            ..Default::default()
        };
        let superset = VulkanTextureInfoData {
            image_usage_flags: VK_IMAGE_USAGE_SAMPLED_BIT | VK_IMAGE_USAGE_TRANSFER_DST_BIT,
            ..base
        };
        assert!(base.is_compatible(&superset, false));
        assert!(!base.is_compatible(&superset, true));
        assert!(!superset.is_compatible(&base, false));
        assert!(base.is_compatible(&base, true));
    }
}
