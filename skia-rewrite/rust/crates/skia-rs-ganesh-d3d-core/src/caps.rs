//! Safe Rust implementation of `GrD3DCaps` (`src/gpu/ganesh/d3d/GrD3DCaps.cpp`).
//!
//! Owns all D3D12 hardware capability resolution, DXGI format flag decoding,
//! `DXGI_FORMAT <-> GrColorType` tables, MSAA sample-count tables, copy/resolve rules,
//! read/write pixel color-type & alignment queries, and testing combinations.

use crate::types::{
    align_to, dxgi_format_bytes_per_block, dxgi_format_compression_type, dxgi_format_index,
    dxgi_format_is_compressed, dxgi_format_is_srgb, GrColorType, SurfaceReadPixelsSupport,
    TextureCompressionType, D3D12_CONSERVATIVE_RASTERIZATION_TIER_NOT_SUPPORTED,
    D3D12_FORMAT_SUPPORT1_BLENDABLE, D3D12_FORMAT_SUPPORT1_DEPTH_STENCIL,
    D3D12_FORMAT_SUPPORT1_MULTISAMPLE_RENDERTARGET, D3D12_FORMAT_SUPPORT1_MULTISAMPLE_RESOLVE,
    D3D12_FORMAT_SUPPORT1_RENDER_TARGET, D3D12_FORMAT_SUPPORT1_SHADER_SAMPLE,
    D3D12_FORMAT_SUPPORT1_TYPED_UNORDERED_ACCESS_VIEW,
    D3D12_PROGRAMMABLE_SAMPLE_POSITIONS_TIER_NOT_SUPPORTED, D3D12_RESOURCE_BINDING_TIER_1,
    D3D12_SHADER_MIN_PRECISION_SUPPORT_NONE, D3D12_TEXTURE_DATA_PITCH_ALIGNMENT,
    D3D12_TEXTURE_DATA_PLACEMENT_ALIGNMENT, D3D_FEATURE_LEVEL_11_0, D3D_VENDOR_QUALCOMM,
    DXGI_FORMATS, DXGI_FORMAT_B4G4R4A4_UNORM, DXGI_FORMAT_B5G6R5_UNORM, DXGI_FORMAT_B8G8R8A8_UNORM,
    DXGI_FORMAT_BC1_UNORM, DXGI_FORMAT_D24_UNORM_S8_UINT, DXGI_FORMAT_D32_FLOAT_S8X24_UINT,
    DXGI_FORMAT_R10G10B10A2_UNORM, DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_FORMAT_R16G16B16A16_UNORM,
    DXGI_FORMAT_R16G16_FLOAT, DXGI_FORMAT_R16G16_UNORM, DXGI_FORMAT_R16_FLOAT,
    DXGI_FORMAT_R16_UNORM, DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_FORMAT_R8G8B8A8_UNORM_SRGB,
    DXGI_FORMAT_R8G8_UNORM, DXGI_FORMAT_R8_UNORM, DXGI_FORMAT_UNKNOWN, GR_COLOR_TYPE_CNT,
    GR_MAP_FLAG_ASYNC_READ, GR_MAP_FLAG_CAN_MAP, GR_MAP_FLAG_SUBSET, NUM_DXGI_FORMATS,
    SWIZZLE_000R, SWIZZLE_A000, SWIZZLE_ARGB, SWIZZLE_GBAR, SWIZZLE_RGB1, SWIZZLE_RGBA,
    SWIZZLE_RRR1,
};

// ============================================================================
// Format & ColorType bitflags (matching `GrD3DCaps::FormatInfo` / `ColorTypeInfo`)
// ============================================================================

pub const FORMAT_FLAG_TEXTURABLE: u16 = 0x1;
pub const FORMAT_FLAG_RENDERABLE: u16 = 0x2;
pub const FORMAT_FLAG_MSAA: u16 = 0x4;
pub const FORMAT_FLAG_RESOLVE: u16 = 0x8;
pub const FORMAT_FLAG_UNORDERED_ACCESS: u16 = 0x10;

pub const COLOR_TYPE_FLAG_UPLOAD_DATA: u32 = 0x1;
pub const COLOR_TYPE_FLAG_RENDERABLE: u32 = 0x2;
pub const COLOR_TYPE_FLAG_WRAPPED_ONLY: u32 = 0x4;

/// Standard MSAA sample counts probed by `GrD3DCaps::FormatInfo::initSampleCounts`.
pub const PROBED_SAMPLE_COUNTS: [i32; 5] = [1, 2, 4, 8, 16];

/// Hardware capability inputs queried from `IDXGIAdapter1` and `ID3D12Device`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct D3dCapsDeviceInput {
    pub max_feature_level: u32,
    pub vendor_id: u32,
    pub resource_binding_tier: u32,
    pub conservative_rasterization_tier: u32,
    pub min_precision_support: u32,
    pub standard_swizzle_64kb_supported: bool,
    pub programmable_sample_positions_tier: u32,
    pub disable_driver_correctness_workarounds: bool,
}

