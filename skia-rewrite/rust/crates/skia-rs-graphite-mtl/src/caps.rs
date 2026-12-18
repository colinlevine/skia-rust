//! Graphite Metal device capability resolution, format table, texture usage
//! queries, and pipeline/texture key encoding (`src/gpu/graphite/mtl/MtlCaps.mm`).

use crate::formats::{
    mtl_pixel_format_support, texture_format_to_mtl_pixel_format, MtlTextureInfoSpec,
};
use crate::types::{
    mtl_feature_flag as ff, mtl_pixel_format as pf, mtl_texture_usage, texture_usage,
    MtlGpuFamily, MtlStorageMode, SampleCount, TextureFormat, Tiling,
    DEFAULT_MAX_STORAGE_BUFFER_BYTES, NUM_SAMPLE_KEY_BITS, TEXTURE_FORMAT_COUNT,
};

/// Bitmask constants for `GraphiteMtlDeviceProbe::family_mask`.
pub mod graphite_family_bits {
    pub const APPLE2: u32 = 1 << 0;
    pub const APPLE3: u32 = 1 << 1;
    pub const APPLE4: u32 = 1 << 2;
    pub const APPLE5: u32 = 1 << 3;
    pub const APPLE6: u32 = 1 << 4;
    pub const APPLE7: u32 = 1 << 5;
    pub const APPLE8: u32 = 1 << 6;
    pub const APPLE9: u32 = 1 << 7;
    pub const MAC2: u32 = 1 << 8;
}

/// Bitmask constants for `GraphiteMtlDeviceProbe::sample_count_mask` (matches `SampleCount` values).
pub mod sample_count_mask {
    pub const K1: u8 = 1;
    pub const K2: u8 = 2;
    pub const K4: u8 = 4;
    pub const K8: u8 = 8;
    pub const K16: u8 = 16;
}

/// Device properties queried from `id<MTLDevice>` in Objective-C++ and passed to Rust.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct GraphiteMtlDeviceProbe {
    pub family_mask: u32,
    pub sample_count_mask: u8,
    pub max_buffer_length: u64,
    pub is_intel_name: bool,
    pub is_mac_build: bool,
    pub is_depth24_stencil8_supported: bool,
}

/// Detects the highest supported `MTLGPUFamily` using `MtlCaps::initGPUFamily` order.
pub const fn detect_graphite_gpu_family(probe: &GraphiteMtlDeviceProbe) -> Option<MtlGpuFamily> {
    let m = probe.family_mask;
    if (m & graphite_family_bits::APPLE9) != 0 {
        return Some(MtlGpuFamily::Apple9);
    }
    if (m & graphite_family_bits::APPLE8) != 0 {
        return Some(MtlGpuFamily::Apple8);
    }
    if (m & graphite_family_bits::APPLE7) != 0 {
        return Some(MtlGpuFamily::Apple7);
    }
    if !probe.is_mac_build {
        if (m & graphite_family_bits::APPLE6) != 0 {
            return Some(MtlGpuFamily::Apple6);
        }
        if (m & graphite_family_bits::APPLE5) != 0 {
            return Some(MtlGpuFamily::Apple5);
        }
        if (m & graphite_family_bits::APPLE4) != 0 {
            return Some(MtlGpuFamily::Apple4);
        }
        if (m & graphite_family_bits::APPLE3) != 0 {
            return Some(MtlGpuFamily::Apple3);
        }
        if (m & graphite_family_bits::APPLE2) != 0 {
            return Some(MtlGpuFamily::Apple2);
        }
    }
    if (m & graphite_family_bits::MAC2) != 0 {
        return Some(MtlGpuFamily::Mac2);
    }
    None
}

/// Per-format resolved capabilities for `Tiling::kOptimal`.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct MtlFormatSupportEntry {
    pub usage_mask: u8,
    pub sample_count_mask: u8,
}

