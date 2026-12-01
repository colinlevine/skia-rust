//! Safe Rust port of `src/gpu/ganesh/mock/`:
//! - `GrMockBackendSurface.cpp`
//! - `GrMockCaps.cpp`
//! - `GrMockGpu.cpp`
//! - `GrMockTypes.cpp`

use std::sync::atomic::{AtomicI32, Ordering};

use crate::types::{
    GrColorFormatDesc, GrColorType, GrColorTypeEncoding, GrMipmapStatus, TextureCompressionType,
};

/// Matches `GrMockCaps::kMaxSampleCnt`.
pub const MOCK_MAX_SAMPLE_CNT: i32 = 16;

/// Matches `GrMockOptions::ConfigOptions::Renderability`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum MockRenderability {
    No = 0,
    NonMsaa = 1,
    Msaa = 2,
}

impl MockRenderability {
    pub const fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::No),
            1 => Some(Self::NonMsaa),
            2 => Some(Self::Msaa),
            _ => None,
        }
    }
}

// ============================================================================
// GrMockBackendSurface.cpp
// ============================================================================

/// Exact Rust model of `GrMockBackendFormatData`.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct MockBackendFormatData {
    pub color_type: GrColorType,
    pub compression: TextureCompressionType,
    pub is_stencil_format: bool,
}

impl MockBackendFormatData {
    pub const fn validate(&self) -> bool {
        let mut true_states = 0u32;
        if !matches!(self.compression, TextureCompressionType::None) {
            true_states += 1;
        }
        if !matches!(self.color_type, GrColorType::Unknown) {
            true_states += 1;
        }
        if self.is_stencil_format {
            true_states += 1;
        }
        true_states == 1
    }

    pub const fn bytes_per_block(&self) -> usize {
        if !matches!(self.compression, TextureCompressionType::None) {
            return self.compression.block_size_bytes();
        }
        if self.is_stencil_format {
            return 4;
        }
        self.color_type.bytes_per_pixel()
    }

    pub const fn stencil_bits(&self) -> i32 {
        if self.is_stencil_format { 8 } else { 0 }
    }

    pub const fn channel_mask(&self) -> u32 {
        self.color_type.channel_flags()
    }

    pub const fn desc(&self) -> GrColorFormatDesc {
        self.color_type.desc()
    }

    pub fn to_string_formatted(&self) -> String {
        let mut s = String::from(self.color_type.to_str());
        s.push('-');
        s.push_str(self.compression.to_str());
        if self.is_stencil_format {
            s.push_str("-stencil");
        }
        s
    }
}

// ============================================================================
// GrMockCaps.cpp
// ============================================================================

/// Matches `SkNextPow2(int value)` for `value > 0`.
#[inline]
pub const fn next_pow2(value: i32) -> i32 {
    debug_assert!(value > 0);
    let v = value as u32;
    if v <= 1 {
        1
    } else {
        1i32 << (32 - (v - 1).leading_zeros())
    }
}

/// Exact port of `GrMockCaps::getRenderTargetSampleCount(int requestCount, GrColorType ct)`.
pub const fn mock_render_target_sample_count(
    request_count: i32,
    renderability: MockRenderability,
) -> i32 {
    let req = if request_count < 1 { 1 } else { request_count };
    match renderability {
        MockRenderability::No => 0,
        MockRenderability::NonMsaa => {
            if req > 1 { 0 } else { 1 }
        }
        MockRenderability::Msaa => {
            if req > MOCK_MAX_SAMPLE_CNT {
                0
            } else {
                next_pow2(req)
            }
        }
    }
}

/// Exact port of `GrMockCaps::maxRenderTargetSampleCount`.
pub const fn mock_max_render_target_sample_count(renderability: MockRenderability) -> i32 {
    match renderability {
        MockRenderability::No => 0,
        MockRenderability::NonMsaa => 1,
        MockRenderability::Msaa => MOCK_MAX_SAMPLE_CNT,
    }
}

/// Exact port of `GrMockCaps::isFormatSRGB`.
pub const fn mock_is_format_srgb(
    compression: TextureCompressionType,
    color_type: GrColorType,
) -> bool {
    if !matches!(compression, TextureCompressionType::None) {
        return false;
    }
    matches!(color_type.desc().encoding, GrColorTypeEncoding::SrgbUnorm)
}