impl Default for D3dCapsDeviceInput {
    fn default() -> Self {
        Self {
            max_feature_level: D3D_FEATURE_LEVEL_11_0,
            vendor_id: 0,
            resource_binding_tier: D3D12_RESOURCE_BINDING_TIER_1,
            conservative_rasterization_tier: D3D12_CONSERVATIVE_RASTERIZATION_TIER_NOT_SUPPORTED,
            min_precision_support: D3D12_SHADER_MIN_PRECISION_SUPPORT_NONE,
            standard_swizzle_64kb_supported: false,
            programmable_sample_positions_tier:
                D3D12_PROGRAMMABLE_SAMPLE_POSITIONS_TIER_NOT_SUPPORTED,
            disable_driver_correctness_workarounds: false,
        }
    }
}

/// Resolved scalar `GrCaps` / `GrShaderCaps` / `GrD3DCaps` fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct D3dCapsResolvedCore {
    // GrCaps fields
    pub npot_texture_tile_support: bool,
    pub mipmap_support: bool,
    pub aniso_support: bool,
    pub reuse_scratch_textures: bool,
    pub gpu_tracing_support: bool,
    pub oversized_stencil_support: bool,
    pub draw_instanced_support: bool,
    pub native_draw_indirect_support: bool,
    pub semaphore_support: bool,
    pub backend_semaphore_support: bool,
    pub finished_proc_async_callback_support: bool,
    pub cross_context_texture_support: bool,
    pub half_float_vertex_attribute_support: bool,
    pub read_pixels_row_bytes_support: bool,
    pub write_pixels_row_bytes_support: bool,
    pub transfer_pixels_to_row_bytes_support: bool,
    pub transfer_from_buffer_to_texture_support: bool,
    pub transfer_from_surface_to_buffer_support: bool,
    pub transfer_from_buffer_to_buffer_support: bool,
    pub max_render_target_size: i32,
    pub max_preferred_render_target_size: i32,
    pub max_texture_size: i32,
    pub transfer_buffer_row_bytes_alignment: usize,
    pub dynamic_state_array_gp_texture_support: bool,
    pub max_vertex_attributes: i32,
    pub sample_locations_support: bool,
    pub conservative_raster_support: bool,
    pub wireframe_support: bool,
    pub buffer_map_threshold: usize,
    pub map_buffer_flags: u32,
    pub two_sided_stencil_refs_and_masks_must_match: bool,

    // GrD3DCaps fields
    pub max_per_stage_srv: i32,
    pub max_per_stage_uav: i32,
    pub standard_swizzle_layout_support: bool,
    pub resolve_subresource_region_support: bool,

    // GrShaderCaps fields
    pub flat_interpolation_support: bool,
    pub prefer_flat_interpolation: bool,
    pub sample_mask_support: bool,
    pub shader_derivative_support: bool,
    pub explicit_texture_lod_support: bool,
    pub dual_source_blending_support: bool,
    pub integer_support: bool,
    pub nonsquare_matrix_support: bool,
    pub inverse_hyperbolic_support: bool,
    pub vertex_id_support: bool,
    pub infinity_support: bool,
    pub nonconstant_array_index_support: bool,
    pub bit_manipulation_support: bool,
    pub float_is_32_bits: bool,
    pub half_is_32_bits: bool,
    pub max_fragment_samplers: i32,
}

