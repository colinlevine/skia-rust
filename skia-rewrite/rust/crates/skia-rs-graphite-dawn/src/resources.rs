//! Safe Rust port of `DawnBuffer.cpp`, `DawnTexture.cpp`, `DawnSampler.cpp`,
//! `DawnSharedContext.cpp`, and `DawnResourceProvider.cpp`.

use std::collections::{HashMap, VecDeque};

use skia_rs_graphite_core::texture_format::TextureFormat;
use skia_rs_graphite_core::types::{AccessPattern, BufferType, SampleCount};

use crate::formats::texture_format_to_dawn_format;
use crate::texture_info::DawnTextureInfoData;
use crate::wgpu_constants::{
    pipeline_bindings, wgpu_address_mode, wgpu_buffer_binding_type, wgpu_buffer_map_state,
    wgpu_buffer_usage, wgpu_compare_function, wgpu_filter_mode, wgpu_map_async_status,
    wgpu_map_mode, wgpu_mipmap_filter_mode, wgpu_sampler_binding_type, wgpu_shader_stage,
    wgpu_texture_aspect, wgpu_texture_dimension, wgpu_texture_sample_type, wgpu_texture_usage,
    wgpu_texture_view_dimension,
};
use crate::ycbcr::{
    descriptor_from_immutable_sampler_info, descriptor_is_valid, descriptor_uses_external_format,
    ImmutableSamplerInfoData, YcbcrVkDescriptor,
};

/// No-op fragment shader WGSL used by `DawnSharedContext::CreateNoopFragment`.
pub const NOOP_FRAGMENT_WGSL: &str = "@fragment\nfn main() {}\n";

// ============================================================================
// DawnBuffer (`DawnBuffer.cpp`)
// ============================================================================

/// Descriptor & behavioral flags planned for `DawnBuffer::Make`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct DawnBufferCreatePlan {
    pub valid: u8,
    pub usage: u64,
    pub size: usize,
    pub mapped_at_creation: u8,
    pub reusable_requires_purgeable: u8,
    pub requires_prepare_for_return_to_cache: u8,
}

/// Exact port of `DawnBuffer::Make` buffer usage & flags computation.
pub const fn plan_buffer_create(
    size: usize,
    buffer_type: i32,
    access_pattern: u8,
    draw_buffer_can_be_mapped: bool,
) -> DawnBufferCreatePlan {
    if size == 0 {
        return DawnBufferCreatePlan {
            valid: 0,
            usage: 0,
            size: 0,
            mapped_at_creation: 0,
            reusable_requires_purgeable: 0,
            requires_prepare_for_return_to_cache: 0,
        };
    }

    let mut usage = match buffer_type {
        x if x == BufferType::Vertex as i32 => {
            wgpu_buffer_usage::VERTEX | wgpu_buffer_usage::COPY_DST
        }
        x if x == BufferType::Index as i32 => {
            wgpu_buffer_usage::INDEX | wgpu_buffer_usage::COPY_DST
        }
        x if x == BufferType::XferCpuToGpu as i32 => {
            wgpu_buffer_usage::COPY_SRC | wgpu_buffer_usage::MAP_WRITE
        }
        x if x == BufferType::XferGpuToCpu as i32 => {
            wgpu_buffer_usage::COPY_DST | wgpu_buffer_usage::MAP_READ
        }
        x if x == BufferType::Uniform as i32 => {
            wgpu_buffer_usage::UNIFORM | wgpu_buffer_usage::COPY_DST
        }
        x if x == BufferType::Storage as i32 => {
            wgpu_buffer_usage::STORAGE | wgpu_buffer_usage::COPY_DST | wgpu_buffer_usage::COPY_SRC
        }
        x if x == BufferType::Query as i32 => {
            wgpu_buffer_usage::QUERY_RESOLVE | wgpu_buffer_usage::COPY_SRC
        }
        x if x == BufferType::Indirect as i32 => {
            wgpu_buffer_usage::INDIRECT | wgpu_buffer_usage::STORAGE | wgpu_buffer_usage::COPY_DST
        }
        x if x == BufferType::VertexStorage as i32 => {
            wgpu_buffer_usage::VERTEX | wgpu_buffer_usage::STORAGE
        }
        x if x == BufferType::IndexStorage as i32 => {
            wgpu_buffer_usage::INDEX | wgpu_buffer_usage::STORAGE
        }
        _ => wgpu_buffer_usage::NONE,
    };

    if draw_buffer_can_be_mapped
        && access_pattern == (AccessPattern::HostVisible as u8)
        && buffer_type != (BufferType::XferGpuToCpu as i32)
    {
        if buffer_type == (BufferType::Query as i32) {
            usage |= wgpu_buffer_usage::MAP_READ;
        } else {
            usage |= wgpu_buffer_usage::MAP_WRITE;
            usage &= !wgpu_buffer_usage::COPY_DST;
        }
    }

    if access_pattern == (AccessPattern::GpuOnlyCopySrc as u8) {
        usage |= wgpu_buffer_usage::COPY_SRC;
    }

    let is_map_write = (usage & wgpu_buffer_usage::MAP_WRITE) != 0;

    DawnBufferCreatePlan {
        valid: 1,
        usage,
        size,
        mapped_at_creation: is_map_write as u8,
        reusable_requires_purgeable: is_map_write as u8,
        requires_prepare_for_return_to_cache: is_map_write as u8,
    }
}

