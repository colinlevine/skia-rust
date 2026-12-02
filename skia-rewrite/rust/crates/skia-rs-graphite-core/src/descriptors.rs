//! Safe Rust port of:
//! - `src/gpu/graphite/TextureInfo.cpp`
//! - `src/gpu/graphite/BackendTexture.cpp`
//! - `src/gpu/graphite/BackendSemaphore.cpp`
//! - `src/gpu/graphite/YUVABackendTextures.cpp`
//! - `src/gpu/graphite/GraphiteResourceKey.cpp`

use std::sync::atomic::{AtomicI32, Ordering};

use skia_rs_color::image_info::{
    COLOR_CHANNEL_FLAGS_GRAY_ALPHA, COLOR_CHANNEL_FLAGS_RG, COLOR_CHANNEL_FLAGS_RGB,
    COLOR_CHANNEL_FLAGS_RGBA, COLOR_CHANNEL_FLAG_ALPHA, COLOR_CHANNEL_FLAG_GRAY,
    COLOR_CHANNEL_FLAG_RED,
};
use skia_rs_geometry::ISize;
use skia_rs_gpu_shared::resource_key::{ResourceKey, INVALID_DOMAIN};

use crate::texture_format::{
    texture_format_bytes_per_block, texture_format_name, TextureFormat,
};
use crate::types::{BackendApi, SampleCount};

// ============================================================================
// GraphiteResourceKey (`src/gpu/graphite/GraphiteResourceKey.cpp`)
// ============================================================================

static NEXT_GRAPHITE_RESOURCE_TYPE: AtomicI32 = AtomicI32::new((INVALID_DOMAIN as i32) + 1);

/// Exact port of `GraphiteResourceKey::GenerateResourceType()`.
/// Returns `None` if `u16::MAX` limit is exceeded.
pub fn generate_graphite_resource_type() -> Option<u32> {
    let t = NEXT_GRAPHITE_RESOURCE_TYPE.fetch_add(1, Ordering::Relaxed);
    if t > (u16::MAX as i32) {
        None
    } else {
        Some(t as u32)
    }
}

/// Pure safe Rust representation of `GraphiteResourceKey`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GraphiteResourceKey {
    inner: ResourceKey,
}

impl GraphiteResourceKey {
    pub fn invalid() -> Self {
        Self {
            inner: ResourceKey::invalid(),
        }
    }

    pub fn from_type_and_data(resource_type: u32, data: &[u32]) -> Self {
        debug_assert!(resource_type <= u16::MAX as u32);
        Self {
            inner: ResourceKey::from_domain_and_data(resource_type as u16, data),
        }
    }

    #[inline]
    pub fn is_valid(&self) -> bool {
        self.inner.is_valid()
    }

    #[inline]
    pub fn resource_type(&self) -> u32 {
        self.inner.domain() as u32
    }

    #[inline]
    pub fn hash(&self) -> u32 {
        self.inner.hash()
    }

    #[inline]
    pub fn data(&self) -> &[u32] {
        self.inner.data()
    }
}

// ============================================================================
// TextureInfo (`src/gpu/graphite/TextureInfo.cpp`)
// ============================================================================

/// Result of base (backend-independent) `TextureInfo::isCompatible` check.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TextureInfoBaseCompat {
    NotCompatible = 0,
    CompatibleDone = 1,
    CheckBackendData = 2,
}

/// Exact port of `TextureInfo::isCompatible` preamble.
pub fn texture_info_base_compatible(
    lhs_backend: BackendApi,
    lhs_sample_count: SampleCount,
    lhs_mipmapped: bool,
    rhs_backend: BackendApi,
    rhs_sample_count: SampleCount,
    rhs_mipmapped: bool,
) -> TextureInfoBaseCompat {
    if lhs_backend != rhs_backend {
        return TextureInfoBaseCompat::NotCompatible;
    }
    if lhs_backend == BackendApi::Unsupported {
        return TextureInfoBaseCompat::CompatibleDone;
    }
    if lhs_sample_count == rhs_sample_count && lhs_mipmapped == rhs_mipmapped {
        TextureInfoBaseCompat::CheckBackendData
    } else {
        TextureInfoBaseCompat::NotCompatible
    }
}

/// Exact port of `TextureInfo::toString()`.
pub fn format_texture_info_to_string(
    is_valid: bool,
    backend: BackendApi,
    view_format: TextureFormat,
    backend_str: &str,
    sample_count: SampleCount,
    mipmapped: bool,
    is_protected: bool,
) -> String {
    if !is_valid {
        return "{}".to_string();
    }
    format!(
        "{}(viewFormat={},{},bpp={},sampleCount={},mipmapped={},protected={})",
        backend.short_name(),
        texture_format_name(view_format),
        backend_str,
        texture_format_bytes_per_block(view_format),
        sample_count as u32,
        mipmapped as i32,
        is_protected as i32,
    )
}