/// Resolves all `GrCaps`, `GrD3DCaps`, and `GrShaderCaps` fields from D3D12 device queries.
pub const fn resolve_caps_core(input: &D3dCapsDeviceInput) -> D3dCapsResolvedCore {
    let (max_per_stage_srv, max_per_stage_uav) =
        if input.resource_binding_tier == D3D12_RESOURCE_BINDING_TIER_1 {
            let uavs = if input.max_feature_level == D3D_FEATURE_LEVEL_11_0 {
                8
            } else {
                64
            };
            (128, uavs)
        } else {
            (2032, 2032)
        };

    let conservative_raster_support =
        input.conservative_rasterization_tier != D3D12_CONSERVATIVE_RASTERIZATION_TIER_NOT_SUPPORTED;
    let resolve_subresource_region_support = input.programmable_sample_positions_tier
        != D3D12_PROGRAMMABLE_SAMPLE_POSITIONS_TIER_NOT_SUPPORTED;
    let max_fragment_samplers = if input.resource_binding_tier == D3D12_RESOURCE_BINDING_TIER_1 {
        16
    } else {
        2032
    };

    D3dCapsResolvedCore {
        npot_texture_tile_support: true,
        mipmap_support: true,
        aniso_support: true,
        reuse_scratch_textures: true,
        gpu_tracing_support: false,
        oversized_stencil_support: true,
        draw_instanced_support: true,
        native_draw_indirect_support: true,
        semaphore_support: true,
        backend_semaphore_support: true,
        finished_proc_async_callback_support: true,
        cross_context_texture_support: false,
        half_float_vertex_attribute_support: false,
        read_pixels_row_bytes_support: true,
        write_pixels_row_bytes_support: true,
        transfer_pixels_to_row_bytes_support: true,
        transfer_from_buffer_to_texture_support: true,
        transfer_from_surface_to_buffer_support: true,
        transfer_from_buffer_to_buffer_support: true,
        max_render_target_size: 16384,
        max_preferred_render_target_size: 16384,
        max_texture_size: 16384,
        transfer_buffer_row_bytes_alignment: D3D12_TEXTURE_DATA_PITCH_ALIGNMENT,
        dynamic_state_array_gp_texture_support: false,
        max_vertex_attributes: 32,
        sample_locations_support: true,
        conservative_raster_support,
        wireframe_support: true,
        buffer_map_threshold: 0,
        map_buffer_flags: GR_MAP_FLAG_CAN_MAP | GR_MAP_FLAG_SUBSET | GR_MAP_FLAG_ASYNC_READ,
        two_sided_stencil_refs_and_masks_must_match: true,

        max_per_stage_srv,
        max_per_stage_uav,
        standard_swizzle_layout_support: input.standard_swizzle_64kb_supported,
        resolve_subresource_region_support,

        flat_interpolation_support: true,
        prefer_flat_interpolation: input.vendor_id != D3D_VENDOR_QUALCOMM,
        sample_mask_support: true,
        shader_derivative_support: true,
        explicit_texture_lod_support: true,
        dual_source_blending_support: true,
        integer_support: true,
        nonsquare_matrix_support: true,
        inverse_hyperbolic_support: false,
        vertex_id_support: true,
        infinity_support: true,
        nonconstant_array_index_support: true,
        bit_manipulation_support: true,
        float_is_32_bits: true,
        half_is_32_bits: input.min_precision_support == D3D12_SHADER_MIN_PRECISION_SUPPORT_NONE,
        max_fragment_samplers,
    }
}

/// Decodes `D3D12_FEATURE_DATA_FORMAT_SUPPORT::Support1` into `GrD3DCaps::FormatInfo` flags.
pub const fn init_format_flags(support1: u32) -> u16 {
    let mut flags = 0u16;
    if (support1 & D3D12_FORMAT_SUPPORT1_SHADER_SAMPLE) != 0 {
        flags |= FORMAT_FLAG_TEXTURABLE;
        // Ganesh assumes that all renderable surfaces are also texturable.
        if (support1 & D3D12_FORMAT_SUPPORT1_RENDER_TARGET) != 0
            && (support1 & D3D12_FORMAT_SUPPORT1_BLENDABLE) != 0
        {
            flags |= FORMAT_FLAG_RENDERABLE;
        }
    }
    if (support1 & D3D12_FORMAT_SUPPORT1_MULTISAMPLE_RENDERTARGET) != 0 {
        flags |= FORMAT_FLAG_MSAA;
    }
    if (support1 & D3D12_FORMAT_SUPPORT1_MULTISAMPLE_RESOLVE) != 0 {
        flags |= FORMAT_FLAG_RESOLVE;
    }
    if (support1 & D3D12_FORMAT_SUPPORT1_TYPED_UNORDERED_ACCESS_VIEW) != 0 {
        flags |= FORMAT_FLAG_UNORDERED_ACCESS;
    }
    flags
}

/// Checks if a `D3D12_FEATURE_DATA_FORMAT_SUPPORT::Support1` mask supports depth-stencil.
pub const fn format_supports_depth_stencil(support1: u32) -> bool {
    (support1 & D3D12_FORMAT_SUPPORT1_DEPTH_STENCIL) != 0
}

/// Selects the preferred stencil format (`GrD3DCaps::initStencilFormat`).
pub const fn select_preferred_stencil_format(d24_s8_supported: bool) -> u32 {
    if d24_s8_supported {
        DXGI_FORMAT_D24_UNORM_S8_UINT
    } else {
        DXGI_FORMAT_D32_FLOAT_S8X24_UINT
    }
}

/// Expands a 5-bit sample-count support mask (bits 0..=4 for sample counts 1, 2, 4, 8, 16)
/// into a sorted list of supported sample counts.
pub fn expand_sample_counts(sample_mask: u8) -> Vec<i32> {
    let mut out = Vec::with_capacity(5);
    for (bit, &count) in PROBED_SAMPLE_COUNTS.iter().enumerate() {
        if (sample_mask & (1u8 << bit)) != 0 {
            out.push(count);
        }
    }
    out
}

/// Resolves `getRenderTargetSampleCount` against a sorted list of supported sample counts.
pub fn resolve_rt_sample_count(requested_count: i32, sample_counts: &[i32]) -> i32 {
    let requested = requested_count.max(1);
    if sample_counts.is_empty() {
        return 0;
    }
    if requested == 1 {
        return 1;
    }
    for &cnt in sample_counts {
        if cnt >= requested {
            return cnt;
        }
    }
    0
}

/// Resolves `maxRenderTargetSampleCount` against a sorted list of supported sample counts.
pub fn max_rt_sample_count(sample_counts: &[i32]) -> i32 {
    sample_counts.last().copied().unwrap_or(0)
}