/// Exact port of `is_map_succeeded` in `DawnBuffer.cpp`.
#[inline]
pub const fn is_buffer_map_succeeded(status: u32) -> bool {
    status == wgpu_map_async_status::SUCCESS
}

/// Exact port of `log_map_error` status string mapping in `DawnBuffer.cpp`.
#[inline]
pub const fn buffer_map_error_status_name(status: u32) -> Option<&'static str> {
    match status {
        wgpu_map_async_status::CALLBACK_CANCELLED => Some("CallbackCancelled"),
        wgpu_map_async_status::ERROR => Some("Error"),
        wgpu_map_async_status::ABORTED => Some("Aborted"),
        wgpu_map_async_status::SUCCESS => None,
        _ => Some("Error"),
    }
}

/// Exact port of `DawnBuffer::isUnmappable()`.
#[inline]
pub const fn is_buffer_unmappable(map_state: u32) -> bool {
    map_state != wgpu_buffer_map_state::UNMAPPED
}

/// Determines `wgpu::MapMode` for `DawnBuffer::onAsyncMap`.
#[inline]
pub const fn buffer_async_map_mode(usage: u64) -> u64 {
    if (usage & wgpu_buffer_usage::MAP_WRITE) != 0 {
        wgpu_map_mode::WRITE
    } else {
        wgpu_map_mode::READ
    }
}

// ============================================================================
// DawnTexture (`DawnTexture.cpp`)
// ============================================================================

/// Exact port of `SkMipmap::ComputeLevelCount(w, h) + 1` used in `DawnTexture::MakeDawnTexture`.
#[inline]
pub const fn compute_mip_level_count(width: i32, height: i32) -> u32 {
    if width < 1 || height < 1 {
        return 1;
    }
    let largest = if width > height { width } else { height };
    if largest < 2 {
        return 1;
    }
    let leading_zeros = (largest as u32).leading_zeros();
    32 - leading_zeros
}

/// Descriptor plan produced by `plan_texture_create`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct DawnTextureCreatePlan {
    pub valid: u8,
    pub too_large: u8,
    pub usage: u64,
    pub dimension: u32,
    pub width: u32,
    pub height: u32,
    pub depth_or_array_layers: u32,
    pub format: u32,
    pub mip_level_count: u32,
    pub sample_count: u32,
}

/// Exact port of `DawnTexture::MakeDawnTexture` validation & descriptor building.
#[allow(clippy::too_many_arguments)]
pub fn plan_texture_create(
    width: i32,
    height: i32,
    max_texture_size: i32,
    info: &DawnTextureInfoData,
    is_texturable: bool,
    is_readable: bool,
    is_renderable: bool,
    is_storage: bool,
) -> DawnTextureCreatePlan {
    if width > max_texture_size || height > max_texture_size {
        return DawnTextureCreatePlan {
            valid: 0,
            too_large: 1,
            ..Default::default()
        };
    }

    if (info.usage & wgpu_texture_usage::TEXTURE_BINDING) != 0 && !is_texturable && !is_readable {
        return DawnTextureCreatePlan::default();
    }
    if (info.usage & wgpu_texture_usage::RENDER_ATTACHMENT) != 0 && !is_renderable {
        return DawnTextureCreatePlan::default();
    }
    if (info.usage & wgpu_texture_usage::STORAGE_BINDING) != 0 && !is_storage {
        return DawnTextureCreatePlan::default();
    }

    if descriptor_is_valid(&info.ycbcr)
        && info.ycbcr.vk_format == 0
        && info.ycbcr.external_format == 0
    {
        return DawnTextureCreatePlan::default();
    }

    let mip_level_count = if info.mipmapped != 0 {
        compute_mip_level_count(width, height)
    } else {
        1
    };

    DawnTextureCreatePlan {
        valid: 1,
        too_large: 0,
        usage: info.usage,
        dimension: wgpu_texture_dimension::E2D,
        width: width as u32,
        height: height as u32,
        depth_or_array_layers: 1,
        format: info.format,
        mip_level_count,
        sample_count: info.sample_count as u32,
    }
}

/// Exact port of `has_transient_usage` in `DawnTexture.cpp`.
#[inline]
pub const fn has_transient_usage(usage: u64) -> bool {
    (usage & wgpu_texture_usage::TRANSIENT_ATTACHMENT) != 0
}

/// Texture view creation plan matching `DawnTexture::CreateTextureViews`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct DawnTextureViewsPlan {
    pub is_all_aspect: u8,
    pub needs_separate_render_view: u8,
    pub attach_ycbcr: u8,
    pub view_format: u32,
    pub dimension: u32,
    pub aspect: u32,
    pub base_array_layer: u32,
    pub array_layer_count: u32,
    pub render_base_mip_level: u32,
    pub render_mip_level_count: u32,
}

