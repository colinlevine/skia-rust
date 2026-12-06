//! Safe Rust port of `src/gpu/graphite/dawn/DawnCaps.cpp`.

use skia_rs_gpu_shared::data_utils::TextureCompressionType;
use skia_rs_graphite_core::texture_format::{
    texture_format_compression_type, texture_format_is_depth_or_stencil, TextureFormat,
    TEXTURE_FORMAT_COUNT,
};
use skia_rs_graphite_core::types::{
    texture_usage, BackendApi, Layout, SampleCount, Tiling,
};

use crate::formats::{dawn_texture_format_support, texture_format_to_dawn_format};
use crate::texture_info::{get_view_format, is_valid_view, DawnTextureInfoData};
use crate::wgpu_constants::{
    attachment_size_policy, dawn_feature_bits as feat, dawn_format_flag as flag, gpu_stats_flags,
    load_op, pipeline_bindings, store_op, wgpu_backend_type, wgpu_load_op, wgpu_store_op,
    wgpu_texture_aspect as aspect, wgpu_texture_format as wf, wgpu_texture_usage as wgpu_usage,
};
use crate::ycbcr::{descriptor_is_valid, descriptor_to_immutable_sampler_info};

/// Number of bits used to encode `SampleCount` in pipeline keys (`kNumSampleKeyBits`).
pub const NUM_SAMPLE_KEY_BITS: u32 = 3;

const FORMAT_BITS: u32 = 8;
const RESOLVE_BITS: u32 = 1;

const DEPTH_STENCIL_NUM_SAMPLES_OFFSET: u32 = RESOLVE_BITS;
const DEPTH_STENCIL_FORMAT_OFFSET: u32 = DEPTH_STENCIL_NUM_SAMPLES_OFFSET + NUM_SAMPLE_KEY_BITS;
const COLOR_NUM_SAMPLES_OFFSET: u32 = DEPTH_STENCIL_FORMAT_OFFSET + FORMAT_BITS;
const COLOR_FORMAT_OFFSET: u32 = COLOR_NUM_SAMPLES_OFFSET + NUM_SAMPLE_KEY_BITS;
const ADDITIONAL_FLAG_OFFSET: u32 = COLOR_FORMAT_OFFSET + FORMAT_BITS;

const FORMAT_MASK: u32 = (1u32 << FORMAT_BITS) - 1;
const NUM_SAMPLES_MASK: u32 = (1u32 << NUM_SAMPLE_KEY_BITS) - 1;
const RESOLVE_MASK: u32 = (1u32 << RESOLVE_BITS) - 1;

/// `kDawnGraphicsPipelineKeyData32Count`
pub const GRAPHICS_PIPELINE_KEY_DATA32_COUNT: u16 = 4;

/// Inputs queried from the `wgpu::Device` / `wgpu::Adapter` / `DawnBackendContext` for `DawnCaps`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct DawnDeviceCapsInput {
    pub max_texture_dimension_2d: u32,
    pub min_uniform_buffer_offset_alignment: u32,
    pub min_storage_buffer_offset_alignment: u32,
    pub max_inter_stage_shader_variables: u32,
    pub max_immediate_size: u32,
    pub max_storage_buffer_binding_size: u64,
    pub max_storage_buffers_in_vertex_stage: u32,
    pub max_storage_buffers_in_fragment_stage: u32,
    pub min_texel_copy_buffer_row_alignment: u32,
    pub backend_type: u32,
    pub feature_bits: u32,
    pub has_tick: u8,
    pub has_subgroup_id_wgsl: u8,
}

/// All computed `DawnCaps` and base `Caps` fields produced by `initCaps`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct DawnCapsInitOutput {
    pub max_texture_size: i32,
    pub required_transfer_buffer_alignment: u32,
    pub required_uniform_buffer_alignment: u32,
    pub required_storage_buffer_alignment: u32,
    pub max_varyings: i32,
    pub texture_data_row_bytes_alignment: u32,

    pub supports_half_precision: u8,
    pub backend_api: u32,
    pub uniform_buffer_layout: u8,
    pub storage_buffer_layout: u8,
    pub separate_texture_and_sampler_binding: u8,
    pub use_push_constants_for_intrinsic_constants: u8,
    pub uniforms_set_idx: u32,
    pub texture_sampler_set_idx: u32,
    pub intrinsic_buffer_binding: u32,
    pub combined_uniform_buffer_binding: u32,
    pub storage_buffer_binding: u32,
    pub max_storage_buffer_bytes: i32,

    pub storage_buffer_support: u8,
    pub draw_buffer_can_be_mapped: u8,
    pub compute_support: u8,
    pub clamp_to_border_support: u8,
    pub buffer_maps_are_async: u8,
    pub draw_buffer_can_be_mapped_for_readback: u8,
    pub msaa_render_to_single_sampled_support: u8,

    pub supported_transient_attachment_usage: u64,
    pub has_resolve_texture_load_op: u8,
    pub resolve_texture_load_op: u32,
    pub supports_partial_load_resolve: u8,
    pub supports_render_pass_render_area: u8,
    pub discard_load_op: u32,
    pub discard_store_op: u32,
    pub emulate_load_store_resolve: u8,
    pub attachment_size_policy: u8,
    pub has_attachment_size_policy_override: u8,

    pub supports_command_buffer_timestamps: u8,
    pub supported_gpu_stats: u32,

    pub allow_cpu_sync: u8,
    pub use_async_pipeline_creation: u8,
    pub allow_scoped_error_checks: u8,
    pub full_compressed_upload_size_must_align_to_block_dims: u8,
}