/// Matches `GrD3DCaps::ColorTypeInfo`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColorTypeInfoEntry {
    pub color_type: GrColorType,
    pub flags: u32,
    pub read_swizzle: u16,
    pub write_swizzle: u16,
}

impl ColorTypeInfoEntry {
    const fn new(
        color_type: GrColorType,
        flags: u32,
        read_swizzle: u16,
        write_swizzle: u16,
    ) -> Self {
        Self {
            color_type,
            flags,
            read_swizzle,
            write_swizzle,
        }
    }
}

/// Static specification of `format_color_type` and texturable `ColorTypeInfoEntry`s for a DXGI format.
pub fn format_static_color_types(format: u32) -> (GrColorType, &'static [ColorTypeInfoEntry]) {
    const UPLOAD_RENDER: u32 = COLOR_TYPE_FLAG_UPLOAD_DATA | COLOR_TYPE_FLAG_RENDERABLE;
    const UPLOAD_ONLY: u32 = COLOR_TYPE_FLAG_UPLOAD_DATA;

    const RGBA8_CTS: &[ColorTypeInfoEntry] = &[
        ColorTypeInfoEntry::new(GrColorType::Rgba8888, UPLOAD_RENDER, SWIZZLE_RGBA, SWIZZLE_RGBA),
        ColorTypeInfoEntry::new(GrColorType::Rgb888x, UPLOAD_ONLY, SWIZZLE_RGB1, SWIZZLE_RGBA),
    ];
    const R8_CTS: &[ColorTypeInfoEntry] = &[
        ColorTypeInfoEntry::new(GrColorType::R8, UPLOAD_RENDER, SWIZZLE_RGBA, SWIZZLE_RGBA),
        ColorTypeInfoEntry::new(GrColorType::Alpha8, UPLOAD_RENDER, SWIZZLE_000R, SWIZZLE_A000),
        ColorTypeInfoEntry::new(GrColorType::Gray8, UPLOAD_ONLY, SWIZZLE_RRR1, SWIZZLE_RGBA),
    ];
    const BGRA8_CTS: &[ColorTypeInfoEntry] = &[
        ColorTypeInfoEntry::new(GrColorType::Bgra8888, UPLOAD_RENDER, SWIZZLE_RGBA, SWIZZLE_RGBA),
        ColorTypeInfoEntry::new(GrColorType::Bgr888x, UPLOAD_ONLY, SWIZZLE_RGB1, SWIZZLE_RGBA),
    ];
    const B5G6R5_CTS: &[ColorTypeInfoEntry] = &[ColorTypeInfoEntry::new(
        GrColorType::Bgr565,
        UPLOAD_RENDER,
        SWIZZLE_RGBA,
        SWIZZLE_RGBA,
    )];
    const RGBA_F16_CTS: &[ColorTypeInfoEntry] = &[
        ColorTypeInfoEntry::new(GrColorType::RgbaF16, UPLOAD_RENDER, SWIZZLE_RGBA, SWIZZLE_RGBA),
        ColorTypeInfoEntry::new(
            GrColorType::RgbaF16Clamped,
            UPLOAD_RENDER,
            SWIZZLE_RGBA,
            SWIZZLE_RGBA,
        ),
        ColorTypeInfoEntry::new(
            GrColorType::RgbF16F16F16x,
            UPLOAD_ONLY,
            SWIZZLE_RGB1,
            SWIZZLE_RGBA,
        ),
    ];
    const R16_FLOAT_CTS: &[ColorTypeInfoEntry] = &[
        ColorTypeInfoEntry::new(GrColorType::AlphaF16, UPLOAD_RENDER, SWIZZLE_000R, SWIZZLE_A000),
        ColorTypeInfoEntry::new(GrColorType::RF16, UPLOAD_RENDER, SWIZZLE_RGBA, SWIZZLE_RGBA),
    ];
    const RG88_CTS: &[ColorTypeInfoEntry] = &[ColorTypeInfoEntry::new(
        GrColorType::Rg88,
        UPLOAD_RENDER,
        SWIZZLE_RGBA,
        SWIZZLE_RGBA,
    )];
    const RGBA1010102_CTS: &[ColorTypeInfoEntry] = &[
        ColorTypeInfoEntry::new(
            GrColorType::Rgba1010102,
            UPLOAD_RENDER,
            SWIZZLE_RGBA,
            SWIZZLE_RGBA,
        ),
        ColorTypeInfoEntry::new(
            GrColorType::Rgb101010x,
            UPLOAD_ONLY,
            SWIZZLE_RGB1,
            SWIZZLE_RGBA,
        ),
    ];
    const BGRA4444_CTS: &[ColorTypeInfoEntry] = &[ColorTypeInfoEntry::new(
        GrColorType::Abgr4444,
        UPLOAD_RENDER,
        SWIZZLE_ARGB,
        SWIZZLE_GBAR,
    )];
    const RGBA8_SRGB_CTS: &[ColorTypeInfoEntry] = &[ColorTypeInfoEntry::new(
        GrColorType::Rgba8888Srgb,
        UPLOAD_RENDER,
        SWIZZLE_RGBA,
        SWIZZLE_RGBA,
    )];
    const R16_UNORM_CTS: &[ColorTypeInfoEntry] = &[
        ColorTypeInfoEntry::new(GrColorType::Alpha16, UPLOAD_RENDER, SWIZZLE_000R, SWIZZLE_A000),
        ColorTypeInfoEntry::new(GrColorType::R16, UPLOAD_RENDER, SWIZZLE_RGBA, SWIZZLE_RGBA),
    ];
    const RG1616_CTS: &[ColorTypeInfoEntry] = &[ColorTypeInfoEntry::new(
        GrColorType::Rg1616,
        UPLOAD_RENDER,
        SWIZZLE_RGBA,
        SWIZZLE_RGBA,
    )];
    const RGBA16161616_CTS: &[ColorTypeInfoEntry] = &[ColorTypeInfoEntry::new(
        GrColorType::Rgba16161616,
        UPLOAD_RENDER,
        SWIZZLE_RGBA,
        SWIZZLE_RGBA,
    )];
    const RG_F16_CTS: &[ColorTypeInfoEntry] = &[ColorTypeInfoEntry::new(
        GrColorType::RgF16,
        UPLOAD_RENDER,
        SWIZZLE_RGBA,
        SWIZZLE_RGBA,
    )];

    match format {
        DXGI_FORMAT_R8G8B8A8_UNORM => (GrColorType::Rgba8888, RGBA8_CTS),
        DXGI_FORMAT_R8_UNORM => (GrColorType::R8, R8_CTS),
        DXGI_FORMAT_B8G8R8A8_UNORM => (GrColorType::Bgra8888, BGRA8_CTS),
        DXGI_FORMAT_B5G6R5_UNORM => (GrColorType::Bgr565, B5G6R5_CTS),
        DXGI_FORMAT_R16G16B16A16_FLOAT => (GrColorType::RgbaF16, RGBA_F16_CTS),
        DXGI_FORMAT_R16_FLOAT => (GrColorType::RF16, R16_FLOAT_CTS),
        DXGI_FORMAT_R8G8_UNORM => (GrColorType::Rg88, RG88_CTS),
        DXGI_FORMAT_R10G10B10A2_UNORM => (GrColorType::Rgba1010102, RGBA1010102_CTS),
        DXGI_FORMAT_B4G4R4A4_UNORM => (GrColorType::Bgra4444, BGRA4444_CTS),
        DXGI_FORMAT_R8G8B8A8_UNORM_SRGB => (GrColorType::Rgba8888Srgb, RGBA8_SRGB_CTS),
        DXGI_FORMAT_R16_UNORM => (GrColorType::R16, R16_UNORM_CTS),
        DXGI_FORMAT_R16G16_UNORM => (GrColorType::Rg1616, RG1616_CTS),
        DXGI_FORMAT_R16G16B16A16_UNORM => (GrColorType::Rgba16161616, RGBA16161616_CTS),
        DXGI_FORMAT_R16G16_FLOAT => (GrColorType::RgF16, RG_F16_CTS),
        DXGI_FORMAT_BC1_UNORM => (GrColorType::Unknown, &[]),
        _ => (GrColorType::Unknown, &[]),
    }
}

