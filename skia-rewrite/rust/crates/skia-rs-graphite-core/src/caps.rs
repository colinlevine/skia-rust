//! Safe Rust port of `src/gpu/graphite/Caps.cpp` and `src/gpu/graphite/Caps.h`.

use skia_rs_color::image_info::ColorType;
use skia_rs_gpu_shared::data_utils::TextureCompressionType;

use crate::texture_format::{
    compression_type_to_texture_format, preferred_texture_formats,
    texture_format_compression_type, write_swizzle_for_color_type, TextureFormat,
    TEXTURE_FORMAT_COUNT,
};
use crate::types::{
    depth_stencil_flags, texture_usage, DstReadStrategy, SampleCount, Tiling,
};

pub const DEFAULT_MAX_FALLBACK_TEXTURE_SIZE: i32 = 2048;
pub const DEFAULT_MAX_STORAGE_BUFFER_BYTES: i32 = 128 * 1024 * 1024;
const FALLBACK_BYTES_PER_TEXEL: i32 = 16;

/// Packed pair matching `Caps::FormatSupport = std::pair<SkEnumBitMask<TextureUsage>, SkEnumBitMask<SampleCount>>`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct FormatSupport {
    pub usage: u8,
    pub sample_counts: u8,
}

/// View over `Caps::fFormatSupport[2][kTextureFormatCount]`.
pub type FormatSupportTable = [[FormatSupport; TEXTURE_FORMAT_COUNT]; 2];

/// Exact port of `Caps::finishInitialization` fallback texture size & bytes computation.
pub fn compute_fallback_texture_limits(max_texture_size: i32) -> (i32, i32) {
    let max_fallback_size = DEFAULT_MAX_FALLBACK_TEXTURE_SIZE.min(max_texture_size).max(1);
    let max_fallback_bytes = max_fallback_size
        .wrapping_mul(max_fallback_size)
        .wrapping_mul(FALLBACK_BYTES_PER_TEXEL);
    (max_fallback_size, max_fallback_bytes)
}

/// Exact port of `Caps::isSampleCountSupported`.
#[inline]
pub fn is_sample_count_supported(
    optimal_table: &[FormatSupport; TEXTURE_FORMAT_COUNT],
    format: TextureFormat,
    sample_count: SampleCount,
) -> bool {
    let support = optimal_table[format as usize];
    (support.usage & texture_usage::RENDER) != 0 && (support.sample_counts & (sample_count as u8)) != 0
}

/// Exact port of `Caps::getDepthStencilFormat`.
pub fn get_depth_stencil_format(
    optimal_table: &[FormatSupport; TEXTURE_FORMAT_COUNT],
    avoid_msaa: bool,
    dss_flags: i32,
) -> TextureFormat {
    let can_use = |format: TextureFormat| -> bool {
        let support = optimal_table[format as usize];
        (support.usage & texture_usage::RENDER) != 0
            && (support.sample_counts & (SampleCount::K1 as u8)) != 0
            && (avoid_msaa || support.sample_counts != (SampleCount::K1 as u8))
    };

    if dss_flags == depth_stencil_flags::DEPTH {
        if can_use(TextureFormat::D16) {
            TextureFormat::D16
        } else if can_use(TextureFormat::D32F) {
            TextureFormat::D32F
        } else {
            get_depth_stencil_format(optimal_table, avoid_msaa, depth_stencil_flags::DEPTH_STENCIL)
        }
    } else if dss_flags == depth_stencil_flags::STENCIL {
        if can_use(TextureFormat::S8) {
            TextureFormat::S8
        } else {
            get_depth_stencil_format(optimal_table, avoid_msaa, depth_stencil_flags::DEPTH_STENCIL)
        }
    } else if dss_flags == depth_stencil_flags::DEPTH_STENCIL {
        if can_use(TextureFormat::D24S8) {
            TextureFormat::D24S8
        } else {
            TextureFormat::D32FS8
        }
    } else {
        TextureFormat::Unsupported
    }
}