/// ShaderCaps fields computed by `DawnCaps::initShaderCaps`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct DawnShaderCapsOutput {
    pub infinity_support: u8,
    pub dual_source_blending_support: u8,
    pub fb_fetch_support: u8,
    pub subgroup_support: u8,
    pub subgroup_maximal_reconvergence: u8,
}

/// Format support entry (`[supportedUsage, supportedSampleCounts]`) for `fFormatSupport`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct DawnFormatSupportEntry {
    pub supported_usage: u8,
    pub supported_sample_counts: u8,
}

/// Result of `DawnCaps::getTextureUsage`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct DawnTextureUsageResult {
    pub usage: u8,
    pub tiling: u8,
}

/// Result of `DawnCaps::extractGraphicsDescs`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct ExtractedDawnGraphicsDescs {
    pub valid: u8,
    pub render_step_id: u32,
    pub paint_params_id: u32,

    pub color_format: u8,
    pub color_load_op: u8,
    pub color_store_op: u8,
    pub color_sample_count: u8,

    pub has_depth_stencil: u8,
    pub depth_stencil_format: u8,
    pub depth_stencil_load_op: u8,
    pub depth_stencil_store_op: u8,
    pub depth_stencil_sample_count: u8,

    pub has_resolve: u8,
    pub resolve_format: u8,
    pub resolve_load_op: u8,
    pub resolve_store_op: u8,
    pub resolve_sample_count: u8,

    pub sample_count: u8,
    pub write_swizzle_key: u16,
    pub dst_read_strategy: u8,
}

/// Output words of `DawnCaps::buildKeyForTexture`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct DawnTextureResourceKeyWords {
    pub count: u16,
    pub words: [u32; 7],
}