/// Fully resolved Graphite Metal capabilities (`MtlCaps::initGPUFamily` + `initCaps` + `initFormatTable`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphiteMtlCapsResolved {
    pub gpu_family: MtlGpuFamily,
    pub is_mac: bool,
    pub is_apple: bool,
    pub max_texture_size: i32,
    pub required_uniform_buffer_alignment: usize,
    pub required_storage_buffer_alignment: usize,
    pub required_transfer_buffer_alignment: usize,
    pub max_storage_buffer_bytes: i32,
    pub storage_buffer_support: bool,
    pub compute_support: bool,
    pub max_varyings: i32,
    pub clamp_to_border_support: bool,
    pub avoid_msaa: bool,
    // ShaderCaps overrides
    pub dual_source_blending_support: bool,
    pub vector_clamp_min_max_support: bool,
    pub fb_fetch_support: bool,
    pub subgroup_support: bool,
    pub subgroup_maximal_reconvergence: bool,
    // Format table (indexed by TextureFormat as usize)
    pub format_support: [MtlFormatSupportEntry; TEXTURE_FORMAT_COUNT],
}

impl GraphiteMtlCapsResolved {
    /// Resolves all Graphite Metal caps from a device probe. Returns `None` if no supported
    /// `MTLGPUFamily` was detected (upstream aborts in `MtlCaps::initGPUFamily`).
    pub fn from_probe(probe: &GraphiteMtlDeviceProbe) -> Option<Self> {
        let gpu_family = detect_graphite_gpu_family(probe)?;
        let is_mac = gpu_family == MtlGpuFamily::Mac2;
        let is_apple = !is_mac;

        let max_texture_size = if is_mac || (gpu_family as i32) >= (MtlGpuFamily::Apple3 as i32) {
            16384
        } else {
            8192
        };

        let (required_uniform_buffer_alignment, required_transfer_buffer_alignment) = if is_mac {
            (256usize, 4usize)
        } else {
            (16usize, 1usize)
        };
        let required_storage_buffer_alignment = required_uniform_buffer_alignment;

        let max_storage_buffer_bytes =
            probe.max_buffer_length.min(DEFAULT_MAX_STORAGE_BUFFER_BYTES) as i32;

        let storage_buffer_support = true;
        let compute_support = true;

        let max_varyings = if is_mac || (gpu_family as i32) >= (MtlGpuFamily::Apple4 as i32) {
            31
        } else {
            15
        };

        let clamp_to_border_support =
            is_mac || (gpu_family as i32) >= (MtlGpuFamily::Apple7 as i32);

        let avoid_msaa = probe.is_intel_name;

        let dual_source_blending_support = true;
        let vector_clamp_min_max_support = !probe.is_intel_name;
        let fb_fetch_support = is_apple;
        let subgroup_support = compute_support
            && !probe.is_intel_name
            && (is_mac || (gpu_family as i32) >= (MtlGpuFamily::Apple7 as i32));
        let subgroup_maximal_reconvergence = subgroup_support;

        // Device sample counts
        let mut device_sample_counts = sample_count_mask::K1;
        if !avoid_msaa {
            for bit in [
                sample_count_mask::K2,
                sample_count_mask::K4,
                sample_count_mask::K8,
            ] {
                if (probe.sample_count_mask & bit) != 0 {
                    device_sample_counts |= bit;
                }
            }
        }

        // Format table
        let mut format_support = [MtlFormatSupportEntry::default(); TEXTURE_FORMAT_COUNT];
        for i in 0..TEXTURE_FORMAT_COUNT {
            let tf = match TextureFormat::from_u8(i as u8) {
                Some(f) => f,
                None => continue,
            };
            let mtl_format = texture_format_to_mtl_pixel_format(tf);
            let mut features = mtl_pixel_format_support(gpu_family, mtl_format);

            if probe.is_mac_build
                && (mtl_format == pf::DEPTH24_UNORM_STENCIL8 || mtl_format == pf::X24_STENCIL8)
                && !probe.is_depth24_stencil8_supported
            {
                features = ff::NOT_AVAILABLE;
            }

            if features == ff::NOT_AVAILABLE {
                continue;
            }

            let mut usage = texture_usage::READ;
            if tf.is_compressed() {
                usage |= texture_usage::COPY_DST;
            } else {
                usage |= texture_usage::COPY_SRC | texture_usage::COPY_DST;
            }

            if (features & ff::FILTER) != 0 {
                usage |= texture_usage::SAMPLE;
            }
            if (features & ff::WRITE) != 0 {
                usage |= texture_usage::STORAGE;
            }

            let mut msaa_flags = ff::MSAA;
            if tf.is_depth_or_stencil() {
                usage |= texture_usage::RENDER;
            } else if (features & ff::COLOR) != 0 && (features & ff::BLEND) != 0 {
                usage |= texture_usage::RENDER;
                msaa_flags |= ff::RESOLVE;
            }

            let sample_counts = if (features & msaa_flags) == msaa_flags {
                device_sample_counts
            } else {
                sample_count_mask::K1
            };

            format_support[i] = MtlFormatSupportEntry {
                usage_mask: usage,
                sample_count_mask: sample_counts,
            };
        }

        Some(Self {
            gpu_family,
            is_mac,
            is_apple,
            max_texture_size,
            required_uniform_buffer_alignment,
            required_storage_buffer_alignment,
            required_transfer_buffer_alignment,
            max_storage_buffer_bytes,
            storage_buffer_support,
            compute_support,
            max_varyings,
            clamp_to_border_support,
            avoid_msaa,
            dual_source_blending_support,
            vector_clamp_min_max_support,
            fb_fetch_support,
            subgroup_support,
            subgroup_maximal_reconvergence,
            format_support,
        })
    }
}

