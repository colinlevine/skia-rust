//! Safe Rust port of `src/gpu/graphite/vk/VulkanCaps.cpp`:
//! - `EnabledFeatures` & physical device capability/limit initialization
//! - Fallback driver ID determination
//! - All driver correctness workarounds (ARM/Mali, Qualcomm/Adreno, Intel, Imagination/PowerVR,
//!   SwiftShader, Android API level)
//! - ShaderCaps initialization (std430, RelaxedPrecision, dual-source blending, subgroups)
//! - Format table decision logic (`initFormatTable`, `getTextureSupport`,
//!   `getSupportedSampleCounts` filtering, `getTextureUsage`, `onGetDefaultTextureInfo`)
//! - Pipeline & texture resource key encoding/decoding (`makeGraphicsPipelineKey`,
//!   `extractGraphicsDescs`, `buildKeyForTexture`)

use skia_rs_gpu_shared::data_utils::TextureCompressionType;
use skia_rs_gpu_vk_shared::utils::{parse_vulkan_driver_version, DriverVersion};
use skia_rs_graphite_core::texture_format::{
    texture_format_compression_type, texture_format_has_depth, texture_format_has_stencil,
    texture_format_is_depth_or_stencil, TextureFormat,
};
use skia_rs_graphite_core::types::{texture_usage, DstReadStrategy, SampleCount, Tiling};

use crate::render_pass::{extract_render_pass_desc, get_render_pass_key};
use crate::texture_info::VulkanTextureInfoData;
use crate::utils::{texture_format_to_vk_format, RenderPassCoreDesc};
use crate::vk_constants::*;
use crate::ycbcr::{to_immutable_sampler_info, ImmutableSamplerInfoData};

/// Plain-data mirror of `VulkanCaps::EnabledFeatures`.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct EnabledFeaturesData {
    pub dual_src_blend: bool,
    pub occlusion_query_precise: bool,
    pub protected_memory: bool,
    pub sampler_ycbcr_conversion: bool,
    pub device_fault: bool,
    pub advanced_blend_modes: bool,
    pub coherent_advanced_blend_modes: bool,
    pub rasterization_order_color_attachment_access: bool,
    pub extended_dynamic_state: bool,
    pub extended_dynamic_state_2: bool,
    pub vertex_input_dynamic_state: bool,
    pub graphics_pipeline_library: bool,
    pub multisampled_render_to_single_sampled: bool,
    pub host_image_copy: bool,
    pub frame_boundary: bool,
    pub pipeline_creation_cache_control: bool,
    pub pipeline_protected_access: bool,
    pub subgroup_size_control: bool,
    pub shader_maximal_reconvergence: bool,
    pub format_rgba10x6_without_ycbcr_sampler: bool,
}

/// Physical device properties & limits extracted from Vulkan queries for `VulkanCaps::init`.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
#[repr(C)]
pub struct PhysicalDeviceCapsInput {
    pub vendor_id: u32,
    pub device_id: u32,
    pub raw_driver_version: u32,
    pub driver_id: u32,
    pub max_image_dimension_2d: u32,
    pub min_uniform_buffer_offset_alignment: u64,
    pub min_storage_buffer_offset_alignment: u64,
    pub optimal_buffer_copy_row_pitch_alignment: u64,
    pub max_vertex_output_components: u32,
    pub max_fragment_input_components: u32,
    pub max_vertex_input_attributes: u32,
    pub max_uniform_buffer_range: u32,
    pub max_storage_buffer_range: u32,
    pub max_draw_indirect_count: u32,
    pub timestamp_period: f32,
    pub timestamp_compute_and_graphics: bool,
    pub gpl_fast_linking: bool,
    pub hic_identical_memory_type_requirements: bool,
    pub hic_has_shader_read_only_dst_layout: bool,
    pub subgroup_supported_stages: u32,
    pub subgroup_supported_operations: u32,
    pub has_ahb_extensions: bool,
    pub is_protected_context: bool,
    pub disable_driver_correctness_workarounds: bool,
    pub is_unix: bool,
    pub is_windows: bool,
    pub is_android: bool,
    pub android_api_version: i32,
}

/// Complete computed state for `VulkanCaps`, `Caps`, and `SkSL::ShaderCaps`.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
#[repr(C)]
pub struct VulkanCapsInitOutput {
    // Base Caps fields
    pub protected_support: bool,
    pub max_texture_size: i32,
    pub required_uniform_buffer_alignment: usize,
    pub required_storage_buffer_alignment: usize,
    pub required_transfer_buffer_alignment: usize,
    pub texture_data_row_bytes_alignment: usize,
    pub max_varyings: i32,
    pub ndc_y_axis_points_down: bool,
    pub storage_buffer_support: bool,
    pub compute_support: bool,
    pub storage_buffer_support_for_compute: bool,
    pub supports_ahb_images: bool,
    pub blend_eq_support: u8,
    pub supported_gpu_stats: u32,
    pub use_basic_dynamic_state: bool,
    pub use_vertex_input_dynamic_state: bool,
    pub use_pipeline_libraries: bool,
    pub attachment_size_policy: u8,
    pub msaa_render_to_single_sampled_support: bool,
    pub supports_host_image_copy: bool,
    pub avoid_msaa: bool,

    // ResourceBindingRequirements
    pub combined_uniform_buffer_binding: i32,
    pub storage_buffer_binding: i32,
    pub uniforms_set_idx: i32,
    pub texture_sampler_set_idx: i32,
    pub input_attachment_set_idx: i32,
    pub max_storage_buffer_bytes: i32,

    // ShaderCaps fields
    pub shader_adv_blend_eq_automatic: bool,
    pub shader_force_std430_array_layout: bool,
    pub shader_cannot_use_relaxed_precision_on_image_sample: bool,
    pub shader_dual_source_blending_support: bool,
    pub shader_subgroup_support: bool,
    pub shader_subgroup_maximal_reconvergence: bool,