/// Exact port of `DawnTexture::CreateTextureViews` descriptor calculation.
pub fn plan_texture_views(info: &DawnTextureInfoData) -> DawnTextureViewsPlan {
    if info.aspect == wgpu_texture_aspect::ALL {
        let attach_ycbcr = descriptor_is_valid(&info.ycbcr);
        let separate_render = info.mipmapped != 0;
        DawnTextureViewsPlan {
            is_all_aspect: 1,
            needs_separate_render_view: separate_render as u8,
            attach_ycbcr: attach_ycbcr as u8,
            view_format: 0, // Undefined -> inherit texture format
            dimension: wgpu_texture_view_dimension::E2D,
            aspect: wgpu_texture_aspect::ALL,
            base_array_layer: info.slice,
            array_layer_count: 1,
            render_base_mip_level: 0,
            render_mip_level_count: 1,
        }
    } else {
        DawnTextureViewsPlan {
            is_all_aspect: 0,
            needs_separate_render_view: 0,
            attach_ycbcr: 0,
            view_format: info.view_format,
            dimension: wgpu_texture_view_dimension::E2D,
            aspect: info.aspect,
            base_array_layer: info.slice,
            array_layer_count: 1,
            render_base_mip_level: 0,
            render_mip_level_count: 0,
        }
    }
}

/// Formats texture view labels identically to `DawnTexture::setBackendLabel`.
pub fn format_texture_view_labels(label: &str, same_view: bool) -> (String, String) {
    if same_view {
        (format!("{label}__TextureView"), String::new())
    } else {
        (
            format!("{label}__SampleTextureView"),
            format!("{label}__RenderTextureView"),
        )
    }
}

/// Exact port of `DawnResourceProvider::findOrCreateDiscardableMSAALoadTexture` info derivation.
pub fn derive_discardable_msaa_load_texture_info(
    msaa_info: &DawnTextureInfoData,
) -> DawnTextureInfoData {
    let mut info = *msaa_info;
    info.sample_count = SampleCount::K1 as u8;
    info.usage |= wgpu_texture_usage::TEXTURE_BINDING;
    info.usage &= !wgpu_texture_usage::TRANSIENT_ATTACHMENT;
    info
}

// ============================================================================
// DawnSampler (`DawnSampler.cpp`)
// ============================================================================

/// Descriptor plan for `DawnSampler::Make`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct DawnSamplerCreatePlan {
    pub address_mode_u: u32,
    pub address_mode_v: u32,
    pub mag_filter: u32,
    pub min_filter: u32,
    pub mipmap_filter: u32,
    pub lod_min_clamp: f32,
    pub lod_max_clamp: f32,
    pub max_anisotropy: u16,
    pub compare: u32,
    pub has_ycbcr: u8,
    pub ycbcr: YcbcrVkDescriptor,
}

#[inline]
const fn tile_mode_to_dawn_address_mode(tm: u32) -> u32 {
    match tm {
        0 => wgpu_address_mode::CLAMP_TO_EDGE, // SkTileMode::kClamp
        1 => wgpu_address_mode::REPEAT,        // SkTileMode::kRepeat
        2 => wgpu_address_mode::MIRROR_REPEAT, // SkTileMode::kMirror
        _ => wgpu_address_mode::UNDEFINED,     // SkTileMode::kDecal (unsupported)
    }
}

#[inline]
const fn filter_mode_to_dawn(mode: u32) -> u32 {
    match mode {
        0 => wgpu_filter_mode::NEAREST,
        _ => wgpu_filter_mode::LINEAR,
    }
}

#[inline]
const fn mipmap_mode_to_dawn(mode: u32) -> u32 {
    match mode {
        0 | 1 => wgpu_mipmap_filter_mode::NEAREST, // kNone | kNearest
        _ => wgpu_mipmap_filter_mode::LINEAR,      // kLinear
    }
}