/// Exact port of `DawnCaps::initCaps` (native Dawn path).
pub fn compute_caps_init(input: &DawnDeviceCapsInput) -> DawnCapsInitOutput {
    let has = |bit: u32| (input.feature_bits & bit) != 0;

    let texture_data_row_bytes_alignment = if has(feat::DAWN_TEXEL_COPY_BUFFER_ROW_ALIGNMENT) {
        input.min_texel_copy_buffer_row_alignment
    } else {
        256
    };

    let supports_half_precision = has(feat::SHADER_F16);
    let uniform_buffer_layout = if supports_half_precision {
        Layout::Std140F16 as u8
    } else {
        Layout::Std140 as u8
    };
    let storage_buffer_layout = if supports_half_precision {
        Layout::Std430F16 as u8
    } else {
        Layout::Std430 as u8
    };

    let use_push_constants = input.max_immediate_size >= pipeline_bindings::INTRINSIC_UNIFORM_SIZE;

    let max_storage_buffer_bytes = input
        .max_storage_buffer_binding_size
        .min(pipeline_bindings::DEFAULT_MAX_STORAGE_BUFFER_BYTES)
        as i32;

    let storage_buffer_support = input.backend_type != wgpu_backend_type::OPENGL
        && input.backend_type != wgpu_backend_type::OPENGLES
        && input.backend_type != wgpu_backend_type::VULKAN
        && input.max_storage_buffers_in_vertex_stage >= 4
        && input.max_storage_buffers_in_fragment_stage >= 4;

    let draw_buffer_can_be_mapped = has(feat::BUFFER_MAP_EXTENDED_USAGES);
    let msaa_rtss = has(feat::MSAA_RENDER_TO_SINGLE_SAMPLED);
    let supported_transient_attachment_usage = if has(feat::TRANSIENT_ATTACHMENTS) {
        wgpu_usage::TRANSIENT_ATTACHMENT
    } else {
        wgpu_usage::NONE
    };

    let mut has_resolve_texture_load_op = false;
    let mut resolve_texture_load_op = wgpu_load_op::UNDEFINED;
    let mut supports_partial_load_resolve = false;
    let mut attachment_size_policy = attachment_size_policy::EXACT;
    let mut has_attachment_size_policy_override = false;

    if has(feat::DAWN_LOAD_RESOLVE_TEXTURE) {
        has_resolve_texture_load_op = true;
        resolve_texture_load_op = wgpu_load_op::EXPAND_RESOLVE_TEXTURE;
        supports_partial_load_resolve = has(feat::DAWN_PARTIAL_LOAD_RESOLVE_TEXTURE);
        if supports_partial_load_resolve {
            attachment_size_policy = attachment_size_policy::MSAA_RENDER_AREA;
            has_attachment_size_policy_override = true;
        }
    }

    let supports_render_pass_render_area = has(feat::RENDER_PASS_RENDER_AREA);

    let (discard_load_op, discard_store_op) = if has(feat::DAWN_ALLOW_UNDEFINED_LOAD_STORE_OP) {
        (wgpu_load_op::UNDEFINED, wgpu_store_op::UNDEFINED)
    } else {
        (wgpu_load_op::CLEAR, wgpu_store_op::DISCARD)
    };

    let mut emulate_load_store_resolve = false;
    if !supports_partial_load_resolve && supported_transient_attachment_usage == wgpu_usage::NONE {
        emulate_load_store_resolve = true;
        attachment_size_policy = attachment_size_policy::MSAA_RENDER_AREA;
        has_attachment_size_policy_override = true;
        has_resolve_texture_load_op = false;
        resolve_texture_load_op = wgpu_load_op::UNDEFINED;
    }

    let mut supports_command_buffer_timestamps = false;
    let mut supported_gpu_stats = gpu_stats_flags::NONE;
    if has(feat::TIMESTAMP_QUERY) {
        supports_command_buffer_timestamps = input.backend_type != wgpu_backend_type::METAL;
        supported_gpu_stats |= gpu_stats_flags::ELAPSED_TIME;
    }

    let has_tick = input.has_tick != 0;
    let allow_cpu_sync = has_tick;
    let use_async_pipeline_creation = has_tick;
    let allow_scoped_error_checks = has_tick;

    DawnCapsInitOutput {
        max_texture_size: input.max_texture_dimension_2d as i32,
        required_transfer_buffer_alignment: 4,
        required_uniform_buffer_alignment: input.min_uniform_buffer_offset_alignment,
        required_storage_buffer_alignment: input.min_storage_buffer_offset_alignment,
        max_varyings: input.max_inter_stage_shader_variables as i32,
        texture_data_row_bytes_alignment,

        supports_half_precision: supports_half_precision as u8,
        backend_api: BackendApi::Dawn as u32,
        uniform_buffer_layout,
        storage_buffer_layout,
        separate_texture_and_sampler_binding: 1,
        use_push_constants_for_intrinsic_constants: use_push_constants as u8,
        uniforms_set_idx: pipeline_bindings::UNIFORM_BUFFER_BIND_GROUP_INDEX,
        texture_sampler_set_idx: pipeline_bindings::TEXTURE_BIND_GROUP_INDEX,
        intrinsic_buffer_binding: pipeline_bindings::INTRINSIC_UNIFORM_BUFFER_INDEX,
        combined_uniform_buffer_binding: pipeline_bindings::COMBINED_UNIFORM_INDEX,
        storage_buffer_binding: pipeline_bindings::STORAGE_BUFFER_INDEX,
        max_storage_buffer_bytes,

        storage_buffer_support: storage_buffer_support as u8,
        draw_buffer_can_be_mapped: draw_buffer_can_be_mapped as u8,
        compute_support: 1,
        clamp_to_border_support: 0,
        buffer_maps_are_async: 1,
        draw_buffer_can_be_mapped_for_readback: 0,
        msaa_render_to_single_sampled_support: msaa_rtss as u8,

        supported_transient_attachment_usage,
        has_resolve_texture_load_op: has_resolve_texture_load_op as u8,
        resolve_texture_load_op,
        supports_partial_load_resolve: supports_partial_load_resolve as u8,
        supports_render_pass_render_area: supports_render_pass_render_area as u8,
        discard_load_op,
        discard_store_op,
        emulate_load_store_resolve: emulate_load_store_resolve as u8,
        attachment_size_policy,
        has_attachment_size_policy_override: has_attachment_size_policy_override as u8,

        supports_command_buffer_timestamps: supports_command_buffer_timestamps as u8,
        supported_gpu_stats,

        allow_cpu_sync: allow_cpu_sync as u8,
        use_async_pipeline_creation: use_async_pipeline_creation as u8,
        allow_scoped_error_checks: allow_scoped_error_checks as u8,
        full_compressed_upload_size_must_align_to_block_dims: 1,
    }
}