    // VulkanCaps-specific fields
    pub max_vertex_attributes: u32,
    pub max_uniform_buffer_range: u64,
    pub max_storage_buffer_range: u64,
    pub supports_memoryless_attachments: bool,
    pub supports_ycbcr_conversion: bool,
    pub should_always_use_dedicated_image_memory: bool,
    pub gpu_only_buffers_more_performant: bool,
    pub should_persistently_map_cpu_to_gpu_buffers: bool,
    pub supports_device_fault_info: bool,
    pub supports_rasterization_order_color_attachment_access: bool,
    pub is_input_attachment_read_coherent: bool,
    pub supports_frame_boundary: bool,
    pub supports_pipeline_creation_cache_control: bool,
    pub supports_pipeline_protected_access: bool,
    pub occlusion_query_precise: bool,
    pub must_load_full_image_for_msaa: bool,
    pub sleep_after_lost_device_wait: bool,
    pub must_leak_descriptor_pool_on_error: bool,
    pub shader_read_only_layout_src_stage_mask: u32,
    pub timestamp_period: f32,
}

/// Exact port of fallback driver ID inference in `VulkanCaps::getProperties`.
#[inline]
pub const fn fallback_driver_id_for_vendor(vendor_id: u32, is_windows: bool) -> u32 {
    match vendor_id {
        K_AMD_VK_VENDOR => VK_DRIVER_ID_AMD_PROPRIETARY,
        K_ARM_VK_VENDOR => VK_DRIVER_ID_ARM_PROPRIETARY,
        K_BROADCOM_VK_VENDOR => VK_DRIVER_ID_BROADCOM_PROPRIETARY,
        K_GOOGLE_VK_VENDOR => VK_DRIVER_ID_GOOGLE_SWIFTSHADER,
        K_IMAGINATION_VK_VENDOR => VK_DRIVER_ID_IMAGINATION_PROPRIETARY,
        K_INTEL_VK_VENDOR => {
            if is_windows {
                VK_DRIVER_ID_INTEL_PROPRIETARY_WINDOWS
            } else {
                VK_DRIVER_ID_INTEL_OPEN_SOURCE_MESA
            }
        }
        K_NVIDIA_VK_VENDOR => VK_DRIVER_ID_NVIDIA_PROPRIETARY,
        K_QUALCOMM_VK_VENDOR => VK_DRIVER_ID_QUALCOMM_PROPRIETARY,
        K_SAMSUNG_VK_VENDOR => VK_DRIVER_ID_SAMSUNG_PROPRIETARY,
        K_VERISILICON_VK_VENDOR => VK_DRIVER_ID_VERISILICON_PROPRIETARY,
        _ => 0,
    }
}

/// Exact port of `is_adreno_6xx_proprietary`.
#[inline]
pub const fn is_adreno_6xx_proprietary(device_id: u32) -> bool {
    const K_ADRENO_6XX_MASK: u32 = 0xFFF0_0000;
    const K_ADRENO_6XX_ID: u32 = 0x0600_0000;
    (device_id & K_ADRENO_6XX_MASK) == K_ADRENO_6XX_ID
}

/// Exact port of `VkFormatNeedsYcbcrSampler` from `src/gpu/vk/VulkanUtilsPriv.h`.
#[inline]
pub const fn vk_format_needs_ycbcr_sampler(vk_format: u32) -> bool {
    vk_format == VK_FORMAT_G8_B8R8_2PLANE_420_UNORM
        || vk_format == VK_FORMAT_G8_B8_R8_3PLANE_420_UNORM
        || vk_format == VK_FORMAT_G10X6_B10X6R10X6_2PLANE_420_UNORM_3PACK16
}