/// Exact port of `DawnSampler::Make` descriptor computation and backend label generation.
pub fn plan_sampler_create(
    tile_mode_x: u32,
    tile_mode_y: u32,
    filter_mode: u32,
    mipmap_mode: u32,
    is_immutable: bool,
    immutable_info: ImmutableSamplerInfoData,
    set_backend_labels: bool,
) -> (DawnSamplerCreatePlan, String) {
    let mag_filter = filter_mode_to_dawn(filter_mode);
    let lod_max_clamp = if mipmap_mode == 0 { 0.0f32 } else { f32::MAX };
    let ycbcr = if is_immutable {
        descriptor_from_immutable_sampler_info(immutable_info)
    } else {
        YcbcrVkDescriptor::default()
    };

    let plan = DawnSamplerCreatePlan {
        address_mode_u: tile_mode_to_dawn_address_mode(tile_mode_x),
        address_mode_v: tile_mode_to_dawn_address_mode(tile_mode_y),
        mag_filter,
        min_filter: mag_filter,
        mipmap_filter: mipmap_mode_to_dawn(mipmap_mode),
        lod_min_clamp: 0.0,
        lod_max_clamp,
        max_anisotropy: 1,
        compare: wgpu_compare_function::UNDEFINED,
        has_ycbcr: is_immutable as u8,
        ycbcr,
    };

    let label = if set_backend_labels {
        const TILE_LABELS: [&str; 4] = ["Clamp", "Repeat", "Mirror", "Decal"];
        const FILTER_LABELS: [&str; 2] = ["Nearest", "Linear"];
        const MIP_LABELS: [&str; 3] = ["MipNone", "MipNearest", "MipLinear"];
        const CHROMA_FILTER_LABELS: [&str; 3] = ["WGPU_Undefined", "WGPU_Nearest", "WGPU_Linear"];

        let mut s = String::new();
        s.push('X');
        s.push_str(TILE_LABELS.get(tile_mode_x as usize).copied().unwrap_or("Clamp"));
        s.push('Y');
        s.push_str(TILE_LABELS.get(tile_mode_y as usize).copied().unwrap_or("Clamp"));
        s.push_str(
            FILTER_LABELS
                .get(filter_mode as usize)
                .copied()
                .unwrap_or("Nearest"),
        );
        s.push_str(
            MIP_LABELS
                .get(mipmap_mode as usize)
                .copied()
                .unwrap_or("MipNone"),
        );

        if descriptor_is_valid(&ycbcr) {
            s.push_str("YCbCr");
            if descriptor_uses_external_format(&ycbcr) {
                s.push_str("ExternalFormat");
                s.push_str(&ycbcr.external_format.to_string());
            } else {
                s.push_str("KnownFormat");
                s.push_str(&ycbcr.vk_format.to_string());
            }
            s.push_str("Model");
            s.push_str(&ycbcr.vk_ycbcr_model.to_string());
            s.push_str("Range");
            s.push_str(&ycbcr.vk_ycbcr_range.to_string());
            s.push_str("ComponentSwizzleRGBA");
            s.push_str(&ycbcr.vk_component_swizzle_red.to_string());
            s.push_str(&ycbcr.vk_component_swizzle_green.to_string());
            s.push_str(&ycbcr.vk_component_swizzle_blue.to_string());
            s.push_str(&ycbcr.vk_component_swizzle_alpha.to_string());
            s.push_str("ChromaOffsetX");
            s.push_str(&ycbcr.vk_x_chroma_offset.to_string());
            s.push('Y');
            s.push_str(&ycbcr.vk_y_chroma_offset.to_string());
            s.push_str("ChromaFilter");
            s.push_str(
                CHROMA_FILTER_LABELS
                    .get(ycbcr.vk_chroma_filter as usize)
                    .copied()
                    .unwrap_or("WGPU_Undefined"),
            );
            s.push_str("ForceExplicitReconstruct");
            s.push_str(&ycbcr.force_explicit_reconstruction.to_string());
        }
        s
    } else {
        String::new()
    };

    (plan, label)
}

// ============================================================================
// DawnSharedContext (`DawnSharedContext.cpp`)
// ============================================================================

/// BindGroupLayoutEntry plan for the 3 uniform/storage slots in `DawnSharedContext`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct DawnUniformBglEntryPlan {
    pub binding: u32,
    pub visibility: u64,
    pub is_buffer: u8,
    pub buffer_type: u32,
    pub has_dynamic_offset: u8,
    pub min_binding_size: u64,
    pub texture_sample_type: u32,
    pub texture_view_dimension: u32,
    pub texture_multisampled: u8,
}

/// Full plan for `DawnSharedContext::createUniformBuffersBindGroupLayout`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct DawnUniformBglPlan {
    pub entries: [DawnUniformBglEntryPlan; 3],
    pub visibilities: [u64; 4],
}

/// Exact port of `DawnSharedContext::createUniformBuffersBindGroupLayout`.
pub const fn plan_uniform_buffers_bind_group_layouts(
    storage_buffer_support: bool,
) -> DawnUniformBglPlan {
    let e0 = DawnUniformBglEntryPlan {
        binding: pipeline_bindings::INTRINSIC_UNIFORM_BUFFER_INDEX,
        visibility: wgpu_shader_stage::VERTEX | wgpu_shader_stage::FRAGMENT,
        is_buffer: 1,
        buffer_type: wgpu_buffer_binding_type::UNIFORM,
        has_dynamic_offset: 1,
        min_binding_size: 0,
        texture_sample_type: 0,
        texture_view_dimension: 0,
        texture_multisampled: 0,
    };

    let e1 = DawnUniformBglEntryPlan {
        binding: pipeline_bindings::COMBINED_UNIFORM_INDEX,
        visibility: wgpu_shader_stage::VERTEX | wgpu_shader_stage::FRAGMENT,
        is_buffer: 1,
        buffer_type: if storage_buffer_support {
            wgpu_buffer_binding_type::READ_ONLY_STORAGE
        } else {
            wgpu_buffer_binding_type::UNIFORM
        },
        has_dynamic_offset: 1,
        min_binding_size: 0,
        texture_sample_type: 0,
        texture_view_dimension: 0,
        texture_multisampled: 0,
    };

    let e2 = if storage_buffer_support {
        DawnUniformBglEntryPlan {
            binding: pipeline_bindings::STORAGE_BUFFER_INDEX,
            visibility: wgpu_shader_stage::NONE,
            is_buffer: 1,
            buffer_type: wgpu_buffer_binding_type::READ_ONLY_STORAGE,
            has_dynamic_offset: 1,
            min_binding_size: 0,
            texture_sample_type: 0,
            texture_view_dimension: 0,
            texture_multisampled: 0,
        }
    } else {
        DawnUniformBglEntryPlan {
            binding: pipeline_bindings::STORAGE_BUFFER_INDEX,
            visibility: wgpu_shader_stage::NONE,
            is_buffer: 0,
            buffer_type: 0,
            has_dynamic_offset: 0,
            min_binding_size: 0,
            texture_sample_type: wgpu_texture_sample_type::UNFILTERABLE_FLOAT,
            texture_view_dimension: wgpu_texture_view_dimension::E2D,
            texture_multisampled: 0,
        }
    };

    DawnUniformBglPlan {
        entries: [e0, e1, e2],
        visibilities: [
            wgpu_shader_stage::NONE,
            wgpu_shader_stage::VERTEX,
            wgpu_shader_stage::FRAGMENT,
            wgpu_shader_stage::VERTEX | wgpu_shader_stage::FRAGMENT,
        ],
    }
}