/// Exact port of `GrMockCaps::computeFormatKey`.
pub const fn mock_compute_format_key(color_type: GrColorType) -> u64 {
    color_type as u64
}

/// Entry in `GrMockCaps::getTestingCombinations`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct MockTestingCombo {
    pub color_type: GrColorType,
    /// When `TextureCompressionType::None`, format is `MakeMockColorType(color_type)`.
    /// Otherwise format is `MakeMockCompressionType(compression)`.
    pub compression: TextureCompressionType,
}

/// Exact 27 entries matching `GrMockCaps::getTestingCombinations`.
pub const MOCK_TESTING_COMBINATIONS: [MockTestingCombo; 27] = [
    MockTestingCombo { color_type: GrColorType::Alpha8, compression: TextureCompressionType::None },
    MockTestingCombo { color_type: GrColorType::Bgr565, compression: TextureCompressionType::None },
    MockTestingCombo { color_type: GrColorType::Rgb565, compression: TextureCompressionType::None },
    MockTestingCombo { color_type: GrColorType::Abgr4444, compression: TextureCompressionType::None },
    MockTestingCombo { color_type: GrColorType::Rgba8888, compression: TextureCompressionType::None },
    MockTestingCombo { color_type: GrColorType::Rgba8888Srgb, compression: TextureCompressionType::None },
    MockTestingCombo { color_type: GrColorType::Rgb888x, compression: TextureCompressionType::None },
    MockTestingCombo { color_type: GrColorType::R8, compression: TextureCompressionType::None },
    MockTestingCombo { color_type: GrColorType::Rg88, compression: TextureCompressionType::None },
    MockTestingCombo { color_type: GrColorType::Bgra8888, compression: TextureCompressionType::None },
    MockTestingCombo { color_type: GrColorType::Bgr888x, compression: TextureCompressionType::None },
    MockTestingCombo { color_type: GrColorType::Rgba1010102, compression: TextureCompressionType::None },
    MockTestingCombo { color_type: GrColorType::Bgra1010102, compression: TextureCompressionType::None },
    MockTestingCombo { color_type: GrColorType::Gray8, compression: TextureCompressionType::None },
    MockTestingCombo { color_type: GrColorType::AlphaF16, compression: TextureCompressionType::None },
    MockTestingCombo { color_type: GrColorType::RgbaF16, compression: TextureCompressionType::None },
    MockTestingCombo { color_type: GrColorType::RgbaF16Clamped, compression: TextureCompressionType::None },
    MockTestingCombo { color_type: GrColorType::RgbF16F16F16x, compression: TextureCompressionType::None },
    MockTestingCombo { color_type: GrColorType::Alpha16, compression: TextureCompressionType::None },
    MockTestingCombo { color_type: GrColorType::R16, compression: TextureCompressionType::None },
    MockTestingCombo { color_type: GrColorType::Rg1616, compression: TextureCompressionType::None },
    MockTestingCombo { color_type: GrColorType::Rgba16161616, compression: TextureCompressionType::None },
    MockTestingCombo { color_type: GrColorType::RF16, compression: TextureCompressionType::None },
    MockTestingCombo { color_type: GrColorType::RgF16, compression: TextureCompressionType::None },
    MockTestingCombo {
        color_type: GrColorType::Rgb888x,
        compression: TextureCompressionType::Etc2Rgb8Unorm,
    },
    MockTestingCombo {
        color_type: GrColorType::Rgb888x,
        compression: TextureCompressionType::Bc1Rgb8Unorm,
    },
    MockTestingCombo {
        color_type: GrColorType::Rgba8888,
        compression: TextureCompressionType::Bc1Rgba8Unorm,
    },
];

// ============================================================================
// GrMockGpu.cpp & GrMockTypes.cpp
// ============================================================================

static NEXT_INTERNAL_TEX_ID: AtomicI32 = AtomicI32::new(1);
static NEXT_EXTERNAL_TEX_ID: AtomicI32 = AtomicI32::new(-1);
static NEXT_INTERNAL_RT_ID: AtomicI32 = AtomicI32::new(i32::MAX);
static NEXT_EXTERNAL_RT_ID: AtomicI32 = AtomicI32::new(i32::MIN);