/// Exact port of `VulkanCaps::init`, `initShaderCaps`, and `applyDriverCorrectnessWorkarounds`.
pub fn compute_vulkan_caps_init(
    input: &PhysicalDeviceCapsInput,
    features: &EnabledFeaturesData,
    memory_type_flags: &[u32],
) -> VulkanCapsInitOutput {
    let mut out = VulkanCapsInitOutput {
        should_persistently_map_cpu_to_gpu_buffers: true,
        shader_read_only_layout_src_stage_mask: VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT,
        timestamp_period: 1.0,
        ..Default::default()
    };

    if input.is_protected_context && features.protected_memory {
        out.protected_support = true;
        out.should_always_use_dedicated_image_memory = true;
    }

    out.max_texture_size = input.max_image_dimension_2d.min(i32::MAX as u32) as i32;
    out.required_uniform_buffer_alignment = input.min_uniform_buffer_offset_alignment as usize;
    out.required_storage_buffer_alignment = input.min_storage_buffer_offset_alignment as usize;
    out.required_transfer_buffer_alignment = 4;
    out.texture_data_row_bytes_alignment =
        4usize.max(input.optimal_buffer_copy_row_pitch_alignment as usize);
    out.max_varyings = (input
        .max_vertex_output_components
        .min(input.max_fragment_input_components)
        / 4) as i32;
    out.ndc_y_axis_points_down = true;

    // ResourceBindingRequirements
    out.combined_uniform_buffer_binding = K_COMBINED_UNIFORM_INDEX;
    out.storage_buffer_binding = K_STORAGE_BUFFER_INDEX;
    out.uniforms_set_idx = K_UNIFORM_BUFFER_DESC_SET_INDEX;
    out.texture_sampler_set_idx = K_TEXTURE_BIND_DESC_SET_INDEX;
    out.input_attachment_set_idx = K_DST_AS_INPUT_DESC_SET_INDEX;

    out.storage_buffer_support = false;
    out.compute_support = false;
    out.storage_buffer_support_for_compute = true;

    // Memoryless attachments check
    let mut required_lazy_flags = VK_MEMORY_PROPERTY_LAZILY_ALLOCATED_BIT;
    if out.protected_support {
        required_lazy_flags |= VK_MEMORY_PROPERTY_PROTECTED_BIT;
    }
    out.supports_memoryless_attachments = memory_type_flags
        .iter()
        .any(|&flags| (flags & required_lazy_flags) == required_lazy_flags);

    if input.is_unix && input.vendor_id == K_NVIDIA_VK_VENDOR {
        out.should_always_use_dedicated_image_memory = true;
    }

    if input.vendor_id == K_NVIDIA_VK_VENDOR || input.vendor_id == K_AMD_VK_VENDOR {
        out.gpu_only_buffers_more_performant = true;
        out.should_persistently_map_cpu_to_gpu_buffers = false;
    }

    out.max_vertex_attributes = if input.vendor_id == K_AMD_VK_VENDOR {
        32
    } else {
        input.max_vertex_input_attributes
    };
    out.max_uniform_buffer_range = input.max_uniform_buffer_range as u64;
    out.max_storage_buffer_range = input.max_storage_buffer_range as u64;
    out.max_storage_buffer_bytes =
        out.max_storage_buffer_range.min(K_DEFAULT_MAX_STORAGE_BUFFER_BYTES) as i32;

    if input.is_android && input.has_ahb_extensions {
        out.supports_ahb_images = true;
    }

    out.supports_ycbcr_conversion = features.sampler_ycbcr_conversion;
    out.supports_device_fault_info = features.device_fault;
    out.supports_frame_boundary = features.frame_boundary;
    out.supports_pipeline_creation_cache_control = features.pipeline_creation_cache_control;
    out.supports_pipeline_protected_access = features.pipeline_protected_access;

    if features.advanced_blend_modes {
        out.blend_eq_support = if features.coherent_advanced_blend_modes {
            BlendEquationSupport::AdvancedCoherent as u8
        } else {
            BlendEquationSupport::AdvancedNoncoherent as u8
        };
        out.shader_adv_blend_eq_automatic = true;
    } else {
        out.blend_eq_support = BlendEquationSupport::Basic as u8;
    }

    out.timestamp_period = input.timestamp_period;
    out.supported_gpu_stats = gpu_stats_flags::NONE;
    if input.timestamp_compute_and_graphics && out.timestamp_period > 0.0 {
        out.supported_gpu_stats |= gpu_stats_flags::ELAPSED_TIME;
    }
    out.occlusion_query_precise = features.occlusion_query_precise;
    if out.occlusion_query_precise {
        out.supported_gpu_stats |= gpu_stats_flags::OCCLUSION_PASS_SAMPLES;
    }

    out.supports_rasterization_order_color_attachment_access =
        features.rasterization_order_color_attachment_access;
    out.is_input_attachment_read_coherent =
        out.supports_rasterization_order_color_attachment_access
            || input.vendor_id == K_ARM_VK_VENDOR
            || input.vendor_id == K_IMAGINATION_VK_VENDOR;

    // initShaderCaps
    // Note: fResourceBindingReqs.fStorageBufferLayout is always Layout::kStd430 for Vulkan.
    out.shader_force_std430_array_layout = out.storage_buffer_support;
    out.shader_cannot_use_relaxed_precision_on_image_sample =
        input.vendor_id == K_NVIDIA_VK_VENDOR;
    out.shader_dual_source_blending_support = features.dual_src_blend;
    out.shader_subgroup_support = out.compute_support
        && features.subgroup_size_control
        && (input.subgroup_supported_stages & VK_SHADER_STAGE_COMPUTE_BIT) != 0
        && (input.subgroup_supported_operations & K_REQUIRED_SUBGROUP_OPS)
            == K_REQUIRED_SUBGROUP_OPS;
    out.shader_subgroup_maximal_reconvergence =
        out.shader_subgroup_support && features.shader_maximal_reconvergence;

    out.use_basic_dynamic_state =
        features.extended_dynamic_state && features.extended_dynamic_state_2;
    out.use_vertex_input_dynamic_state = features.vertex_input_dynamic_state;
    out.use_pipeline_libraries = features.graphics_pipeline_library
        && (input.gpl_fast_linking || input.vendor_id == K_ARM_VK_VENDOR);

    out.attachment_size_policy = AttachmentSizePolicy::Approx as u8;
    out.msaa_render_to_single_sampled_support = features.multisampled_render_to_single_sampled;
    out.supports_host_image_copy = features.host_image_copy
        && input.hic_identical_memory_type_requirements
        && input.hic_has_shader_read_only_dst_layout;

    out.shader_read_only_layout_src_stage_mask = VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT;
    if out.compute_support {
        out.shader_read_only_layout_src_stage_mask |= VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT;
    }

    // Driver correctness workarounds (applied last, matching VulkanCaps::init).
    if !input.disable_driver_correctness_workarounds {
        let driver_id = if input.driver_id != 0 {
            input.driver_id
        } else {
            fallback_driver_id_for_vendor(input.vendor_id, input.is_windows)
        };
        let driver_version = parse_vulkan_driver_version(driver_id, input.raw_driver_version);

        let is_arm = input.vendor_id == K_ARM_VK_VENDOR;
        let is_intel = input.vendor_id == K_INTEL_VK_VENDOR;
        let is_qualcomm = input.vendor_id == K_QUALCOMM_VK_VENDOR;
        let is_imagination = input.vendor_id == K_IMAGINATION_VK_VENDOR;
        let is_swiftshader =
            input.vendor_id == K_GOOGLE_VK_VENDOR && input.device_id == K_SWIFTSHADER_DEVICE_ID;

        let is_arm_proprietary = is_arm && driver_id == VK_DRIVER_ID_ARM_PROPRIETARY;
        let is_intel_windows_proprietary =
            is_intel && driver_id == VK_DRIVER_ID_INTEL_PROPRIETARY_WINDOWS;
        let is_qualcomm_proprietary =
            is_qualcomm && driver_id == VK_DRIVER_ID_QUALCOMM_PROPRIETARY;
        let is_mali_job_manager_arch = is_arm && input.max_draw_indirect_count <= 1;

        if is_arm_proprietary && input.android_api_version <= 28 {
            out.should_always_use_dedicated_image_memory = true;
        }

        if is_arm_proprietary
            && driver_version >= DriverVersion::new(42, 0)
            && driver_version < DriverVersion::new(56, 0)
        {
            out.sleep_after_lost_device_wait = true;
        }

        if is_qualcomm_proprietary || is_imagination || is_swiftshader {
            out.must_load_full_image_for_msaa = true;
        }

        if (is_qualcomm_proprietary && is_adreno_6xx_proprietary(input.device_id))
            || driver_id == VK_DRIVER_ID_GOOGLE_SWIFTSHADER
        {
            out.attachment_size_policy = AttachmentSizePolicy::Exact as u8;
        }

        if is_intel {
            out.avoid_msaa = true;
        }

        let avoid_extended_dynamic_state =
            (is_arm_proprietary && driver_version < DriverVersion::new(44, 1))
                || is_mali_job_manager_arch;
        if avoid_extended_dynamic_state {
            out.use_basic_dynamic_state = false;
        }

        if is_intel_windows_proprietary
            || (is_arm_proprietary && driver_version < DriverVersion::new(48, 0))
            || (is_qualcomm_proprietary && driver_version < DriverVersion::new(512, 777))
        {
            out.use_vertex_input_dynamic_state = false;
        }

        if is_qualcomm_proprietary && driver_version < DriverVersion::new(512, 822) {
            out.msaa_render_to_single_sampled_support = false;
        }

        if is_imagination {
            out.must_leak_descriptor_pool_on_error = true;
        }

        if input.is_android && is_imagination {
            out.shader_subgroup_maximal_reconvergence = false;
        }
    }

    out
}