/// Exact port of `DawnSharedContext::createSingleTextureSamplerBindGroupLayout`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct DawnSingleTextureSamplerBglPlan {
    pub sampler_binding: u32,
    pub sampler_visibility: u64,
    pub sampler_type: u32,
    pub texture_binding: u32,
    pub texture_visibility: u64,
    pub texture_sample_type: u32,
    pub texture_view_dimension: u32,
    pub texture_multisampled: u8,
}

pub const fn plan_single_texture_sampler_bind_group_layout() -> DawnSingleTextureSamplerBglPlan {
    DawnSingleTextureSamplerBglPlan {
        sampler_binding: 0,
        sampler_visibility: wgpu_shader_stage::FRAGMENT,
        sampler_type: wgpu_sampler_binding_type::FILTERING,
        texture_binding: 1,
        texture_visibility: wgpu_shader_stage::FRAGMENT,
        texture_sample_type: wgpu_texture_sample_type::FLOAT,
        texture_view_dimension: wgpu_texture_view_dimension::E2D,
        texture_multisampled: 0,
    }
}

// ============================================================================
// DawnResourceProvider (`DawnResourceProvider.cpp`)
// ============================================================================

/// Aligns a uniform/storage binding size to `kBufferBindingSizeAlignment` (16 bytes).
#[inline]
pub const fn align_buffer_binding_size(size: u32) -> u32 {
    let align = pipeline_bindings::BUFFER_BINDING_SIZE_ALIGNMENT;
    (size + (align - 1)) & !(align - 1)
}

/// Aligns `size` up to `alignment` (power-of-two or arbitrary positive alignment, matching `SkAlignTo`).
#[inline]
pub const fn align_to(size: usize, alignment: usize) -> usize {
    if alignment <= 1 {
        return size;
    }
    size.div_ceil(alignment) * alignment
}

/// Null buffer descriptor parameters (`DawnResourceProvider::getOrCreateNullBuffer`).
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct DawnNullBufferPlan {
    pub usage: u64,
    pub size: u64,
    pub mapped_at_creation: u8,
}

pub const fn plan_null_buffer() -> DawnNullBufferPlan {
    DawnNullBufferPlan {
        usage: wgpu_buffer_usage::COPY_DST
            | wgpu_buffer_usage::UNIFORM
            | wgpu_buffer_usage::STORAGE,
        size: pipeline_bindings::BUFFER_BINDING_SIZE_ALIGNMENT as u64,
        mapped_at_creation: 0,
    }
}

/// Null texture descriptor parameters (`DawnResourceProvider::getOrCreateNullTextureView`).
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct DawnNullTexturePlan {
    pub usage: u64,
    pub dimension: u32,
    pub width: u32,
    pub height: u32,
    pub depth_or_array_layers: u32,
    pub format: u32,
    pub mip_level_count: u32,
    pub sample_count: u32,
}

pub const fn plan_null_texture() -> DawnNullTexturePlan {
    DawnNullTexturePlan {
        usage: wgpu_texture_usage::TEXTURE_BINDING,
        dimension: wgpu_texture_dimension::E2D,
        width: 1,
        height: 1,
        depth_or_array_layers: 1,
        // Matches StorageContext::kTextureFormat == TextureFormat::kRGBA32F
        format: texture_format_to_dawn_format(TextureFormat::RGBA32F),
        mip_level_count: 1,
        sample_count: 1,
    }
}

