//! C++/Rust FFI exports for Phase 4B Module P4.25 (`skia-rs-graphite-vk-core`)
//! plus direct `VulkanInterface::fFunctions` execution (`gr_vk_abi`).
//!
//! All `unsafe` FFI and raw `PFN_vk*` calls live strictly in `skia-rs-ffi`;
//! logic crate `skia_rs_graphite_vk_core` remains `#![forbid(unsafe_code)]`.

use core::ffi::c_void;
use core::ptr;
use core::slice;

use skia_rs_gpu_vk_shared::interface::VkProcSlot;
use skia_rs_graphite_core::texture_format::TextureFormat;
use skia_rs_graphite_core::types::Tiling;
use skia_rs_graphite_vk_core::caps::{
    self, EnabledFeaturesData, ExtractedGraphicsDescs, FormatSupportPair, PhysicalDeviceCapsInput,
    VkTextureResourceKeyWords, TextureUsageAndTiling, VulkanCapsInitOutput,
};
use skia_rs_graphite_vk_core::render_pass;
use skia_rs_graphite_vk_core::resources::{
    self, BufferAccessBarrierPlan, VulkanBufferCreatePlan, VulkanImageCreatePlan,
};
use skia_rs_graphite_vk_core::texture_info::{self, VulkanTextureInfoData};
use skia_rs_graphite_vk_core::utils::{
    self, AttachmentDescInfo, DescriptorDataInput, ImageMemoryBarrierPlan, RenderPassCoreDesc,
};
use skia_rs_graphite_vk_core::vk_constants::{
    AccessPattern, BlendEquationSupport, BufferType, DescriptorType, FilterMode, ImageViewUsage,
    MipmapMode, TileMode, VK_UUID_SIZE,
};
use skia_rs_graphite_vk_core::ycbcr::{self, ImmutableSamplerInfoData, YcbcrConversionInfo};

use crate::gpu_vk_shared::{vk_abi, SkiaRsVkDeviceCtx};

// ============================================================================
// Public C ABI Type Aliases (triggers full struct emission in gen-ffi-headers)
// ============================================================================

pub type SkiaRsGrVkAttachmentDescInfo = AttachmentDescInfo;
pub type SkiaRsGrVkRenderPassCoreDesc = RenderPassCoreDesc;
pub type SkiaRsGrVkYcbcrConversionInfo = YcbcrConversionInfo;
pub type SkiaRsGrVkImmutableSamplerInfoData = ImmutableSamplerInfoData;
pub type SkiaRsGrVkVulkanTextureInfoData = VulkanTextureInfoData;
pub type SkiaRsGrVkImageMemoryBarrierPlan = ImageMemoryBarrierPlan;
pub type SkiaRsGrVkDescriptorDataInput = DescriptorDataInput;
pub type SkiaRsGrVkEnabledFeaturesData = EnabledFeaturesData;
pub type SkiaRsGrVkPhysicalDeviceCapsInput = PhysicalDeviceCapsInput;
pub type SkiaRsGrVkVulkanCapsInitOutput = VulkanCapsInitOutput;
pub type SkiaRsGrVkFormatSupportPair = FormatSupportPair;
pub type SkiaRsGrVkTextureUsageAndTiling = TextureUsageAndTiling;
pub type SkiaRsGrVkExtractedGraphicsDescs = ExtractedGraphicsDescs;
pub type SkiaRsGrVkTextureResourceKeyWords = VkTextureResourceKeyWords;
pub type SkiaRsGrVkVulkanBufferCreatePlan = VulkanBufferCreatePlan;
pub type SkiaRsGrVkBufferAccessBarrierPlan = BufferAccessBarrierPlan;
pub type SkiaRsGrVkVulkanImageCreatePlan = VulkanImageCreatePlan;

pub type SkiaRsGrVkPipelineCacheStoreCb =
    unsafe extern "C" fn(ctx: *mut c_void, data: *const u8, len: usize);

// ============================================================================
// Internal Graphite-Specific Vulkan C ABI Structs & Direct Dispatch
// (Skipped by `gen-ffi-headers`)
// ============================================================================

mod gr_vk_abi {
    use core::ffi::c_void;

    use crate::gpu_vk_shared::vk_abi::{
        VkExtent3D, VkImageFormatProperties, VkImageSubresourceLayers, VkImageSubresourceRange,
        VkOffset3D,
    };

    pub const VK_INCOMPLETE: i32 = 5;
    pub const VK_ERROR_FORMAT_NOT_SUPPORTED: i32 = -11;
    pub const VK_API_VERSION_1_3: u32 = (1 << 22) | (3 << 12);

    pub const VK_STRUCTURE_TYPE_ATTACHMENT_DESCRIPTION_2: u32 = 1000109000;
    pub const VK_STRUCTURE_TYPE_ATTACHMENT_REFERENCE_2: u32 = 1000109001;
    pub const VK_STRUCTURE_TYPE_SUBPASS_DESCRIPTION_2: u32 = 1000109002;
    pub const VK_STRUCTURE_TYPE_SUBPASS_DEPENDENCY_2: u32 = 1000109003;
    pub const VK_STRUCTURE_TYPE_RENDER_PASS_CREATE_INFO_2: u32 = 1000109004;
    pub const VK_STRUCTURE_TYPE_MULTISAMPLED_RENDER_TO_SINGLE_SAMPLED_INFO_EXT: u32 = 1000376002;
    pub const VK_STRUCTURE_TYPE_SUBPASS_DESCRIPTION_DEPTH_STENCIL_RESOLVE: u32 = 1000199001;
    pub const VK_STRUCTURE_TYPE_HOST_IMAGE_COPY_DEVICE_PERFORMANCE_QUERY: u32 = 1000270009;
    pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_IMAGE_FORMAT_INFO_2: u32 = 1000059004;
    pub const VK_STRUCTURE_TYPE_IMAGE_FORMAT_PROPERTIES_2: u32 = 1000059003;
    pub const VK_STRUCTURE_TYPE_HOST_IMAGE_LAYOUT_TRANSITION_INFO: u32 = 1000270006;
    pub const VK_STRUCTURE_TYPE_MEMORY_TO_IMAGE_COPY: u32 = 1000270002;
    pub const VK_STRUCTURE_TYPE_COPY_MEMORY_TO_IMAGE_INFO: u32 = 1000270005;

    pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_1_FEATURES: u32 = 49;
    pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_3_FEATURES: u32 = 53;
    pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_4_FEATURES: u32 = 55;
    pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PIPELINE_CREATION_CACHE_CONTROL_FEATURES: u32 =
        1000297000;
    pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SUBGROUP_SIZE_CONTROL_FEATURES: u32 = 1000225002;
    pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_MAXIMAL_RECONVERGENCE_FEATURES_KHR: u32 =
        1000434000;
    pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SAMPLER_YCBCR_CONVERSION_FEATURES: u32 = 1000156004;
    pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_FAULT_FEATURES_EXT: u32 = 1000341000;
    pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_BLEND_OPERATION_ADVANCED_FEATURES_EXT: u32 =
        1000148000;
    pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_RASTERIZATION_ORDER_ATTACHMENT_ACCESS_FEATURES_EXT:
        u32 = 1000342000;
    pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_EXTENDED_DYNAMIC_STATE_FEATURES_EXT: u32 =
        1000267000;
    pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_EXTENDED_DYNAMIC_STATE_2_FEATURES_EXT: u32 =
        1000377000;
    pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VERTEX_INPUT_DYNAMIC_STATE_FEATURES_EXT: u32 =
        1000352000;
    pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_GRAPHICS_PIPELINE_LIBRARY_FEATURES_EXT: u32 =
        1000320000;
    pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_MULTISAMPLED_RENDER_TO_SINGLE_SAMPLED_FEATURES_EXT:
        u32 = 1000376000;
    pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_HOST_IMAGE_COPY_FEATURES: u32 = 1000270000;
    pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_FRAME_BOUNDARY_FEATURES_EXT: u32 = 1000375000;
    pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_RGBA10X6_FORMATS_FEATURES_EXT: u32 = 1000344000;
    pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PROTECTED_MEMORY_FEATURES: u32 = 1000145001;
    pub const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PIPELINE_PROTECTED_ACCESS_FEATURES: u32 =
        1000466000;

