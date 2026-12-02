//! Safe Rust port of `DawnTextureInfo.cpp` and `DawnBackendTexture.cpp`.

use skia_rs_graphite_core::texture_format::TextureFormat;
use skia_rs_graphite_core::types::SampleCount;

use crate::formats::dawn_format_to_texture_format;
use crate::wgpu_constants::{wgpu_texture_aspect as aspect, wgpu_texture_format as wf, wgpu_texture_usage as usage};
use crate::ycbcr::{descriptors_are_equivalent, YcbcrVkDescriptor};

/// Plain-data representation of `skgpu::graphite::DawnTextureInfo`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct DawnTextureInfoData {
    pub sample_count: u8,
    pub mipmapped: u8,
    pub format: u32,
    pub view_format: u32,
    pub usage: u64,
    pub aspect: u32,
    pub slice: u32,
    pub ycbcr: YcbcrVkDescriptor,
}

impl Default for DawnTextureInfoData {
    fn default() -> Self {
        Self {
            sample_count: SampleCount::K1 as u8,
            mipmapped: 0,
            format: wf::UNDEFINED,
            view_format: wf::UNDEFINED,
            usage: usage::NONE,
            aspect: aspect::ALL,
            slice: 0,
            ycbcr: YcbcrVkDescriptor::default(),
        }
    }
}

/// Exact port of `DawnTextureInfo::getViewFormat()`.
#[inline]
pub const fn get_view_format(info: &DawnTextureInfoData) -> u32 {
    if info.view_format != wf::UNDEFINED {
        info.view_format
    } else {
        info.format
    }
}

/// Exact port of `DawnTextureInfo::DawnTextureInfo(WGPUTexture)` property derivation.
#[inline]
pub fn info_from_wgpu_texture_props(
    sample_count_raw: u32,
    mip_level_count: u32,
    format: u32,
    tex_usage: u64,
) -> DawnTextureInfoData {
    DawnTextureInfoData {
        sample_count: SampleCount::to_sample_count(sample_count_raw) as u8,
        mipmapped: if mip_level_count > 1 { 1 } else { 0 },
        format,
        view_format: format,
        usage: tex_usage,
        aspect: aspect::ALL,
        slice: 0,
        ycbcr: YcbcrVkDescriptor::default(),
    }
}

/// Exact port of `DawnTextureInfo::viewFormat()`.
#[inline]
pub const fn view_texture_format(info: &DawnTextureInfoData) -> TextureFormat {
    if info.ycbcr.external_format != 0 {
        return TextureFormat::External;
    }
    dawn_format_to_texture_format(get_view_format(info))
}

/// Exact port of `DawnTextureInfo::toBackendString()`.
pub fn to_backend_string(info: &DawnTextureInfoData) -> String {
    format!(
        "wgpuFormat={},usage=0x{:08X},aspect=0x{:08X},slice={}",
        info.format,
        info.usage as u32,
        info.aspect,
        info.slice
    )
}

/// Exact port of `DawnTextureInfo::isCompatible(const TextureInfo&, bool requireExact)`.
#[inline]
pub const fn is_compatible(
    lhs: &DawnTextureInfoData,
    rhs: &DawnTextureInfoData,
    require_exact: bool,
) -> bool {
    get_view_format(lhs) == get_view_format(rhs)
        && (lhs.usage & rhs.usage) == lhs.usage
        && descriptors_are_equivalent(&lhs.ycbcr, &rhs.ycbcr)
        && (lhs.aspect == rhs.aspect || (!require_exact && lhs.aspect == aspect::ALL))
}