/// Exact port of `Caps::isSupported`.
#[allow(clippy::too_many_arguments)]
pub fn is_supported(
    table: &FormatSupportTable,
    format: TextureFormat,
    texture_usage_mask: u8,
    tiling: Tiling,
    info_sample_count: SampleCount,
    info_is_protected: bool,
    test_usage: u8,
    allow_msaa: bool,
    allow_external: bool,
    allow_compressed: bool,
    allow_protected: bool,
) -> bool {
    if matches!(format, TextureFormat::Unsupported) {
        return false;
    }

    let support = table[tiling as usize][format as usize];
    let mut supported_sample_counts = support.sample_counts;
    if !allow_msaa {
        supported_sample_counts &= SampleCount::K1 as u8;
    }

    if (support.usage & texture_usage_mask & test_usage) == test_usage
        && (supported_sample_counts & (info_sample_count as u8)) != 0
    {
        debug_assert!(
            (allow_protected || !info_is_protected)
                && (allow_msaa || info_sample_count == SampleCount::K1)
                && (allow_compressed
                    || matches!(
                        texture_format_compression_type(format),
                        TextureCompressionType::None
                    ))
                && (allow_external || !matches!(format, TextureFormat::External))
        );
        true
    } else {
        false
    }
}

/// Result of `Caps::getDefaultTextureInfo` format selection before invoking backend
/// `onGetDefaultTextureInfo`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct SelectedDefaultTexture {
    pub format: TextureFormat,
    pub usage: u8,
}

/// Exact port of `Caps::getDefaultTextureInfo` selection & proactive usage augmentation.
pub fn select_default_texture(
    optimal_table: &[FormatSupport; TEXTURE_FORMAT_COUNT],
    protected_support: bool,
    mut usage: u8,
    formats: &[TextureFormat],
    sample_count: SampleCount,
    is_protected: bool,
    discardable: bool,
) -> Option<SelectedDefaultTexture> {
    debug_assert!(!discardable || (usage & texture_usage::DISCARDABLE_ALLOWED) == usage);

    if is_protected && !protected_support {
        return None;
    }

    for &format in formats {
        let support = optimal_table[format as usize];
        if (support.usage & usage) != usage
            || (support.sample_counts & (sample_count as u8)) == 0
        {
            continue;
        }

        if (usage & texture_usage::RENDER) != 0
            && (support.usage & texture_usage::MSRTSS) != 0
            && sample_count == SampleCount::K1
        {
            usage |= texture_usage::MSRTSS;
        }

        if (usage & texture_usage::COPY_DST) != 0
            && (support.usage & texture_usage::HOST_COPY) != 0
            && (usage & texture_usage::RENDER) == 0
            && !is_protected
        {
            usage |= texture_usage::HOST_COPY;
        }

        return Some(SelectedDefaultTexture { format, usage });
    }

    None
}

/// Exact port of `Caps::getDefaultSampledTextureInfo` format selection.
pub fn select_default_sampled_texture(
    optimal_table: &[FormatSupport; TEXTURE_FORMAT_COUNT],
    protected_support: bool,
    color_type: ColorType,
    is_protected: bool,
    renderable: bool,
) -> Option<SelectedDefaultTexture> {
    let mut usage = texture_usage::DEFAULT_SAMPLED;
    let preferred = preferred_texture_formats(color_type);
    if renderable {
        usage |= texture_usage::RENDER;
        let mut valid_formats = [TextureFormat::Unsupported; 4];
        let mut count = 0usize;
        for &f in preferred {
            if write_swizzle_for_color_type(color_type, f).is_some() {
                valid_formats[count] = f;
                count += 1;
            }
        }
        select_default_texture(
            optimal_table,
            protected_support,
            usage,
            &valid_formats[..count],
            SampleCount::K1,
            is_protected,
            false,
        )
    } else {
        select_default_texture(
            optimal_table,
            protected_support,
            usage,
            preferred,
            SampleCount::K1,
            is_protected,
            false,
        )
    }
}