/// Priority mapping from `GrColorType` to preferred `DXGI_FORMAT`s (`GrD3DCaps::initFormatTable`).
pub const COLOR_TYPE_PREFERRED_FORMATS: [(GrColorType, u32); 23] = [
    (GrColorType::Alpha8, DXGI_FORMAT_R8_UNORM),
    (GrColorType::Bgr565, DXGI_FORMAT_B5G6R5_UNORM),
    (GrColorType::Abgr4444, DXGI_FORMAT_B4G4R4A4_UNORM),
    (GrColorType::Rgba8888, DXGI_FORMAT_R8G8B8A8_UNORM),
    (GrColorType::Rgba8888Srgb, DXGI_FORMAT_R8G8B8A8_UNORM_SRGB),
    (GrColorType::Rgb888x, DXGI_FORMAT_R8G8B8A8_UNORM),
    (GrColorType::R8, DXGI_FORMAT_R8_UNORM),
    (GrColorType::Rg88, DXGI_FORMAT_R8G8_UNORM),
    (GrColorType::Bgra8888, DXGI_FORMAT_B8G8R8A8_UNORM),
    (GrColorType::Bgr888x, DXGI_FORMAT_B8G8R8A8_UNORM),
    (GrColorType::Rgba1010102, DXGI_FORMAT_R10G10B10A2_UNORM),
    (GrColorType::Rgb101010x, DXGI_FORMAT_R10G10B10A2_UNORM),
    (GrColorType::Gray8, DXGI_FORMAT_R8_UNORM),
    (GrColorType::AlphaF16, DXGI_FORMAT_R16_FLOAT),
    (GrColorType::RF16, DXGI_FORMAT_R16_FLOAT),
    (GrColorType::RgbaF16, DXGI_FORMAT_R16G16B16A16_FLOAT),
    (GrColorType::RgbaF16Clamped, DXGI_FORMAT_R16G16B16A16_FLOAT),
    (GrColorType::RgbF16F16F16x, DXGI_FORMAT_R16G16B16A16_FLOAT),
    (GrColorType::Alpha16, DXGI_FORMAT_R16_UNORM),
    (GrColorType::R16, DXGI_FORMAT_R16_UNORM),
    (GrColorType::Rg1616, DXGI_FORMAT_R16G16_UNORM),
    (GrColorType::Rgba16161616, DXGI_FORMAT_R16G16B16A16_UNORM),
    (GrColorType::RgF16, DXGI_FORMAT_R16G16_FLOAT),
];