// ============================================================================
// BackendTexture (`src/gpu/graphite/BackendTexture.cpp`)
// ============================================================================

/// Matches `assert_is_supported_backend` in `BackendTexture.cpp`.
#[inline]
pub const fn is_supported_backend_texture_api(backend: BackendApi) -> bool {
    matches!(
        backend,
        BackendApi::Dawn | BackendApi::Metal | BackendApi::Vulkan
    )
}

/// Exact preamble check for `BackendTexture::operator==`.
#[inline]
pub const fn backend_texture_base_equal(
    lhs_valid: bool,
    rhs_valid: bool,
    lhs_dims: ISize,
    rhs_dims: ISize,
    info_equal: bool,
) -> bool {
    if !lhs_valid || !rhs_valid {
        return false;
    }
    if lhs_dims.width != rhs_dims.width || lhs_dims.height != rhs_dims.height || !info_equal {
        return false;
    }
    true
}

// ============================================================================
// BackendSemaphore (`src/gpu/graphite/BackendSemaphore.cpp`)
// ============================================================================

/// Exact backend support check in `BackendSemaphore::operator=`.
#[inline]
pub const fn backend_semaphore_supports_api(backend: BackendApi) -> bool {
    matches!(backend, BackendApi::Metal | BackendApi::Vulkan)
}

// ============================================================================
// YUVABackendTextures (`src/gpu/graphite/YUVABackendTextures.cpp`)
// ============================================================================