/// Exact port of `Caps::getDefaultCompressedTextureInfo` format selection.
pub fn select_default_compressed_texture(
    optimal_table: &[FormatSupport; TEXTURE_FORMAT_COUNT],
    protected_support: bool,
    compression_type: TextureCompressionType,
    is_protected: bool,
) -> Option<SelectedDefaultTexture> {
    let format = compression_type_to_texture_format(compression_type);
    let usage = texture_usage::DEFAULT_SAMPLED & !texture_usage::COPY_SRC;
    select_default_texture(
        optimal_table,
        protected_support,
        usage,
        &[format],
        SampleCount::K1,
        is_protected,
        false,
    )
}

/// Exact port of `Caps::getDefaultStorageTextureInfo` format selection.
pub fn select_default_storage_texture(
    optimal_table: &[FormatSupport; TEXTURE_FORMAT_COUNT],
    protected_support: bool,
    color_type: ColorType,
) -> Option<SelectedDefaultTexture> {
    let usage = texture_usage::STORAGE | texture_usage::SAMPLE | texture_usage::COPY_SRC;
    select_default_texture(
        optimal_table,
        protected_support,
        usage,
        preferred_texture_formats(color_type),
        SampleCount::K1,
        false,
        false,
    )
}

/// Exact port of `Caps::getCompatibleMSAASampleCount`.
pub fn get_compatible_msaa_sample_count(
    optimal_table: &[FormatSupport; TEXTURE_FORMAT_COUNT],
    avoid_msaa: bool,
    max_internal_sample_count: SampleCount,
    format: TextureFormat,
    info_sample_count: SampleCount,
) -> SampleCount {
    if info_sample_count > SampleCount::K1 {
        return info_sample_count;
    }
    if !avoid_msaa {
        let mut s = max_internal_sample_count as u8;
        while s > (SampleCount::K1 as u8) {
            if let Some(sc) = SampleCount::from_u8(s) {
                if is_sample_count_supported(optimal_table, format, sc) {
                    return sc;
                }
            }
            s >>= 1;
        }
    }
    SampleCount::K1
}

/// Exact port of `Caps::getDstReadStrategy`.
#[inline]
pub const fn get_dst_read_strategy(fb_fetch_support: bool) -> DstReadStrategy {
    if fb_fetch_support {
        DstReadStrategy::FramebufferFetch
    } else {
        DstReadStrategy::TextureCopy
    }
}

/// Safe aligned texture data rowBytes matching `Caps::getAlignedTextureDataRowBytes`.
pub fn get_aligned_texture_data_row_bytes(
    row_bytes: usize,
    bytes_per_block: usize,
    row_bytes_alignment: usize,
) -> usize {
    if bytes_per_block == 0 || row_bytes_alignment == 0 {
        return 0;
    }
    let g = gcd_usize(bytes_per_block, row_bytes_alignment);
    let Some(alignment) = (bytes_per_block / g).checked_mul(row_bytes_alignment) else {
        return 0;
    };
    if alignment == 0 {
        return 0;
    }
    let rem = row_bytes % alignment;
    if rem == 0 {
        row_bytes
    } else {
        row_bytes.checked_add(alignment - rem).unwrap_or(0)
    }
}