/// Testing format/color-type combinations (`GrD3DCaps::getTestingCombinations`).
pub const TESTING_COMBINATIONS: [(GrColorType, u32); 24] = [
    (GrColorType::Alpha8, DXGI_FORMAT_R8_UNORM),
    (GrColorType::Bgr565, DXGI_FORMAT_B5G6R5_UNORM),
    (GrColorType::Abgr4444, DXGI_FORMAT_B4G4R4A4_UNORM),
    (GrColorType::Rgba8888, DXGI_FORMAT_R8G8B8A8_UNORM),
    (GrColorType::Rgba8888Srgb, DXGI_FORMAT_R8G8B8A8_UNORM_SRGB),
    (GrColorType::Rgb888x, DXGI_FORMAT_R8G8B8A8_UNORM),
    (GrColorType::R8, DXGI_FORMAT_R8_UNORM),
    (GrColorType::Rg88, DXGI_FORMAT_R8G8_UNORM),
    (GrColorType::Bgra8888, DXGI_FORMAT_B8G8R8A8_UNORM),
    (GrColorType::Bgr888x, DXGI_FORMAT_B8G8R8A8_UNORM),
    (GrColorType::Rgba1010102, DXGI_FORMAT_R10G10B10A2_UNORM),
    (GrColorType::Rgb101010x, DXGI_FORMAT_R10G10B10A2_UNORM),
    (GrColorType::Gray8, DXGI_FORMAT_R8_UNORM),
    (GrColorType::AlphaF16, DXGI_FORMAT_R16_FLOAT),
    (GrColorType::RF16, DXGI_FORMAT_R16_FLOAT),
    (GrColorType::RgbaF16, DXGI_FORMAT_R16G16B16A16_FLOAT),
    (GrColorType::RgbaF16Clamped, DXGI_FORMAT_R16G16B16A16_FLOAT),
    (GrColorType::RgbF16F16F16x, DXGI_FORMAT_R16G16B16A16_FLOAT),
    (GrColorType::Alpha16, DXGI_FORMAT_R16_UNORM),
    (GrColorType::R16, DXGI_FORMAT_R16_UNORM),
    (GrColorType::Rg1616, DXGI_FORMAT_R16G16_UNORM),
    (GrColorType::Rgba16161616, DXGI_FORMAT_R16G16B16A16_UNORM),
    (GrColorType::RgF16, DXGI_FORMAT_R16G16_FLOAT),
    (GrColorType::Rgba8888, DXGI_FORMAT_BC1_UNORM),
];

/// Per-format resolved table entry mirroring `GrD3DCaps::FormatInfo`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormatTableEntry {
    pub format: u32,
    pub flags: u16,
    pub format_color_type: GrColorType,
    pub sample_counts: Vec<i32>,
    pub color_type_infos: Vec<ColorTypeInfoEntry>,
}

impl FormatTableEntry {
    pub fn invalid() -> Self {
        Self {
            format: DXGI_FORMAT_UNKNOWN,
            flags: 0,
            format_color_type: GrColorType::Unknown,
            sample_counts: Vec::new(),
            color_type_infos: Vec::new(),
        }
    }

    pub fn color_type_flags(&self, ct: GrColorType) -> u32 {
        self.color_type_infos
            .iter()
            .find(|c| c.color_type == ct)
            .map(|c| c.flags)
            .unwrap_or(0)
    }

    pub fn find_color_type(&self, ct: GrColorType) -> Option<&ColorTypeInfoEntry> {
        self.color_type_infos.iter().find(|c| c.color_type == ct)
    }
}

/// Complete, reusable Rust-owned D3D12 capabilities state.
#[derive(Debug, Clone)]
pub struct D3dCapsState {
    pub core: D3dCapsResolvedCore,
    pub preferred_stencil_format: u32,
    pub format_table: [FormatTableEntry; NUM_DXGI_FORMATS],
    pub color_type_to_format: [u32; GR_COLOR_TYPE_CNT],
}