/// Mirrors `MtlCaps::getTextureUsage(const TextureInfo&) const`.
pub const fn get_texture_usage(mtl_usage: u32, framebuffer_only: bool) -> (u8, Tiling) {
    let mut usage = texture_usage::NONE;
    if (mtl_usage & mtl_texture_usage::RENDER_TARGET) != 0 {
        usage |= texture_usage::RENDER;
    }
    if !framebuffer_only {
        if (mtl_usage & mtl_texture_usage::SHADER_READ) != 0 {
            usage |= texture_usage::READ | texture_usage::SAMPLE;
            if (mtl_usage & mtl_texture_usage::SHADER_WRITE) != 0 {
                usage |= texture_usage::STORAGE;
            }
        }
        usage |= texture_usage::COPY_SRC | texture_usage::COPY_DST;
    }
    (usage, Tiling::Optimal)
}

/// Mirrors `MtlCaps::onGetDefaultTextureInfo(...) const`.
pub const fn default_texture_info(
    usage_mask: u8,
    format: TextureFormat,
    sample_count: SampleCount,
    mipmapped: bool,
    discardable: bool,
    is_apple: bool,
) -> MtlTextureInfoSpec {
    let mtl_format = texture_format_to_mtl_pixel_format(format);
    let mut storage_mode = MtlStorageMode::Private as u32;
    let mut mtl_usage = mtl_texture_usage::UNKNOWN;

    if (usage_mask & (texture_usage::SAMPLE | texture_usage::READ)) != 0 {
        mtl_usage |= mtl_texture_usage::SHADER_READ;
    }
    if (usage_mask & texture_usage::STORAGE) != 0 {
        mtl_usage |= mtl_texture_usage::SHADER_READ | mtl_texture_usage::SHADER_WRITE;
    }
    if (usage_mask & texture_usage::RENDER) != 0 {
        mtl_usage |= mtl_texture_usage::RENDER_TARGET;
        if discardable && is_apple {
            storage_mode = MtlStorageMode::Memoryless as u32;
        }
    }

    MtlTextureInfoSpec {
        sample_count,
        mipmapped,
        format: mtl_format,
        usage: mtl_usage,
        storage_mode,
        framebuffer_only: false,
    }
}

