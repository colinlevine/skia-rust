//! Shared Graphite core enums, bitmasks, and helper types matching
//! `include/gpu/GpuTypes.h`, `include/gpu/graphite/GraphiteTypes.h`, and
//! `src/gpu/graphite/ResourceTypes.h`.

/// Matches `skgpu::BackendApi : unsigned`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum BackendApi {
    Dawn = 0,
    Metal = 1,
    Vulkan = 2,
    Mock = 3,
    #[default]
    Unsupported = 4,
}

impl BackendApi {
    #[inline]
    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::Dawn),
            1 => Some(Self::Metal),
            2 => Some(Self::Vulkan),
            3 => Some(Self::Mock),
            4 => Some(Self::Unsupported),
            _ => None,
        }
    }

    /// Exact port of `skgpu::BackendApiToStr`.
    #[inline]
    pub const fn to_str(self) -> &'static str {
        match self {
            Self::Dawn => "kDawn",
            Self::Metal => "kMetal",
            Self::Vulkan => "kVulkan",
            Self::Mock => "kMock",
            Self::Unsupported => "kUnsupported",
        }
    }

    /// Strips the leading `'k'` matching `TextureInfo::toString()`.
    #[inline]
    pub const fn short_name(self) -> &'static str {
        match self {
            Self::Dawn => "Dawn",
            Self::Metal => "Metal",
            Self::Vulkan => "Vulkan",
            Self::Mock => "Mock",
            Self::Unsupported => "Unsupported",
        }
    }
}

/// Matches `skgpu::graphite::SampleCount : uint8_t`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SampleCount {
    #[default]
    K1 = 1,
    K2 = 2,
    K4 = 4,
    K8 = 8,
    K16 = 16,
}

impl SampleCount {
    #[inline]
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            1 => Some(Self::K1),
            2 => Some(Self::K2),
            4 => Some(Self::K4),
            8 => Some(Self::K8),
            16 => Some(Self::K16),
            _ => None,
        }
    }

    /// Exact port of `skgpu::graphite::ToSampleCount`.
    #[inline]
    pub const fn to_sample_count(sample_count: u32) -> Self {
        if sample_count >= 16 {
            Self::K16
        } else if sample_count >= 8 {
            Self::K8
        } else if sample_count >= 4 {
            Self::K4
        } else if sample_count >= 2 {
            Self::K2
        } else {
            Self::K1
        }
    }

    /// Exact port of `skgpu::graphite::SamplesToKey`.
    #[inline]
    pub const fn to_key(self) -> u32 {
        match self {
            Self::K1 => 0,
            Self::K2 => 1,
            Self::K4 => 2,
            Self::K8 => 3,
            Self::K16 => 4,
        }
    }

    /// Exact port of `skgpu::graphite::KeyToSamples`.
    #[inline]
    pub const fn from_key(key_bits: u32) -> Option<Self> {
        match key_bits {
            0 => Some(Self::K1),
            1 => Some(Self::K2),
            2 => Some(Self::K4),
            3 => Some(Self::K8),
            4 => Some(Self::K16),
            _ => None,
        }
    }
}

/// Bitmask flags matching `skgpu::graphite::DepthStencilFlags : int`.
pub mod depth_stencil_flags {
    pub const NONE: i32 = 0b000;
    pub const DEPTH: i32 = 0b001;
    pub const STENCIL: i32 = 0b010;
    pub const DEPTH_STENCIL: i32 = DEPTH | STENCIL;
}

/// Bitmask flags matching `skgpu::graphite::TextureUsage : uint8_t`.
pub mod texture_usage {
    pub const RENDER: u8 = 0x01;
    pub const MSRTSS: u8 = 0x02;
    pub const SAMPLE: u8 = 0x04;
    pub const COPY_SRC: u8 = 0x08;
    pub const COPY_DST: u8 = 0x10;
    pub const STORAGE: u8 = 0x20;
    pub const HOST_COPY: u8 = 0x40;
    pub const READ: u8 = 0x80;

    pub const DEFAULT_SAMPLED: u8 = SAMPLE | COPY_SRC | COPY_DST;
    pub const DISCARDABLE_ALLOWED: u8 = RENDER | MSRTSS;
}

/// Matches `skgpu::graphite::Tiling : uint8_t`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum Tiling {
    #[default]
    Optimal = 0,
    Linear = 1,
}

impl Tiling {
    #[inline]
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Optimal),
            1 => Some(Self::Linear),
            _ => None,
        }
    }
}

/// Matches `skgpu::graphite::DstReadStrategy : uint8_t`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum DstReadStrategy {
    #[default]
    NoneRequired = 0,
    TextureCopy = 1,
    TextureSample = 2,
    ReadFromInput = 3,
    FramebufferFetch = 4,
}

/// Matches `skgpu::graphite::Layout : uint8_t`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum Layout {
    #[default]
    Invalid = 0,
    Std140 = 1,
    Std140F16 = 2,
    Std430 = 3,
    Std430F16 = 4,
    Metal = 5,
}