/// Generates the WGSL source and fragment entry point name for `BlitWithDrawEncoder`.
pub fn generate_blit_with_draw_wgsl(src_sample_count: u8) -> (String, &'static str) {
    let wgsl = format!(
        "struct VertexOutput {{\
            @builtin(position) position: vec4f,\
            @location(1) @interpolate(flat, either) srcOffset: vec2i,\
        }};\
        var<private> fullscreenTriPositions : array<vec2<f32>, 3> = array<vec2<f32>, 3>(\
            vec2(-1.0, -1.0), vec2(-1.0, 3.0), vec2(3.0, -1.0));\
        @vertex \
        fn VS(@builtin(vertex_index) vertexIndex : u32,\
              @builtin(instance_index) instanceIndex : u32)\
              -> VertexOutput {{\
            var out: VertexOutput;\
            out.position = vec4(fullscreenTriPositions[vertexIndex], 1.0, 1.0);\
            var srcOffset = vec2u(\
                bitcast<u32>(instanceIndex & 0xffff),\
                bitcast<u32>(instanceIndex >> 16)\
            );\
            let hasSignBit = (srcOffset & vec2u(0x8000)) != vec2u(0u);\
            srcOffset = select(srcOffset, srcOffset | vec2u(0xffff0000), hasSignBit);\
            out.srcOffset = bitcast<vec2i>(srcOffset);\
            return out;\
        }}\
        fn getSamplingCoords(input: VertexOutput) -> vec2i {{\
            var coords : vec2<i32> = vec2<i32>(i32(input.position.x), i32(input.position.y));\
            return coords - input.srcOffset;\
        }}\
        @group(0) @binding(0) var colorMap: texture_2d<f32>;\
        @fragment \
        fn SampleFS(input: VertexOutput) -> @location(0) vec4<f32> {{\
            let coords = getSamplingCoords(input);\
            return textureLoad(colorMap, coords, 0);\
        }}\
        @group(0) @binding(1) var msColorMap: texture_multisampled_2d<f32>;\
        @fragment\n\
        fn SampleMSAAFS(input: VertexOutput) -> @location(0) vec4<f32> {{\
            let coords = getSamplingCoords(input);\
            const sampleCount = {};\
            var sum = vec4f(0.0);\
            for (var i: u32 = 0; i < sampleCount; i = i + 1) {{\
                sum += textureLoad(msColorMap, coords, i);\
            }}\
            return sum * (1.0 / f32(sampleCount));\
        }}",
        src_sample_count as u32
    );
    let fs_entry = if src_sample_count > (SampleCount::K1 as u8) {
        "SampleMSAAFS"
    } else {
        "SampleFS"
    };
    (wgsl, fs_entry)
}

/// Parameters for `BlitWithDrawEncoder::EncodeBlit`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct DawnBlitEncodePlan {
    pub binding: u32,
    pub scissor_x: u32,
    pub scissor_y: u32,
    pub scissor_w: u32,
    pub scissor_h: u32,
    pub viewport_x: f32,
    pub viewport_y: f32,
    pub viewport_w: f32,
    pub viewport_h: f32,
    pub vertex_count: u32,
    pub instance_count: u32,
    pub first_vertex: u32,
    pub first_instance: u32,
}

/// Exact port of `BlitWithDrawEncoder::EncodeBlit` coordinate & baseInstance packing.
pub const fn plan_blit_encode(
    src_is_msaa: bool,
    src_offset_x: i32,
    src_offset_y: i32,
    dst_left: i32,
    dst_top: i32,
    dst_right: i32,
    dst_bottom: i32,
) -> DawnBlitEncodePlan {
    let dst_w = dst_right - dst_left;
    let dst_h = dst_bottom - dst_top;
    let delta_x = dst_left - src_offset_x;
    let delta_y = dst_top - src_offset_y;
    let base_instance = (delta_x & 0xffff) | (delta_y.wrapping_shl(16));

    DawnBlitEncodePlan {
        binding: if src_is_msaa { 1 } else { 0 },
        scissor_x: dst_left as u32,
        scissor_y: dst_top as u32,
        scissor_w: dst_w as u32,
        scissor_h: dst_h as u32,
        viewport_x: dst_left as f32,
        viewport_y: dst_top as f32,
        viewport_w: dst_w as f32,
        viewport_h: dst_h as f32,
        vertex_count: 3,
        instance_count: 1,
        first_vertex: 0,
        first_instance: base_instance as u32,
    }
}

// ============================================================================
// IntrinsicConstantsTracker (`DawnResourceProvider::IntrinsicConstantsManager`)
// ============================================================================

/// Action returned when looking up / inserting intrinsic uniform data.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct IntrinsicLookupResult {
    /// 0 = Hit (reuse existing slot), 1 = WriteExisting (write into current buffer),
    /// 2 = NeedNewBuffer (caller must allocate a new buffer of `new_buffer_size` and commit).
    pub action: u8,
    pub buffer_id: u64,
    pub offset: u32,
    pub size: u32,
    pub new_buffer_size: usize,
    pub stride: u32,
}

struct IntrinsicBufferEntry {
    id: u64,
    slots: HashMap<Vec<u8>, u32>,
    last_access_ns: u64,
}

/// Safe Rust LRU state machine for `DawnResourceProvider::IntrinsicConstantsManager`.
///
/// Mirrors the exact capacities (`kNumSlots = 8`, `kMaxNumBuffers = 16`), LRU promotion,
/// pending eviction list, and head-to-tail time-based purging of C++.
pub struct IntrinsicConstantsTracker {
    lru: VecDeque<IntrinsicBufferEntry>,
    pending: Vec<u64>,
    current_buffer_id: Option<u64>,
    next_id: u64,
}