/// Checks if a `TextureFormat` should be skipped during `VulkanCaps::initFormatTable`.
#[inline]
pub const fn is_format_disabled_in_table(
    format: TextureFormat,
    protected_support: bool,
    vendor_id: u32,
    format_rgba10x6_without_ycbcr_sampler: bool,
) -> bool {
    if matches!(format, TextureFormat::D16) && protected_support && vendor_id == K_QUALCOMM_VK_VENDOR
    {
        return true;
    }
    if matches!(format, TextureFormat::RGBA10x6) && !format_rgba10x6_without_ycbcr_sampler {
        return true;
    }
    false
}

/// Preparation info for querying Vulkan image format properties for a single `(format, tiling)` pair.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct TextureSupportQueryPlan {
    pub vk_format: u32,
    pub needs_host_copy_query: bool,
    pub needs_sample_count_query: bool,
    pub render_usage_flags: u32,
}

/// Determines which Vulkan driver queries are needed for `VulkanCaps::getTextureSupport`.
#[inline]
pub const fn plan_texture_support_queries(
    format: TextureFormat,
    tiling: Tiling,
    feature_flags: u32,
    supports_host_image_copy: bool,
) -> TextureSupportQueryPlan {
    let vk_format = texture_format_to_vk_format(format);
    let is_ds = texture_format_is_depth_or_stencil(format);

    let (render_bits, render_usage_flags, needs_host_copy_query) = if is_ds {
        (
            VK_FORMAT_FEATURE_DEPTH_STENCIL_ATTACHMENT_BIT,
            VK_IMAGE_USAGE_DEPTH_STENCIL_ATTACHMENT_BIT,
            false,
        )
    } else {
        (
            VK_FORMAT_FEATURE_COLOR_ATTACHMENT_BIT | VK_FORMAT_FEATURE_COLOR_ATTACHMENT_BLEND_BIT,
            VK_IMAGE_USAGE_TRANSFER_SRC_BIT
                | VK_IMAGE_USAGE_TRANSFER_DST_BIT
                | VK_IMAGE_USAGE_SAMPLED_BIT
                | VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT
                | VK_IMAGE_USAGE_INPUT_ATTACHMENT_BIT,
            matches!(tiling, Tiling::Optimal)
                && supports_host_image_copy
                && vk_format != VK_FORMAT_UNDEFINED,
        )
    };

    let can_render = (feature_flags & render_bits) == render_bits;
    let needs_sample_count_query = can_render && matches!(tiling, Tiling::Optimal);

    TextureSupportQueryPlan {
        vk_format,
        needs_host_copy_query,
        needs_sample_count_query,
        render_usage_flags,
    }
}

/// Result of filtering supported sample counts (including MSRTSS consistency check).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct SampleCountsFilterResult {
    pub sample_counts: u8,
    pub msrtss_inconsistent: bool,
    pub failed: bool,
}

/// Exact port of `VulkanCaps::getSupportedSampleCounts` post-query filtering logic.
#[inline]
pub const fn filter_supported_sample_counts(
    base_result: i32,
    raw_sample_counts: u32,
    avoid_msaa: bool,
    msrtss_support: bool,
    msrtss_query_performed: bool,
    msrtss_result: i32,
    msrtss_sample_counts: u32,
) -> SampleCountsFilterResult {
    if base_result != VK_SUCCESS {
        return SampleCountsFilterResult {
            sample_counts: 0,
            msrtss_inconsistent: false,
            failed: true,
        };
    }

    let mut sample_counts = raw_sample_counts & VK_SAMPLE_COUNTS_UP_TO_16;
    if avoid_msaa {
        sample_counts &= VK_SAMPLE_COUNT_1_BIT;
    }

    let mut inconsistent = false;
    if msrtss_support && msrtss_query_performed && sample_counts > VK_SAMPLE_COUNT_1_BIT {
        if msrtss_result != VK_SUCCESS && msrtss_result != VK_ERROR_FORMAT_NOT_SUPPORTED {
            return SampleCountsFilterResult {
                sample_counts: 0,
                msrtss_inconsistent: false,
                failed: true,
            };
        }
        if msrtss_result == VK_ERROR_FORMAT_NOT_SUPPORTED
            || msrtss_sample_counts <= VK_SAMPLE_COUNT_1_BIT
            || (sample_counts & msrtss_sample_counts) != sample_counts
        {
            inconsistent = true;
            if msrtss_result == VK_SUCCESS {
                sample_counts &= msrtss_sample_counts | VK_SAMPLE_COUNT_1_BIT;
            } else {
                sample_counts &= VK_SAMPLE_COUNT_1_BIT;
            }
        }
    }

    SampleCountsFilterResult {
        sample_counts: sample_counts as u8,
        msrtss_inconsistent: inconsistent,
        failed: false,
    }
}

/// Result of `VulkanCaps::getTextureSupport`.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct FormatSupportPair {
    pub usage: u8,
    pub sample_counts: u8,
}