#[inline]
fn gcd_usize(mut a: usize, mut b: usize) -> usize {
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_table() -> FormatSupportTable {
        let mut t = [[FormatSupport::default(); TEXTURE_FORMAT_COUNT]; 2];
        let opt = &mut t[Tiling::Optimal as usize];
        opt[TextureFormat::RGBA8 as usize] = FormatSupport {
            usage: texture_usage::DEFAULT_SAMPLED
                | texture_usage::RENDER
                | texture_usage::MSRTSS
                | texture_usage::HOST_COPY,
            sample_counts: (SampleCount::K1 as u8) | (SampleCount::K4 as u8),
        };
        opt[TextureFormat::D16 as usize] = FormatSupport {
            usage: texture_usage::RENDER,
            sample_counts: (SampleCount::K1 as u8) | (SampleCount::K4 as u8),
        };
        opt[TextureFormat::S8 as usize] = FormatSupport {
            usage: texture_usage::RENDER,
            sample_counts: SampleCount::K1 as u8, // no MSAA
        };
        opt[TextureFormat::D24S8 as usize] = FormatSupport {
            usage: texture_usage::RENDER,
            sample_counts: (SampleCount::K1 as u8) | (SampleCount::K4 as u8),
        };
        opt[TextureFormat::D32FS8 as usize] = FormatSupport {
            usage: texture_usage::RENDER,
            sample_counts: (SampleCount::K1 as u8) | (SampleCount::K4 as u8),
        };
        t
    }

    #[test]
    fn depth_stencil_selection() {
        let table = sample_table();
        let opt = &table[Tiling::Optimal as usize];
        assert_eq!(
            get_depth_stencil_format(opt, false, depth_stencil_flags::DEPTH),
            TextureFormat::D16
        );
        // S8 lacks MSAA, so when avoid_msaa=false it falls back to D24S8!
        assert_eq!(
            get_depth_stencil_format(opt, false, depth_stencil_flags::STENCIL),
            TextureFormat::D24S8
        );
        // When avoid_msaa=true, S8 is usable!
        assert_eq!(
            get_depth_stencil_format(opt, true, depth_stencil_flags::STENCIL),
            TextureFormat::S8
        );
        assert_eq!(
            get_depth_stencil_format(opt, false, depth_stencil_flags::NONE),
            TextureFormat::Unsupported
        );
    }

    #[test]
    fn default_texture_proactive_flags() {
        let table = sample_table();
        let opt = &table[Tiling::Optimal as usize];

        // Non-renderable gets HOST_COPY proactively
        let non_render =
            select_default_sampled_texture(opt, false, ColorType::Rgba8888, false, false).unwrap();
        assert_eq!(non_render.format, TextureFormat::RGBA8);
        assert!((non_render.usage & texture_usage::HOST_COPY) != 0);
        assert!((non_render.usage & texture_usage::MSRTSS) == 0);

        // Renderable gets MSRTSS proactively, NOT HOST_COPY
        let render =
            select_default_sampled_texture(opt, false, ColorType::Rgba8888, false, true).unwrap();
        assert_eq!(render.format, TextureFormat::RGBA8);
        assert!((render.usage & texture_usage::MSRTSS) != 0);
        assert!((render.usage & texture_usage::HOST_COPY) == 0);

        // Protected rejected when protected_support is false
        assert!(select_default_sampled_texture(opt, false, ColorType::Rgba8888, true, false).is_none());
    }

    #[test]
    fn msaa_sample_count_and_alignment() {
        let table = sample_table();
        let opt = &table[Tiling::Optimal as usize];
        assert_eq!(
            get_compatible_msaa_sample_count(
                opt,
                false,
                SampleCount::K8,
                TextureFormat::RGBA8,
                SampleCount::K1
            ),
            SampleCount::K4
        );
        assert_eq!(
            get_compatible_msaa_sample_count(
                opt,
                true,
                SampleCount::K8,
                TextureFormat::RGBA8,
                SampleCount::K1
            ),
            SampleCount::K1
        );
        assert_eq!(get_aligned_texture_data_row_bytes(10, 4, 256), 256);
        assert_eq!(get_aligned_texture_data_row_bytes(30, 3, 4), 36);
        assert_eq!(compute_fallback_texture_limits(4096), (2048, 2048 * 2048 * 16));
        assert_eq!(compute_fallback_texture_limits(512), (512, 512 * 512 * 16));
        assert_eq!(compute_fallback_texture_limits(0), (1, 16));
        assert_eq!(get_dst_read_strategy(true), DstReadStrategy::FramebufferFetch);
        assert_eq!(get_dst_read_strategy(false), DstReadStrategy::TextureCopy);
    }
}
