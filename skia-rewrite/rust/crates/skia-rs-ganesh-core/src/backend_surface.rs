//! Safe Rust port of `GrBackendSemaphore.cpp`, `GrBackendSurface.cpp`,
//! `GrSurfaceCharacterization.cpp`, and `GrYUVABackendTextures.cpp`.

use crate::types::{
    GrBackendApi, GrSurfaceOrigin, ALPHA_CHANNEL_FLAG, GRAY_ALPHA_CHANNEL_FLAGS, GRAY_CHANNEL_FLAG,
    RED_CHANNEL_FLAG, RGBA_CHANNEL_FLAGS, RGB_CHANNEL_FLAGS, RG_CHANNEL_FLAGS,
};

// ============================================================================
// GrBackendSemaphore.cpp
// ============================================================================

/// Outcome of `GrBackendSemaphore::operator=`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SemaphoreCopyAction {
    CopyData = 0,
    AbortUnsupported = 1,
    AbortUnknown = 2,
}

/// Validates and classifies `GrBackendSemaphore::operator=`.
pub const fn classify_semaphore_copy(src_backend: GrBackendApi) -> SemaphoreCopyAction {
    match src_backend {
        GrBackendApi::OpenGL => SemaphoreCopyAction::AbortUnsupported,
        GrBackendApi::Vulkan | GrBackendApi::Metal | GrBackendApi::Direct3D => {
            SemaphoreCopyAction::CopyData
        }
        GrBackendApi::Mock | GrBackendApi::Unsupported => SemaphoreCopyAction::AbortUnknown,
    }
}

/// Debug assertion predicate in `GrBackendSemaphore::operator=`.
pub const fn semaphore_copy_backends_compatible(
    dst_backend: GrBackendApi,
    src_backend: GrBackendApi,
) -> bool {
    matches!(dst_backend, GrBackendApi::Unsupported) || (dst_backend as u32 == src_backend as u32)
}

// ============================================================================
// GrBackendSurface.cpp
// ============================================================================

/// Non-virtual precheck for `GrBackendFormat::operator==`.
pub const fn backend_format_equal_precheck(
    a_valid: bool,
    a_backend: GrBackendApi,
    b_valid: bool,
    b_backend: GrBackendApi,
) -> bool {
    a_valid && b_valid && (a_backend as u32 == b_backend as u32)
}

/// Exact port of `GrBackendFormat::toStr`.
pub fn format_backend_format_str(valid: bool, backend: GrBackendApi, data_str: &str) -> String {
    if !valid {
        return "invalid".to_owned();
    }
    let mut s = String::with_capacity(backend.to_str().len() + 1 + data_str.len());
    s.push_str(backend.to_str());
    s.push('-');
    s.push_str(data_str);
    s
}

/// Non-virtual precheck for `GrBackendTexture::isSameTexture`.
pub const fn backend_texture_same_precheck(
    a_valid: bool,
    a_backend: GrBackendApi,
    b_valid: bool,
    b_backend: GrBackendApi,
) -> bool {
    a_valid && b_valid && (a_backend as u32 == b_backend as u32)
}

/// Non-virtual precheck for `GrBackendTexture::TestingOnly_Equals`.
#[allow(clippy::too_many_arguments)]
pub const fn backend_texture_testing_equals_precheck(
    a_valid: bool,
    a_w: i32,
    a_h: i32,
    a_mipped: bool,
    a_backend: GrBackendApi,
    b_valid: bool,
    b_w: i32,
    b_h: i32,
    b_mipped: bool,
    b_backend: GrBackendApi,
) -> bool {
    a_valid
        && b_valid
        && a_w == b_w
        && a_h == b_h
        && a_mipped == b_mipped
        && (a_backend as u32 == b_backend as u32)
}

/// Non-virtual precheck for `GrBackendRenderTarget::TestingOnly_Equals`.
#[allow(clippy::too_many_arguments)]
pub const fn backend_rt_testing_equals_precheck(
    a_valid: bool,
    a_w: i32,
    a_h: i32,
    a_samples: i32,
    a_stencil_bits: i32,
    a_backend: GrBackendApi,
    b_valid: bool,
    b_w: i32,
    b_h: i32,
    b_samples: i32,
    b_stencil_bits: i32,
    b_backend: GrBackendApi,
) -> bool {
    a_valid
        && b_valid
        && a_w == b_w
        && a_h == b_h
        && a_samples == b_samples
        && a_stencil_bits == b_stencil_bits
        && (a_backend as u32 == b_backend as u32)
}