/// Exact port of `VulkanCaps::getTextureSupport`.
#[inline]
pub const fn compute_texture_support(
    format: TextureFormat,
    tiling: Tiling,
    feature_flags: u32,
    queried_optimal_sample_counts: u8,
    queried_efficient_host_copy: bool,
    msrtss_support: bool,
) -> FormatSupportPair {
    let vk_format = texture_format_to_vk_format(format);
    let is_ds = texture_format_is_depth_or_stencil(format);

    let (is_efficient_with_host_copy, render_bits) = if is_ds {
        (false, VK_FORMAT_FEATURE_DEPTH_STENCIL_ATTACHMENT_BIT)
    } else {
        (
            matches!(tiling, Tiling::Linear) || queried_efficient_host_copy,
            VK_FORMAT_FEATURE_COLOR_ATTACHMENT_BIT | VK_FORMAT_FEATURE_COLOR_ATTACHMENT_BLEND_BIT,
        )
    };

    let mut supports = 0u8;
    let mut sample_counts = 0u8;

    if (feature_flags & render_bits) == render_bits {
        supports |= texture_usage::RENDER;
        sample_counts = match tiling {
            Tiling::Optimal => queried_optimal_sample_counts,
            Tiling::Linear => SampleCount::K1 as u8,
        };
        if msrtss_support && sample_counts != 0 && sample_counts != SampleCount::K1 as u8 {
            supports |= texture_usage::MSRTSS;
        }
    }

    if vk_format_needs_ycbcr_sampler(vk_format) || matches!(format, TextureFormat::External) {
        supports |= texture_usage::SAMPLE | texture_usage::READ;
    } else if (feature_flags & VK_FORMAT_FEATURE_SAMPLED_IMAGE_BIT) != 0 {
        supports |= texture_usage::READ;
        if (feature_flags & VK_FORMAT_FEATURE_SAMPLED_IMAGE_FILTER_LINEAR_BIT) != 0 {
            supports |= texture_usage::SAMPLE;
        }
    }

    if (feature_flags & VK_FORMAT_FEATURE_TRANSFER_SRC_BIT) != 0
        && matches!(
            texture_format_compression_type(format),
            TextureCompressionType::None
        )
    {
        supports |= texture_usage::COPY_SRC;
    }

    if (feature_flags & VK_FORMAT_FEATURE_TRANSFER_DST_BIT) != 0 {
        supports |= texture_usage::COPY_DST;
        if is_efficient_with_host_copy {
            supports |= texture_usage::HOST_COPY;
        }
    }

    if (feature_flags & VK_FORMAT_FEATURE_STORAGE_IMAGE_BIT) != 0 {
        supports |= texture_usage::STORAGE;
    }

    if (sample_counts & SampleCount::K1 as u8) == 0
        && (supports & (texture_usage::SAMPLE | texture_usage::READ)) != 0
    {
        sample_counts |= SampleCount::K1 as u8;
    }

    FormatSupportPair {
        usage: supports,
        sample_counts,
    }
}

/// Result of `VulkanCaps::getTextureUsage`.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct TextureUsageAndTiling {
    pub usage: u8,
    pub tiling: u8,
}

/// Exact port of `VulkanCaps::getTextureUsage`.
#[inline]
pub const fn get_texture_usage(
    vk_info: &VulkanTextureInfoData,
    msrtss_support: bool,
) -> TextureUsageAndTiling {
    let view_fmt = vk_info.view_format();
    let is_protected = vk_info.is_protected();
    let mut usage = 0u8;

    if texture_format_is_depth_or_stencil(view_fmt) {
        if (vk_info.image_usage_flags & VK_IMAGE_USAGE_DEPTH_STENCIL_ATTACHMENT_BIT) != 0 {
            usage |= texture_usage::RENDER;
        }
    } else if (vk_info.image_usage_flags & VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT) != 0
        && (vk_info.image_usage_flags & VK_IMAGE_USAGE_INPUT_ATTACHMENT_BIT) != 0
    {
        usage |= texture_usage::RENDER;
        if msrtss_support
            && (vk_info.flags & VK_IMAGE_CREATE_MULTISAMPLED_RENDER_TO_SINGLE_SAMPLED_BIT_EXT) != 0
        {
            usage |= texture_usage::MSRTSS;
        }
    }

    if vk_info.format == VK_FORMAT_UNDEFINED && vk_info.ycbcr.is_valid() {
        usage |= texture_usage::SAMPLE | texture_usage::READ;
    } else if (vk_info.image_usage_flags & VK_IMAGE_USAGE_SAMPLED_BIT) != 0 {
        usage |= texture_usage::SAMPLE | texture_usage::READ;
    }

    if !is_protected && (vk_info.image_usage_flags & VK_IMAGE_USAGE_TRANSFER_SRC_BIT) != 0 {
        usage |= texture_usage::COPY_SRC;
    }

    if (vk_info.image_usage_flags & VK_IMAGE_USAGE_TRANSFER_DST_BIT) != 0 {
        usage |= texture_usage::COPY_DST;
        if !is_protected && (vk_info.image_usage_flags & VK_IMAGE_USAGE_HOST_TRANSFER_BIT) != 0 {
            usage |= texture_usage::HOST_COPY;
        }
    }

    if (vk_info.image_usage_flags & VK_IMAGE_USAGE_STORAGE_BIT) != 0 {
        usage |= texture_usage::STORAGE;
    }

    let tiling = if vk_info.image_tiling == VK_IMAGE_TILING_OPTIMAL {
        Tiling::Optimal as u8
    } else {
        Tiling::Linear as u8
    };

    TextureUsageAndTiling { usage, tiling }
}