/// Exact port of `DawnCaps::initShaderCaps`.
pub fn compute_shader_caps(input: &DawnDeviceCapsInput) -> DawnShaderCapsOutput {
    let has = |bit: u32| (input.feature_bits & bit) != 0;

    let dual_source = has(feat::DUAL_SOURCE_BLENDING);
    let fb_fetch = has(feat::FRAMEBUFFER_FETCH);
    let subgroup_support = has(feat::SUBGROUPS) && input.has_subgroup_id_wgsl != 0;
    let subgroup_maximal_reconvergence = subgroup_support
        && (input.backend_type == wgpu_backend_type::D3D12
            || input.backend_type == wgpu_backend_type::METAL);

    DawnShaderCapsOutput {
        infinity_support: 0,
        dual_source_blending_support: dual_source as u8,
        fb_fetch_support: fb_fetch as u8,
        subgroup_support: subgroup_support as u8,
        subgroup_maximal_reconvergence: subgroup_maximal_reconvergence as u8,
    }
}

/// Exact port of `DawnCaps::initFormatTable`.
pub fn compute_format_table(
    feature_bits: u32,
    msaa_render_to_single_sampled_support: bool,
) -> [DawnFormatSupportEntry; TEXTURE_FORMAT_COUNT] {
    let mut table = [DawnFormatSupportEntry::default(); TEXTURE_FORMAT_COUNT];
    for (i, slot) in table.iter_mut().enumerate() {
        let tf = match TextureFormat::from_u8(i as u8) {
            Some(tf) => tf,
            None => continue,
        };
        let wgpu_fmt = texture_format_to_dawn_format(tf);
        let format_caps = dawn_texture_format_support(feature_bits, wgpu_fmt);
        if format_caps == flag::NONE {
            continue;
        }

        let mut supported_usage: u8 = texture_usage::READ;
        let mut supported_sample_counts: u8 = SampleCount::K1 as u8;

        if (format_caps & flag::FILTER) != 0 {
            supported_usage |= texture_usage::SAMPLE;
        }

        if (format_caps & flag::RENDER) != 0 {
            supported_usage |= texture_usage::RENDER;

            let mut msaa_flag = flag::MSAA;
            let is_ds = texture_format_is_depth_or_stencil(tf);
            if !is_ds {
                msaa_flag |= flag::RESOLVE;
            }
            if (format_caps & msaa_flag) == msaa_flag {
                supported_sample_counts |= SampleCount::K4 as u8;
                if msaa_render_to_single_sampled_support && !is_ds {
                    supported_usage |= texture_usage::MSRTSS;
                }
            }
        }

        if (format_caps & flag::READ_ONLY) != 0 && (format_caps & flag::WRITE_ONLY) != 0 {
            supported_usage |= texture_usage::STORAGE;
        }

        if texture_format_compression_type(tf) != TextureCompressionType::None {
            supported_usage |= texture_usage::COPY_DST;
        } else if tf != TextureFormat::External {
            supported_usage |= texture_usage::COPY_SRC | texture_usage::COPY_DST;
        }

        slot.supported_usage = supported_usage;
        slot.supported_sample_counts = supported_sample_counts;
    }
    table
}

/// Exact port of `DawnCaps::getTextureUsage`.
pub fn get_texture_usage(
    info: &DawnTextureInfoData,
    view_tf: TextureFormat,
    msaa_render_to_single_sampled_support: bool,
) -> DawnTextureUsageResult {
    let mut usage: u8 = 0;
    if is_valid_view(info) {
        if (info.usage & wgpu_usage::RENDER_ATTACHMENT) != 0 {
            usage |= texture_usage::RENDER;
            if msaa_render_to_single_sampled_support
                && !texture_format_is_depth_or_stencil(view_tf)
            {
                usage |= texture_usage::MSRTSS;
            }
        }
        if (info.usage & wgpu_usage::TEXTURE_BINDING) != 0 {
            usage |= texture_usage::READ | texture_usage::SAMPLE;
        }
        if (info.usage & wgpu_usage::COPY_SRC) != 0 {
            usage |= texture_usage::COPY_SRC;
        }
        if (info.usage & wgpu_usage::COPY_DST) != 0 {
            usage |= texture_usage::COPY_DST;
        }
        if (info.usage & wgpu_usage::STORAGE_BINDING) != 0 {
            usage |= texture_usage::STORAGE;
        }
    }
    DawnTextureUsageResult {
        usage,
        tiling: Tiling::Optimal as u8,
    }
}