impl Layout {
    #[inline]
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Invalid),
            1 => Some(Self::Std140),
            2 => Some(Self::Std140F16),
            3 => Some(Self::Std430),
            4 => Some(Self::Std430F16),
            5 => Some(Self::Metal),
            _ => None,
        }
    }

    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Std140 => "std140",
            Self::Std140F16 => "std140-f16",
            Self::Std430 => "std430",
            Self::Std430F16 => "std430-f16",
            Self::Metal => "metal",
            Self::Invalid => "invalid",
        }
    }
}

/// Matches `skgpu::graphite::Ownership : uint8_t`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum Ownership {
    #[default]
    Owned = 0,
    Wrapped = 1,
}

impl Ownership {
    #[inline]
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Owned),
            1 => Some(Self::Wrapped),
            _ => None,
        }
    }
}

/// Matches `skgpu::graphite::Shareable : uint8_t`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum Shareable {
    #[default]
    No = 0,
    Scratch = 1,
    Yes = 2,
}

impl Shareable {
    #[inline]
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::No),
            1 => Some(Self::Scratch),
            2 => Some(Self::Yes),
            _ => None,
        }
    }
}

/// Matches `skgpu::graphite::BufferType : int`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum BufferType {
    #[default]
    Vertex = 0,
    Index = 1,
    XferCpuToGpu = 2,
    XferGpuToCpu = 3,
    Uniform = 4,
    Storage = 5,
    Query = 6,
    Indirect = 7,
    VertexStorage = 8,
    IndexStorage = 9,
}

/// Matches `skgpu::graphite::AccessPattern : uint8_t`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum AccessPattern {
    #[default]
    GpuOnly = 0,
    HostVisible = 1,
    GpuOnlyCopySrc = 2,
}

/// Constants matching `skgpu::graphite::SamplerDesc` bit layout.
pub mod sampler_desc {
    pub const NUM_TILE_MODE_BITS: u32 = 2;
    pub const NUM_FILTER_MODE_BITS: u32 = 1;
    pub const NUM_MIPMAP_MODE_BITS: u32 = 2;

    pub const TILE_MODE_X_SHIFT: u32 = 0;
    pub const TILE_MODE_Y_SHIFT: u32 = TILE_MODE_X_SHIFT + NUM_TILE_MODE_BITS;
    pub const FILTER_MODE_SHIFT: u32 = TILE_MODE_Y_SHIFT + NUM_TILE_MODE_BITS;
    pub const MIPMAP_MODE_SHIFT: u32 = FILTER_MODE_SHIFT + NUM_FILTER_MODE_BITS;
    pub const IMMUTABLE_SAMPLER_INFO_SHIFT: u32 = MIPMAP_MODE_SHIFT + NUM_MIPMAP_MODE_BITS;
    pub const NUM_DYNAMIC_SAMPLERS: usize = 1 << IMMUTABLE_SAMPLER_INFO_SHIFT;

    #[inline]
    pub const fn pack_dynamic(tile_x: u32, tile_y: u32, filter: u32, mipmap: u32) -> u32 {
        (tile_x << TILE_MODE_X_SHIFT)
            | (tile_y << TILE_MODE_Y_SHIFT)
            | (filter << FILTER_MODE_SHIFT)
            | (mipmap << MIPMAP_MODE_SHIFT)
    }

    #[inline]
    pub const fn is_immutable(desc: u32) -> bool {
        (desc >> IMMUTABLE_SAMPLER_INFO_SHIFT) != 0
    }

    #[inline]
    pub const fn uses_external_format(desc: u32) -> bool {
        ((desc >> IMMUTABLE_SAMPLER_INFO_SHIFT) & 0b1) != 0
    }

    #[inline]
    pub const fn span_len(desc: u32) -> u16 {
        1 + (is_immutable(desc) as u16) + (uses_external_format(desc) as u16)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_count_roundtrip() {
        for (sc, key) in [
            (SampleCount::K1, 0),
            (SampleCount::K2, 1),
            (SampleCount::K4, 2),
            (SampleCount::K8, 3),
            (SampleCount::K16, 4),
        ] {
            assert_eq!(sc.to_key(), key);
            assert_eq!(SampleCount::from_key(key), Some(sc));
        }
        assert_eq!(SampleCount::from_key(5), None);
        assert_eq!(SampleCount::to_sample_count(0), SampleCount::K1);
        assert_eq!(SampleCount::to_sample_count(3), SampleCount::K2);
        assert_eq!(SampleCount::to_sample_count(7), SampleCount::K4);
        assert_eq!(SampleCount::to_sample_count(15), SampleCount::K8);
        assert_eq!(SampleCount::to_sample_count(32), SampleCount::K16);
    }

    #[test]
    fn sampler_desc_bit_layout() {
        assert_eq!(sampler_desc::IMMUTABLE_SAMPLER_INFO_SHIFT, 7);
        assert_eq!(sampler_desc::NUM_DYNAMIC_SAMPLERS, 128);
        let d = sampler_desc::pack_dynamic(3, 2, 1, 2);
        assert!(!sampler_desc::is_immutable(d));
        assert_eq!(sampler_desc::span_len(d), 1);
        assert_eq!(sampler_desc::span_len(d | (0b10 << 7)), 2);
        assert_eq!(sampler_desc::span_len(d | (0b11 << 7)), 3);
    }
}