/// Exact port of `VulkanCaps::onGetDefaultTextureInfo`.
#[inline]
pub const fn build_default_texture_info(
    usage: u8,
    format: TextureFormat,
    sample_count: u8,
    mipmapped: bool,
    is_protected: bool,
    discardable: bool,
    supports_memoryless_attachments: bool,
) -> VulkanTextureInfoData {
    let vk_format = texture_format_to_vk_format(format);
    let mut vk_usage = 0u32;
    let mut create_flags = if is_protected {
        VK_IMAGE_CREATE_PROTECTED_BIT
    } else {
        0
    };

    if (usage & (texture_usage::SAMPLE | texture_usage::READ)) != 0 {
        vk_usage |= VK_IMAGE_USAGE_SAMPLED_BIT;
    }
    if (usage & texture_usage::STORAGE) != 0 {
        vk_usage |= VK_IMAGE_USAGE_STORAGE_BIT;
    }
    if (usage & texture_usage::COPY_SRC) != 0 {
        vk_usage |= VK_IMAGE_USAGE_TRANSFER_SRC_BIT;
    }
    if (usage & texture_usage::COPY_DST) != 0 {
        vk_usage |= VK_IMAGE_USAGE_TRANSFER_DST_BIT;
        if (usage & texture_usage::HOST_COPY) != 0 {
            vk_usage |= VK_IMAGE_USAGE_HOST_TRANSFER_BIT;
        }
    }
    if (usage & texture_usage::RENDER) != 0 {
        if texture_format_is_depth_or_stencil(format) {
            vk_usage |= VK_IMAGE_USAGE_DEPTH_STENCIL_ATTACHMENT_BIT;
        } else {
            vk_usage |= VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT | VK_IMAGE_USAGE_INPUT_ATTACHMENT_BIT;
        }
        if (usage & texture_usage::MSRTSS) != 0 {
            create_flags |= VK_IMAGE_CREATE_MULTISAMPLED_RENDER_TO_SINGLE_SAMPLED_BIT_EXT;
        }
        if discardable && supports_memoryless_attachments {
            vk_usage |= VK_IMAGE_USAGE_TRANSIENT_ATTACHMENT_BIT;
        }
    }

    let mut vk_aspect_mask = 0u32;
    if texture_format_is_depth_or_stencil(format) {
        if texture_format_has_depth(format) {
            vk_aspect_mask |= VK_IMAGE_ASPECT_DEPTH_BIT;
        }
        if texture_format_has_stencil(format) {
            vk_aspect_mask |= VK_IMAGE_ASPECT_STENCIL_BIT;
        }
    } else {
        vk_aspect_mask = VK_IMAGE_ASPECT_COLOR_BIT;
    }

    VulkanTextureInfoData {
        sample_count,
        mipmapped,
        flags: create_flags,
        format: vk_format,
        image_tiling: VK_IMAGE_TILING_OPTIMAL,
        image_usage_flags: vk_usage,
        sharing_mode: VK_SHARING_MODE_EXCLUSIVE,
        aspect_mask: vk_aspect_mask,
        ycbcr: crate::ycbcr::YcbcrConversionInfo {
            format: VK_FORMAT_UNDEFINED,
            external_format: 0,
            model: 0,
            range: 0,
            x_chroma_offset: 0,
            y_chroma_offset: 0,
            chroma_filter: 0,
            force_explicit_reconstruction: 0,
            component_r: 0,
            component_g: 0,
            component_b: 0,
            component_a: 0,
            sampler_filter_must_match_chroma_filter: false,
            supports_linear_filter: false,
        },
    }
}

/// Exact port of `VulkanCaps::getDstReadStrategy`.
#[inline]
pub const fn get_dst_read_strategy() -> DstReadStrategy {
    DstReadStrategy::ReadFromInput
}

/// Exact port of `VulkanCaps::getImmutableSamplerInfo`.
#[inline]
pub const fn get_immutable_sampler_info(
    vk_info: &VulkanTextureInfoData,
) -> ImmutableSamplerInfoData {
    if vk_info.ycbcr.is_valid() {
        to_immutable_sampler_info(&vk_info.ycbcr)
    } else {
        ImmutableSamplerInfoData {
            non_format_ycbcr_conversion_info: 0,
            format: 0,
        }
    }
}

/// Exact port of `VulkanCaps::makeGraphicsPipelineKey` payload words.
#[inline]
pub const fn encode_graphics_pipeline_key(
    render_step_id: u32,
    paint_params_id: u32,
    render_pass_desc: &RenderPassCoreDesc,
) -> [u32; 4] {
    [
        render_step_id,
        paint_params_id,
        get_render_pass_key(render_pass_desc, true),
        render_pass_desc.write_swizzle_key as u32,
    ]
}

/// Result of `VulkanCaps::extractGraphicsDescs`.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct ExtractedGraphicsDescs {
    pub valid: bool,
    pub render_step_id: u32,
    pub paint_params_id: u32,
    pub render_pass: RenderPassCoreDesc,
}

/// Exact port of `VulkanCaps::extractGraphicsDescs`.
#[inline]
pub const fn decode_graphics_pipeline_key(
    raw_key: &[u32; 4],
    dst_read_strategy: u8,
    avoid_msaa: bool,
    avoid_depth_mode: bool,
) -> ExtractedGraphicsDescs {
    let render_step_id = raw_key[0];
    let paint_params_id = raw_key[1];
    let mut rp = extract_render_pass_desc(raw_key[2], raw_key[3] as u16, dst_read_strategy);

    if (rp.color.sample_count > SampleCount::K1 as u8 && avoid_msaa)
        || (rp.depth_stencil.format != TextureFormat::Unsupported as u8 && avoid_depth_mode)
    {
        return ExtractedGraphicsDescs {
            valid: false,
            render_step_id,
            paint_params_id,
            render_pass: RenderPassCoreDesc {
                color: crate::utils::AttachmentDescInfo {
                    format: 0,
                    load_op: 2,
                    store_op: 1,
                    sample_count: 1,
                },
                resolve: crate::utils::AttachmentDescInfo {
                    format: 0,
                    load_op: 2,
                    store_op: 1,
                    sample_count: 1,
                },
                depth_stencil: crate::utils::AttachmentDescInfo {
                    format: 0,
                    load_op: 2,
                    store_op: 1,
                    sample_count: 1,
                },
                sample_count: 1,
                write_swizzle_key: 0,
                dst_read_strategy: 0,
            },
        };
    }

    if avoid_depth_mode {
        rp.depth_stencil = crate::utils::AttachmentDescInfo {
            format: TextureFormat::Unsupported as u8,
            load_op: LoadOp::Discard as u8,
            store_op: StoreOp::Discard as u8,
            sample_count: SampleCount::K1 as u8,
        };
    }

    ExtractedGraphicsDescs {
        valid: true,
        render_step_id,
        paint_params_id,
        render_pass: rp,
    }
}