    pub const VK_IMAGE_CREATE_MULTISAMPLED_RENDER_TO_SINGLE_SAMPLED_BIT_EXT: u32 = 0x0004_0000;
    pub const VK_IMAGE_USAGE_TRANSFER_SRC_BIT: u32 = 0x0000_0001;
    pub const VK_IMAGE_USAGE_TRANSFER_DST_BIT: u32 = 0x0000_0002;
    pub const VK_IMAGE_USAGE_SAMPLED_BIT: u32 = 0x0000_0004;
    pub const VK_IMAGE_USAGE_HOST_TRANSFER_BIT: u32 = 0x0040_0000;
    pub const VK_FORMAT_FEATURE_SAMPLED_IMAGE_BIT: u32 = 0x0000_0001;
    pub const VK_IMAGE_LAYOUT_UNDEFINED: u32 = 0;
    pub const VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL: u32 = 5;
    pub const VK_IMAGE_TYPE_2D: u32 = 1;
    pub const VK_IMAGE_VIEW_TYPE_2D: u32 = 1;
    pub const VK_IMAGE_TILING_OPTIMAL: u32 = 0;
    pub const VK_SHARING_MODE_EXCLUSIVE: u32 = 0;
    pub const VK_PIPELINE_BIND_POINT_GRAPHICS: u32 = 0;
    pub const VK_SAMPLE_COUNT_1_BIT: u32 = 1;

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct VkAttachmentDescription2 {
        pub s_type: u32,
        pub p_next: *const c_void,
        pub flags: u32,
        pub format: u32,
        pub samples: u32,
        pub load_op: u32,
        pub store_op: u32,
        pub stencil_load_op: u32,
        pub stencil_store_op: u32,
        pub initial_layout: u32,
        pub final_layout: u32,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct VkAttachmentReference2 {
        pub s_type: u32,
        pub p_next: *const c_void,
        pub attachment: u32,
        pub layout: u32,
        pub aspect_mask: u32,
    }

    #[repr(C)]
    pub struct VkSubpassDescription2 {
        pub s_type: u32,
        pub p_next: *const c_void,
        pub flags: u32,
        pub pipeline_bind_point: u32,
        pub view_mask: u32,
        pub input_attachment_count: u32,
        pub p_input_attachments: *const VkAttachmentReference2,
        pub color_attachment_count: u32,
        pub p_color_attachments: *const VkAttachmentReference2,
        pub p_resolve_attachments: *const VkAttachmentReference2,
        pub p_depth_stencil_attachment: *const VkAttachmentReference2,
        pub preserve_attachment_count: u32,
        pub p_preserve_attachments: *const u32,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    pub struct VkSubpassDependency2 {
        pub s_type: u32,
        pub p_next: *const c_void,
        pub src_subpass: u32,
        pub dst_subpass: u32,
        pub src_stage_mask: u32,
        pub dst_stage_mask: u32,
        pub src_access_mask: u32,
        pub dst_access_mask: u32,
        pub dependency_flags: u32,
        pub view_offset: i32,
    }

    #[repr(C)]
    pub struct VkRenderPassCreateInfo2 {
        pub s_type: u32,
        pub p_next: *const c_void,
        pub flags: u32,
        pub attachment_count: u32,
        pub p_attachments: *const VkAttachmentDescription2,
        pub subpass_count: u32,
        pub p_subpasses: *const VkSubpassDescription2,
        pub dependency_count: u32,
        pub p_dependencies: *const VkSubpassDependency2,
        pub correlated_view_mask_count: u32,
        pub p_correlated_view_masks: *const u32,
    }

    #[repr(C)]
    pub struct VkMultisampledRenderToSingleSampledInfoEXT {
        pub s_type: u32,
        pub p_next: *const c_void,
        pub multisampled_render_to_single_sampled_enable: u32,
        pub rasterization_samples: u32,
    }

    #[repr(C)]
    pub struct VkSubpassDescriptionDepthStencilResolve {
        pub s_type: u32,
        pub p_next: *const c_void,
        pub depth_resolve_mode: u32,
        pub stencil_resolve_mode: u32,
        pub p_depth_stencil_resolve_attachment: *const VkAttachmentReference2,
    }

    #[repr(C)]
    pub struct VkHostImageCopyDevicePerformanceQuery {
        pub s_type: u32,
        pub p_next: *mut c_void,
        pub optimal_device_access: u32,
        pub identical_memory_layout: u32,
    }

    #[repr(C)]
    pub struct VkPhysicalDeviceImageFormatInfo2 {
        pub s_type: u32,
        pub p_next: *const c_void,
        pub format: u32,
        pub image_type: u32,
        pub tiling: u32,
        pub usage: u32,
        pub flags: u32,
    }

    #[repr(C)]
    pub struct VkImageFormatProperties2 {
        pub s_type: u32,
        pub p_next: *mut c_void,
        pub image_format_properties: VkImageFormatProperties,
    }

    #[repr(C)]
    pub struct VkHostImageLayoutTransitionInfo {
        pub s_type: u32,
        pub p_next: *const c_void,
        pub image: u64,
        pub old_layout: u32,
        pub new_layout: u32,
        pub subresource_range: VkImageSubresourceRange,
    }

    #[repr(C)]
    pub struct VkMemoryToImageCopy {
        pub s_type: u32,
        pub p_next: *const c_void,
        pub p_host_pointer: *const c_void,
        pub memory_row_length: u32,
        pub memory_image_height: u32,
        pub image_subresource: VkImageSubresourceLayers,
        pub image_offset: VkOffset3D,
        pub image_extent: VkExtent3D,
    }

    #[repr(C)]
    pub struct VkCopyMemoryToImageInfo {
        pub s_type: u32,
        pub p_next: *const c_void,
        pub flags: u32,
        pub dst_image: u64,
        pub dst_image_layout: u32,
        pub region_count: u32,
        pub p_regions: *const VkMemoryToImageCopy,
    }

    #[inline]
    pub unsafe fn read_u32_at(base: *const c_void, byte_offset: usize) -> u32 {
        ptr_read_unaligned_u32((base as *const u8).add(byte_offset))
    }

    #[inline]
    unsafe fn ptr_read_unaligned_u32(p: *const u8) -> u32 {
        core::ptr::read_unaligned(p as *const u32)
    }
}

// ============================================================================
// Helper
// ============================================================================

unsafe fn write_str_to_c(s: &str, out_buf: *mut u8, out_cap: usize) -> usize {
    let bytes = s.as_bytes();
    if !out_buf.is_null() && out_cap > 0 {
        let n = bytes.len().min(out_cap);
        ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, n);
    }
    bytes.len()
}

unsafe fn query_efficient_with_host_copy(
    fns: *const c_void,
    phys_dev: *mut c_void,
    vk_format: u32,
    supports_host_image_copy: bool,
) -> bool {
    if !supports_host_image_copy || vk_format == 0 || fns.is_null() || phys_dev.is_null() {
        return false;
    }
    type PfnGetImgFmtProps2 = unsafe extern "system" fn(
        *mut c_void,
        *const gr_vk_abi::VkPhysicalDeviceImageFormatInfo2,
        *mut gr_vk_abi::VkImageFormatProperties2,
    ) -> i32;
    let Some(func) = vk_abi::load_fn::<PfnGetImgFmtProps2>(
        fns,
        VkProcSlot::GetPhysicalDeviceImageFormatProperties2,
    ) else {
        return false;
    };
    let mut perf_query = gr_vk_abi::VkHostImageCopyDevicePerformanceQuery {
        s_type: gr_vk_abi::VK_STRUCTURE_TYPE_HOST_IMAGE_COPY_DEVICE_PERFORMANCE_QUERY,
        p_next: ptr::null_mut(),
        optimal_device_access: 0,
        identical_memory_layout: 0,
    };
    let info = gr_vk_abi::VkPhysicalDeviceImageFormatInfo2 {
        s_type: gr_vk_abi::VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_IMAGE_FORMAT_INFO_2,
        p_next: ptr::null(),
        format: vk_format,
        image_type: gr_vk_abi::VK_IMAGE_TYPE_2D,
        tiling: gr_vk_abi::VK_IMAGE_TILING_OPTIMAL,
        usage: gr_vk_abi::VK_IMAGE_USAGE_TRANSFER_SRC_BIT
            | gr_vk_abi::VK_IMAGE_USAGE_TRANSFER_DST_BIT
            | gr_vk_abi::VK_IMAGE_USAGE_SAMPLED_BIT
            | gr_vk_abi::VK_IMAGE_USAGE_HOST_TRANSFER_BIT,
        flags: 0,
    };
    let mut props2 = gr_vk_abi::VkImageFormatProperties2 {
        s_type: gr_vk_abi::VK_STRUCTURE_TYPE_IMAGE_FORMAT_PROPERTIES_2,
        p_next: (&mut perf_query as *mut gr_vk_abi::VkHostImageCopyDevicePerformanceQuery)
            as *mut c_void,
        image_format_properties: vk_abi::VkImageFormatProperties::default(),
    };
    func(phys_dev, &info, &mut props2) == vk_abi::VK_SUCCESS && perf_query.identical_memory_layout != 0
}

unsafe fn query_supported_sample_counts(
    fns: *const c_void,
    phys_dev: *mut c_void,
    vk_format: u32,
    usage: u32,
    avoid_msaa: bool,
    msrtss_support: bool,
) -> u8 {
    if fns.is_null() || phys_dev.is_null() {
        return 0;
    }
    type PfnGetImgFmtProps = unsafe extern "system" fn(
        *mut c_void,
        u32,
        u32,
        u32,
        u32,
        u32,
        *mut vk_abi::VkImageFormatProperties,
    ) -> i32;
    let Some(func) = vk_abi::load_fn::<PfnGetImgFmtProps>(
        fns,
        VkProcSlot::GetPhysicalDeviceImageFormatProperties,
    ) else {
        return 0;
    };

    let mut base_props = vk_abi::VkImageFormatProperties::default();
    let base_result = func(
        phys_dev,
        vk_format,
        gr_vk_abi::VK_IMAGE_TYPE_2D,
        gr_vk_abi::VK_IMAGE_TILING_OPTIMAL,
        usage,
        0,
        &mut base_props,
    );
    if base_result != vk_abi::VK_SUCCESS {
        return 0;
    }

    let pre = caps::filter_supported_sample_counts(
        base_result,
        base_props.sample_counts,
        avoid_msaa,
        msrtss_support,
        false,
        vk_abi::VK_SUCCESS,
        0,
    );

    let mut msrtss_performed = false;
    let mut msrtss_result = vk_abi::VK_SUCCESS;
    let mut msrtss_samples = gr_vk_abi::VK_SAMPLE_COUNT_1_BIT;
    if msrtss_support && (pre.sample_counts as u32) > gr_vk_abi::VK_SAMPLE_COUNT_1_BIT {
        msrtss_performed = true;
        let mut msrtss_props = vk_abi::VkImageFormatProperties {
            sample_counts: gr_vk_abi::VK_SAMPLE_COUNT_1_BIT,
            ..Default::default()
        };
        msrtss_result = func(
            phys_dev,
            vk_format,
            gr_vk_abi::VK_IMAGE_TYPE_2D,
            gr_vk_abi::VK_IMAGE_TILING_OPTIMAL,
            usage,
            gr_vk_abi::VK_IMAGE_CREATE_MULTISAMPLED_RENDER_TO_SINGLE_SAMPLED_BIT_EXT,
            &mut msrtss_props,
        );
        msrtss_samples = msrtss_props.sample_counts;
        if msrtss_result != vk_abi::VK_SUCCESS
            && msrtss_result != gr_vk_abi::VK_ERROR_FORMAT_NOT_SUPPORTED
        {
            return 0;
        }
    }

    let final_res = caps::filter_supported_sample_counts(
        base_result,
        base_props.sample_counts,
        avoid_msaa,
        msrtss_support,
        msrtss_performed,
        msrtss_result,
        msrtss_samples,
    );
    if final_res.failed {
        0
    } else {
        final_res.sample_counts
    }
}

unsafe fn query_texture_support_for_tiling(
    fns: *const c_void,
    phys_dev: *mut c_void,
    tf: TextureFormat,
    tiling: Tiling,
    optimal_features: u32,
    linear_features: u32,
    supports_host_image_copy: bool,
    avoid_msaa: bool,
    msrtss_support: bool,
) -> FormatSupportPair {
    let feature_flags = match tiling {
        Tiling::Optimal => optimal_features,
        Tiling::Linear => linear_features,
    };
    let qplan =
        caps::plan_texture_support_queries(tf, tiling, feature_flags, supports_host_image_copy);
    let efficient_host_copy = if qplan.needs_host_copy_query {
        query_efficient_with_host_copy(fns, phys_dev, qplan.vk_format, supports_host_image_copy)
    } else {
        false
    };
    let optimal_samples = if qplan.needs_sample_count_query {
        query_supported_sample_counts(
            fns,
            phys_dev,
            qplan.vk_format,
            qplan.render_usage_flags,
            avoid_msaa,
            msrtss_support,
        )
    } else {
        0
    };
    caps::compute_texture_support(
        tf,
        tiling,
        feature_flags,
        optimal_samples,
        efficient_host_copy,
        msrtss_support,
    )
}

// ============================================================================
// 1. VulkanGraphiteUtils (`src/gpu/graphite/vk/VulkanGraphiteUtils.cpp`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_create_shader_module(
    ctx: *const SkiaRsVkDeviceCtx,
    spirv_words: *const u32,
    word_count: usize,
    out_module: *mut u64,
) -> bool {
    if ctx.is_null() || out_module.is_null() {
        return false;
    }
    *out_module = 0;
    let c = &*ctx;
    type PfnCreateShaderModule = unsafe extern "system" fn(
        *mut c_void,
        *const vk_abi::VkShaderModuleCreateInfo,
        *const c_void,
        *mut u64,
    ) -> i32;
    let Some(func) = vk_abi::load_fn::<PfnCreateShaderModule>(c.fns, VkProcSlot::CreateShaderModule)
    else {
        return false;
    };
    let ci = vk_abi::VkShaderModuleCreateInfo {
        s_type: vk_abi::VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO,
        p_next: ptr::null(),
        flags: 0,
        code_size: word_count * core::mem::size_of::<u32>(),
        p_code: spirv_words,
    };
    let mut module = 0u64;
    let res = func(c.device, &ci, ptr::null(), &mut module);
    vk_abi::check_vk_result(c, res, b"CreateShaderModule\0", true);
    if res != vk_abi::VK_SUCCESS {
        return false;
    }
    *out_module = module;
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_create_descriptor_set_layout(
    ctx: *const SkiaRsVkDeviceCtx,
    descriptors: *const DescriptorDataInput,
    immutable_samplers: *const u64,
    count: usize,
    out_layout: *mut u64,
) -> bool {
    if ctx.is_null() || out_layout.is_null() {
        return false;
    }
    let c = &*ctx;
    type PfnCreateDsl = unsafe extern "system" fn(
        *mut c_void,
        *const vk_abi::VkDescriptorSetLayoutCreateInfo,
        *const c_void,
        *mut u64,
    ) -> i32;
    let Some(func) = vk_abi::load_fn::<PfnCreateDsl>(c.fns, VkProcSlot::CreateDescriptorSetLayout)
    else {
        return false;
    };

    let desc_slice = if descriptors.is_null() || count == 0 {
        &[]
    } else {
        slice::from_raw_parts(descriptors, count)
    };
    let planned = utils::plan_descriptor_set_layout_bindings(desc_slice);
    let mut bindings = Vec::with_capacity(planned.len());
    for p in &planned {
        let imm_ptr = if !immutable_samplers.is_null()
            && (p.source_index as usize) < count
            && *immutable_samplers.add(p.source_index as usize) != 0
        {
            immutable_samplers.add(p.source_index as usize)
        } else {
            ptr::null()
        };
        bindings.push(vk_abi::VkDescriptorSetLayoutBinding {
            binding: p.binding,
            descriptor_type: p.descriptor_type,
            descriptor_count: p.descriptor_count,
            stage_flags: p.stage_flags,
            p_immutable_samplers: imm_ptr,
        });
    }

    let ci = vk_abi::VkDescriptorSetLayoutCreateInfo {
        s_type: vk_abi::VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO,
        p_next: ptr::null(),
        flags: 0,
        binding_count: bindings.len() as u32,
        p_bindings: bindings.as_ptr(),
    };
    let res = func(c.device, &ci, ptr::null(), out_layout);
    vk_abi::check_vk_result(c, res, b"CreateDescriptorSetLayout\0", true);
    res == vk_abi::VK_SUCCESS
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_vk_core_vk_format_to_texture_format(vk_format: u32) -> u8 {
    utils::vk_format_to_texture_format(vk_format) as u8
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_vk_core_texture_format_to_vk_format(format: u8) -> u32 {
    let tf = TextureFormat::from_u8(format).unwrap_or(TextureFormat::Unsupported);
    utils::texture_format_to_vk_format(tf)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_vk_core_get_vk_image_aspect_flags(format: u8) -> u32 {
    let tf = TextureFormat::from_u8(format).unwrap_or(TextureFormat::Unsupported);
    utils::get_vk_image_aspect_flags(tf)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_vk_core_ds_type_to_vk_ds(ds_type: u8) -> u32 {
    let dt = DescriptorType::from_u8(ds_type).unwrap_or(DescriptorType::UniformBuffer);
    utils::ds_type_enum_to_vk_ds(dt)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_vk_core_pipeline_stage_to_vk_shader_stage(
    stage_flags: u8,
) -> u32 {
    utils::pipeline_stage_flags_to_vk_shader_stage_flags(stage_flags)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_vk_core_pipeline_stage_to_vk_pipeline_stage(
    stage_flags: u8,
) -> u32 {
    utils::pipeline_stage_flags_to_vk_pipeline_stage_flags(stage_flags)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_vk_core_image_layout_to_src_stage(
    layout: u32,
    shader_read_only_src_stage_mask: u32,
) -> u32 {
    utils::vk_image_layout_to_pipeline_src_stage_flags(layout, shader_read_only_src_stage_mask)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_vk_core_image_layout_to_src_access(
    layout: u32,
    usage_flags: u32,
) -> u32 {
    utils::vk_image_layout_to_src_access_mask(layout, usage_flags)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_plan_image_memory_barrier(
    shared_context_queue_index: u32,
    sharing_mode: u32,
    image_usage_flags: u32,
    aspect_mask: u32,
    current_layout: u32,
    current_queue_index: u32,
    new_layout: u32,
    dst_access_mask: u32,
    new_queue_family_index: u32,
    out_plan: *mut ImageMemoryBarrierPlan,
) {
    if out_plan.is_null() {
        return;
    }
    *out_plan = utils::plan_image_memory_barrier(
        shared_context_queue_index,
        sharing_mode,
        image_usage_flags,
        aspect_mask,
        current_layout,
        current_queue_index,
        new_layout,
        dst_access_mask,
        new_queue_family_index,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_rp_will_load_msaa_from_resolve(
    desc: *const RenderPassCoreDesc,
) -> bool {
    if desc.is_null() {
        return false;
    }
    utils::render_pass_desc_will_load_msaa_from_resolve(&*desc)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_rp_will_implicitly_load_msaa(
    desc: *const RenderPassCoreDesc,
) -> bool {
    if desc.is_null() {
        return false;
    }
    utils::render_pass_desc_will_implicitly_load_msaa(&*desc)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_make_pipeline_compatible_rp(
    desc: *const RenderPassCoreDesc,
    out_desc: *mut RenderPassCoreDesc,
) {
    if desc.is_null() || out_desc.is_null() {
        return;
    }
    *out_desc = utils::make_pipeline_compatible_render_pass(&*desc);
}

// ============================================================================
// 2. VulkanYcbcrConversion (`src/gpu/graphite/vk/VulkanYcbcrConversion.cpp`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_create_ycbcr_conversion(
    ctx: *const SkiaRsVkDeviceCtx,
    create_info: *const c_void,
    out_conversion: *mut u64,
) -> bool {
    if ctx.is_null() || create_info.is_null() || out_conversion.is_null() {
        return false;
    }
    *out_conversion = 0;
    let c = &*ctx;
    type PfnCreateYcbcr =
        unsafe extern "system" fn(*mut c_void, *const c_void, *const c_void, *mut u64) -> i32;
    let Some(func) =
        vk_abi::load_fn::<PfnCreateYcbcr>(c.fns, VkProcSlot::CreateSamplerYcbcrConversion)
    else {
        return false;
    };
    let mut conv = 0u64;
    let res = func(c.device, create_info, ptr::null(), &mut conv);
    vk_abi::check_vk_result(c, res, b"CreateSamplerYcbcrConversion\0", true);
    if res != vk_abi::VK_SUCCESS {
        return false;
    }
    *out_conversion = conv;
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_destroy_ycbcr_conversion(
    ctx: *const SkiaRsVkDeviceCtx,
    conversion: u64,
) {
    if ctx.is_null() || conversion == 0 {
        return;
    }
    let c = &*ctx;
    type PfnDestroyYcbcr = unsafe extern "system" fn(*mut c_void, u64, *const c_void);
    if let Some(func) =
        vk_abi::load_fn::<PfnDestroyYcbcr>(c.fns, VkProcSlot::DestroySamplerYcbcrConversion)
    {
        func(c.device, conversion, ptr::null());
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_ycbcr_to_immutable_sampler_info(
    info: *const YcbcrConversionInfo,
    out_info: *mut ImmutableSamplerInfoData,
) {
    if info.is_null() || out_info.is_null() {
        return;
    }
    *out_info = ycbcr::to_immutable_sampler_info(&*info);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_ycbcr_from_immutable_sampler_info(
    info: ImmutableSamplerInfoData,
    out_info: *mut YcbcrConversionInfo,
) {
    if out_info.is_null() {
        return;
    }
    *out_info = ycbcr::from_immutable_sampler_info(info);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_ycbcr_info_to_string(
    info: *const YcbcrConversionInfo,
    out_buf: *mut u8,
    out_cap: usize,
) -> usize {
    if info.is_null() {
        return 0;
    }
    let s = ycbcr::info_to_string(&*info);
    write_str_to_c(&s, out_buf, out_cap)
}

// ============================================================================
// 3. VulkanTextureInfo / BackendTexture / BackendSemaphore
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_texture_info_view_format(
    info: *const VulkanTextureInfoData,
) -> u8 {
    if info.is_null() {
        return TextureFormat::Unsupported as u8;
    }
    (*info).view_format() as u8
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_texture_info_is_compatible(
    lhs: *const VulkanTextureInfoData,
    rhs: *const VulkanTextureInfoData,
    require_exact: bool,
) -> bool {
    if lhs.is_null() || rhs.is_null() {
        return false;
    }
    (*lhs).is_compatible(&*rhs, require_exact)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_texture_info_to_backend_string(
    info: *const VulkanTextureInfoData,
    out_buf: *mut u8,
    out_cap: usize,
) -> usize {
    if info.is_null() {
        return 0;
    }
    let s = (*info).to_backend_string();
    write_str_to_c(&s, out_buf, out_cap)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_vk_core_is_valid_vulkan_backend(
    is_valid: bool,
    backend_api: u32,
) -> bool {
    texture_info::is_valid_vulkan_backend(is_valid, backend_api)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_vk_core_backend_texture_handles_equal(
    lhs_image: u64,
    rhs_image: u64,
) -> bool {
    texture_info::backend_texture_handles_equal(lhs_image, rhs_image)
}

// ============================================================================
// 4. VulkanCaps (`src/gpu/graphite/vk/VulkanCaps.cpp`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_parse_enabled_features(
    features: *const c_void,
    physical_device_version: u32,
    out: *mut EnabledFeaturesData,
) {
    if out.is_null() {
        return;
    }
    let mut enabled = EnabledFeaturesData::default();
    if !features.is_null() {
        // Offsets verified against vulkan_core.h:
        // VkPhysicalDeviceFeatures2.features.dualSrcBlend = 44, occlusionQueryPrecise = 108.
        enabled.dual_src_blend = gr_vk_abi::read_u32_at(features, 44) != 0;
        enabled.occlusion_query_precise = gr_vk_abi::read_u32_at(features, 108) != 0;

        if physical_device_version >= gr_vk_abi::VK_API_VERSION_1_3 {
            enabled.extended_dynamic_state = true;
            enabled.extended_dynamic_state_2 = true;
        }

        let base = features as *const vk_abi::VkBaseInStructure;
        let mut p_next = (*base).p_next;
        while !p_next.is_null() {
            let p = p_next as *const c_void;
            match (*p_next).s_type {
                gr_vk_abi::VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_1_FEATURES => {
                    enabled.sampler_ycbcr_conversion = gr_vk_abi::read_u32_at(p, 56) != 0;
                }
                gr_vk_abi::VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_3_FEATURES => {
                    enabled.pipeline_creation_cache_control = gr_vk_abi::read_u32_at(p, 28) != 0;
                    enabled.subgroup_size_control = gr_vk_abi::read_u32_at(p, 44) != 0;
                }
                gr_vk_abi::VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_4_FEATURES => {
                    enabled.pipeline_protected_access = gr_vk_abi::read_u32_at(p, 84) != 0;
                    enabled.host_image_copy = gr_vk_abi::read_u32_at(p, 92) != 0;
                }
                gr_vk_abi::VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PIPELINE_CREATION_CACHE_CONTROL_FEATURES => {
                    enabled.pipeline_creation_cache_control = gr_vk_abi::read_u32_at(p, 16) != 0;
                }
                gr_vk_abi::VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SUBGROUP_SIZE_CONTROL_FEATURES => {
                    enabled.subgroup_size_control = gr_vk_abi::read_u32_at(p, 16) != 0;
                }
                gr_vk_abi::VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_MAXIMAL_RECONVERGENCE_FEATURES_KHR => {
                    enabled.shader_maximal_reconvergence = gr_vk_abi::read_u32_at(p, 16) != 0;
                }
                gr_vk_abi::VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SAMPLER_YCBCR_CONVERSION_FEATURES => {
                    enabled.sampler_ycbcr_conversion = gr_vk_abi::read_u32_at(p, 16) != 0;
                }
                gr_vk_abi::VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_FAULT_FEATURES_EXT => {
                    enabled.device_fault = gr_vk_abi::read_u32_at(p, 16) != 0;
                }
                gr_vk_abi::VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_BLEND_OPERATION_ADVANCED_FEATURES_EXT => {
                    enabled.advanced_blend_modes = true;
                    enabled.coherent_advanced_blend_modes = gr_vk_abi::read_u32_at(p, 16) == 1;
                }
                gr_vk_abi::VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_RASTERIZATION_ORDER_ATTACHMENT_ACCESS_FEATURES_EXT => {
                    enabled.rasterization_order_color_attachment_access =
                        gr_vk_abi::read_u32_at(p, 16) != 0;
                }
                gr_vk_abi::VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_EXTENDED_DYNAMIC_STATE_FEATURES_EXT => {
                    enabled.extended_dynamic_state = gr_vk_abi::read_u32_at(p, 16) != 0;
                }
                gr_vk_abi::VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_EXTENDED_DYNAMIC_STATE_2_FEATURES_EXT => {
                    enabled.extended_dynamic_state_2 = gr_vk_abi::read_u32_at(p, 16) != 0;
                }
                gr_vk_abi::VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VERTEX_INPUT_DYNAMIC_STATE_FEATURES_EXT => {
                    enabled.vertex_input_dynamic_state = gr_vk_abi::read_u32_at(p, 16) != 0;
                }
                gr_vk_abi::VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_GRAPHICS_PIPELINE_LIBRARY_FEATURES_EXT => {
                    enabled.graphics_pipeline_library = gr_vk_abi::read_u32_at(p, 16) != 0;
                }
                gr_vk_abi::VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_MULTISAMPLED_RENDER_TO_SINGLE_SAMPLED_FEATURES_EXT => {
                    enabled.multisampled_render_to_single_sampled =
                        gr_vk_abi::read_u32_at(p, 16) != 0;
                }
                gr_vk_abi::VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_HOST_IMAGE_COPY_FEATURES => {
                    enabled.host_image_copy = gr_vk_abi::read_u32_at(p, 16) != 0;
                }
                gr_vk_abi::VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_FRAME_BOUNDARY_FEATURES_EXT => {
                    enabled.frame_boundary = gr_vk_abi::read_u32_at(p, 16) != 0;
                }
                gr_vk_abi::VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_RGBA10X6_FORMATS_FEATURES_EXT => {
                    enabled.format_rgba10x6_without_ycbcr_sampler =
                        gr_vk_abi::read_u32_at(p, 16) != 0;
                }
                gr_vk_abi::VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PROTECTED_MEMORY_FEATURES => {
                    enabled.protected_memory = gr_vk_abi::read_u32_at(p, 16) != 0;
                }
                gr_vk_abi::VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PIPELINE_PROTECTED_ACCESS_FEATURES => {
                    enabled.pipeline_protected_access = gr_vk_abi::read_u32_at(p, 16) != 0;
                }
                _ => {}
            }
            p_next = (*p_next).p_next;
        }
    }
    *out = enabled;
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_vk_core_fallback_driver_id(
    vendor_id: u32,
    is_windows: bool,
) -> u32 {
    caps::fallback_driver_id_for_vendor(vendor_id, is_windows)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_compute_caps_init(
    input: *const PhysicalDeviceCapsInput,
    features: *const EnabledFeaturesData,
    memory_type_flags: *const u32,
    memory_type_count: usize,
    out: *mut VulkanCapsInitOutput,
) {
    if input.is_null() || features.is_null() || out.is_null() {
        return;
    }
    let mem_slice = if memory_type_flags.is_null() || memory_type_count == 0 {
        &[]
    } else {
        slice::from_raw_parts(memory_type_flags, memory_type_count)
    };
    *out = caps::compute_vulkan_caps_init(&*input, &*features, mem_slice);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_init_format_table(
    fns: *const c_void,
    phys_dev: *mut c_void,
    protected_support: bool,
    vendor_id: u32,
    format_rgba10x6_without_ycbcr: bool,
    supports_host_image_copy: bool,
    avoid_msaa: bool,
    msrtss_support: bool,
    out_optimal: *mut FormatSupportPair,
    out_linear: *mut FormatSupportPair,
    format_count: usize,
) {
    if fns.is_null() || phys_dev.is_null() || out_optimal.is_null() || out_linear.is_null() {
        return;
    }
    type PfnGetFmtProps =
        unsafe extern "system" fn(*mut c_void, u32, *mut vk_abi::VkFormatProperties);
    let Some(get_fmt_props) =
        vk_abi::load_fn::<PfnGetFmtProps>(fns, VkProcSlot::GetPhysicalDeviceFormatProperties)
    else {
        return;
    };

    for i in 0..format_count {
        let tf = TextureFormat::from_u8(i as u8).unwrap_or(TextureFormat::Unsupported);
        if caps::is_format_disabled_in_table(
            tf,
            protected_support,
            vendor_id,
            format_rgba10x6_without_ycbcr,
        ) {
            continue;
        }
        let mut fmt_props = vk_abi::VkFormatProperties::default();
        if tf == TextureFormat::External {
            fmt_props.optimal_tiling_features = gr_vk_abi::VK_FORMAT_FEATURE_SAMPLED_IMAGE_BIT;
        } else {
            let vk_fmt = utils::texture_format_to_vk_format(tf);
            get_fmt_props(phys_dev, vk_fmt, &mut fmt_props);
        }
        *out_optimal.add(i) = query_texture_support_for_tiling(
            fns,
            phys_dev,
            tf,
            Tiling::Optimal,
            fmt_props.optimal_tiling_features,
            fmt_props.linear_tiling_features,
            supports_host_image_copy,
            avoid_msaa,
            msrtss_support,
        );
        *out_linear.add(i) = query_texture_support_for_tiling(
            fns,
            phys_dev,
            tf,
            Tiling::Linear,
            fmt_props.optimal_tiling_features,
            fmt_props.linear_tiling_features,
            supports_host_image_copy,
            avoid_msaa,
            msrtss_support,
        );
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_get_texture_support(
    fns: *const c_void,
    phys_dev: *mut c_void,
    format: u8,
    tiling: u8,
    optimal_features: u32,
    linear_features: u32,
    supports_host_image_copy: bool,
    avoid_msaa: bool,
    msrtss_support: bool,
    out: *mut FormatSupportPair,
) {
    if out.is_null() {
        return;
    }
    let tf = TextureFormat::from_u8(format).unwrap_or(TextureFormat::Unsupported);
    let tl = Tiling::from_u8(tiling).unwrap_or(Tiling::Optimal);
    *out = query_texture_support_for_tiling(
        fns,
        phys_dev,
        tf,
        tl,
        optimal_features,
        linear_features,
        supports_host_image_copy,
        avoid_msaa,
        msrtss_support,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_get_supported_sample_counts(
    fns: *const c_void,
    phys_dev: *mut c_void,
    vk_format: u32,
    usage: u32,
    avoid_msaa: bool,
    msrtss_support: bool,
) -> u8 {
    query_supported_sample_counts(fns, phys_dev, vk_format, usage, avoid_msaa, msrtss_support)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_is_efficient_with_host_copy(
    fns: *const c_void,
    phys_dev: *mut c_void,
    vk_format: u32,
    supports_host_image_copy: bool,
) -> bool {
    query_efficient_with_host_copy(fns, phys_dev, vk_format, supports_host_image_copy)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_get_texture_usage(
    vk_info: *const VulkanTextureInfoData,
    msrtss_support: bool,
    out: *mut TextureUsageAndTiling,
) {
    if vk_info.is_null() || out.is_null() {
        return;
    }
    *out = caps::get_texture_usage(&*vk_info, msrtss_support);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_build_default_texture_info(
    usage: u8,
    format: u8,
    sample_count: u8,
    mipmapped: bool,
    is_protected: bool,
    discardable: bool,
    supports_memoryless_attachments: bool,
    out: *mut VulkanTextureInfoData,
) {
    if out.is_null() {
        return;
    }
    let tf = TextureFormat::from_u8(format).unwrap_or(TextureFormat::Unsupported);
    *out = caps::build_default_texture_info(
        usage,
        tf,
        sample_count,
        mipmapped,
        is_protected,
        discardable,
        supports_memoryless_attachments,
    );
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_vk_core_get_dst_read_strategy() -> u8 {
    caps::get_dst_read_strategy() as u8
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_get_immutable_sampler_info(
    vk_info: *const VulkanTextureInfoData,
    out: *mut ImmutableSamplerInfoData,
) {
    if vk_info.is_null() || out.is_null() {
        return;
    }
    *out = caps::get_immutable_sampler_info(&*vk_info);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_encode_graphics_pipeline_key(
    render_step_id: u32,
    paint_params_id: u32,
    render_pass_desc: *const RenderPassCoreDesc,
    out_words: *mut u32,
) {
    if render_pass_desc.is_null() || out_words.is_null() {
        return;
    }
    let words = caps::encode_graphics_pipeline_key(
        render_step_id,
        paint_params_id,
        &*render_pass_desc,
    );
    ptr::copy_nonoverlapping(words.as_ptr(), out_words, 4);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_decode_graphics_pipeline_key(
    raw_words: *const u32,
    dst_read_strategy: u8,
    avoid_msaa: bool,
    avoid_depth_mode: bool,
    out: *mut ExtractedGraphicsDescs,
) {
    if raw_words.is_null() || out.is_null() {
        return;
    }
    let key = [
        *raw_words,
        *raw_words.add(1),
        *raw_words.add(2),
        *raw_words.add(3),
    ];
    *out = caps::decode_graphics_pipeline_key(
        &key,
        dst_read_strategy,
        avoid_msaa,
        avoid_depth_mode,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_build_texture_resource_key(
    width: i32,
    height: i32,
    vk_info: *const VulkanTextureInfoData,
    out: *mut VkTextureResourceKeyWords,
) {
    if vk_info.is_null() || out.is_null() {
        return;
    }
    *out = caps::build_texture_resource_key(width, height, &*vk_info);
}

// ============================================================================
// 5. VulkanRenderPass & VulkanFramebuffer
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_get_render_pass_key(
    desc: *const RenderPassCoreDesc,
    compatible_for_pipeline_key: bool,
) -> u32 {
    if desc.is_null() {
        return 0;
    }
    render_pass::get_render_pass_key(&*desc, compatible_for_pipeline_key)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_extract_render_pass_desc(
    key: u32,
    write_swizzle_key: u16,
    dst_read_strategy: u8,
    out_desc: *mut RenderPassCoreDesc,
) {
    if out_desc.is_null() {
        return;
    }
    *out_desc = render_pass::extract_render_pass_desc(key, write_swizzle_key, dst_read_strategy);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_create_render_pass(
    ctx: *const SkiaRsVkDeviceCtx,
    desc: *const RenderPassCoreDesc,
    supports_roaa: bool,
    blend_eq_support: u8,
    out_rp: *mut u64,
    out_gran_w: *mut u32,
    out_gran_h: *mut u32,
) -> bool {
    if ctx.is_null() || desc.is_null() || out_rp.is_null() {
        return false;
    }
    *out_rp = 0;
    let c = &*ctx;
    let blend = match blend_eq_support {
        1 => BlendEquationSupport::AdvancedNoncoherent,
        2 => BlendEquationSupport::AdvancedCoherent,
        _ => BlendEquationSupport::Basic,
    };
    let plan = render_pass::plan_vulkan_render_pass(&*desc, supports_roaa, blend);
    let mut rp = 0u64;

    let res = if plan.use_render_pass_2 {
        type PfnCreateRp2 = unsafe extern "system" fn(
            *mut c_void,
            *const gr_vk_abi::VkRenderPassCreateInfo2,
            *const c_void,
            *mut u64,
        ) -> i32;
        let Some(func) = vk_abi::load_fn::<PfnCreateRp2>(c.fns, VkProcSlot::CreateRenderPass2)
        else {
            return false;
        };
        let mut atts = [gr_vk_abi::VkAttachmentDescription2 {
            s_type: gr_vk_abi::VK_STRUCTURE_TYPE_ATTACHMENT_DESCRIPTION_2,
            p_next: ptr::null(),
            flags: 0,
            format: 0,
            samples: 0,
            load_op: 0,
            store_op: 0,
            stencil_load_op: 0,
            stencil_store_op: 0,
            initial_layout: 0,
            final_layout: 0,
        }; 3];
        for i in 0..(plan.attachment_count as usize).min(3) {
            let s = &plan.attachments[i];
            atts[i].format = s.format;
            atts[i].samples = s.samples;
            atts[i].load_op = s.load_op;
            atts[i].store_op = s.store_op;
            atts[i].stencil_load_op = s.stencil_load_op;
            atts[i].stencil_store_op = s.stencil_store_op;
            atts[i].initial_layout = s.initial_layout;
            atts[i].final_layout = s.final_layout;
        }
        let mk_ref2 = |r: &render_pass::VkAttachmentRefPlan| gr_vk_abi::VkAttachmentReference2 {
            s_type: gr_vk_abi::VK_STRUCTURE_TYPE_ATTACHMENT_REFERENCE_2,
            p_next: ptr::null(),
            attachment: r.attachment,
            layout: r.layout,
            aspect_mask: r.aspect_mask,
        };
        let color_ref = mk_ref2(&plan.color_ref);
        let resolve_ref = mk_ref2(&plan.resolve_ref);
        let ds_ref = mk_ref2(&plan.depth_stencil_ref);

        let msrtss = gr_vk_abi::VkMultisampledRenderToSingleSampledInfoEXT {
            s_type: gr_vk_abi::VK_STRUCTURE_TYPE_MULTISAMPLED_RENDER_TO_SINGLE_SAMPLED_INFO_EXT,
            p_next: ptr::null(),
            multisampled_render_to_single_sampled_enable: 1,
            rasterization_samples: plan.msrtss_rasterization_samples,
        };
        let ds_resolve = gr_vk_abi::VkSubpassDescriptionDepthStencilResolve {
            s_type: gr_vk_abi::VK_STRUCTURE_TYPE_SUBPASS_DESCRIPTION_DEPTH_STENCIL_RESOLVE,
            p_next: (&msrtss as *const gr_vk_abi::VkMultisampledRenderToSingleSampledInfoEXT)
                as *const c_void,
            depth_resolve_mode: plan.ds_resolve_depth_mode,
            stencil_resolve_mode: plan.ds_resolve_stencil_mode,
            p_depth_stencil_resolve_attachment: ptr::null(),
        };
        let main_subpass = gr_vk_abi::VkSubpassDescription2 {
            s_type: gr_vk_abi::VK_STRUCTURE_TYPE_SUBPASS_DESCRIPTION_2,
            p_next: (&ds_resolve as *const gr_vk_abi::VkSubpassDescriptionDepthStencilResolve)
                as *const c_void,
            flags: plan.subpass_flags,
            pipeline_bind_point: gr_vk_abi::VK_PIPELINE_BIND_POINT_GRAPHICS,
            view_mask: 0,
            input_attachment_count: 1,
            p_input_attachments: &color_ref,
            color_attachment_count: 1,
            p_color_attachments: &color_ref,
            p_resolve_attachments: &resolve_ref,
            p_depth_stencil_attachment: &ds_ref,
            preserve_attachment_count: 0,
            p_preserve_attachments: ptr::null(),
        };
        let mut deps = [gr_vk_abi::VkSubpassDependency2 {
            s_type: gr_vk_abi::VK_STRUCTURE_TYPE_SUBPASS_DEPENDENCY_2,
            p_next: ptr::null(),
            src_subpass: 0,
            dst_subpass: 0,
            src_stage_mask: 0,
            dst_stage_mask: 0,
            src_access_mask: 0,
            dst_access_mask: 0,
            dependency_flags: 0,
            view_offset: 0,
        }; 2];
        for i in 0..(plan.dependency_count as usize).min(2) {
            let d = &plan.dependencies[i];
            deps[i].src_subpass = d.src_subpass;
            deps[i].dst_subpass = d.dst_subpass;
            deps[i].src_stage_mask = d.src_stage_mask;
            deps[i].dst_stage_mask = d.dst_stage_mask;
            deps[i].src_access_mask = d.src_access_mask;
            deps[i].dst_access_mask = d.dst_access_mask;
            deps[i].dependency_flags = d.dependency_flags;
        }
        let rp_info = gr_vk_abi::VkRenderPassCreateInfo2 {
            s_type: gr_vk_abi::VK_STRUCTURE_TYPE_RENDER_PASS_CREATE_INFO_2,
            p_next: ptr::null(),
            flags: 0,
            attachment_count: plan.attachment_count,
            p_attachments: atts.as_ptr(),
            subpass_count: 1,
            p_subpasses: &main_subpass,
            dependency_count: plan.dependency_count,
            p_dependencies: deps.as_ptr(),
            correlated_view_mask_count: 0,
            p_correlated_view_masks: ptr::null(),
        };
        let r = func(c.device, &rp_info, ptr::null(), &mut rp);
        vk_abi::check_vk_result(c, r, b"CreateRenderPass2\0", true);
        r
    } else {
        type PfnCreateRp = unsafe extern "system" fn(
            *mut c_void,
            *const vk_abi::VkRenderPassCreateInfo,
            *const c_void,
            *mut u64,
        ) -> i32;
        let Some(func) = vk_abi::load_fn::<PfnCreateRp>(c.fns, VkProcSlot::CreateRenderPass) else {
            return false;
        };
        let mut atts = [vk_abi::VkAttachmentDescription::default(); 3];
        for i in 0..(plan.attachment_count as usize).min(3) {
            let s = &plan.attachments[i];
            atts[i] = vk_abi::VkAttachmentDescription {
                flags: 0,
                format: s.format,
                samples: s.samples,
                load_op: s.load_op,
                store_op: s.store_op,
                stencil_load_op: s.stencil_load_op,
                stencil_store_op: s.stencil_store_op,
                initial_layout: s.initial_layout,
                final_layout: s.final_layout,
            };
        }
        let mk_ref = |r: &render_pass::VkAttachmentRefPlan| vk_abi::VkAttachmentReference {
            attachment: r.attachment,
            layout: r.layout,
        };
        let color_ref = mk_ref(&plan.color_ref);
        let resolve_ref = mk_ref(&plan.resolve_ref);
        let resolve_load_input_ref = mk_ref(&plan.resolve_load_input_ref);
        let ds_ref = mk_ref(&plan.depth_stencil_ref);

        let mut subpasses = Vec::with_capacity(2);
        if plan.need_load_msaa_from_resolve {
            subpasses.push(vk_abi::VkSubpassDescription {
                flags: plan.subpass_flags,
                pipeline_bind_point: gr_vk_abi::VK_PIPELINE_BIND_POINT_GRAPHICS,
                input_attachment_count: 1,
                p_input_attachments: &resolve_load_input_ref,
                color_attachment_count: 1,
                p_color_attachments: &color_ref,
                p_resolve_attachments: ptr::null(),
                p_depth_stencil_attachment: ptr::null(),
                preserve_attachment_count: 0,
                p_preserve_attachments: ptr::null(),
            });
        }
        subpasses.push(vk_abi::VkSubpassDescription {
            flags: plan.subpass_flags,
            pipeline_bind_point: gr_vk_abi::VK_PIPELINE_BIND_POINT_GRAPHICS,
            input_attachment_count: 1,
            p_input_attachments: &color_ref,
            color_attachment_count: 1,
            p_color_attachments: &color_ref,
            p_resolve_attachments: &resolve_ref,
            p_depth_stencil_attachment: &ds_ref,
            preserve_attachment_count: 0,
            p_preserve_attachments: ptr::null(),
        });

        let mut deps = [vk_abi::VkSubpassDependency::default(); 2];
        for i in 0..(plan.dependency_count as usize).min(2) {
            let d = &plan.dependencies[i];
            deps[i] = vk_abi::VkSubpassDependency {
                src_subpass: d.src_subpass,
                dst_subpass: d.dst_subpass,
                src_stage_mask: d.src_stage_mask,
                dst_stage_mask: d.dst_stage_mask,
                src_access_mask: d.src_access_mask,
                dst_access_mask: d.dst_access_mask,
                dependency_flags: d.dependency_flags,
            };
        }
        let rp_info = vk_abi::VkRenderPassCreateInfo {
            s_type: vk_abi::VK_STRUCTURE_TYPE_RENDER_PASS_CREATE_INFO,
            p_next: ptr::null(),
            flags: 0,
            attachment_count: plan.attachment_count,
            p_attachments: atts.as_ptr(),
            subpass_count: subpasses.len() as u32,
            p_subpasses: subpasses.as_ptr(),
            dependency_count: plan.dependency_count,
            p_dependencies: deps.as_ptr(),
        };
        let r = func(c.device, &rp_info, ptr::null(), &mut rp);
        vk_abi::check_vk_result(c, r, b"CreateRenderPass\0", true);
        r
    };

    if res != vk_abi::VK_SUCCESS {
        return false;
    }

    let mut gran = vk_abi::VkExtent2D::default();
    type PfnGetGran = unsafe extern "system" fn(*mut c_void, u64, *mut vk_abi::VkExtent2D);
    if let Some(f) = vk_abi::load_fn::<PfnGetGran>(c.fns, VkProcSlot::GetRenderAreaGranularity) {
        f(c.device, rp, &mut gran);
    }
    *out_rp = rp;
    if !out_gran_w.is_null() {
        *out_gran_w = gran.width;
    }
    if !out_gran_h.is_null() {
        *out_gran_h = gran.height;
    }
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_destroy_render_pass(
    ctx: *const SkiaRsVkDeviceCtx,
    rp: u64,
) {
    if ctx.is_null() || rp == 0 {
        return;
    }
    let c = &*ctx;
    type PfnDestroyRp = unsafe extern "system" fn(*mut c_void, u64, *const c_void);
    if let Some(func) = vk_abi::load_fn::<PfnDestroyRp>(c.fns, VkProcSlot::DestroyRenderPass) {
        func(c.device, rp, ptr::null());
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_create_framebuffer(
    ctx: *const SkiaRsVkDeviceCtx,
    fb_create_info: *const c_void,
    out_fb: *mut u64,
) -> bool {
    if ctx.is_null() || fb_create_info.is_null() || out_fb.is_null() {
        return false;
    }
    *out_fb = 0;
    let c = &*ctx;
    type PfnCreateFb =
        unsafe extern "system" fn(*mut c_void, *const c_void, *const c_void, *mut u64) -> i32;
    let Some(func) = vk_abi::load_fn::<PfnCreateFb>(c.fns, VkProcSlot::CreateFramebuffer) else {
        return false;
    };
    let mut fb = 0u64;
    let res = func(c.device, fb_create_info, ptr::null(), &mut fb);
    vk_abi::check_vk_result(c, res, b"CreateFramebuffer\0", true);
    if res != vk_abi::VK_SUCCESS {
        return false;
    }
    *out_fb = fb;
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_destroy_framebuffer(
    ctx: *const SkiaRsVkDeviceCtx,
    fb: u64,
) {
    if ctx.is_null() || fb == 0 {
        return;
    }
    let c = &*ctx;
    type PfnDestroyFb = unsafe extern "system" fn(*mut c_void, u64, *const c_void);
    if let Some(func) = vk_abi::load_fn::<PfnDestroyFb>(c.fns, VkProcSlot::DestroyFramebuffer) {
        func(c.device, fb, ptr::null());
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_framebuffer_is_compatible(
    stored_load_msaa_from_resolve: bool,
    desc: *const RenderPassCoreDesc,
    has_stored_msaa: bool,
    stored_msaa_uid: u32,
    has_query_msaa: bool,
    query_msaa_uid: u32,
    has_stored_ds: bool,
    stored_ds_uid: u32,
    has_query_ds: bool,
    query_ds_uid: u32,
) -> bool {
    if desc.is_null() {
        return false;
    }
    render_pass::framebuffer_is_compatible(
        stored_load_msaa_from_resolve,
        &*desc,
        has_stored_msaa,
        stored_msaa_uid,
        has_query_msaa,
        query_msaa_uid,
        has_stored_ds,
        stored_ds_uid,
        has_query_ds,
        query_ds_uid,
    )
}

// ============================================================================
// 6. VulkanBuffer / VulkanTexture / VulkanImageView / VulkanSampler / SharedContext
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_create_buffer(
    ctx: *const SkiaRsVkDeviceCtx,
    size: usize,
    buffer_type: i32,
    access_pattern: u8,
    context_is_protected: bool,
    gpu_only_buffers_more_performant: bool,
    out_plan: *mut VulkanBufferCreatePlan,
    out_buffer: *mut u64,
) -> bool {
    if ctx.is_null() || out_plan.is_null() || out_buffer.is_null() {
        return false;
    }
    *out_buffer = 0;
    let bt = BufferType::from_i32(buffer_type).unwrap_or(BufferType::Vertex);
    let ap = AccessPattern::from_u8(access_pattern).unwrap_or(AccessPattern::GpuOnly);
    let plan = resources::plan_vulkan_buffer_create(
        size,
        bt,
        ap,
        context_is_protected,
        gpu_only_buffers_more_performant,
    );
    *out_plan = plan;
    if plan.is_query_abort || !plan.valid {
        return false;
    }
    let c = &*ctx;
    type PfnCreateBuffer = unsafe extern "system" fn(
        *mut c_void,
        *const vk_abi::VkBufferCreateInfo,
        *const c_void,
        *mut u64,
    ) -> i32;
    let Some(func) = vk_abi::load_fn::<PfnCreateBuffer>(c.fns, VkProcSlot::CreateBuffer) else {
        return false;
    };
    let ci = vk_abi::VkBufferCreateInfo {
        s_type: vk_abi::VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO,
        p_next: ptr::null(),
        flags: plan.create_flags,
        size: size as u64,
        usage: plan.usage_flags,
        sharing_mode: gr_vk_abi::VK_SHARING_MODE_EXCLUSIVE,
        queue_family_index_count: 0,
        p_queue_family_indices: ptr::null(),
    };
    let mut buf = 0u64;
    let res = func(c.device, &ci, ptr::null(), &mut buf);
    vk_abi::check_vk_result(c, res, b"CreateBuffer\0", true);
    if res != vk_abi::VK_SUCCESS {
        return false;
    }
    *out_buffer = buf;
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_bind_buffer_memory(
    ctx: *const SkiaRsVkDeviceCtx,
    buffer: u64,
    memory: u64,
    offset: u64,
) -> bool {
    if ctx.is_null() {
        return false;
    }
    let c = &*ctx;
    type PfnBindBufMem = unsafe extern "system" fn(*mut c_void, u64, u64, u64) -> i32;
    let Some(func) = vk_abi::load_fn::<PfnBindBufMem>(c.fns, VkProcSlot::BindBufferMemory) else {
        return false;
    };
    let res = func(c.device, buffer, memory, offset);
    vk_abi::check_vk_result(c, res, b"BindBufferMemory\0", true);
    res == vk_abi::VK_SUCCESS
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_destroy_buffer(
    ctx: *const SkiaRsVkDeviceCtx,
    buffer: u64,
) {
    if ctx.is_null() || buffer == 0 {
        return;
    }
    let c = &*ctx;
    type PfnDestroyBuffer = unsafe extern "system" fn(*mut c_void, u64, *const c_void);
    if let Some(func) = vk_abi::load_fn::<PfnDestroyBuffer>(c.fns, VkProcSlot::DestroyBuffer) {
        func(c.device, buffer, ptr::null());
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_plan_buffer_access_barrier(
    current_access: u32,
    dst_access: u32,
    out: *mut BufferAccessBarrierPlan,
) {
    if out.is_null() {
        return;
    }
    *out = resources::plan_buffer_access_barrier(current_access, dst_access);
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_vk_core_compute_mip_level_count(
    width: i32,
    height: i32,
    mipmapped: bool,
) -> u32 {
    resources::compute_mip_level_count(width, height, mipmapped)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_create_image(
    ctx: *const SkiaRsVkDeviceCtx,
    width: i32,
    height: i32,
    max_texture_size: i32,
    info_is_protected: bool,
    caps_protected_support: bool,
    vk_flags: u32,
    vk_format: u32,
    vk_tiling: u32,
    sample_count: u8,
    mipmapped: bool,
    vk_usage: u32,
    vk_sharing_mode: u32,
    should_always_use_dedicated_memory: bool,
    out_plan: *mut VulkanImageCreatePlan,
    out_image: *mut u64,
    out_vk_result: *mut i32,
) -> bool {
    if ctx.is_null() || out_plan.is_null() || out_image.is_null() {
        return false;
    }
    *out_image = 0;
    let plan = resources::plan_vulkan_image_create(
        width,
        height,
        max_texture_size,
        info_is_protected,
        caps_protected_support,
        vk_tiling,
        sample_count,
        mipmapped,
        vk_usage,
        should_always_use_dedicated_memory,
    );
    *out_plan = plan;
    if plan.error != 0 {
        return false;
    }
    let c = &*ctx;
    type PfnCreateImage = unsafe extern "system" fn(
        *mut c_void,
        *const vk_abi::VkImageCreateInfo,
        *const c_void,
        *mut u64,
    ) -> i32;
    let Some(func) = vk_abi::load_fn::<PfnCreateImage>(c.fns, VkProcSlot::CreateImage) else {
        return false;
    };
    let ci = vk_abi::VkImageCreateInfo {
        s_type: vk_abi::VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO,
        p_next: ptr::null(),
        flags: vk_flags,
        image_type: gr_vk_abi::VK_IMAGE_TYPE_2D,
        format: vk_format,
        extent: vk_abi::VkExtent3D {
            width: plan.width,
            height: plan.height,
            depth: 1,
        },
        mip_levels: plan.mip_levels,
        array_layers: 1,
        samples: plan.samples,
        tiling: vk_tiling,
        usage: vk_usage,
        sharing_mode: vk_sharing_mode,
        queue_family_index_count: 0,
        p_queue_family_indices: ptr::null(),
        initial_layout: plan.initial_layout,
    };
    let mut img = 0u64;
    let res = func(c.device, &ci, ptr::null(), &mut img);
    vk_abi::check_vk_result(c, res, b"CreateImage\0", true);
    if !out_vk_result.is_null() {
        *out_vk_result = res;
    }
    if res != vk_abi::VK_SUCCESS {
        return false;
    }
    *out_image = img;
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_bind_image_memory(
    ctx: *const SkiaRsVkDeviceCtx,
    image: u64,
    memory: u64,
    offset: u64,
) -> bool {
    if ctx.is_null() {
        return false;
    }
    let c = &*ctx;
    type PfnBindImgMem = unsafe extern "system" fn(*mut c_void, u64, u64, u64) -> i32;
    let Some(func) = vk_abi::load_fn::<PfnBindImgMem>(c.fns, VkProcSlot::BindImageMemory) else {
        return false;
    };
    let res = func(c.device, image, memory, offset);
    vk_abi::check_vk_result(c, res, b"BindImageMemory\0", true);
    res == vk_abi::VK_SUCCESS
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_destroy_image(
    ctx: *const SkiaRsVkDeviceCtx,
    image: u64,
) {
    if ctx.is_null() || image == 0 {
        return;
    }
    let c = &*ctx;
    type PfnDestroyImage = unsafe extern "system" fn(*mut c_void, u64, *const c_void);
    if let Some(func) = vk_abi::load_fn::<PfnDestroyImage>(c.fns, VkProcSlot::DestroyImage) {
        func(c.device, image, ptr::null());
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_get_device_memory_commitment(
    ctx: *const SkiaRsVkDeviceCtx,
    memory: u64,
) -> u64 {
    if ctx.is_null() {
        return 0;
    }
    let c = &*ctx;
    type PfnGetCommit = unsafe extern "system" fn(*mut c_void, u64, *mut u64);
    let mut committed = 0u64;
    if let Some(func) =
        vk_abi::load_fn::<PfnGetCommit>(c.fns, VkProcSlot::GetDeviceMemoryCommitment)
    {
        func(c.device, memory, &mut committed);
    }
    committed
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_vk_core_texture_can_upload_on_host(
    image_usage_flags: u32,
    is_shareable: bool,
    is_busy_on_gpu: bool,
    current_layout: u32,
) -> bool {
    resources::texture_can_upload_on_host(
        image_usage_flags,
        is_shareable,
        is_busy_on_gpu,
        current_layout,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_vk_core_texture_supports_input_attachment_usage(
    image_usage_flags: u32,
) -> bool {
    resources::texture_supports_input_attachment_usage(image_usage_flags)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_upload_texture_on_host(
    ctx: *const SkiaRsVkDeviceCtx,
    image: u64,
    format: u8,
    dst_x: i32,
    dst_y: i32,
    dst_width: i32,
    dst_height: i32,
    pixels_ptrs: *const *const c_void,
    row_bytes: *const usize,
    mip_count: usize,
    bytes_per_block: i32,
    out_transitioned: *mut bool,
) -> bool {
    if !out_transitioned.is_null() {
        *out_transitioned = false;
    }
    if ctx.is_null() || pixels_ptrs.is_null() || row_bytes.is_null() || mip_count == 0 {
        return false;
    }
    let c = &*ctx;
    let tf = TextureFormat::from_u8(format).unwrap_or(TextureFormat::Unsupported);
    let aspect_flags = utils::get_vk_image_aspect_flags(tf);

    type PfnTransition = unsafe extern "system" fn(
        *mut c_void,
        u32,
        *const gr_vk_abi::VkHostImageLayoutTransitionInfo,
    ) -> i32;
    type PfnCopyMemToImg = unsafe extern "system" fn(
        *mut c_void,
        *const gr_vk_abi::VkCopyMemoryToImageInfo,
    ) -> i32;
    let Some(transition_fn) =
        vk_abi::load_fn::<PfnTransition>(c.fns, VkProcSlot::TransitionImageLayout)
    else {
        return false;
    };
    let Some(copy_fn) = vk_abi::load_fn::<PfnCopyMemToImg>(c.fns, VkProcSlot::CopyMemoryToImage)
    else {
        return false;
    };

    let transition = gr_vk_abi::VkHostImageLayoutTransitionInfo {
        s_type: gr_vk_abi::VK_STRUCTURE_TYPE_HOST_IMAGE_LAYOUT_TRANSITION_INFO,
        p_next: ptr::null(),
        image,
        old_layout: gr_vk_abi::VK_IMAGE_LAYOUT_UNDEFINED,
        new_layout: gr_vk_abi::VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
        subresource_range: vk_abi::VkImageSubresourceRange {
            aspect_mask: aspect_flags,
            base_mip_level: 0,
            level_count: mip_count as u32,
            base_array_layer: 0,
            layer_count: 1,
        },
    };
    if transition_fn(c.device, 1, &transition) != vk_abi::VK_SUCCESS {
        return false;
    }
    if !out_transitioned.is_null() {
        *out_transitioned = true;
    }

    let rb_slice = slice::from_raw_parts(row_bytes, mip_count);
    let pix_slice = slice::from_raw_parts(pixels_ptrs, mip_count);
    let plans = resources::plan_host_upload_copy_regions(
        tf,
        dst_x,
        dst_y,
        dst_width,
        dst_height,
        rb_slice,
        bytes_per_block,
    );
    let mut regions = Vec::with_capacity(plans.len());
    for (i, p) in plans.iter().enumerate() {
        regions.push(gr_vk_abi::VkMemoryToImageCopy {
            s_type: gr_vk_abi::VK_STRUCTURE_TYPE_MEMORY_TO_IMAGE_COPY,
            p_next: ptr::null(),
            p_host_pointer: pix_slice[i],
            memory_row_length: p.memory_row_length,
            memory_image_height: 0,
            image_subresource: vk_abi::VkImageSubresourceLayers {
                aspect_mask: p.aspect_mask,
                mip_level: p.mip_level,
                base_array_layer: 0,
                layer_count: 1,
            },
            image_offset: vk_abi::VkOffset3D {
                x: p.offset_x,
                y: p.offset_y,
                z: 0,
            },
            image_extent: vk_abi::VkExtent3D {
                width: p.extent_width,
                height: p.extent_height,
                depth: 1,
            },
        });
    }
    let copy_info = gr_vk_abi::VkCopyMemoryToImageInfo {
        s_type: gr_vk_abi::VK_STRUCTURE_TYPE_COPY_MEMORY_TO_IMAGE_INFO,
        p_next: ptr::null(),
        flags: 0,
        dst_image: image,
        dst_image_layout: gr_vk_abi::VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
        region_count: regions.len() as u32,
        p_regions: regions.as_ptr(),
    };
    copy_fn(c.device, &copy_info) == vk_abi::VK_SUCCESS
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_create_image_view(
    ctx: *const SkiaRsVkDeviceCtx,
    image: u64,
    vk_format: u32,
    usage: u32,
    requested_mip_levels: u32,
    ycbcr_conversion: u64,
    out_view: *mut u64,
) -> bool {
    if ctx.is_null() || out_view.is_null() {
        return false;
    }
    *out_view = 0;
    let c = &*ctx;
    type PfnCreateImgView = unsafe extern "system" fn(
        *mut c_void,
        *const vk_abi::VkImageViewCreateInfo,
        *const c_void,
        *mut u64,
    ) -> i32;
    let Some(func) = vk_abi::load_fn::<PfnCreateImgView>(c.fns, VkProcSlot::CreateImageView) else {
        return false;
    };

    let u = ImageViewUsage::from_u32(usage).unwrap_or(ImageViewUsage::ShaderInput);
    let plan = resources::plan_vulkan_image_view(vk_format, u, requested_mip_levels);
    let conv_info = vk_abi::VkSamplerYcbcrConversionInfo {
        s_type: vk_abi::VK_STRUCTURE_TYPE_SAMPLER_YCBCR_CONVERSION_INFO,
        p_next: ptr::null(),
        conversion: ycbcr_conversion,
    };
    let p_next = if ycbcr_conversion != 0 {
        (&conv_info as *const vk_abi::VkSamplerYcbcrConversionInfo) as *const c_void
    } else {
        ptr::null()
    };
    let ci = vk_abi::VkImageViewCreateInfo {
        s_type: vk_abi::VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO,
        p_next,
        flags: 0,
        image,
        view_type: gr_vk_abi::VK_IMAGE_VIEW_TYPE_2D,
        format: vk_format,
        components: vk_abi::VkComponentMapping::default(),
        subresource_range: vk_abi::VkImageSubresourceRange {
            aspect_mask: plan.aspect_flags,
            base_mip_level: 0,
            level_count: plan.mip_levels,
            base_array_layer: 0,
            layer_count: 1,
        },
    };
    let mut view = 0u64;
    let res = func(c.device, &ci, ptr::null(), &mut view);
    vk_abi::check_vk_result(c, res, b"CreateImageView\0", true);
    if res != vk_abi::VK_SUCCESS {
        return false;
    }
    *out_view = view;
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_destroy_image_view(
    ctx: *const SkiaRsVkDeviceCtx,
    view: u64,
) {
    if ctx.is_null() || view == 0 {
        return;
    }
    let c = &*ctx;
    type PfnDestroyImgView = unsafe extern "system" fn(*mut c_void, u64, *const c_void);
    if let Some(func) = vk_abi::load_fn::<PfnDestroyImgView>(c.fns, VkProcSlot::DestroyImageView) {
        func(c.device, view, ptr::null());
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_create_sampler(
    ctx: *const SkiaRsVkDeviceCtx,
    filter_mode: u32,
    mipmap_mode: u32,
    tile_mode_x: u32,
    tile_mode_y: u32,
    has_required_ycbcr_filter: bool,
    required_ycbcr_filter: u32,
    ycbcr_conversion: u64,
    out_sampler: *mut u64,
) -> bool {
    if ctx.is_null() || out_sampler.is_null() {
        return false;
    }
    *out_sampler = 0;
    let c = &*ctx;
    type PfnCreateSampler = unsafe extern "system" fn(
        *mut c_void,
        *const vk_abi::VkSamplerCreateInfo,
        *const c_void,
        *mut u64,
    ) -> i32;
    let Some(func) = vk_abi::load_fn::<PfnCreateSampler>(c.fns, VkProcSlot::CreateSampler) else {
        return false;
    };
    let plan = resources::plan_vulkan_sampler_create(
        FilterMode::from_u32(filter_mode).unwrap_or(FilterMode::Nearest),
        MipmapMode::from_u32(mipmap_mode).unwrap_or(MipmapMode::None),
        TileMode::from_u32(tile_mode_x).unwrap_or(TileMode::Clamp),
        TileMode::from_u32(tile_mode_y).unwrap_or(TileMode::Clamp),
        has_required_ycbcr_filter,
        required_ycbcr_filter,
    );
    let conv_info = vk_abi::VkSamplerYcbcrConversionInfo {
        s_type: vk_abi::VK_STRUCTURE_TYPE_SAMPLER_YCBCR_CONVERSION_INFO,
        p_next: ptr::null(),
        conversion: ycbcr_conversion,
    };
    let p_next = if ycbcr_conversion != 0 {
        (&conv_info as *const vk_abi::VkSamplerYcbcrConversionInfo) as *const c_void
    } else {
        ptr::null()
    };
    let ci = vk_abi::VkSamplerCreateInfo {
        s_type: vk_abi::VK_STRUCTURE_TYPE_SAMPLER_CREATE_INFO,
        p_next,
        flags: 0,
        mag_filter: plan.mag_filter,
        min_filter: plan.min_filter,
        mipmap_mode: plan.mipmap_mode,
        address_mode_u: plan.address_mode_u,
        address_mode_v: plan.address_mode_v,
        address_mode_w: plan.address_mode_w,
        mip_lod_bias: plan.mip_lod_bias,
        anisotropy_enable: plan.anisotropy_enable,
        max_anisotropy: plan.max_anisotropy,
        compare_enable: plan.compare_enable,
        compare_op: plan.compare_op,
        min_lod: plan.min_lod,
        max_lod: plan.max_lod,
        border_color: plan.border_color,
        unnormalized_coordinates: plan.unnormalized_coordinates,
    };
    let mut sampler = 0u64;
    let res = func(c.device, &ci, ptr::null(), &mut sampler);
    vk_abi::check_vk_result(c, res, b"CreateSampler\0", true);
    if res != vk_abi::VK_SUCCESS {
        return false;
    }
    *out_sampler = sampler;
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_destroy_sampler(
    ctx: *const SkiaRsVkDeviceCtx,
    sampler: u64,
) {
    if ctx.is_null() || sampler == 0 {
        return;
    }
    let c = &*ctx;
    type PfnDestroySampler = unsafe extern "system" fn(*mut c_void, u64, *const c_void);
    if let Some(func) = vk_abi::load_fn::<PfnDestroySampler>(c.fns, VkProcSlot::DestroySampler) {
        func(c.device, sampler, ptr::null());
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_vk_core_validate_shared_context_handles(
    has_instance: bool,
    has_phys_device: bool,
    has_device: bool,
    has_queue: bool,
    has_get_proc: bool,
) -> u32 {
    resources::validate_shared_context_handles(
        has_instance,
        has_phys_device,
        has_device,
        has_queue,
        has_get_proc,
    ) as u32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_create_pipeline_cache(
    ctx: *const SkiaRsVkDeviceCtx,
    phys_dev: *mut c_void,
    cached_data: *const u8,
    cached_len: usize,
    out_cache: *mut u64,
    out_last_known_size: *mut usize,
) -> bool {
    if ctx.is_null() || out_cache.is_null() {
        return false;
    }
    *out_cache = 0;
    let c = &*ctx;
    type PfnCreateCache = unsafe extern "system" fn(
        *mut c_void,
        *const vk_abi::VkPipelineCacheCreateInfo,
        *const c_void,
        *mut u64,
    ) -> i32;
    let Some(create_cache) =
        vk_abi::load_fn::<PfnCreateCache>(c.fns, VkProcSlot::CreatePipelineCache)
    else {
        return false;
    };

    let mut init_size = 0usize;
    let mut init_ptr: *const c_void = ptr::null();
    if !cached_data.is_null() && cached_len > 0 {
        let bytes = slice::from_raw_parts(cached_data, cached_len);
        if resources::pipeline_cache_has_v1_header(bytes) && !phys_dev.is_null() {
            type PfnGetProps2 = unsafe extern "system" fn(*mut c_void, *mut c_void);
            if let Some(get_props2) =
                vk_abi::load_fn::<PfnGetProps2>(c.fns, VkProcSlot::GetPhysicalDeviceProperties2)
            {
                // sizeof(VkPhysicalDeviceProperties2) == 840; 256*8 == 2048 bytes aligned to 8.
                let mut props_buf = [0u64; 256];
                let base = props_buf.as_mut_ptr() as *mut u8;
                ptr::write(base as *mut u32, vk_abi::VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PROPERTIES_2);
                get_props2(phys_dev, base as *mut c_void);
                let vendor_id = gr_vk_abi::read_u32_at(base as *const c_void, 24);
                let device_id = gr_vk_abi::read_u32_at(base as *const c_void, 28);
                let mut uuid = [0u8; VK_UUID_SIZE];
                ptr::copy_nonoverlapping(base.add(292), uuid.as_mut_ptr(), VK_UUID_SIZE);
                if resources::validate_pipeline_cache_v1_header(bytes, vendor_id, device_id, &uuid) {
                    init_size = cached_len;
                    init_ptr = cached_data as *const c_void;
                    if !out_last_known_size.is_null() {
                        *out_last_known_size = cached_len;
                    }
                }
            }
        }
    }

    let ci = vk_abi::VkPipelineCacheCreateInfo {
        s_type: vk_abi::VK_STRUCTURE_TYPE_PIPELINE_CACHE_CREATE_INFO,
        p_next: ptr::null(),
        flags: 0,
        initial_data_size: init_size,
        p_initial_data: init_ptr,
    };
    let mut cache = 0u64;
    let res = create_cache(c.device, &ci, ptr::null(), &mut cache);
    vk_abi::check_vk_result(c, res, b"CreatePipelineCache\0", true);
    if res != vk_abi::VK_SUCCESS {
        return false;
    }
    *out_cache = cache;
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_destroy_pipeline_cache(
    ctx: *const SkiaRsVkDeviceCtx,
    cache: u64,
) {
    if ctx.is_null() || cache == 0 {
        return;
    }
    let c = &*ctx;
    type PfnDestroyCache = unsafe extern "system" fn(*mut c_void, u64, *const c_void);
    if let Some(func) = vk_abi::load_fn::<PfnDestroyCache>(c.fns, VkProcSlot::DestroyPipelineCache) {
        func(c.device, cache, ptr::null());
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_sync_pipeline_data(
    ctx: *const SkiaRsVkDeviceCtx,
    cache: u64,
    supports_cache_control: bool,
    last_known_size: usize,
    max_size: usize,
    store_cb: Option<SkiaRsGrVkPipelineCacheStoreCb>,
    store_ctx: *mut c_void,
    out_new_last_known_size: *mut usize,
) -> bool {
    if ctx.is_null() || cache == 0 {
        return false;
    }
    let c = &*ctx;
    type PfnGetCacheData =
        unsafe extern "system" fn(*mut c_void, u64, *mut usize, *mut c_void) -> i32;
    let Some(get_data) =
        vk_abi::load_fn::<PfnGetCacheData>(c.fns, VkProcSlot::GetPipelineCacheData)
    else {
        return false;
    };

    let mut orig_size = 0usize;
    let res = get_data(c.device, cache, &mut orig_size, ptr::null_mut());
    vk_abi::check_vk_result(c, res, b"GetPipelineCacheData\0", true);
    if res != vk_abi::VK_SUCCESS {
        return false;
    }

    let plan = resources::plan_sync_pipeline_data(
        supports_cache_control,
        last_known_size,
        orig_size,
        max_size,
    );
    if !plan.should_read_data {
        return false;
    }

    let mut capped_size = plan.capped_size;
    let mut buf = vec![0u8; capped_size];
    let res2 = get_data(c.device, cache, &mut capped_size, buf.as_mut_ptr() as *mut c_void);
    vk_abi::check_vk_result(c, res2, b"GetPipelineCacheData\0", false);
    if res2 != vk_abi::VK_SUCCESS && res2 != gr_vk_abi::VK_INCOMPLETE {
        return false;
    }

    if !out_new_last_known_size.is_null() {
        *out_new_last_known_size = orig_size;
    }
    if let Some(cb) = store_cb {
        cb(store_ctx, buf.as_ptr(), capped_size);
    }
    true
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_vk_core_classify_vk_result(vk_result: i32) -> u32 {
    resources::classify_vk_result(vk_result) as u32
}