/// Exact port of `is_valid_view(const DawnTextureInfo&)` in `DawnCaps.cpp`.
pub const fn is_valid_view(info: &DawnTextureInfoData) -> bool {
    let vf = get_view_format(info);
    match info.format {
        wf::R8_BG8_BIPLANAR_420_UNORM
        | wf::R8_BG8_BIPLANAR_422_UNORM
        | wf::R8_BG8_BIPLANAR_444_UNORM => {
            if info.aspect == aspect::PLANE0_ONLY {
                return vf == wf::R8_UNORM;
            } else if info.aspect == aspect::PLANE1_ONLY {
                return vf == wf::RG8_UNORM;
            }
        }
        wf::R10X6_BG10X6_BIPLANAR_420_UNORM
        | wf::R10X6_BG10X6_BIPLANAR_422_UNORM
        | wf::R10X6_BG10X6_BIPLANAR_444_UNORM => {
            if info.aspect == aspect::PLANE0_ONLY {
                return vf == wf::R16_UNORM;
            } else if info.aspect == aspect::PLANE1_ONLY {
                return vf == wf::RG16_UNORM;
            }
        }
        wf::R8_BG8_A8_TRIPLANAR_420_UNORM => {
            if info.aspect == aspect::PLANE0_ONLY || info.aspect == aspect::PLANE2_ONLY {
                return vf == wf::R8_UNORM;
            } else if info.aspect == aspect::PLANE1_ONLY {
                return vf == wf::RG8_UNORM;
            }
        }
        _ => {}
    }

    info.aspect == aspect::ALL
        && vf != wf::UNDEFINED
        && (info.format == vf || info.format == wf::UNDEFINED)
}

/// Exact port of `strip_copy_usage` in `DawnBackendTexture.cpp`.
#[inline]
pub const fn strip_copy_usage(tex_usage: u64) -> u64 {
    tex_usage & !(usage::COPY_DST | usage::COPY_SRC)
}

/// Exact port of the plane aspect assertion in `BackendTextures::MakeDawn(planeDimensions, ...)`.
#[inline]
pub const fn is_valid_plane_aspect(tex_aspect: u32) -> bool {
    tex_aspect == aspect::ALL
        || tex_aspect == aspect::PLANE0_ONLY
        || tex_aspect == aspect::PLANE1_ONLY
        || tex_aspect == aspect::PLANE2_ONLY
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texture_info_backend_string_and_view_format() {
        let mut info = DawnTextureInfoData {
            format: wf::RGBA8_UNORM,
            view_format: wf::UNDEFINED,
            usage: usage::TEXTURE_BINDING | usage::COPY_DST,
            aspect: aspect::ALL,
            slice: 2,
            ..Default::default()
        };
        assert_eq!(get_view_format(&info), wf::RGBA8_UNORM);
        assert_eq!(view_texture_format(&info), TextureFormat::RGBA8);
        assert_eq!(
            to_backend_string(&info),
            "wgpuFormat=22,usage=0x00000006,aspect=0x00000001,slice=2"
        );

        info.ycbcr.external_format = 42;
        assert_eq!(view_texture_format(&info), TextureFormat::External);
    }

    #[test]
    fn compatibility_and_valid_views() {
        let a = DawnTextureInfoData {
            format: wf::R8_BG8_BIPLANAR_420_UNORM,
            view_format: wf::R8_UNORM,
            usage: usage::TEXTURE_BINDING,
            aspect: aspect::PLANE0_ONLY,
            ..Default::default()
        };
        assert!(is_valid_view(&a));

        let bad_plane = DawnTextureInfoData {
            view_format: wf::RG8_UNORM,
            ..a
        };
        assert!(!is_valid_view(&bad_plane));

        let superset = DawnTextureInfoData {
            usage: usage::TEXTURE_BINDING | usage::COPY_SRC,
            ..a
        };
        assert!(is_compatible(&a, &superset, true));
        assert!(!is_compatible(&superset, &a, true));

        let all_aspect = DawnTextureInfoData {
            aspect: aspect::ALL,
            ..a
        };
        assert!(is_compatible(&all_aspect, &a, false));
        assert!(!is_compatible(&all_aspect, &a, true));
    }

    #[test]
    fn strip_copy_and_wgpu_props() {
        let u = usage::COPY_SRC | usage::COPY_DST | usage::RENDER_ATTACHMENT;
        assert_eq!(strip_copy_usage(u), usage::RENDER_ATTACHMENT);

        let derived = info_from_wgpu_texture_props(4, 3, wf::BGRA8_UNORM, u);
        assert_eq!(derived.sample_count, 4);
        assert_eq!(derived.mipmapped, 1);
        assert_eq!(derived.format, wf::BGRA8_UNORM);
        assert_eq!(derived.view_format, wf::BGRA8_UNORM);
        assert_eq!(derived.aspect, aspect::ALL);
    }
}