/// Exact port of `DawnCaps::onGetDefaultTextureInfo`.
pub fn get_default_texture_info(
    usage: u8,
    format: TextureFormat,
    sample_count: u8,
    mipmapped: u8,
    discardable: bool,
    supported_transient_attachment_usage: u64,
    emulate_load_store_resolve: bool,
) -> DawnTextureInfoData {
    let dawn_format = texture_format_to_dawn_format(format);
    let mut dawn_usage = wgpu_usage::NONE;

    if (usage & (texture_usage::SAMPLE | texture_usage::READ)) != 0 {
        dawn_usage |= wgpu_usage::TEXTURE_BINDING;
    }
    if (usage & texture_usage::STORAGE) != 0 {
        dawn_usage |= wgpu_usage::STORAGE_BINDING;
    }
    if (usage & texture_usage::COPY_SRC) != 0 {
        dawn_usage |= wgpu_usage::COPY_SRC;
    }
    if (usage & texture_usage::COPY_DST) != 0 {
        dawn_usage |= wgpu_usage::COPY_DST;
    }
    if (usage & texture_usage::RENDER) != 0 {
        dawn_usage |= wgpu_usage::RENDER_ATTACHMENT;
        if supported_transient_attachment_usage != wgpu_usage::NONE && discardable {
            dawn_usage |= supported_transient_attachment_usage;
        }
        if emulate_load_store_resolve && !texture_format_is_depth_or_stencil(format) {
            dawn_usage |= wgpu_usage::TEXTURE_BINDING;
        }
    }

    DawnTextureInfoData {
        sample_count,
        mipmapped,
        format: dawn_format,
        view_format: wf::UNDEFINED,
        usage: dawn_usage,
        aspect: aspect::ALL,
        slice: 0,
        ycbcr: Default::default(),
    }
}

/// Exact port of `DawnCaps::getDepthAttachmentDimensions`.
pub const fn get_depth_attachment_dimensions(
    dawn_format: u32,
    dawn_aspect: u32,
    color_width: i32,
    color_height: i32,
) -> (i32, i32) {
    match dawn_format {
        wf::R8_BG8_BIPLANAR_420_UNORM
        | wf::R10X6_BG10X6_BIPLANAR_420_UNORM
        | wf::R8_BG8_A8_TRIPLANAR_420_UNORM => {
            if dawn_aspect == aspect::PLANE1_ONLY {
                return (color_width * 2, color_height * 2);
            }
        }
        wf::R8_BG8_BIPLANAR_422_UNORM | wf::R10X6_BG10X6_BIPLANAR_422_UNORM => {
            if dawn_aspect == aspect::PLANE1_ONLY {
                return (color_width * 2, color_height);
            }
        }
        wf::R8_BG8_BIPLANAR_444_UNORM | wf::R10X6_BG10X6_BIPLANAR_444_UNORM => {}
        _ => {}
    }
    (color_width, color_height)
}

/// Exact port of `DawnCaps::getRenderPassDescKeyForPipeline`.
#[allow(clippy::too_many_arguments)]
pub const fn get_render_pass_desc_key_for_pipeline(
    color_format: u8,
    color_sample_count: u8,
    depth_stencil_format: u8,
    depth_stencil_sample_count: u8,
    resolve_format: u8,
    resolve_load_op: u8,
    load_op_affects_msaa_pipelines: bool,
    additional_flag: bool,
) -> u32 {
    let color_samples = match SampleCount::from_u8(color_sample_count) {
        Some(sc) => sc.to_key(),
        None => 0,
    };
    let ds_samples = match SampleCount::from_u8(depth_stencil_sample_count) {
        Some(sc) => sc.to_key(),
        None => 0,
    };

    let load_resolve_bit: u32 = if load_op_affects_msaa_pipelines
        && resolve_format != (TextureFormat::Unsupported as u8)
        && resolve_load_op == load_op::LOAD
    {
        1
    } else {
        0
    };

    let additional_bit: u32 = if additional_flag { 1 } else { 0 };

    (additional_bit << ADDITIONAL_FLAG_OFFSET)
        | ((color_format as u32) << COLOR_FORMAT_OFFSET)
        | (color_samples << COLOR_NUM_SAMPLES_OFFSET)
        | ((depth_stencil_format as u32) << DEPTH_STENCIL_FORMAT_OFFSET)
        | (ds_samples << DEPTH_STENCIL_NUM_SAMPLES_OFFSET)
        | load_resolve_bit
}