/// Exact port of `num_channels(uint32_t ChannelMasks)` in `YUVABackendTextures.cpp`.
#[inline]
pub const fn yuva_num_channels_from_mask(channel_mask: u32) -> i32 {
    match channel_mask {
        COLOR_CHANNEL_FLAG_RED | COLOR_CHANNEL_FLAG_ALPHA | COLOR_CHANNEL_FLAG_GRAY => 1,
        COLOR_CHANNEL_FLAGS_GRAY_ALPHA | COLOR_CHANNEL_FLAGS_RG => 2,
        COLOR_CHANNEL_FLAGS_RGB => 3,
        COLOR_CHANNEL_FLAGS_RGBA => 4,
        _ => 0,
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct YuvaPlaneTextureInfoDesc {
    pub is_valid: bool,
    pub backend: u32,
    pub channel_mask: u32,
    pub required_channels: i32,
}

/// Validates plane descriptions for `YUVABackendTextureInfo`.
pub fn validate_yuva_texture_infos(
    yuva_is_valid: bool,
    num_planes: i32,
    planes: &[YuvaPlaneTextureInfoDesc],
) -> bool {
    if !yuva_is_valid || num_planes <= 0 || (num_planes as usize) > planes.len() {
        return false;
    }
    let backend0 = planes[0].backend;
    for plane in &planes[..num_planes as usize] {
        debug_assert!(plane.required_channels > 0);
        if !plane.is_valid
            || plane.backend != backend0
            || yuva_num_channels_from_mask(plane.channel_mask) < plane.required_channels
        {
            return false;
        }
    }
    true
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct YuvaPlaneBackendTextureDesc {
    pub is_valid: bool,
    pub backend: u32,
    pub channel_mask: u32,
    pub required_channels: i32,
    pub tex_width: i32,
    pub tex_height: i32,
    pub expected_width: i32,
    pub expected_height: i32,
}

/// Validates plane backend textures for `YUVABackendTextures`.
pub fn validate_yuva_backend_textures(
    yuva_is_valid: bool,
    num_planes: i32,
    planes: &[YuvaPlaneBackendTextureDesc],
) -> bool {
    if !yuva_is_valid || num_planes <= 0 || (num_planes as usize) > planes.len() {
        return false;
    }
    let backend0 = planes[0].backend;
    for plane in &planes[..num_planes as usize] {
        debug_assert!(plane.required_channels > 0);
        if !plane.is_valid
            || plane.tex_width != plane.expected_width
            || plane.tex_height != plane.expected_height
            || plane.backend != backend0
            || yuva_num_channels_from_mask(plane.channel_mask) < plane.required_channels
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
    fn graphite_resource_key_type_generation_and_hash() {
        let t1 = generate_graphite_resource_type().unwrap();
        let t2 = generate_graphite_resource_type().unwrap();
        assert!(t1 >= 1);
        assert_eq!(t2, t1 + 1);

        let k1 = GraphiteResourceKey::from_type_and_data(t1, &[10, 20, 30]);
        let k2 = GraphiteResourceKey::from_type_and_data(t1, &[10, 20, 30]);
        let k3 = GraphiteResourceKey::from_type_and_data(t2, &[10, 20, 30]);
        assert!(k1.is_valid());
        assert_eq!(k1, k2);
        assert_eq!(k1.hash(), k2.hash());
        assert_ne!(k1, k3);
        assert!(!GraphiteResourceKey::invalid().is_valid());
    }

    #[test]
    fn texture_info_string_and_compat() {
        assert_eq!(
            format_texture_info_to_string(
                false,
                BackendApi::Unsupported,
                TextureFormat::Unsupported,
                "",
                SampleCount::K1,
                false,
                false,
            ),
            "{}"
        );
        assert_eq!(
            format_texture_info_to_string(
                true,
                BackendApi::Vulkan,
                TextureFormat::RGBA8,
                "flags=0x0,format=37",
                SampleCount::K4,
                true,
                false,
            ),
            "Vulkan(viewFormat=RGBA8,flags=0x0,format=37,bpp=4,sampleCount=4,mipmapped=1,protected=0)"
        );
        assert_eq!(
            texture_info_base_compatible(
                BackendApi::Unsupported,
                SampleCount::K1,
                false,
                BackendApi::Unsupported,
                SampleCount::K1,
                false,
            ),
            TextureInfoBaseCompat::CompatibleDone
        );
        assert_eq!(
            texture_info_base_compatible(
                BackendApi::Vulkan,
                SampleCount::K4,
                false,
                BackendApi::Vulkan,
                SampleCount::K4,
                false,
            ),
            TextureInfoBaseCompat::CheckBackendData
        );
        assert_eq!(
            texture_info_base_compatible(
                BackendApi::Vulkan,
                SampleCount::K1,
                false,
                BackendApi::Dawn,
                SampleCount::K1,
                false,
            ),
            TextureInfoBaseCompat::NotCompatible
        );
    }

    #[test]
    fn yuva_validation() {
        assert_eq!(yuva_num_channels_from_mask(COLOR_CHANNEL_FLAG_RED), 1);
        assert_eq!(yuva_num_channels_from_mask(COLOR_CHANNEL_FLAGS_RG), 2);
        assert_eq!(yuva_num_channels_from_mask(COLOR_CHANNEL_FLAGS_RGB), 3);
        assert_eq!(yuva_num_channels_from_mask(COLOR_CHANNEL_FLAGS_RGBA), 4);
        assert_eq!(yuva_num_channels_from_mask(0), 0);

        let good = [
            YuvaPlaneTextureInfoDesc {
                is_valid: true,
                backend: BackendApi::Vulkan as u32,
                channel_mask: COLOR_CHANNEL_FLAG_RED,
                required_channels: 1,
            },
            YuvaPlaneTextureInfoDesc {
                is_valid: true,
                backend: BackendApi::Vulkan as u32,
                channel_mask: COLOR_CHANNEL_FLAGS_RG,
                required_channels: 2,
            },
        ];
        assert!(validate_yuva_texture_infos(true, 2, &good));
        assert!(!validate_yuva_texture_infos(true, 3, &good));

        let bad_backend = [
            good[0],
            YuvaPlaneTextureInfoDesc {
                backend: BackendApi::Dawn as u32,
                ..good[1]
            },
        ];
        assert!(!validate_yuva_texture_infos(true, 2, &bad_backend));

        let tex_good = [YuvaPlaneBackendTextureDesc {
            is_valid: true,
            backend: BackendApi::Vulkan as u32,
            channel_mask: COLOR_CHANNEL_FLAG_RED,
            required_channels: 1,
            tex_width: 64,
            tex_height: 64,
            expected_width: 64,
            expected_height: 64,
        }];
        assert!(validate_yuva_backend_textures(true, 1, &tex_good));
        let tex_bad_dims = [YuvaPlaneBackendTextureDesc {
            tex_width: 32,
            ..tex_good[0]
        }];
        assert!(!validate_yuva_backend_textures(true, 1, &tex_bad_dims));
    }

    #[test]
    fn backend_texture_and_semaphore_checks() {
        assert!(is_supported_backend_texture_api(BackendApi::Dawn));
        assert!(is_supported_backend_texture_api(BackendApi::Vulkan));
        assert!(!is_supported_backend_texture_api(BackendApi::Mock));
        assert!(!backend_semaphore_supports_api(BackendApi::Dawn));
        assert!(backend_semaphore_supports_api(BackendApi::Vulkan));
        assert!(backend_semaphore_supports_api(BackendApi::Metal));
    }
}