impl D3dCapsState {
    /// Builds the full D3D12 capabilities state from device properties, per-format
    /// `D3D12_FORMAT_SUPPORT1` flags, per-format 5-bit MSAA sample-count masks, and stencil support.
    pub fn new(
        device_input: &D3dCapsDeviceInput,
        format_support1: &[u32; NUM_DXGI_FORMATS],
        sample_count_masks: &[u8; NUM_DXGI_FORMATS],
        d24_s8_supported: bool,
    ) -> Self {
        let core = resolve_caps_core(device_input);
        let preferred_stencil_format = select_preferred_stencil_format(d24_s8_supported);

        let format_table: [FormatTableEntry; NUM_DXGI_FORMATS] = std::array::from_fn(|i| {
            let format = DXGI_FORMATS[i];
            let flags = init_format_flags(format_support1[i]);
            let sample_counts = if (flags & FORMAT_FLAG_RENDERABLE) != 0 {
                expand_sample_counts(sample_count_masks[i])
            } else {
                Vec::new()
            };
            let (format_color_type, static_cts) = format_static_color_types(format);
            let color_type_infos = if (flags & FORMAT_FLAG_TEXTURABLE) != 0 {
                static_cts.to_vec()
            } else {
                Vec::new()
            };
            FormatTableEntry {
                format,
                flags,
                format_color_type,
                sample_counts,
                color_type_infos,
            }
        });

        let mut color_type_to_format = [DXGI_FORMAT_UNKNOWN; GR_COLOR_TYPE_CNT];
        for &(ct, format) in &COLOR_TYPE_PREFERRED_FORMATS {
            if let Some(idx) = dxgi_format_index(format) {
                if format_table[idx].find_color_type(ct).is_some() {
                    color_type_to_format[ct.as_index()] = format;
                }
            }
        }

        Self {
            core,
            preferred_stencil_format,
            format_table,
            color_type_to_format,
        }
    }

    pub fn format_entry(&self, format: u32) -> Option<&FormatTableEntry> {
        dxgi_format_index(format).map(|i| &self.format_table[i])
    }

    pub fn is_format_srgb(&self, format: u32) -> bool {
        dxgi_format_is_srgb(format)
    }

    pub fn is_format_texturable(&self, format: u32) -> bool {
        self.format_entry(format)
            .map(|e| (e.flags & FORMAT_FLAG_TEXTURABLE) != 0)
            .unwrap_or(false)
    }

    pub fn is_format_unordered_accessible(&self, format: u32) -> bool {
        self.format_entry(format)
            .map(|e| (e.flags & FORMAT_FLAG_UNORDERED_ACCESS) != 0)
            .unwrap_or(false)
    }

    pub fn max_render_target_sample_count(&self, format: u32) -> i32 {
        self.format_entry(format)
            .map(|e| max_rt_sample_count(&e.sample_counts))
            .unwrap_or(0)
    }

    pub fn get_render_target_sample_count(&self, requested_count: i32, format: u32) -> i32 {
        self.format_entry(format)
            .map(|e| resolve_rt_sample_count(requested_count, &e.sample_counts))
            .unwrap_or(0)
    }

    pub fn is_format_renderable(&self, format: u32, sample_count: i32) -> bool {
        sample_count <= self.max_render_target_sample_count(format)
    }

    pub fn is_format_as_color_type_renderable(
        &self,
        ct: GrColorType,
        format: u32,
        sample_count: i32,
    ) -> bool {
        if !self.is_format_renderable(format, sample_count) {
            return false;
        }
        self.format_entry(format)
            .map(|e| (e.color_type_flags(ct) & COLOR_TYPE_FLAG_RENDERABLE) != 0)
            .unwrap_or(false)
    }

    pub fn get_format_color_type(&self, format: u32) -> GrColorType {
        self.format_entry(format)
            .map(|e| e.format_color_type)
            .unwrap_or(GrColorType::Unknown)
    }

    pub fn get_format_from_color_type(&self, ct: GrColorType) -> u32 {
        self.color_type_to_format[ct.as_index()]
    }

    pub fn are_color_type_and_format_compatible(&self, ct: GrColorType, format: u32) -> bool {
        self.format_entry(format)
            .map(|e| e.find_color_type(ct).is_some())
            .unwrap_or(false)
    }

    pub fn get_read_swizzle(&self, format: u32, ct: GrColorType) -> Option<u16> {
        self.format_entry(format)?
            .find_color_type(ct)
            .map(|c| c.read_swizzle)
    }

    pub fn get_write_swizzle(&self, format: u32, ct: GrColorType) -> Option<u16> {
        self.format_entry(format)?
            .find_color_type(ct)
            .map(|c| c.write_swizzle)
    }

    pub fn supported_write_pixels_color_type(
        &self,
        surface_color_type: GrColorType,
        surface_format: u32,
    ) -> (GrColorType, usize) {
        let supported = self.are_color_type_and_format_compatible(surface_color_type, surface_format);
        supported_write_pixels_for_format(surface_color_type, surface_format, supported)
    }

    pub fn supported_read_pixels_color_type(
        &self,
        src_color_type: GrColorType,
        src_format: u32,
    ) -> (GrColorType, usize) {
        let supported = self.are_color_type_and_format_compatible(src_color_type, src_format);
        supported_read_pixels_for_format(src_color_type, src_format, supported)
    }