/// Mirrors `MtlCaps::getRenderPassDescKey(const RenderPassDesc&) const`.
pub const fn render_pass_desc_key(
    color_format: TextureFormat,
    color_sample_count: SampleCount,
    ds_format: TextureFormat,
    ds_sample_count: SampleCount,
) -> u32 {
    let color_key = ((color_format as u32) << 8) | (color_sample_count as u32);
    let ds_key = ((ds_format as u32) << 8) | (ds_sample_count as u32);
    (color_key << 16) | ds_key
}

/// Mirrors `MtlCaps::makeGraphicsPipelineKey(...)` 4-word key layout.
pub const fn make_graphics_pipeline_key_words(
    render_step_id: u32,
    paint_params_id: u32,
    color_format: TextureFormat,
    color_sample_count: SampleCount,
    ds_format: TextureFormat,
    ds_sample_count: SampleCount,
    write_swizzle_key: u16,
) -> [u32; 4] {
    [
        render_step_id,
        paint_params_id,
        render_pass_desc_key(color_format, color_sample_count, ds_format, ds_sample_count),
        write_swizzle_key as u32,
    ]
}

/// Unpacked result of `MtlCaps::extractGraphicsDescs`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ExtractedGraphicsDescs {
    pub render_step_id: u32,
    pub paint_params_id: u32,
    pub color_format: TextureFormat,
    pub color_sample_count: SampleCount,
    pub ds_format: TextureFormat,
    pub ds_sample_count: SampleCount,
    pub write_swizzle_key: u16,
    pub has_resolve_attachment: bool,
    pub include_depth_stencil: bool,
}

/// Mirrors `MtlCaps::extractGraphicsDescs` decoding and validation logic.
pub const fn extract_graphics_descs(
    raw: [u32; 4],
    avoid_msaa: bool,
    avoid_depth_mode: bool,
) -> Option<ExtractedGraphicsDescs> {
    let ds_format = match TextureFormat::from_u8(((raw[2] >> 8) & 0xFF) as u8) {
        Some(f) => f,
        None => return None,
    };
    let ds_sample_count = match SampleCount::from_u8((raw[2] & 0xFF) as u8) {
        Some(s) => s,
        None => return None,
    };
    let color_format = match TextureFormat::from_u8(((raw[2] >> 24) & 0xFF) as u8) {
        Some(f) => f,
        None => return None,
    };
    let color_sample_count = match SampleCount::from_u8(((raw[2] >> 16) & 0xFF) as u8) {
        Some(s) => s,
        None => return None,
    };

    if ((color_sample_count as u8) > 1 && avoid_msaa)
        || (!matches!(ds_format, TextureFormat::Unsupported) && avoid_depth_mode)
    {
        return None;
    }

    Some(ExtractedGraphicsDescs {
        render_step_id: raw[0],
        paint_params_id: raw[1],
        color_format,
        color_sample_count,
        ds_format,
        ds_sample_count,
        write_swizzle_key: raw[3] as u16,
        has_resolve_attachment: (color_sample_count as u8) > 1,
        include_depth_stencil: !avoid_depth_mode,
    })
}

/// Mirrors `MtlCaps::buildKeyForTexture` 5-word key layout.
pub const fn build_texture_key_words(
    width: i32,
    height: i32,
    mtl_format: u64,
    sample_count: SampleCount,
    mipmapped: bool,
    is_protected: bool,
    usage: u32,
    storage_mode: u32,
    framebuffer_only: bool,
) -> [u32; 5] {
    let samples_key = sample_count.to_key_bits();
    let packed = (samples_key << 0)
        | ((mipmapped as u32) << NUM_SAMPLE_KEY_BITS)
        | ((is_protected as u32) << 4)
        | (usage << 5)
        | (storage_mode << 10)
        | ((framebuffer_only as u32) << 12);
    [
        width as u32,
        height as u32,
        (mtl_format & 0xFFFF_FFFF) as u32,
        ((mtl_format >> 32) & 0xFFFF_FFFF) as u32,
        packed,
    ]
}