// ============================================================================
// GrSurfaceCharacterization.cpp
// ============================================================================

/// Scalar/flag fields of `GrSurfaceCharacterization` used by validation & equality.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct SurfaceCharacterizationMeta {
    pub is_valid: bool,
    pub cache_max_resource_bytes: usize,
    pub origin: GrSurfaceOrigin,
    pub sample_cnt: i32,
    pub is_textureable: bool,
    pub is_mipmapped: bool,
    pub uses_gl_fbo0: bool,
    pub vk_rt_supports_input_attachment: bool,
    pub vulkan_secondary_cb_compatible: bool,
    pub is_protected: bool,
    pub backend: GrBackendApi,
}

impl SurfaceCharacterizationMeta {
    /// Mirrors all non-caps assertions in `GrSurfaceCharacterization::validate`.
    pub const fn validate_flags(&self) -> bool {
        if self.sample_cnt == 0 {
            return false;
        }
        if self.is_mipmapped && !self.is_textureable {
            return false;
        }
        if self.is_textureable && self.uses_gl_fbo0 {
            return false;
        }
        if self.uses_gl_fbo0 && !matches!(self.backend, GrBackendApi::OpenGL) {
            return false;
        }
        if (self.vulkan_secondary_cb_compatible || self.vk_rt_supports_input_attachment)
            && !matches!(self.backend, GrBackendApi::Vulkan)
        {
            return false;
        }
        if self.vulkan_secondary_cb_compatible && self.vk_rt_supports_input_attachment {
            return false;
        }
        if self.is_textureable && self.vulkan_secondary_cb_compatible {
            return false;
        }
        true
    }

    /// Mirrors the scalar comparison in `GrSurfaceCharacterization::operator==`.
    /// Note: intentionally matches Skia, which omits `fVkRTSupportsInputAttachment` in `operator==`.
    pub const fn scalar_fields_equal(&self, other: &Self) -> bool {
        self.is_valid
            && other.is_valid
            && self.cache_max_resource_bytes == other.cache_max_resource_bytes
            && (self.origin as i32 == other.origin as i32)
            && self.sample_cnt == other.sample_cnt
            && self.is_textureable == other.is_textureable
            && self.is_mipmapped == other.is_mipmapped
            && self.uses_gl_fbo0 == other.uses_gl_fbo0
            && self.vulkan_secondary_cb_compatible == other.vulkan_secondary_cb_compatible
            && self.is_protected == other.is_protected
    }

    /// Mirrors `GrSurfaceCharacterization::createResized` dimension check.
    pub const fn can_resize(width: i32, height: i32, max_render_target_size: i32) -> bool {
        width > 0
            && height > 0
            && width <= max_render_target_size
            && height <= max_render_target_size
    }

    /// Mirrors `GrSurfaceCharacterization::createFBO0` validation.
    pub const fn can_create_fbo0(&self) -> bool {
        self.is_valid
            && !self.is_textureable
            && !self.vk_rt_supports_input_attachment
            && !self.vulkan_secondary_cb_compatible
    }
}

// ============================================================================
// GrYUVABackendTextures.cpp
// ============================================================================

/// Exact port of `num_channels` in `GrYUVABackendTextures.cpp`.
pub const fn num_channels_from_mask(channel_mask: u32) -> i32 {
    match channel_mask {
        RED_CHANNEL_FLAG => 1,
        ALPHA_CHANNEL_FLAG => 1,
        GRAY_CHANNEL_FLAG => 1,
        GRAY_ALPHA_CHANNEL_FLAGS => 2,
        RG_CHANNEL_FLAGS => 2,
        RGB_CHANNEL_FLAGS => 3,
        RGBA_CHANNEL_FLAGS => 4,
        _ => 0,
    }
}

/// Validates plane formats for `GrYUVABackendTextureInfo`'s constructor.
pub fn validate_yuva_texture_info_planes(
    yuva_valid: bool,
    num_planes: usize,
    plane_valid: &[bool],
    plane_backends: &[u32],
    plane_channel_masks: &[u32],
    required_channels: &[i32],
) -> bool {
    if !yuva_valid || num_planes == 0 || num_planes > 4 {
        return false;
    }
    if plane_valid.len() < num_planes
        || plane_backends.len() < num_planes
        || plane_channel_masks.len() < num_planes
        || required_channels.len() < num_planes
    {
        return false;
    }
    let first_backend = plane_backends[0];
    for i in 0..num_planes {
        if !plane_valid[i] || plane_backends[i] != first_backend {
            return false;
        }
        let actual = num_channels_from_mask(plane_channel_masks[i]);
        if actual < required_channels[i] {
            return false;
        }
    }
    true
}