/// Exact port of `DawnCaps::makeGraphicsPipelineKey` word generation.
#[allow(clippy::too_many_arguments)]
pub const fn make_graphics_pipeline_key_words(
    render_step_id: u32,
    paint_params_id: u32,
    color_format: u8,
    color_sample_count: u8,
    depth_stencil_format: u8,
    depth_stencil_sample_count: u8,
    resolve_format: u8,
    resolve_load_op: u8,
    load_op_affects_msaa_pipelines: bool,
    write_swizzle_key: u16,
) -> [u32; 4] {
    let rp_key = get_render_pass_desc_key_for_pipeline(
        color_format,
        color_sample_count,
        depth_stencil_format,
        depth_stencil_sample_count,
        resolve_format,
        resolve_load_op,
        load_op_affects_msaa_pipelines,
        false,
    );
    [
        render_step_id,
        paint_params_id,
        rp_key,
        write_swizzle_key as u32,
    ]
}

/// Exact port of `DawnCaps::extractGraphicsDescs`.
pub fn extract_graphics_descs(
    raw_key_data: [u32; 4],
    avoid_msaa: bool,
    avoid_depth_mode: bool,
    dst_read_strategy: u8,
) -> ExtractedDawnGraphicsDescs {
    let render_step_id = raw_key_data[0];
    let paint_params_id = raw_key_data[1];
    let rp_desc_bits = raw_key_data[2];

    let color_format = ((rp_desc_bits >> COLOR_FORMAT_OFFSET) & FORMAT_MASK) as u8;
    let color_samples =
        SampleCount::from_key((rp_desc_bits >> COLOR_NUM_SAMPLES_OFFSET) & NUM_SAMPLES_MASK)
            .unwrap_or(SampleCount::K1);

    let ds_format = ((rp_desc_bits >> DEPTH_STENCIL_FORMAT_OFFSET) & FORMAT_MASK) as u8;
    let ds_samples = SampleCount::from_key(
        (rp_desc_bits >> DEPTH_STENCIL_NUM_SAMPLES_OFFSET) & NUM_SAMPLES_MASK,
    )
    .unwrap_or(SampleCount::K1);

    if (color_samples > SampleCount::K1 && avoid_msaa)
        || (ds_format != (TextureFormat::Unsupported as u8) && avoid_depth_mode)
    {
        return ExtractedDawnGraphicsDescs::default();
    }

    let load_from_resolve = (rp_desc_bits & RESOLVE_MASK) != 0;

    let mut out = ExtractedDawnGraphicsDescs {
        valid: 1,
        render_step_id,
        paint_params_id,
        color_format,
        color_load_op: load_op::CLEAR,
        color_store_op: store_op::STORE,
        color_sample_count: color_samples as u8,
        has_depth_stencil: (!avoid_depth_mode) as u8,
        depth_stencil_format: if !avoid_depth_mode {
            ds_format
        } else {
            TextureFormat::Unsupported as u8
        },
        depth_stencil_load_op: load_op::CLEAR,
        depth_stencil_store_op: store_op::DISCARD,
        depth_stencil_sample_count: if !avoid_depth_mode {
            ds_samples as u8
        } else {
            SampleCount::K1 as u8
        },
        has_resolve: 0,
        resolve_format: TextureFormat::Unsupported as u8,
        resolve_load_op: load_op::CLEAR,
        resolve_store_op: store_op::STORE,
        resolve_sample_count: SampleCount::K1 as u8,
        sample_count: color_samples as u8,
        write_swizzle_key: raw_key_data[3] as u16,
        dst_read_strategy,
    };

    if color_samples > SampleCount::K1 {
        out.has_resolve = 1;
        out.resolve_format = color_format;
        out.resolve_load_op = if load_from_resolve {
            load_op::LOAD
        } else {
            load_op::CLEAR
        };
        out.resolve_store_op = store_op::STORE;
        out.resolve_sample_count = SampleCount::K1 as u8;
        out.color_store_op = store_op::DISCARD;
    }

    out
}