/// Exact port of `GrMockGpu::NextInternalTextureID`.
pub fn next_internal_texture_id() -> i32 {
    loop {
        let id = NEXT_INTERNAL_TEX_ID.fetch_add(1, Ordering::Relaxed);
        if id != 0 {
            return id;
        }
    }
}

/// Exact port of `GrMockGpu::NextExternalTextureID`.
pub fn next_external_texture_id() -> i32 {
    NEXT_EXTERNAL_TEX_ID.fetch_add(-1, Ordering::Relaxed)
}

/// Exact port of `GrMockGpu::NextInternalRenderTargetID`.
pub fn next_internal_render_target_id() -> i32 {
    NEXT_INTERNAL_RT_ID.fetch_add(-1, Ordering::Relaxed)
}

/// Exact port of `GrMockGpu::NextExternalRenderTargetID`.
pub fn next_external_render_target_id() -> i32 {
    NEXT_EXTERNAL_RT_ID.fetch_add(1, Ordering::Relaxed)
}

/// Mipmap status computed in `GrMockGpu::onCreateTexture`.
pub const fn mipmap_status_for_create_texture(mip_level_count: i32) -> GrMipmapStatus {
    if mip_level_count > 1 {
        GrMipmapStatus::Dirty
    } else {
        GrMipmapStatus::NotAllocated
    }
}

/// Mipmap status computed in `GrMockGpu::onCreateCompressedTexture` / `onWrap*`.
pub const fn mipmap_status_for_mipped_flag(has_mipmaps: bool) -> GrMipmapStatus {
    if has_mipmaps {
        GrMipmapStatus::Valid
    } else {
        GrMipmapStatus::NotAllocated
    }
}

/// Exact port of `GrMockTextureSpecToSurfaceInfo` in `GrMockTypes.cpp`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct MockSurfaceInfo {
    pub sample_count: u32,
    pub level_count: u32,
    pub is_protected: bool,
    pub color_type: GrColorType,
    pub compression: TextureCompressionType,
}

pub const fn mock_texture_spec_to_surface_info(
    color_type: GrColorType,
    compression: TextureCompressionType,
    sample_count: u32,
    level_count: u32,
    is_protected: bool,
) -> MockSurfaceInfo {
    MockSurfaceInfo {
        sample_count,
        level_count,
        is_protected,
        color_type,
        compression,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mock_format_and_caps_rules() {
        let fmt = MockBackendFormatData {
            color_type: GrColorType::Rgba8888,
            compression: TextureCompressionType::None,
            is_stencil_format: false,
        };
        assert!(fmt.validate());
        assert_eq!(fmt.bytes_per_block(), 4);
        assert_eq!(fmt.stencil_bits(), 0);
        assert_eq!(fmt.to_string_formatted(), "kRGBA_8888-kNone");

        let stencil = MockBackendFormatData {
            color_type: GrColorType::Unknown,
            compression: TextureCompressionType::None,
            is_stencil_format: true,
        };
        assert!(stencil.validate());
        assert_eq!(stencil.bytes_per_block(), 4);
        assert_eq!(stencil.stencil_bits(), 8);
        assert_eq!(stencil.to_string_formatted(), "kUnknown-kNone-stencil");

        assert_eq!(mock_render_target_sample_count(3, MockRenderability::Msaa), 4);
        assert_eq!(mock_render_target_sample_count(16, MockRenderability::Msaa), 16);
        assert_eq!(mock_render_target_sample_count(17, MockRenderability::Msaa), 0);
        assert_eq!(mock_render_target_sample_count(2, MockRenderability::NonMsaa), 0);
        assert_eq!(mock_render_target_sample_count(0, MockRenderability::NonMsaa), 1);
        assert_eq!(MOCK_TESTING_COMBINATIONS.len(), 27);
    }

    #[test]
    fn mock_id_generators_monotonic() {
        let a = next_internal_texture_id();
        let b = next_internal_texture_id();
        assert!(a > 0 && b > a);

        let e1 = next_external_texture_id();
        let e2 = next_external_texture_id();
        assert!(e1 < 0 && e2 < e1);

        let r1 = next_internal_render_target_id();
        let r2 = next_internal_render_target_id();
        assert!(r2 < r1);

        let x1 = next_external_render_target_id();
        let x2 = next_external_render_target_id();
        assert!(x2 > x1);
    }
}