/// Validates plane textures for `GrYUVABackendTextures`'s constructor.
#[allow(clippy::too_many_arguments)]
pub fn validate_yuva_textures_planes(
    yuva_valid: bool,
    num_planes: usize,
    tex_valid: &[bool],
    tex_widths: &[i32],
    tex_heights: &[i32],
    expected_widths: &[i32],
    expected_heights: &[i32],
    tex_backends: &[u32],
    tex_channel_masks: &[u32],
    required_channels: &[i32],
) -> bool {
    if !yuva_valid || num_planes == 0 || num_planes > 4 {
        return false;
    }
    if tex_valid.len() < num_planes
        || tex_widths.len() < num_planes
        || tex_heights.len() < num_planes
        || expected_widths.len() < num_planes
        || expected_heights.len() < num_planes
        || tex_backends.len() < num_planes
        || tex_channel_masks.len() < num_planes
        || required_channels.len() < num_planes
    {
        return false;
    }
    let first_backend = tex_backends[0];
    for i in 0..num_planes {
        if !tex_valid[i]
            || tex_widths[i] != expected_widths[i]
            || tex_heights[i] != expected_heights[i]
            || tex_backends[i] != first_backend
            || num_channels_from_mask(tex_channel_masks[i]) < required_channels[i]
        {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semaphore_and_surface_helpers() {
        assert_eq!(
            classify_semaphore_copy(GrBackendApi::OpenGL),
            SemaphoreCopyAction::AbortUnsupported
        );
        assert_eq!(
            classify_semaphore_copy(GrBackendApi::Vulkan),
            SemaphoreCopyAction::CopyData
        );
        assert_eq!(
            classify_semaphore_copy(GrBackendApi::Mock),
            SemaphoreCopyAction::AbortUnknown
        );
        assert_eq!(format_backend_format_str(false, GrBackendApi::Vulkan, "R8"), "invalid");
        assert_eq!(
            format_backend_format_str(true, GrBackendApi::Vulkan, "VK_FORMAT_R8G8B8A8_UNORM"),
            "Vulkan-VK_FORMAT_R8G8B8A8_UNORM"
        );
    }

    #[test]
    fn surface_characterization_rules() {
        let mut c = SurfaceCharacterizationMeta {
            is_valid: true,
            cache_max_resource_bytes: 1024,
            origin: GrSurfaceOrigin::TopLeft,
            sample_cnt: 4,
            is_textureable: false,
            is_mipmapped: false,
            uses_gl_fbo0: true,
            vk_rt_supports_input_attachment: false,
            vulkan_secondary_cb_compatible: false,
            is_protected: false,
            backend: GrBackendApi::OpenGL,
        };
        assert!(c.validate_flags());
        assert!(c.can_create_fbo0());
        c.backend = GrBackendApi::Vulkan;
        assert!(!c.validate_flags());
        assert!(SurfaceCharacterizationMeta::can_resize(64, 64, 4096));
        assert!(!SurfaceCharacterizationMeta::can_resize(0, 64, 4096));
        assert!(!SurfaceCharacterizationMeta::can_resize(5000, 64, 4096));
    }

    #[test]
    fn yuva_validation() {
        assert_eq!(num_channels_from_mask(RED_CHANNEL_FLAG), 1);
        assert_eq!(num_channels_from_mask(RG_CHANNEL_FLAGS), 2);
        assert_eq!(num_channels_from_mask(RGBA_CHANNEL_FLAGS), 4);
        assert_eq!(num_channels_from_mask(0), 0);

        assert!(validate_yuva_texture_info_planes(
            true,
            2,
            &[true, true],
            &[1, 1],
            &[RED_CHANNEL_FLAG, RG_CHANNEL_FLAGS],
            &[1, 2],
        ));
        assert!(!validate_yuva_texture_info_planes(
            true,
            2,
            &[true, true],
            &[1, 0],
            &[RED_CHANNEL_FLAG, RG_CHANNEL_FLAGS],
            &[1, 2],
        ));
        assert!(!validate_yuva_texture_info_planes(
            true,
            2,
            &[true, true],
            &[1, 1],
            &[RED_CHANNEL_FLAG, RED_CHANNEL_FLAG],
            &[1, 2],
        ));
    }
}