/// Encoded words for `VulkanCaps::buildKeyForTexture` (6 words without YCbCr, 8 words with YCbCr).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct VkTextureResourceKeyWords {
    pub count: u16,
    pub words: [u32; 8],
}

/// Exact port of `VulkanCaps::buildKeyForTexture`.
#[inline]
pub const fn build_texture_resource_key(
    width: i32,
    height: i32,
    vk_info: &VulkanTextureInfoData,
) -> VkTextureResourceKeyWords {
    let sample_count = match SampleCount::from_u8(vk_info.sample_count) {
        Some(s) => s,
        None => SampleCount::K1,
    };
    let samples = sample_count.to_key();
    let is_mipped = vk_info.mipmapped as u32;
    let is_protected = vk_info.is_protected() as u32;

    let mut words = [0u32; 8];
    let mut i = 0usize;
    words[i] = width as u32;
    i += 1;
    words[i] = height as u32;
    i += 1;

    if vk_info.ycbcr.is_valid() {
        let packed = to_immutable_sampler_info(&vk_info.ycbcr);
        words[i] = packed.non_format_ycbcr_conversion_info;
        i += 1;
        words[i] = packed.format as u32;
        i += 1;
        words[i] = (packed.format >> 32) as u32;
        i += 1;
    } else {
        words[i] = vk_info.format;
        i += 1;
    }

    words[i] = vk_info.flags;
    i += 1;
    words[i] = vk_info.image_usage_flags;
    i += 1;
    words[i] = (samples << 0)
        | (is_mipped << 3)
        | (is_protected << 4)
        | (vk_info.image_tiling << 5)
        | (vk_info.sharing_mode << 6)
        | (vk_info.aspect_mask << 7);
    i += 1;

    VkTextureResourceKeyWords {
        count: i as u16,
        words,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ycbcr::YcbcrConversionInfo;

    #[test]
    fn test_caps_init_nvidia_unix_and_discrete() {
        let input = PhysicalDeviceCapsInput {
            vendor_id: K_NVIDIA_VK_VENDOR,
            device_id: 0x2204,
            raw_driver_version: 0,
            driver_id: VK_DRIVER_ID_NVIDIA_PROPRIETARY,
            max_image_dimension_2d: 32768,
            min_uniform_buffer_offset_alignment: 256,
            min_storage_buffer_offset_alignment: 16,
            optimal_buffer_copy_row_pitch_alignment: 1,
            max_vertex_output_components: 128,
            max_fragment_input_components: 128,
            max_vertex_input_attributes: 32,
            max_uniform_buffer_range: 65536,
            max_storage_buffer_range: u32::MAX,
            max_draw_indirect_count: 1024,
            timestamp_period: 1.0,
            timestamp_compute_and_graphics: true,
            is_unix: true,
            ..Default::default()
        };
        let features = EnabledFeaturesData {
            dual_src_blend: true,
            occlusion_query_precise: true,
            sampler_ycbcr_conversion: true,
            ..Default::default()
        };
        let out = compute_vulkan_caps_init(&input, &features, &[VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT]);
        assert!(out.should_always_use_dedicated_image_memory);
        assert!(out.gpu_only_buffers_more_performant);
        assert!(!out.should_persistently_map_cpu_to_gpu_buffers);
        assert!(out.shader_cannot_use_relaxed_precision_on_image_sample);
        assert!(out.shader_dual_source_blending_support);
        assert_eq!(out.texture_data_row_bytes_alignment, 4);
        assert_eq!(out.max_varyings, 32);
        assert_eq!(
            out.supported_gpu_stats,
            gpu_stats_flags::ELAPSED_TIME | gpu_stats_flags::OCCLUSION_PASS_SAMPLES
        );
        assert!(!out.supports_memoryless_attachments);
        assert_eq!(out.max_storage_buffer_bytes, K_DEFAULT_MAX_STORAGE_BUFFER_BYTES as i32);
    }

    #[test]
    fn test_caps_workarounds_qualcomm_adreno_6xx() {
        // Qualcomm driver version 512.700 (< 512.777 and < 512.822).
        let raw_qc_700 = 0x8000_0000u32 | (0u32 << 22) | (700u32 << 12);
        let input = PhysicalDeviceCapsInput {
            vendor_id: K_QUALCOMM_VK_VENDOR,
            device_id: 0x0604_0001, // Adreno 640
            raw_driver_version: raw_qc_700,
            driver_id: VK_DRIVER_ID_QUALCOMM_PROPRIETARY,
            max_image_dimension_2d: 16384,
            ..Default::default()
        };
        let features = EnabledFeaturesData {
            vertex_input_dynamic_state: true,
            multisampled_render_to_single_sampled: true,
            ..Default::default()
        };
        let out = compute_vulkan_caps_init(&input, &features, &[]);
        assert!(out.must_load_full_image_for_msaa);
        assert_eq!(out.attachment_size_policy, AttachmentSizePolicy::Exact as u8);
        assert!(!out.use_vertex_input_dynamic_state);
        assert!(!out.msaa_render_to_single_sampled_support);
    }

    #[test]
    fn test_caps_workarounds_arm_and_imagination_and_intel() {
        // ARM Mali r45 CSF (maxDrawIndirectCount > 1) on Android API 28
        let raw_arm_45 = (45u32 << 22) | (0u32 << 12);
        let arm_in = PhysicalDeviceCapsInput {
            vendor_id: K_ARM_VK_VENDOR,
            raw_driver_version: raw_arm_45,
            driver_id: VK_DRIVER_ID_ARM_PROPRIETARY,
            max_draw_indirect_count: 16,
            is_android: true,
            android_api_version: 28,
            ..Default::default()
        };
        let arm_feat = EnabledFeaturesData {
            extended_dynamic_state: true,
            extended_dynamic_state_2: true,
            vertex_input_dynamic_state: true,
            graphics_pipeline_library: true,
            ..Default::default()
        };
        let arm_out = compute_vulkan_caps_init(&arm_in, &arm_feat, &[]);
        assert!(arm_out.should_always_use_dedicated_image_memory);
        assert!(arm_out.sleep_after_lost_device_wait);
        assert!(arm_out.is_input_attachment_read_coherent);
        assert!(arm_out.use_basic_dynamic_state);
        assert!(!arm_out.use_vertex_input_dynamic_state); // < 48.0
        assert!(arm_out.use_pipeline_libraries); // ARM ignores gpl_fast_linking=false

        // Intel disables MSAA
        let intel_in = PhysicalDeviceCapsInput {
            vendor_id: K_INTEL_VK_VENDOR,
            driver_id: 0,
            is_windows: true,
            ..Default::default()
        };
        let intel_out = compute_vulkan_caps_init(
            &intel_in,
            &EnabledFeaturesData {
                vertex_input_dynamic_state: true,
                ..Default::default()
            },
            &[],
        );
        assert!(intel_out.avoid_msaa);
        assert!(!intel_out.use_vertex_input_dynamic_state);
    }

    #[test]
    fn test_texture_support_and_default_info_and_usage_roundtrip() {
        let support = compute_texture_support(
            TextureFormat::RGBA8,
            Tiling::Optimal,
            VK_FORMAT_FEATURE_COLOR_ATTACHMENT_BIT
                | VK_FORMAT_FEATURE_COLOR_ATTACHMENT_BLEND_BIT
                | VK_FORMAT_FEATURE_SAMPLED_IMAGE_BIT
                | VK_FORMAT_FEATURE_SAMPLED_IMAGE_FILTER_LINEAR_BIT
                | VK_FORMAT_FEATURE_TRANSFER_SRC_BIT
                | VK_FORMAT_FEATURE_TRANSFER_DST_BIT,
            (VK_SAMPLE_COUNT_1_BIT | VK_SAMPLE_COUNT_4_BIT) as u8,
            true,
            true,
        );
        assert_ne!(support.usage & texture_usage::RENDER, 0);
        assert_ne!(support.usage & texture_usage::MSRTSS, 0);
        assert_ne!(support.usage & texture_usage::SAMPLE, 0);
        assert_ne!(support.usage & texture_usage::HOST_COPY, 0);
        assert_eq!(support.sample_counts, 5);

        let info = build_default_texture_info(
            texture_usage::RENDER | texture_usage::SAMPLE | texture_usage::COPY_DST | texture_usage::HOST_COPY | texture_usage::MSRTSS,
            TextureFormat::RGBA8,
            SampleCount::K1 as u8,
            false,
            false,
            true,
            true,
        );
        assert_ne!(info.image_usage_flags & VK_IMAGE_USAGE_TRANSIENT_ATTACHMENT_BIT, 0);
        assert_ne!(info.image_usage_flags & VK_IMAGE_USAGE_HOST_TRANSFER_BIT, 0);
        assert_ne!(info.flags & VK_IMAGE_CREATE_MULTISAMPLED_RENDER_TO_SINGLE_SAMPLED_BIT_EXT, 0);

        let uat = get_texture_usage(&info, true);
        assert_eq!(uat.tiling, Tiling::Optimal as u8);
        assert_ne!(uat.usage & texture_usage::RENDER, 0);
        assert_ne!(uat.usage & texture_usage::MSRTSS, 0);
        assert_ne!(uat.usage & texture_usage::HOST_COPY, 0);
    }

    #[test]
    fn test_graphics_pipeline_key_and_texture_resource_key() {
        let rp = RenderPassCoreDesc {
            color: crate::utils::AttachmentDescInfo::new(
                TextureFormat::RGBA8,
                LoadOp::Clear,
                StoreOp::Store,
                SampleCount::K1,
            ),
            resolve: crate::utils::AttachmentDescInfo::default(),
            depth_stencil: crate::utils::AttachmentDescInfo::new(
                TextureFormat::D24S8,
                LoadOp::Clear,
                StoreOp::Discard,
                SampleCount::K1,
            ),
            sample_count: SampleCount::K1 as u8,
            write_swizzle_key: 0x0688,
            dst_read_strategy: DstReadStrategy::ReadFromInput as u8,
        };
        let key = encode_graphics_pipeline_key(7, 42, &rp);
        let decoded = decode_graphics_pipeline_key(
            &key,
            DstReadStrategy::ReadFromInput as u8,
            false,
            false,
        );
        assert!(decoded.valid);
        assert_eq!(decoded.render_step_id, 7);
        assert_eq!(decoded.paint_params_id, 42);
        assert_eq!(decoded.render_pass, rp);

        // avoidDepthMode rejects non-empty depth/stencil attachment.
        let rejected = decode_graphics_pipeline_key(
            &key,
            DstReadStrategy::ReadFromInput as u8,
            false,
            true,
        );
        assert!(!rejected.valid);

        // Texture resource key without and with YCbCr
        let tex_info = build_default_texture_info(
            texture_usage::SAMPLE,
            TextureFormat::RGBA8,
            SampleCount::K4 as u8,
            true,
            true,
            false,
            false,
        );
        let k_no_ycbcr = build_texture_resource_key(128, 64, &tex_info);
        assert_eq!(k_no_ycbcr.count, 6);
        assert_eq!(k_no_ycbcr.words[0], 128);
        assert_eq!(k_no_ycbcr.words[1], 64);
        assert_eq!(k_no_ycbcr.words[2], VK_FORMAT_R8G8B8A8_UNORM);

        let mut ycbcr_tex = tex_info;
        ycbcr_tex.ycbcr = YcbcrConversionInfo {
            format: VK_FORMAT_G8_B8R8_2PLANE_420_UNORM,
            model: VK_SAMPLER_YCBCR_MODEL_CONVERSION_YCBCR_601,
            ..Default::default()
        };
        let k_ycbcr = build_texture_resource_key(128, 64, &ycbcr_tex);
        assert_eq!(k_ycbcr.count, 8);
    }
}