impl Default for IntrinsicConstantsTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl IntrinsicConstantsTracker {
    pub const NUM_SLOTS: usize = 8;
    pub const MAX_NUM_BUFFERS: usize = 16;

    pub fn new() -> Self {
        Self {
            lru: VecDeque::new(),
            pending: Vec::new(),
            current_buffer_id: None,
            next_id: 1,
        }
    }

    /// Searches the LRU for `data`. On hit, promotes to head and updates `now_ns`.
    /// On miss, either returns `WriteExisting` (if current buffer has room) or
    /// `NeedNewBuffer` (if caller needs to allocate a GPU buffer first).
    pub fn lookup_or_prepare(
        &mut self,
        data: &[u8],
        uniform_buffer_alignment: usize,
        now_ns: u64,
    ) -> IntrinsicLookupResult {
        // Search LRU from head to tail.
        if let Some(pos) = self.lru.iter().position(|b| b.slots.contains_key(data)) {
            let mut entry = self.lru.remove(pos).unwrap();
            let offset = *entry.slots.get(data).unwrap();
            let buffer_id = entry.id;
            entry.last_access_ns = now_ns;
            self.lru.push_front(entry);
            return IntrinsicLookupResult {
                action: 0, // Hit
                buffer_id,
                offset,
                size: data.len() as u32,
                new_buffer_size: 0,
                stride: 0,
            };
        }

        let stride = align_to(data.len(), uniform_buffer_alignment) as u32;

        // Check if current buffer exists and has room.
        if let Some(cur_id) = self.current_buffer_id {
            if let Some(entry) = self.lru.iter_mut().find(|b| b.id == cur_id) {
                if entry.slots.len() < Self::NUM_SLOTS {
                    let new_offset = (entry.slots.len() as u32) * stride;
                    entry.slots.insert(data.to_vec(), new_offset);
                    entry.last_access_ns = now_ns;
                    return IntrinsicLookupResult {
                        action: 1, // WriteExisting
                        buffer_id: cur_id,
                        offset: new_offset,
                        size: data.len() as u32,
                        new_buffer_size: 0,
                        stride,
                    };
                }
            }
        }

        IntrinsicLookupResult {
            action: 2, // NeedNewBuffer
            buffer_id: 0,
            offset: 0,
            size: data.len() as u32,
            new_buffer_size: (stride as usize) * Self::NUM_SLOTS,
            stride,
        }
    }

    /// Commits a newly allocated GPU buffer as the new current buffer and records `data` at offset 0.
    /// Returns `(new_buffer_id, evicted_to_pending)` where evicted buffers stay in `pending` until
    /// `release_pending()` is called.
    pub fn commit_new_buffer(&mut self, data: &[u8], now_ns: u64) -> u64 {
        let id = self.next_id;
        self.next_id += 1;

        let mut slots = HashMap::with_capacity(Self::NUM_SLOTS);
        slots.insert(data.to_vec(), 0);
        let entry = IntrinsicBufferEntry {
            id,
            slots,
            last_access_ns: now_ns,
        };
        self.lru.push_front(entry);
        self.current_buffer_id = Some(id);

        if self.lru.len() > Self::MAX_NUM_BUFFERS {
            if let Some(tail) = self.lru.pop_back() {
                if self.current_buffer_id == Some(tail.id) {
                    self.current_buffer_id = None;
                }
                self.pending.push(tail.id);
            }
        }

        id
    }

    /// Purges LRU buffers from head to tail until a buffer fails the predicate
    /// (exact port of `purgeBuffersUntilDoneOrFalse` + `purgeResourcesNotUsedSince`).
    pub fn purge_not_used_since(
        &mut self,
        purge_time_ns: u64,
        has_quit_time: bool,
        quit_time_ns: u64,
        now_ns: u64,
    ) -> Vec<u64> {
        let mut purged = Vec::new();
        while let Some(front) = self.lru.front() {
            let within_time = !has_quit_time || now_ns < quit_time_ns;
            let not_current = self.current_buffer_id != Some(front.id);
            let old_enough = front.last_access_ns < purge_time_ns;
            if within_time && not_current && old_enough {
                let removed = self.lru.pop_front().unwrap();
                purged.push(removed.id);
            } else {
                break;
            }
        }
        purged
    }

    /// Drains all buffers previously bumped out of the LRU into the pending list.
    pub fn release_pending(&mut self) -> Vec<u64> {
        std::mem::take(&mut self.pending)
    }

    /// Drains every remaining buffer (used on destruction).
    pub fn clear_all(&mut self) -> Vec<u64> {
        let mut out: Vec<u64> = self.lru.drain(..).map(|e| e.id).collect();
        out.extend(self.pending.drain(..));
        self.current_buffer_id = None;
        out
    }

    pub fn lru_len(&self) -> usize {
        self.lru.len()
    }