/// Exact port of `DawnCaps::buildKeyForTexture`.
pub fn build_key_for_texture(
    width: i32,
    height: i32,
    info: &DawnTextureInfoData,
) -> DawnTextureResourceKeyWords {
    let format_key = get_view_format(info);
    let samples_key = SampleCount::from_u8(info.sample_count)
        .unwrap_or(SampleCount::K1)
        .to_key();
    let is_mipped: u32 = if info.mipmapped != 0 { 1 } else { 0 };

    let mut out = DawnTextureResourceKeyWords {
        count: 4,
        words: [0; 7],
    };
    out.words[0] = width as u32;
    out.words[1] = height as u32;
    out.words[2] = format_key;
    out.words[3] = samples_key | (is_mipped << 3) | ((info.usage as u32) << 4);

    if descriptor_is_valid(&info.ycbcr) {
        let packed = descriptor_to_immutable_sampler_info(&info.ycbcr);
        out.count = 7;
        out.words[4] = packed.non_format_ycbcr_conversion_info;
        out.words[5] = packed.format as u32;
        out.words[6] = (packed.format >> 32) as u32;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ycbcr::YcbcrVkDescriptor;

    #[test]
    fn key_bit_layout_invariants() {
        assert!(2 * (FORMAT_BITS + NUM_SAMPLE_KEY_BITS) + RESOLVE_BITS <= 32);
        assert!(TEXTURE_FORMAT_COUNT < (1 << FORMAT_BITS));
        assert!(ADDITIONAL_FLAG_OFFSET <= 31);
    }

    #[test]
    fn caps_init_emulation_vs_transient_and_partial() {
        let mut input = DawnDeviceCapsInput {
            max_texture_dimension_2d: 8192,
            min_uniform_buffer_offset_alignment: 256,
            min_storage_buffer_offset_alignment: 256,
            max_inter_stage_shader_variables: 16,
            max_immediate_size: 32,
            max_storage_buffer_binding_size: 1024 * 1024,
            max_storage_buffers_in_vertex_stage: 4,
            max_storage_buffers_in_fragment_stage: 4,
            min_texel_copy_buffer_row_alignment: 64,
            backend_type: wgpu_backend_type::D3D12,
            feature_bits: feat::SHADER_F16 | feat::DAWN_LOAD_RESOLVE_TEXTURE | feat::TIMESTAMP_QUERY,
            has_tick: 1,
            has_subgroup_id_wgsl: 1,
        };
        // Without transient attachments or partial load resolve -> emulateLoadStoreResolve = true
        // and ExpandResolveTexture is disabled.
        let out = compute_caps_init(&input);
        assert_eq!(out.emulate_load_store_resolve, 1);
        assert_eq!(out.has_resolve_texture_load_op, 0);
        assert_eq!(out.attachment_size_policy, attachment_size_policy::MSAA_RENDER_AREA);
        assert_eq!(out.storage_buffer_support, 1);
        assert_eq!(out.use_push_constants_for_intrinsic_constants, 1);
        assert_eq!(out.uniform_buffer_layout, Layout::Std140F16 as u8);
        assert_eq!(out.storage_buffer_layout, Layout::Std430F16 as u8);
        assert_eq!(out.supports_command_buffer_timestamps, 1);
        assert_eq!(out.supported_gpu_stats, gpu_stats_flags::ELAPSED_TIME);

        // With transient attachments -> emulation disabled, ExpandResolveTexture kept.
        input.feature_bits |= feat::TRANSIENT_ATTACHMENTS | feat::DAWN_ALLOW_UNDEFINED_LOAD_STORE_OP;
        let out2 = compute_caps_init(&input);
        assert_eq!(out2.emulate_load_store_resolve, 0);
        assert_eq!(out2.has_resolve_texture_load_op, 1);
        assert_eq!(out2.resolve_texture_load_op, wgpu_load_op::EXPAND_RESOLVE_TEXTURE);
        assert_eq!(out2.discard_load_op, wgpu_load_op::UNDEFINED);
        assert_eq!(out2.discard_store_op, wgpu_store_op::UNDEFINED);

        // Vulkan disables SSBOs currently, Metal disables command-buffer timestamps.
        input.backend_type = wgpu_backend_type::VULKAN;
        assert_eq!(compute_caps_init(&input).storage_buffer_support, 0);
        input.backend_type = wgpu_backend_type::METAL;
        assert_eq!(compute_caps_init(&input).supports_command_buffer_timestamps, 0);

        // Non-yielding context (no tick) disables cpu sync, async pipeline creation, error checks.
        input.has_tick = 0;
        let out_no_tick = compute_caps_init(&input);
        assert_eq!(out_no_tick.allow_cpu_sync, 0);
        assert_eq!(out_no_tick.use_async_pipeline_creation, 0);
        assert_eq!(out_no_tick.allow_scoped_error_checks, 0);
    }

    #[test]
    fn shader_caps_subgroups_and_reconvergence() {
        let mut input = DawnDeviceCapsInput {
            backend_type: wgpu_backend_type::METAL,
            feature_bits: feat::DUAL_SOURCE_BLENDING | feat::FRAMEBUFFER_FETCH | feat::SUBGROUPS,
            has_subgroup_id_wgsl: 1,
            ..Default::default()
        };
        let sc = compute_shader_caps(&input);
        assert_eq!(sc.infinity_support, 0);
        assert_eq!(sc.dual_source_blending_support, 1);
        assert_eq!(sc.fb_fetch_support, 1);
        assert_eq!(sc.subgroup_support, 1);
        assert_eq!(sc.subgroup_maximal_reconvergence, 1);

        input.backend_type = wgpu_backend_type::VULKAN;
        assert_eq!(compute_shader_caps(&input).subgroup_maximal_reconvergence, 0);

        input.has_subgroup_id_wgsl = 0;
        assert_eq!(compute_shader_caps(&input).subgroup_support, 0);
    }

    #[test]
    fn format_table_and_depth_dimensions() {
        let table = compute_format_table(feat::CORE_FEATURES_AND_LIMITS, true);
        let rgba8 = table[TextureFormat::RGBA8 as usize];
        assert_ne!(rgba8.supported_usage & texture_usage::RENDER, 0);
        assert_ne!(rgba8.supported_usage & texture_usage::SAMPLE, 0);
        assert_ne!(rgba8.supported_usage & texture_usage::MSRTSS, 0);
        assert_ne!(rgba8.supported_usage & texture_usage::STORAGE, 0);
        assert_eq!(
            rgba8.supported_sample_counts,
            (SampleCount::K1 as u8) | (SampleCount::K4 as u8)
        );

        let d24s8 = table[TextureFormat::D24S8 as usize];
        assert_ne!(d24s8.supported_usage & texture_usage::RENDER, 0);
        assert_eq!(d24s8.supported_usage & texture_usage::MSRTSS, 0);
        assert_eq!(
            d24s8.supported_sample_counts,
            (SampleCount::K1 as u8) | (SampleCount::K4 as u8)
        );

        assert_eq!(
            get_depth_attachment_dimensions(
                wf::R8_BG8_BIPLANAR_420_UNORM,
                aspect::PLANE1_ONLY,
                160,
                90
            ),
            (320, 180)
        );
        assert_eq!(
            get_depth_attachment_dimensions(
                wf::R8_BG8_BIPLANAR_422_UNORM,
                aspect::PLANE1_ONLY,
                160,
                90
            ),
            (320, 90)
        );
        assert_eq!(
            get_depth_attachment_dimensions(
                wf::R8_BG8_BIPLANAR_420_UNORM,
                aspect::PLANE0_ONLY,
                320,
                180
            ),
            (320, 180)
        );
    }

    #[test]
    fn pipeline_key_and_extract_roundtrip() {
        let words = make_graphics_pipeline_key_words(
            7,
            42,
            TextureFormat::RGBA8 as u8,
            SampleCount::K4 as u8,
            TextureFormat::D24S8 as u8,
            SampleCount::K4 as u8,
            TextureFormat::RGBA8 as u8,
            load_op::LOAD,
            true,
            0x1234,
        );
        let extracted = extract_graphics_descs(words, false, false, 1);
        assert_eq!(extracted.valid, 1);
        assert_eq!(extracted.render_step_id, 7);
        assert_eq!(extracted.paint_params_id, 42);
        assert_eq!(extracted.color_format, TextureFormat::RGBA8 as u8);
        assert_eq!(extracted.color_sample_count, 4);
        assert_eq!(extracted.color_store_op, store_op::DISCARD);
        assert_eq!(extracted.has_resolve, 1);
        assert_eq!(extracted.resolve_load_op, load_op::LOAD);
        assert_eq!(extracted.depth_stencil_format, TextureFormat::D24S8 as u8);
        assert_eq!(extracted.write_swizzle_key, 0x1234);

        // Avoid MSAA rejects MSAA key
        assert_eq!(extract_graphics_descs(words, true, false, 1).valid, 0);
        // Avoid depth rejects depth key
        assert_eq!(extract_graphics_descs(words, false, true, 1).valid, 0);
    }

    #[test]
    fn build_texture_key_with_and_without_ycbcr() {
        let mut info = DawnTextureInfoData {
            sample_count: 4,
            mipmapped: 1,
            format: wf::RGBA8_UNORM,
            view_format: wf::RGBA8_UNORM,
            usage: wgpu_usage::RENDER_ATTACHMENT | wgpu_usage::TEXTURE_BINDING,
            aspect: aspect::ALL,
            slice: 0,
            ycbcr: YcbcrVkDescriptor::default(),
        };
        let k1 = build_key_for_texture(256, 128, &info);
        assert_eq!(k1.count, 4);
        assert_eq!(k1.words[0], 256);
        assert_eq!(k1.words[1], 128);
        assert_eq!(k1.words[2], wf::RGBA8_UNORM);
        assert_eq!(k1.words[3], 2 | (1 << 3) | ((info.usage as u32) << 4));

        info.ycbcr.external_format = 0x1122_3344_5566_7788;
        let k2 = build_key_for_texture(256, 128, &info);
        assert_eq!(k2.count, 7);
        assert_eq!(k2.words[5], 0x5566_7788);
        assert_eq!(k2.words[6], 0x1122_3344);
    }
}