    pub fn backend_format_from_compression_type(&self, compression: TextureCompressionType) -> u32 {
        match compression {
            TextureCompressionType::Bc1Rgba8Unorm => {
                if self.is_format_texturable(DXGI_FORMAT_BC1_UNORM) {
                    DXGI_FORMAT_BC1_UNORM
                } else {
                    DXGI_FORMAT_UNKNOWN
                }
            }
            _ => DXGI_FORMAT_UNKNOWN,
        }
    }
}

// ============================================================================
// Pure stateless copy/read/write/key rules (also callable directly via FFI)
// ============================================================================

/// Matches `GrD3DCaps::canCopyTexture`.
pub const fn can_copy_texture(
    dst_format: u32,
    dst_sample_cnt: i32,
    src_format: u32,
    src_sample_cnt: i32,
) -> bool {
    if (dst_sample_cnt > 1 || src_sample_cnt > 1) && dst_sample_cnt != src_sample_cnt {
        return false;
    }
    src_format == dst_format
}

/// Matches `GrD3DCaps::canCopyAsResolve`.
pub const fn can_copy_as_resolve(
    dst_format: u32,
    dst_sample_cnt: i32,
    src_format: u32,
    src_sample_cnt: i32,
) -> bool {
    if src_sample_cnt <= 1 {
        return false;
    }
    if dst_sample_cnt > 1 {
        return false;
    }
    src_format == dst_format
}

/// Matches `GrD3DCaps::onCanCopySurface`.
#[allow(clippy::too_many_arguments)]
pub const fn can_copy_surface(
    dst_w: i32,
    dst_h: i32,
    src_w: i32,
    src_h: i32,
    src_protected: bool,
    dst_protected: bool,
    dst_format: u32,
    dst_sample_cnt: i32,
    src_format: u32,
    src_sample_cnt: i32,
) -> bool {
    if src_w != dst_w || src_h != dst_h {
        return false;
    }
    if src_protected && !dst_protected {
        return false;
    }
    can_copy_texture(dst_format, dst_sample_cnt, src_format, src_sample_cnt)
        || can_copy_as_resolve(dst_format, dst_sample_cnt, src_format, src_sample_cnt)
}

/// Matches `GrD3DCaps::supportedWritePixelsColorType` given whether `surface_ct` is compatible.
pub const fn supported_write_pixels_for_format(
    surface_color_type: GrColorType,
    dxgi_format: u32,
    is_compatible: bool,
) -> (GrColorType, usize) {
    if !is_compatible {
        return (GrColorType::Unknown, 0);
    }
    let offset_alignment = align_to(
        dxgi_format_bytes_per_block(dxgi_format),
        D3D12_TEXTURE_DATA_PLACEMENT_ALIGNMENT,
    );
    (surface_color_type, offset_alignment)
}

/// Matches `GrD3DCaps::onSupportedReadPixelsColorType` given whether `src_ct` is compatible.
pub const fn supported_read_pixels_for_format(
    src_color_type: GrColorType,
    dxgi_format: u32,
    is_compatible: bool,
) -> (GrColorType, usize) {
    let compression = dxgi_format_compression_type(dxgi_format);
    if !matches!(compression, TextureCompressionType::None) {
        let ct = if compression.is_opaque() {
            GrColorType::Rgb888x
        } else {
            GrColorType::Rgba8888
        };
        return (ct, 0);
    }
    if !is_compatible {
        return (GrColorType::Unknown, 0);
    }
    (src_color_type, D3D12_TEXTURE_DATA_PLACEMENT_ALIGNMENT)
}

/// Matches `GrD3DCaps::surfaceSupportsReadPixels`.
pub const fn surface_supports_read_pixels(
    is_protected: bool,
    is_texture: bool,
    texture_dxgi_format: u32,
    is_render_target: bool,
    rt_num_samples: i32,
) -> SurfaceReadPixelsSupport {
    if is_protected {
        return SurfaceReadPixelsSupport::Unsupported;
    }
    if is_texture {
        if dxgi_format_is_compressed(texture_dxgi_format) {
            return SurfaceReadPixelsSupport::CopyToTexture2D;
        }
        return SurfaceReadPixelsSupport::Supported;
    }
    if is_render_target {
        if rt_num_samples > 1 {
            return SurfaceReadPixelsSupport::CopyToTexture2D;
        }
        return SurfaceReadPixelsSupport::Supported;
    }
    SurfaceReadPixelsSupport::Unsupported
}

/// Matches `GrD3DCaps::onSurfaceSupportsWritePixels`.
pub const fn surface_supports_write_pixels(
    is_render_target: bool,
    rt_num_samples: i32,
    is_texture: bool,
) -> bool {
    if is_render_target {
        return rt_num_samples <= 1 && is_texture;
    }
    true
}

/// Matches `GrD3DCaps::computeFormatKey`.
pub const fn compute_format_key(dxgi_format: u32) -> u64 {
    dxgi_format as u64
}