    pub fn pending_len(&self) -> usize {
        self.pending.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buffer_create_plans() {
        assert_eq!(plan_buffer_create(0, BufferType::Vertex as i32, 0, true).valid, 0);

        let vtx = plan_buffer_create(
            128,
            BufferType::Vertex as i32,
            AccessPattern::HostVisible as u8,
            true,
        );
        assert_eq!(vtx.valid, 1);
        assert_eq!(
            vtx.usage,
            wgpu_buffer_usage::VERTEX | wgpu_buffer_usage::MAP_WRITE
        );
        assert_eq!(vtx.mapped_at_creation, 1);
        assert_eq!(vtx.reusable_requires_purgeable, 1);

        let qry = plan_buffer_create(
            16,
            BufferType::Query as i32,
            AccessPattern::HostVisible as u8,
            true,
        );
        assert_eq!(
            qry.usage,
            wgpu_buffer_usage::QUERY_RESOLVE
                | wgpu_buffer_usage::COPY_SRC
                | wgpu_buffer_usage::MAP_READ
        );
        assert_eq!(qry.mapped_at_creation, 0);

        let copy_src = plan_buffer_create(
            64,
            BufferType::Uniform as i32,
            AccessPattern::GpuOnlyCopySrc as u8,
            false,
        );
        assert_eq!(
            copy_src.usage,
            wgpu_buffer_usage::UNIFORM | wgpu_buffer_usage::COPY_DST | wgpu_buffer_usage::COPY_SRC
        );
    }

    #[test]
    fn mip_level_count_matches_skmipmap() {
        assert_eq!(compute_mip_level_count(0, 0), 1);
        assert_eq!(compute_mip_level_count(1, 1), 1);
        assert_eq!(compute_mip_level_count(2, 1), 2);
        assert_eq!(compute_mip_level_count(4, 4), 3);
        assert_eq!(compute_mip_level_count(16, 8), 5);
        assert_eq!(compute_mip_level_count(256, 256), 9);
        assert_eq!(compute_mip_level_count(257, 1), 9);
    }

    #[test]
    fn sampler_plan_and_labels() {
        let (plan, label) = plan_sampler_create(
            0,
            1,
            1,
            0,
            false,
            ImmutableSamplerInfoData::default(),
            true,
        );
        assert_eq!(plan.address_mode_u, wgpu_address_mode::CLAMP_TO_EDGE);
        assert_eq!(plan.address_mode_v, wgpu_address_mode::REPEAT);
        assert_eq!(plan.mag_filter, wgpu_filter_mode::LINEAR);
        assert_eq!(plan.mipmap_filter, wgpu_mipmap_filter_mode::NEAREST);
        assert_eq!(plan.lod_max_clamp, 0.0);
        assert_eq!(label, "XClampYRepeatLinearMipNone");
    }

    #[test]
    fn blit_encode_negative_offset_packing() {
        let p = plan_blit_encode(true, 10, 20, 5, 10, 105, 110);
        assert_eq!(p.binding, 1);
        // deltaX = -5 (0xFFFB), deltaY = -10 (0xFFF6) -> 0xFFF6FFFB
        assert_eq!(p.first_instance, 0xFFF6_FFFB);
        assert_eq!(p.scissor_w, 100);
        assert_eq!(p.scissor_h, 100);
    }

    #[test]
    fn intrinsic_constants_tracker_lru_and_eviction() {
        let mut tracker = IntrinsicConstantsTracker::new();
        let data0 = [1u8; 32];
        let r0 = tracker.lookup_or_prepare(&data0, 256, 100);
        assert_eq!(r0.action, 2); // NeedNewBuffer
        assert_eq!(r0.new_buffer_size, 256 * 8);
        let id1 = tracker.commit_new_buffer(&data0, 100);
        assert_eq!(id1, 1);

        // Hit on same data
        let hit = tracker.lookup_or_prepare(&data0, 256, 110);
        assert_eq!(hit.action, 0);
        assert_eq!(hit.buffer_id, id1);
        assert_eq!(hit.offset, 0);

        // Fill remaining 7 slots in buffer 1
        for i in 1..8u8 {
            let d = [i + 10; 32];
            let r = tracker.lookup_or_prepare(&d, 256, 120 + i as u64);
            assert_eq!(r.action, 1);
            assert_eq!(r.buffer_id, id1);
            assert_eq!(r.offset, (i as u32) * 256);
        }

        // 9th distinct entry forces new buffer
        let d8 = [99u8; 32];
        let r8 = tracker.lookup_or_prepare(&d8, 256, 200);
        assert_eq!(r8.action, 2);
        let id2 = tracker.commit_new_buffer(&d8, 200);
        assert_eq!(id2, 2);
        assert_eq!(tracker.lru_len(), 2);

        // Push 16 more buffers to trigger eviction into pending
        for b in 0..16u8 {
            for s in 0..8u8 {
                let mut d = [0u8; 32];
                d[0] = b + 50;
                d[1] = s;
                let res = tracker.lookup_or_prepare(&d, 256, 300 + (b as u64) * 10 + s as u64);
                if res.action == 2 {
                    tracker.commit_new_buffer(&d, 300 + (b as u64) * 10 + s as u64);
                }
            }
        }
        assert_eq!(tracker.lru_len(), IntrinsicConstantsTracker::MAX_NUM_BUFFERS);
        assert!(tracker.pending_len() > 0);
        let released = tracker.release_pending();
        assert!(!released.is_empty());
        assert_eq!(tracker.pending_len(), 0);
    }
}
