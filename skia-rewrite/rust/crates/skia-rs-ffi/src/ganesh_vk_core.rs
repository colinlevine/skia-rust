//! C++/Rust FFI exports for Phase 4A Module P4.14 (`skia-rs-ganesh-vk-core`)
//! with direct `VulkanInterface::fFunctions` (`PFN_vk*`) execution.
//!
//! All `unsafe` FFI and raw Vulkan calls live here; logic crate
//! `skia_rs_ganesh_vk_core` remains `#![forbid(unsafe_code)]`.

use core::ffi::{c_char, c_void};
use core::ptr;
use core::slice;

use skia_rs_ganesh_core::types::TextureCompressionType;
use skia_rs_ganesh_vk_core::backend_surface::{self, MakeTexture2DResult};
use skia_rs_ganesh_vk_core::buffer::{self, GrAccessPattern, GrGpuBufferType};
use skia_rs_ganesh_vk_core::caps::{
    self, CanCopySurfaceInput, ProgramDescRenderPassPlan, SupportedTransferColorType,
    VkCapsInitInput, VkCapsResolved, VkColorTypeInfoSpec, K_VK_FORMATS, NUM_VK_FORMATS,
    TESTING_COMBINATIONS,
};
use skia_rs_ganesh_vk_core::descriptor::{self, DescriptorAllocStep, SemaphoreWrapPlan};
use skia_rs_ganesh_vk_core::image::{
    self, BuiltAttachmentsDescriptor, ImageLayoutTransitionPlan, ImageViewsPlan,
    TextureImageUsagePlan,
};
use skia_rs_ganesh_vk_core::render_pass::{
    self, AttachmentsDescriptor, LoadFromResolve, LoadStoreOps, RenderPassKeyWords,
};
use skia_rs_ganesh_vk_core::sampler::{
    self, SamplerMipmapMode, SamplerWrapMode, YcbcrConversionKey,
};
use skia_rs_ganesh_vk_core::util::{self, VkImageSpecFields, VkSurfaceInfoFields};
use skia_rs_gpu_vk_shared::interface::VkProcSlot;

use crate::gpu_vk_shared::{vk_abi, SkiaRsVkDeviceCtx};

// ============================================================================
// Public C ABI Aliases & Composite Structs
// ============================================================================

pub type SkiaRsVkImageSpecFields = VkImageSpecFields;
pub type SkiaRsVkSurfaceInfoFields = VkSurfaceInfoFields;
pub type SkiaRsVkMakeTexture2DResult = MakeTexture2DResult;
pub type SkiaRsVkCapsInitInput = VkCapsInitInput;
pub type SkiaRsVkCapsResolved = VkCapsResolved;
pub type SkiaRsVkColorTypeInfoSpec = VkColorTypeInfoSpec;
pub type SkiaRsVkCanCopySurfaceInput = CanCopySurfaceInput;
pub type SkiaRsVkSupportedTransferColorType = SupportedTransferColorType;
pub type SkiaRsVkProgramDescRenderPassPlan = ProgramDescRenderPassPlan;
pub type SkiaRsVkTextureImageUsagePlan = TextureImageUsagePlan;

#[repr(C)]
#[derive(Copy, Clone)]
pub struct SkiaRsVkTestingCombination {
    pub color_type: u32,
    pub vk_format: u32,
}
pub type SkiaRsVkImageViewsPlan = ImageViewsPlan;
pub type SkiaRsVkImageLayoutTransitionPlan = ImageLayoutTransitionPlan;
pub type SkiaRsVkLoadStoreOps = LoadStoreOps;
pub type SkiaRsVkAttachmentsDescriptor = AttachmentsDescriptor;
pub type SkiaRsVkBuiltAttachmentsDescriptor = BuiltAttachmentsDescriptor;
pub type SkiaRsVkRenderPassKeyWords = RenderPassKeyWords;
pub type SkiaRsVkYcbcrConversionKey = YcbcrConversionKey;
pub type SkiaRsVkSemaphoreWrapPlan = SemaphoreWrapPlan;
pub type SkiaRsVkDescriptorAllocStep = DescriptorAllocStep;

/// Per-format initialization result computed directly via `vkGetPhysicalDeviceFormatProperties`
/// and `vkGetPhysicalDeviceImageFormatProperties` in Rust.
#[repr(C)]
#[derive(Copy, Clone)]
pub struct SkiaRsVkFormatInitResult {
    pub optimal_flags: u16,
    pub linear_flags: u16,
    pub sample_counts: [i32; 5],
    pub sample_count_len: u32,
    pub color_type_infos: [SkiaRsVkColorTypeInfoSpec; 4],
    pub color_type_info_len: u32,
}

/// Handle kind for unified direct Vulkan object destruction (`vkDestroy*`).
#[repr(u32)]
#[derive(Copy, Clone, PartialEq, Eq)]
pub enum SkiaRsVkDestroyKind {
    Framebuffer = 0,
    RenderPass = 1,
    Sampler = 2,
    SamplerYcbcrConversion = 3,
    Semaphore = 4,
    DescriptorPool = 5,
    DescriptorSetLayout = 6,
    Buffer = 7,
    Image = 8,
    ImageView = 9,
    ShaderModule = 10,
    Pipeline = 11,
    PipelineLayout = 12,
    PipelineCache = 13,
    CommandPool = 14,
    Fence = 15,
}

// ============================================================================
// 0. Unified Direct Vulkan Destruction (`vkDestroy*`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_core_destroy_handle(
    ctx: *const SkiaRsVkDeviceCtx,
    kind: SkiaRsVkDestroyKind,
    handle: u64,
) {
    if ctx.is_null() || handle == 0 {
        return;
    }
    let ctx = &*ctx;
    let slot = match kind {
        SkiaRsVkDestroyKind::Framebuffer => VkProcSlot::DestroyFramebuffer,
        SkiaRsVkDestroyKind::RenderPass => VkProcSlot::DestroyRenderPass,
        SkiaRsVkDestroyKind::Sampler => VkProcSlot::DestroySampler,
        SkiaRsVkDestroyKind::SamplerYcbcrConversion => VkProcSlot::DestroySamplerYcbcrConversion,
        SkiaRsVkDestroyKind::Semaphore => VkProcSlot::DestroySemaphore,
        SkiaRsVkDestroyKind::DescriptorPool => VkProcSlot::DestroyDescriptorPool,
        SkiaRsVkDestroyKind::DescriptorSetLayout => VkProcSlot::DestroyDescriptorSetLayout,
        SkiaRsVkDestroyKind::Buffer => VkProcSlot::DestroyBuffer,
        SkiaRsVkDestroyKind::Image => VkProcSlot::DestroyImage,
        SkiaRsVkDestroyKind::ImageView => VkProcSlot::DestroyImageView,
        SkiaRsVkDestroyKind::ShaderModule => VkProcSlot::DestroyShaderModule,
        SkiaRsVkDestroyKind::Pipeline => VkProcSlot::DestroyPipeline,
        SkiaRsVkDestroyKind::PipelineLayout => VkProcSlot::DestroyPipelineLayout,
        SkiaRsVkDestroyKind::PipelineCache => VkProcSlot::DestroyPipelineCache,
        SkiaRsVkDestroyKind::CommandPool => VkProcSlot::DestroyCommandPool,
        SkiaRsVkDestroyKind::Fence => VkProcSlot::DestroyFence,
    };
    type PfnDestroy = unsafe extern "system" fn(*mut c_void, u64, *const c_void);
    if let Some(f) = vk_abi::load_fn::<PfnDestroy>(ctx.fns, slot) {
        f(ctx.device, handle, ptr::null());
    }
}

// ============================================================================
// 1. Util & TypesPriv (`GrVkUtil.cpp`, `GrVkTypesPriv.cpp`)
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_format_is_supported(vk_format: u32) -> bool {
    util::gr_vk_format_is_supported(vk_format)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_shader_stage_to_sksl_kind(stage: u32) -> i8 {
    util::vk_shader_stage_to_sksl_kind(stage)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_image_spec_to_surface_info(
    spec: SkiaRsVkImageSpecFields,
    sample_count: u32,
    level_count: u32,
    is_protected: bool,
) -> SkiaRsVkSurfaceInfoFields {
    util::image_spec_to_surface_info(spec, sample_count, level_count, is_protected)
}

/// Directly calls `vkCreateShaderModule` and populates `VkPipelineShaderStageCreateInfo`.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_core_install_shader_module(
    ctx: *const SkiaRsVkDeviceCtx,
    spirv_words: *const u32,
    word_count: usize,
    stage: u32,
    out_module: *mut u64,
    out_stage_info: *mut c_void,
) -> bool {
    if ctx.is_null() || out_module.is_null() || out_stage_info.is_null() {
        return false;
    }
    let ctx = &*ctx;
    type PfnCreateShaderModule = unsafe extern "system" fn(
        *mut c_void,
        *const vk_abi::VkShaderModuleCreateInfo,
        *const c_void,
        *mut u64,
    ) -> i32;
    let Some(create_fn) =
        vk_abi::load_fn::<PfnCreateShaderModule>(ctx.fns, VkProcSlot::CreateShaderModule)
    else {
        return false;
    };
    let info = vk_abi::VkShaderModuleCreateInfo {
        s_type: vk_abi::VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO,
        p_next: ptr::null(),
        flags: 0,
        code_size: util::spirv_word_count_to_byte_size(word_count),
        p_code: spirv_words,
    };
    let mut module = 0u64;
    let err = create_fn(ctx.device, &info, ptr::null(), &mut module);
    vk_abi::check_vk_result(ctx, err, b"CreateShaderModule\0", true);
    if err != vk_abi::VK_SUCCESS {
        return false;
    }
    *out_module = module;
    let stage_info = out_stage_info as *mut vk_abi::VkPipelineShaderStageCreateInfo;
    *stage_info = vk_abi::VkPipelineShaderStageCreateInfo {
        s_type: vk_abi::VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO,
        p_next: ptr::null(),
        flags: 0,
        stage,
        module,
        p_name: b"main\0".as_ptr() as *const c_char,
        p_specialization_info: ptr::null(),
    };
    true
}

// ============================================================================
// 2. BackendSurface (`GrVkBackendSurface.cpp`)
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_format_to_compression_type(vk_format: u32) -> u32 {
    backend_surface::vk_format_to_compression_type(vk_format) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_ycbcr_backend_format_texture_type(
    ycbcr_is_valid: bool,
    ycbcr_has_external_format: bool,
    will_use_drm_format_modifiers: bool,
) -> u32 {
    backend_surface::ycbcr_backend_format_texture_type(
        ycbcr_is_valid,
        ycbcr_has_external_format,
        will_use_drm_format_modifiers,
    ) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_image_info_to_texture_type(
    ycbcr_is_valid: bool,
    ycbcr_has_external_format: bool,
    image_tiling: u32,
) -> u32 {
    backend_surface::image_info_to_texture_type(
        ycbcr_is_valid,
        ycbcr_has_external_format,
        image_tiling,
    ) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_apply_default_tex_rt_usage_flags(flags: u32) -> u32 {
    backend_surface::apply_default_tex_rt_usage_flags(flags)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_apply_default_rt_usage_flags(flags: u32) -> u32 {
    backend_surface::apply_default_rt_usage_flags(flags)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_backend_format_make_texture_2d(
    vk_format: u32,
    ycbcr_is_valid: bool,
) -> SkiaRsVkMakeTexture2DResult {
    backend_surface::backend_format_make_texture_2d(vk_format, ycbcr_is_valid)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_backend_rt_sample_count(sample_count: u32) -> u32 {
    backend_surface::backend_rt_sample_count(sample_count)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_image_tiling_uses_drm_modifier(
    image_tiling: u32,
) -> bool {
    backend_surface::image_tiling_uses_drm_modifier(image_tiling)
}

// ============================================================================
// 3. Caps (`GrVkCaps.cpp`) — Direct Vulkan physical device probing
// ============================================================================

/// Walks `features2_pnext`, queries blend-op-advanced / format properties / image format
/// properties / stencil format directly via `VulkanInterface::fFunctions`, and resolves all
/// caps, format tables, color-type-to-format table, and preferred stencil format in one call.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_core_init_caps_all(
    vk_fns: *const c_void,
    phys_dev: *mut c_void,
    features2_pnext: *const c_void,
    mem_type_prop_flags: *const u32,
    mem_type_count: usize,
    base_input: *const SkiaRsVkCapsInitInput,
    allow_msaa_on_new_intel: bool,
    out_resolved: *mut SkiaRsVkCapsResolved,
    out_formats: *mut SkiaRsVkFormatInitResult,
    out_formats_cap: usize,
    out_ct_table: *mut u32,
    out_ct_table_cap: usize,
    out_preferred_stencil_format: *mut u32,
) {
    if vk_fns.is_null() || phys_dev.is_null() || base_input.is_null() || out_resolved.is_null() {
        return;
    }
    let mut inp = *base_input;

    // 1. Walk features2.pNext to extract extension feature booleans directly.
    let mut supports_rgba10x6 = false;
    let mut cur = features2_pnext as *const vk_abi::VkBaseInStructure;
    while !cur.is_null() {
        let bools = cur.add(1) as *const u32;
        match (*cur).s_type {
            vk_abi::VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SAMPLER_YCBCR_CONVERSION_FEATURES => {
                if *bools != 0 {
                    inp.has_ycbcr_conversion_feature = true;
                }
            }
            vk_abi::VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_1_FEATURES => {
                if *bools.add(10) != 0 {
                    inp.has_ycbcr_conversion_feature = true;
                }
            }
            vk_abi::VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_FAULT_FEATURES_EXT => {
                inp.has_device_fault_feature = *bools != 0;
            }
            vk_abi::VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_FRAME_BOUNDARY_FEATURES_EXT => {
                inp.has_frame_boundary_feature = *bools != 0;
            }
            vk_abi::VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PIPELINE_CREATION_CACHE_CONTROL_FEATURES => {
                if *bools != 0 {
                    inp.has_pipeline_cache_control_feature = true;
                }
            }
            vk_abi::VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_3_FEATURES => {
                if *bools.add(3) != 0 {
                    inp.has_pipeline_cache_control_feature = true;
                }
            }
            vk_abi::VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_BLEND_OPERATION_ADVANCED_FEATURES_EXT => {
                if inp.has_blend_op_advanced_ext {
                    inp.blend_op_advanced_coherent_operations = *bools != 0;
                }
            }
            vk_abi::VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_RGBA10X6_FORMATS_FEATURES_EXT => {
                supports_rgba10x6 = *bools != 0;
            }
            _ => {}
        }
        cur = (*cur).p_next;
    }

    // 2. If VK_EXT_blend_operation_advanced v2 is present, query properties2 directly.
    if inp.has_blend_op_advanced_ext {
        type PfnGetProps2 = unsafe extern "system" fn(*mut c_void, *mut c_void);
        if let Some(get_props2) =
            vk_abi::load_fn::<PfnGetProps2>(vk_fns, VkProcSlot::GetPhysicalDeviceProperties2)
        {
            let mut blend_props = vk_abi::VkPhysicalDeviceBlendOperationAdvancedPropertiesEXT {
                s_type: vk_abi::VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_BLEND_OPERATION_ADVANCED_PROPERTIES_EXT,
                p_next: ptr::null_mut(),
                advanced_blend_max_color_attachments: 0,
                advanced_blend_independent_blend: 0,
                advanced_blend_non_premultiplied_src_color: 0,
                advanced_blend_non_premultiplied_dst_color: 0,
                advanced_blend_correlated_overlap: 0,
                advanced_blend_all_operations: 0,
            };
            #[repr(C, align(8))]
            struct Props2Buf {
                s_type: u32,
                p_next: *mut c_void,
                _props_storage: [u64; 128],
            }
            let mut props2 = Props2Buf {
                s_type: vk_abi::VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PROPERTIES_2,
                p_next: (&mut blend_props as *mut _) as *mut c_void,
                _props_storage: [0u64; 128],
            };
            get_props2(phys_dev, (&mut props2 as *mut _) as *mut c_void);
            inp.blend_op_advanced_all_operations = blend_props.advanced_blend_all_operations != 0;
        }
    }

    // 3. Scan memory types for lazy allocation support.
    let mem_flags = if mem_type_count > 0 && !mem_type_prop_flags.is_null() {
        slice::from_raw_parts(mem_type_prop_flags, mem_type_count)
    } else {
        &[]
    };
    let (has_lazy, has_lazy_prot) = caps::scan_memory_type_lazy_support(mem_flags);
    inp.has_lazy_memory = has_lazy;
    inp.has_lazy_protected_memory = has_lazy_prot;

    // 4. Resolve core caps.
    let resolved = caps::resolve_vk_caps(&inp);
    *out_resolved = resolved;

    // 5. Probe all K_VK_FORMATS directly via vkGetPhysicalDeviceFormatProperties &
    //    vkGetPhysicalDeviceImageFormatProperties.
    type PfnGetFormatProps =
        unsafe extern "system" fn(*mut c_void, u32, *mut vk_abi::VkFormatProperties);
    type PfnGetImageFormatProps = unsafe extern "system" fn(
        *mut c_void,
        u32,
        u32,
        u32,
        u32,
        u32,
        *mut vk_abi::VkImageFormatProperties,
    ) -> i32;
    let get_fmt_props =
        vk_abi::load_fn::<PfnGetFormatProps>(vk_fns, VkProcSlot::GetPhysicalDeviceFormatProperties);
    let get_img_fmt_props = vk_abi::load_fn::<PfnGetImageFormatProps>(
        vk_fns,
        VkProcSlot::GetPhysicalDeviceImageFormatProperties,
    );

    let mut texturable = [false; NUM_VK_FORMATS];
    const K_TEXTURABLE_FLAG: u16 = 0x1;
    const K_RENDERABLE_FLAG: u16 = 0x2;
    const VK_IMAGE_TYPE_2D: u32 = 1;
    const VK_IMAGE_TILING_OPTIMAL: u32 = 0;
    const RT_USAGE: u32 = 0x01 | 0x02 | 0x04 | 0x10; // TRANSFER_SRC | DST | SAMPLED | COLOR_ATT

    for i in 0..NUM_VK_FORMATS {
        let vk_fmt = K_VK_FORMATS[i];
        let mut res = SkiaRsVkFormatInitResult {
            optimal_flags: 0,
            linear_flags: 0,
            sample_counts: [0; 5],
            sample_count_len: 0,
            color_type_infos: [SkiaRsVkColorTypeInfoSpec {
                color_type: 0,
                transfer_color_type: 0,
                flags: 0,
                read_swizzle_key: 0,
                write_swizzle_key: 0,
            }; 4],
            color_type_info_len: 0,
        };
        if caps::format_should_init(vk_fmt, resolved.supports_ycbcr_conversion, supports_rgba10x6) {
            if let Some(f) = get_fmt_props {
                let mut props = vk_abi::VkFormatProperties::default();
                f(phys_dev, vk_fmt, &mut props);
                res.linear_flags = caps::init_format_flags(props.linear_tiling_features);
                res.optimal_flags = caps::init_format_flags(props.optimal_tiling_features);
                if (res.optimal_flags & K_RENDERABLE_FLAG) != 0 {
                    if let Some(img_f) = get_img_fmt_props {
                        let mut img_props = vk_abi::VkImageFormatProperties::default();
                        if img_f(
                            phys_dev,
                            vk_fmt,
                            VK_IMAGE_TYPE_2D,
                            VK_IMAGE_TILING_OPTIMAL,
                            RT_USAGE,
                            0,
                            &mut img_props,
                        ) == vk_abi::VK_SUCCESS
                        {
                            let sc = caps::filter_sample_counts(
                                img_props.sample_counts,
                                inp.vendor_id,
                                inp.device_id,
                                inp.allow_msaa_on_imagination,
                                allow_msaa_on_new_intel,
                            );
                            res.sample_counts = sc.counts;
                            res.sample_count_len = sc.len;
                        }
                    }
                }
            }
        }
        let is_tex = (res.optimal_flags & K_TEXTURABLE_FLAG) != 0;
        texturable[i] = is_tex;
        if is_tex {
            let infos = caps::format_color_type_infos(vk_fmt);
            let n = infos.len().min(4);
            res.color_type_infos[..n].copy_from_slice(&infos[..n]);
            res.color_type_info_len = n as u32;
        }
        if !out_formats.is_null() && i < out_formats_cap {
            *out_formats.add(i) = res;
        }
    }

    // 6. Build color-type-to-format table.
    if !out_ct_table.is_null() && out_ct_table_cap > 0 {
        let ct_table = caps::build_color_type_to_format_table(&texturable);
        let n = ct_table.len().min(out_ct_table_cap);
        ptr::copy_nonoverlapping(ct_table.as_ptr(), out_ct_table, n);
    }

    // 7. Probe preferred stencil format.
    if !out_preferred_stencil_format.is_null() {
        const VK_FORMAT_S8_UINT: u32 = 127;
        const VK_FORMAT_D24_UNORM_S8_UINT: u32 = 129;
        let stencil_ok = |fmt: u32| -> bool {
            if let Some(f) = get_fmt_props {
                let mut props = vk_abi::VkFormatProperties::default();
                f(phys_dev, fmt, &mut props);
                caps::stencil_format_features_supported(props.optimal_tiling_features)
            } else {
                false
            }
        };
        let s8 = stencil_ok(VK_FORMAT_S8_UINT);
        let d24s8 = !s8 && stencil_ok(VK_FORMAT_D24_UNORM_S8_UINT);
        *out_preferred_stencil_format = caps::select_preferred_stencil_format(s8, d24s8);
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_vk_format_table_index(vk_format: u32) -> i32 {
    caps::vk_format_table_index(vk_format).map_or(-1, |i| i as i32)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_get_intel_gpu_type(device_id: u32) -> u32 {
    caps::get_intel_gpu_type(device_id) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_format_is_srgb(vk_format: u32) -> bool {
    caps::format_is_srgb(vk_format)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_can_copy_image(
    dst_format: u32,
    dst_sample_cnt: i32,
    dst_has_ycbcr: bool,
    src_format: u32,
    src_sample_cnt: i32,
    src_has_ycbcr: bool,
) -> bool {
    caps::can_copy_image(dst_format, dst_sample_cnt, dst_has_ycbcr, src_format, src_sample_cnt, src_has_ycbcr)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_can_copy_as_blit(
    dst_can_be_blit_dst: bool,
    src_can_be_blit_src: bool,
    dst_sample_cnt: i32,
    dst_has_ycbcr: bool,
    src_sample_cnt: i32,
    src_has_ycbcr: bool,
) -> bool {
    caps::can_copy_as_blit(
        dst_can_be_blit_dst,
        src_can_be_blit_src,
        dst_sample_cnt,
        dst_has_ycbcr,
        src_sample_cnt,
        src_has_ycbcr,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_can_copy_as_resolve(
    dst_format: u32,
    dst_sample_cnt: i32,
    dst_has_ycbcr: bool,
    src_format: u32,
    src_sample_cnt: i32,
    src_has_ycbcr: bool,
) -> bool {
    caps::can_copy_as_resolve(dst_format, dst_sample_cnt, dst_has_ycbcr, src_format, src_sample_cnt, src_has_ycbcr)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_core_can_copy_surface(
    input: *const SkiaRsVkCanCopySurfaceInput,
) -> bool {
    !input.is_null() && caps::can_copy_surface(&*input)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_core_resolve_rt_sample_count(
    requested_count: i32,
    counts: *const i32,
    len: usize,
) -> i32 {
    let s = if len > 0 && !counts.is_null() { slice::from_raw_parts(counts, len) } else { &[] };
    caps::resolve_render_target_sample_count(requested_count, s)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_core_max_rt_sample_count(
    counts: *const i32,
    len: usize,
) -> i32 {
    let s = if len > 0 && !counts.is_null() { slice::from_raw_parts(counts, len) } else { &[] };
    caps::max_render_target_sample_count(s)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_supported_write_pixels_color_type(
    surface_color_type: u32,
    vk_format: u32,
    is_external: bool,
    format_is_texturable: bool,
) -> SkiaRsVkSupportedTransferColorType {
    caps::supported_write_pixels_color_type(surface_color_type, vk_format, is_external, format_is_texturable)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_supported_read_pixels_color_type(
    src_color_type: u32,
    vk_format: u32,
    compression: u32,
    format_is_texturable: bool,
) -> SkiaRsVkSupportedTransferColorType {
    let comp = TextureCompressionType::from_u32(compression).unwrap_or(TextureCompressionType::None);
    caps::supported_read_pixels_color_type(src_color_type, vk_format, comp, format_is_texturable)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_surface_supports_read_pixels(
    is_protected: bool,
    is_texture: bool,
    has_texture_image: bool,
    tex_has_valid_ycbcr: bool,
    tex_vk_format: u32,
    is_render_target: bool,
    rt_num_samples: i32,
) -> u32 {
    caps::surface_supports_read_pixels(
        is_protected,
        is_texture,
        has_texture_image,
        tex_has_valid_ycbcr,
        tex_vk_format,
        is_render_target,
        rt_num_samples,
    ) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_surface_supports_write_pixels(
    is_render_target: bool,
    rt_num_samples: i32,
    is_texture: bool,
    has_texture_image: bool,
    tex_has_valid_ycbcr: bool,
) -> bool {
    caps::surface_supports_write_pixels(
        is_render_target,
        rt_num_samples,
        is_texture,
        has_texture_image,
        tex_has_valid_ycbcr,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_are_color_type_and_format_compatible(
    color_type: u32,
    vk_format: u32,
    ycbcr_is_valid: bool,
    ycbcr_has_external_format: bool,
    format_is_texturable: bool,
) -> bool {
    caps::are_color_type_and_format_compatible(
        color_type,
        vk_format,
        ycbcr_is_valid,
        ycbcr_has_external_format,
        format_is_texturable,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_compression_type_to_vk_format(
    compression: u32,
    etc2_texturable: bool,
    bc1_rgb_texturable: bool,
    bc1_rgba_texturable: bool,
) -> u32 {
    let comp = TextureCompressionType::from_u32(compression).unwrap_or(TextureCompressionType::None);
    caps::compression_type_to_vk_format(comp, etc2_texturable, bc1_rgb_texturable, bc1_rgba_texturable)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_dst_sample_flags_for_proxy(
    num_samples: i32,
    is_texture_proxy: bool,
    supports_vk_input_attachment: bool,
) -> u32 {
    caps::dst_sample_flags_for_proxy(num_samples, is_texture_proxy, supports_vk_input_attachment)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_supports_dynamic_msaa(
    supports_discardable_msaa_for_dmsaa: bool,
    supports_vk_input_attachment: bool,
    num_samples: i32,
) -> bool {
    caps::supports_dynamic_msaa(
        supports_discardable_msaa_for_dmsaa,
        supports_vk_input_attachment,
        num_samples,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_rt_supports_discardable_msaa(
    has_resolve_attachment: bool,
    resolve_supports_input_attachment: bool,
    rt_num_samples: i32,
    prefer_discardable_msaa: bool,
    supports_discardable_msaa_for_dmsaa: bool,
) -> bool {
    caps::render_target_supports_discardable_msaa(
        has_resolve_attachment,
        resolve_supports_input_attachment,
        rt_num_samples,
        prefer_discardable_msaa,
        supports_discardable_msaa_for_dmsaa,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_program_info_uses_discardable_msaa(
    target_has_vk_resolve_with_input: bool,
    program_num_samples: i32,
    target_num_samples: i32,
    prefer_discardable_msaa: bool,
    supports_discardable_msaa_for_dmsaa: bool,
) -> bool {
    caps::program_info_will_use_discardable_msaa(
        target_has_vk_resolve_with_input,
        program_num_samples,
        target_num_samples,
        prefer_discardable_msaa,
        supports_discardable_msaa_for_dmsaa,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_plan_program_desc_rp(
    render_pass_barriers: u32,
    target_has_vk_resolve_with_input: bool,
    program_num_samples: i32,
    target_num_samples: i32,
    color_load_op: u32,
    override_flags: u32,
    prefer_discardable_msaa: bool,
    supports_discardable_msaa_for_dmsaa: bool,
) -> SkiaRsVkProgramDescRenderPassPlan {
    caps::plan_program_desc_render_pass(
        render_pass_barriers,
        target_has_vk_resolve_with_input,
        program_num_samples,
        target_num_samples,
        color_load_op,
        override_flags,
        prefer_discardable_msaa,
        supports_discardable_msaa_for_dmsaa,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_fragment_uniform_binding() -> i32 {
    caps::fragment_uniform_binding()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_fragment_uniform_set() -> i32 {
    caps::fragment_uniform_set()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_push_constant_stage_flags() -> u32 {
    caps::push_constant_stage_flags()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_core_testing_combinations(
    out: *mut SkiaRsVkTestingCombination,
    cap: usize,
) -> usize {
    if !out.is_null() && cap > 0 {
        let n = TESTING_COMBINATIONS.len().min(cap);
        for i in 0..n {
            let c = TESTING_COMBINATIONS[i];
            *out.add(i) = SkiaRsVkTestingCombination {
                color_type: c.color_type,
                vk_format: c.vk_format,
            };
        }
    }
    TESTING_COMBINATIONS.len()
}

// ============================================================================
// 4. Buffer (`GrVkBuffer.cpp`) — Direct `vkCreateBuffer` / `vkBindBufferMemory` / `vkUpdateDescriptorSets`
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_core_create_buffer(
    ctx: *const SkiaRsVkDeviceCtx,
    size: u64,
    buffer_type: u32,
    access_pattern: u32,
    protected_context: bool,
    gpu_only_buffers_more_performant: bool,
    out_buffer: *mut u64,
    out_is_protected: *mut bool,
    out_alloc_usage: *mut u32,
) -> bool {
    if ctx.is_null() || out_buffer.is_null() {
        return false;
    }
    let ctx = &*ctx;
    let bt = GrGpuBufferType::from_u32(buffer_type).unwrap_or(GrGpuBufferType::Vertex);
    let ap = GrAccessPattern::from_u32(access_pattern).unwrap_or(GrAccessPattern::Dynamic);
    let plan = buffer::plan_vk_buffer_create(bt, ap, protected_context, gpu_only_buffers_more_performant);

    type PfnCreateBuffer = unsafe extern "system" fn(
        *mut c_void,
        *const vk_abi::VkBufferCreateInfo,
        *const c_void,
        *mut u64,
    ) -> i32;
    let Some(create_fn) = vk_abi::load_fn::<PfnCreateBuffer>(ctx.fns, VkProcSlot::CreateBuffer)
    else {
        return false;
    };
    let info = vk_abi::VkBufferCreateInfo {
        s_type: vk_abi::VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO,
        p_next: ptr::null(),
        flags: plan.vk_create_flags,
        size,
        usage: plan.vk_usage_flags,
        sharing_mode: 0, // VK_SHARING_MODE_EXCLUSIVE
        queue_family_index_count: 0,
        p_queue_family_indices: ptr::null(),
    };
    let mut buf = 0u64;
    let err = create_fn(ctx.device, &info, ptr::null(), &mut buf);
    vk_abi::check_vk_result(ctx, err, b"CreateBuffer\0", true);
    if err != vk_abi::VK_SUCCESS {
        return false;
    }
    *out_buffer = buf;
    if !out_is_protected.is_null() {
        *out_is_protected = plan.is_protected;
    }
    if !out_alloc_usage.is_null() {
        *out_alloc_usage = plan.alloc_usage;
    }
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_core_bind_buffer_memory(
    ctx: *const SkiaRsVkDeviceCtx,
    buffer: u64,
    memory: u64,
    offset: u64,
) -> bool {
    if ctx.is_null() {
        return false;
    }
    let ctx = &*ctx;
    type PfnBindBuffer = unsafe extern "system" fn(*mut c_void, u64, u64, u64) -> i32;
    let Some(bind_fn) = vk_abi::load_fn::<PfnBindBuffer>(ctx.fns, VkProcSlot::BindBufferMemory)
    else {
        return false;
    };
    let err = bind_fn(ctx.device, buffer, memory, offset);
    vk_abi::check_vk_result(ctx, err, b"BindBufferMemory\0", true);
    err == vk_abi::VK_SUCCESS
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_core_write_uniform_descriptor_set(
    ctx: *const SkiaRsVkDeviceCtx,
    dst_set: u64,
    dst_binding: u32,
    buffer: u64,
    size: u64,
) {
    if ctx.is_null() {
        return;
    }
    let ctx = &*ctx;
    type PfnUpdateDs = unsafe extern "system" fn(
        *mut c_void,
        u32,
        *const vk_abi::VkWriteDescriptorSet,
        u32,
        *const c_void,
    );
    let Some(update_fn) =
        vk_abi::load_fn::<PfnUpdateDs>(ctx.fns, VkProcSlot::UpdateDescriptorSets)
    else {
        return;
    };
    let buf_info = vk_abi::VkDescriptorBufferInfo {
        buffer,
        offset: 0,
        range: size,
    };
    let write = vk_abi::VkWriteDescriptorSet {
        s_type: vk_abi::VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET,
        p_next: ptr::null(),
        dst_set,
        dst_binding,
        dst_array_element: 0,
        descriptor_count: 1,
        descriptor_type: 6, // VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER
        p_image_info: ptr::null(),
        p_buffer_info: &buf_info,
        p_texel_buffer_view: ptr::null(),
    };
    update_fn(ctx.device, 1, &write, 0, ptr::null());
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_can_use_cmd_update_buffer(
    offset: usize,
    size: usize,
    avoid_update_buffers: bool,
) -> bool {
    buffer::can_use_vk_cmd_update_buffer(offset, size, avoid_update_buffers)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_buffer_map_read_size(
    is_read_map: bool,
    buffer_size: usize,
) -> usize {
    buffer::buffer_map_read_size(is_read_map, buffer_size)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_buffer_unmap_flush_size(
    is_write_discard: bool,
    buffer_size: usize,
) -> usize {
    buffer::buffer_unmap_flush_size(is_write_discard, buffer_size)
}

// ============================================================================
// 5. Image / ImageView / Texture / RenderTarget
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_stencil_image_usage_flags() -> u32 {
    image::stencil_image_usage_flags()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_msaa_image_usage_flags(memoryless: bool) -> u32 {
    image::msaa_image_usage_flags(memoryless)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_texture_image_usage_plan(
    renderable: bool,
) -> SkiaRsVkTextureImageUsagePlan {
    image::texture_image_usage_plan(renderable)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_plan_image_views(
    attachment_usages: u8,
) -> SkiaRsVkImageViewsPlan {
    image::plan_image_views(attachment_usages)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_core_create_image_view(
    ctx: *const SkiaRsVkDeviceCtx,
    image_handle: u64,
    format: u32,
    is_stencil: bool,
    miplevels: u32,
    ycbcr_conversion: u64,
    out_view: *mut u64,
) -> bool {
    if ctx.is_null() || out_view.is_null() {
        return false;
    }
    let ctx = &*ctx;
    type PfnCreateImageView = unsafe extern "system" fn(
        *mut c_void,
        *const vk_abi::VkImageViewCreateInfo,
        *const c_void,
        *mut u64,
    ) -> i32;
    let Some(create_fn) =
        vk_abi::load_fn::<PfnCreateImageView>(ctx.fns, VkProcSlot::CreateImageView)
    else {
        return false;
    };
    let ycbcr_info = vk_abi::VkSamplerYcbcrConversionInfo {
        s_type: vk_abi::VK_STRUCTURE_TYPE_SAMPLER_YCBCR_CONVERSION_INFO,
        p_next: ptr::null(),
        conversion: ycbcr_conversion,
    };
    let info = vk_abi::VkImageViewCreateInfo {
        s_type: vk_abi::VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO,
        p_next: if ycbcr_conversion != 0 {
            (&ycbcr_info as *const _) as *const c_void
        } else {
            ptr::null()
        },
        flags: 0,
        image: image_handle,
        view_type: 1, // VK_IMAGE_VIEW_TYPE_2D
        format,
        components: vk_abi::VkComponentMapping { r: 0, g: 0, b: 0, a: 0 },
        subresource_range: vk_abi::VkImageSubresourceRange {
            aspect_mask: image::image_view_aspect_mask(is_stencil),
            base_mip_level: 0,
            level_count: miplevels,
            base_array_layer: 0,
            layer_count: 1,
        },
    };
    let mut view = 0u64;
    let err = create_fn(ctx.device, &info, ptr::null(), &mut view);
    vk_abi::check_vk_result(ctx, err, b"CreateImageView\0", true);
    if err != vk_abi::VK_SUCCESS {
        return false;
    }
    *out_view = view;
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_core_create_image(
    ctx: *const SkiaRsVkDeviceCtx,
    image_type: u32,
    format: u32,
    width: u32,
    height: u32,
    levels: u32,
    samples: u32,
    image_tiling: u32,
    usage_flags: u32,
    desc_is_protected: bool,
    gpu_protected_context: bool,
    caps_supports_protected_content: bool,
    out_image: *mut u64,
    out_initial_layout: *mut u32,
    out_use_lazy_allocation: *mut bool,
    out_is_protected: *mut bool,
) -> bool {
    if ctx.is_null() || out_image.is_null() {
        return false;
    }
    let plan = image::plan_init_image_info(
        width,
        height,
        samples,
        image_tiling,
        usage_flags,
        desc_is_protected,
        gpu_protected_context,
        caps_supports_protected_content,
    );
    if !plan.valid {
        return false;
    }
    let ctx = &*ctx;
    type PfnCreateImage = unsafe extern "system" fn(
        *mut c_void,
        *const vk_abi::VkImageCreateInfo,
        *const c_void,
        *mut u64,
    ) -> i32;
    let Some(create_fn) = vk_abi::load_fn::<PfnCreateImage>(ctx.fns, VkProcSlot::CreateImage)
    else {
        return false;
    };
    let info = vk_abi::VkImageCreateInfo {
        s_type: vk_abi::VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO,
        p_next: ptr::null(),
        flags: plan.create_flags,
        image_type,
        format,
        extent: vk_abi::VkExtent3D { width, height, depth: 1 },
        mip_levels: levels,
        array_layers: 1,
        samples: plan.vk_samples,
        tiling: image_tiling,
        usage: usage_flags,
        sharing_mode: 0, // VK_SHARING_MODE_EXCLUSIVE
        queue_family_index_count: 0,
        p_queue_family_indices: ptr::null(),
        initial_layout: plan.initial_layout,
    };
    let mut img = 0u64;
    let res = create_fn(ctx.device, &info, ptr::null(), &mut img);
    vk_abi::check_vk_result(ctx, res, b"CreateImage\0", true);
    if res != vk_abi::VK_SUCCESS {
        return false;
    }
    *out_image = img;
    if !out_initial_layout.is_null() {
        *out_initial_layout = plan.initial_layout;
    }
    if !out_use_lazy_allocation.is_null() {
        *out_use_lazy_allocation = plan.use_lazy_allocation;
    }
    if !out_is_protected.is_null() {
        *out_is_protected = plan.is_protected_result;
    }
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_core_bind_image_memory(
    ctx: *const SkiaRsVkDeviceCtx,
    image_handle: u64,
    memory: u64,
    offset: u64,
) -> bool {
    if ctx.is_null() {
        return false;
    }
    let ctx = &*ctx;
    type PfnBindImage = unsafe extern "system" fn(*mut c_void, u64, u64, u64) -> i32;
    let Some(bind_fn) = vk_abi::load_fn::<PfnBindImage>(ctx.fns, VkProcSlot::BindImageMemory)
    else {
        return false;
    };
    let err = bind_fn(ctx.device, image_handle, memory, offset);
    vk_abi::check_vk_result(ctx, err, b"BindImageMemory\0", true);
    err == vk_abi::VK_SUCCESS
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_core_write_input_descriptor_set(
    ctx: *const SkiaRsVkDeviceCtx,
    dst_set: u64,
    dst_binding: u32,
    image_view: u64,
    image_layout: u32,
) {
    if ctx.is_null() {
        return;
    }
    let ctx = &*ctx;
    type PfnUpdateDs = unsafe extern "system" fn(
        *mut c_void,
        u32,
        *const vk_abi::VkWriteDescriptorSet,
        u32,
        *const c_void,
    );
    let Some(update_fn) =
        vk_abi::load_fn::<PfnUpdateDs>(ctx.fns, VkProcSlot::UpdateDescriptorSets)
    else {
        return;
    };
    let img_info = vk_abi::VkDescriptorImageInfo {
        sampler: 0,
        image_view,
        image_layout,
    };
    let write = vk_abi::VkWriteDescriptorSet {
        s_type: vk_abi::VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET,
        p_next: ptr::null(),
        dst_set,
        dst_binding,
        dst_array_element: 0,
        descriptor_count: 1,
        descriptor_type: 10, // VK_DESCRIPTOR_TYPE_INPUT_ATTACHMENT
        p_image_info: &img_info,
        p_buffer_info: ptr::null(),
        p_texel_buffer_view: ptr::null(),
    };
    update_fn(ctx.device, 1, &write, 0, ptr::null());
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_layout_to_pipeline_src_stage_flags(layout: u32) -> u32 {
    image::layout_to_pipeline_src_stage_flags(layout)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_layout_to_src_access_mask(layout: u32) -> u32 {
    image::layout_to_src_access_mask(layout)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_vk_format_to_aspect_flags(vk_format: u32) -> u32 {
    image::vk_format_to_aspect_flags(vk_format)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_solve_image_layout_transition(
    sharing_mode: u32,
    gpu_queue_index: u32,
    current_layout: u32,
    new_layout: u32,
    current_queue_index: u32,
    new_queue_family_index: u32,
    vk_format: u32,
) -> SkiaRsVkImageLayoutTransitionPlan {
    image::solve_image_layout_transition(
        sharing_mode,
        gpu_queue_index,
        current_layout,
        new_layout,
        current_queue_index,
        new_queue_family_index,
        vk_format,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_prepare_for_present_layout(
    current_layout: u32,
    initial_queue_family: u32,
    supports_swapchain: bool,
) -> u32 {
    image::prepare_for_present_layout(current_layout, initial_queue_family, supports_swapchain)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_renderpass_features_to_index(
    has_resolve: bool,
    has_stencil: bool,
    self_dep_flags: u32,
    load_from_resolve: u32,
) -> i32 {
    let lfr = LoadFromResolve::from_u32(load_from_resolve).unwrap_or(LoadFromResolve::No);
    image::renderpass_features_to_index(has_resolve, has_stencil, self_dep_flags, lfr) as i32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_wrapped_rt_sample_count_valid(
    requested_sample_cnt: i32,
    wrapped_sample_cnt: i32,
) -> bool {
    image::wrapped_rt_sample_count_valid(requested_sample_cnt, wrapped_sample_cnt)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_can_attempt_stencil_attachment(
    use_msaa_surface: bool,
    rt_num_samples: i32,
    supports_discardable_msaa_for_dmsaa: bool,
    color_supports_input_attachment: bool,
    wraps_secondary_cb: bool,
) -> bool {
    image::can_attempt_stencil_attachment(
        use_msaa_surface,
        rt_num_samples,
        supports_discardable_msaa_for_dmsaa,
        color_supports_input_attachment,
        wraps_secondary_cb,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_build_attachments_descriptor(
    color_format: u32,
    color_samples: i32,
    with_resolve: bool,
    with_stencil: bool,
    stencil_format: u32,
    stencil_samples: i32,
) -> SkiaRsVkBuiltAttachmentsDescriptor {
    image::build_attachments_descriptor(
        color_format,
        color_samples,
        with_resolve,
        with_stencil,
        stencil_format,
        stencil_samples,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_wrapped_texture_rt_usage_flags(
    vk_image_usage_flags: u32,
) -> u8 {
    image::wrapped_texture_rt_usage_flags(vk_image_usage_flags)
}

// ============================================================================
// 6. RenderPass & Framebuffer — Direct `vkCreateRenderPass` / `vkCreateFramebuffer`
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_core_create_framebuffer(
    ctx: *const SkiaRsVkDeviceCtx,
    compatible_render_pass: u64,
    color_view: u64,
    resolve_view: u64,
    stencil_view: u64,
    width: u32,
    height: u32,
    out_fb: *mut u64,
) -> bool {
    if ctx.is_null() || out_fb.is_null() {
        return false;
    }
    let ctx = &*ctx;
    type PfnCreateFb = unsafe extern "system" fn(
        *mut c_void,
        *const vk_abi::VkFramebufferCreateInfo,
        *const c_void,
        *mut u64,
    ) -> i32;
    let Some(create_fn) =
        vk_abi::load_fn::<PfnCreateFb>(ctx.fns, VkProcSlot::CreateFramebuffer)
    else {
        return false;
    };
    let plan = render_pass::plan_framebuffer_attachments(resolve_view != 0, stencil_view != 0);
    let mut attachments = [0u64; 3];
    attachments[0] = color_view;
    if plan.resolve_slot >= 0 {
        attachments[plan.resolve_slot as usize] = resolve_view;
    }
    if plan.stencil_slot >= 0 {
        attachments[plan.stencil_slot as usize] = stencil_view;
    }
    let info = vk_abi::VkFramebufferCreateInfo {
        s_type: vk_abi::VK_STRUCTURE_TYPE_FRAMEBUFFER_CREATE_INFO,
        p_next: ptr::null(),
        flags: 0,
        render_pass: compatible_render_pass,
        attachment_count: plan.num_attachments,
        p_attachments: attachments.as_ptr(),
        width,
        height,
        layers: 1,
    };
    let mut fb = 0u64;
    let err = create_fn(ctx.device, &info, ptr::null(), &mut fb);
    vk_abi::check_vk_result(ctx, err, b"CreateFramebuffer\0", true);
    if err != vk_abi::VK_SUCCESS {
        return false;
    }
    *out_fb = fb;
    true
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_simple_rp_color_ops(
    load_from_resolve: u32,
) -> SkiaRsVkLoadStoreOps {
    let lfr = LoadFromResolve::from_u32(load_from_resolve).unwrap_or(LoadFromResolve::No);
    render_pass::simple_render_pass_color_ops(lfr)
}

/// Plans attachments/subpasses/dependencies in safe Rust and directly invokes
/// `vkCreateRenderPass` + `vkGetRenderAreaGranularity`.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_core_create_render_pass(
    ctx: *const SkiaRsVkDeviceCtx,
    attachment_flags: u32,
    desc_io: *mut SkiaRsVkAttachmentsDescriptor,
    color_op: SkiaRsVkLoadStoreOps,
    resolve_op: SkiaRsVkLoadStoreOps,
    stencil_op: SkiaRsVkLoadStoreOps,
    self_dep_flags: u32,
    load_from_resolve: u32,
    out_render_pass: *mut u64,
    out_granularity_w: *mut u32,
    out_granularity_h: *mut u32,
    out_clear_value_count: *mut u32,
) -> bool {
    if ctx.is_null() || desc_io.is_null() || out_render_pass.is_null() {
        return false;
    }
    let lfr = LoadFromResolve::from_u32(load_from_resolve).unwrap_or(LoadFromResolve::No);
    let Some(plan) = render_pass::plan_render_pass_create(
        attachment_flags,
        *desc_io,
        color_op,
        resolve_op,
        stencil_op,
        self_dep_flags,
        lfr,
    ) else {
        return false;
    };
    *desc_io = plan.updated_descriptor;

    let ctx = &*ctx;
    type PfnCreateRp = unsafe extern "system" fn(
        *mut c_void,
        *const vk_abi::VkRenderPassCreateInfo,
        *const c_void,
        *mut u64,
    ) -> i32;
    type PfnGetGranularity =
        unsafe extern "system" fn(*mut c_void, u64, *mut vk_abi::VkExtent2D);
    let Some(create_fn) = vk_abi::load_fn::<PfnCreateRp>(ctx.fns, VkProcSlot::CreateRenderPass)
    else {
        return false;
    };

    let mut attachments = [vk_abi::VkAttachmentDescription::default(); 3];
    for i in 0..(plan.attachment_count as usize).min(3) {
        let a = &plan.attachments[i];
        attachments[i] = vk_abi::VkAttachmentDescription {
            flags: a.flags,
            format: a.format,
            samples: a.samples,
            load_op: a.load_op,
            store_op: a.store_op,
            stencil_load_op: a.stencil_load_op,
            stencil_store_op: a.stencil_store_op,
            initial_layout: a.initial_layout,
            final_layout: a.final_layout,
        };
    }

    let color_ref = vk_abi::VkAttachmentReference {
        attachment: plan.color_ref.attachment,
        layout: plan.color_ref.layout,
    };
    let resolve_ref = vk_abi::VkAttachmentReference {
        attachment: plan.resolve_ref.attachment,
        layout: plan.resolve_ref.layout,
    };
    let resolve_load_input_ref = vk_abi::VkAttachmentReference {
        attachment: plan.resolve_load_input_ref.attachment,
        layout: plan.resolve_load_input_ref.layout,
    };
    let stencil_ref = vk_abi::VkAttachmentReference {
        attachment: plan.stencil_ref.attachment,
        layout: plan.stencil_ref.layout,
    };

    let empty_subpass = vk_abi::VkSubpassDescription {
        flags: 0,
        pipeline_bind_point: 0, // VK_PIPELINE_BIND_POINT_GRAPHICS
        input_attachment_count: 0,
        p_input_attachments: ptr::null(),
        color_attachment_count: 0,
        p_color_attachments: ptr::null(),
        p_resolve_attachments: ptr::null(),
        p_depth_stencil_attachment: ptr::null(),
        preserve_attachment_count: 0,
        p_preserve_attachments: ptr::null(),
    };
    let mut subpasses = [empty_subpass; 2];
    subpasses[plan.main_subpass_index as usize] = vk_abi::VkSubpassDescription {
        flags: 0,
        pipeline_bind_point: 0,
        input_attachment_count: if plan.main_has_input_attachment { 1 } else { 0 },
        p_input_attachments: if plan.main_has_input_attachment { &color_ref } else { ptr::null() },
        color_attachment_count: plan.main_color_attachment_count,
        p_color_attachments: &color_ref,
        p_resolve_attachments: if plan.main_has_resolve_attachment {
            &resolve_ref
        } else {
            ptr::null()
        },
        p_depth_stencil_attachment: &stencil_ref,
        preserve_attachment_count: 0,
        p_preserve_attachments: ptr::null(),
    };
    if plan.has_load_subpass {
        subpasses[0] = vk_abi::VkSubpassDescription {
            flags: 0,
            pipeline_bind_point: 0,
            input_attachment_count: 1,
            p_input_attachments: &resolve_load_input_ref,
            color_attachment_count: 1,
            p_color_attachments: &color_ref,
            p_resolve_attachments: ptr::null(),
            p_depth_stencil_attachment: ptr::null(),
            preserve_attachment_count: 0,
            p_preserve_attachments: ptr::null(),
        };
    }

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

    let create_info = vk_abi::VkRenderPassCreateInfo {
        s_type: vk_abi::VK_STRUCTURE_TYPE_RENDER_PASS_CREATE_INFO,
        p_next: ptr::null(),
        flags: 0,
        attachment_count: plan.attachment_count,
        p_attachments: attachments.as_ptr(),
        subpass_count: plan.subpass_count,
        p_subpasses: subpasses.as_ptr(),
        dependency_count: plan.dependency_count,
        p_dependencies: deps.as_ptr(),
    };

    let mut rp = 0u64;
    let res = create_fn(ctx.device, &create_info, ptr::null(), &mut rp);
    vk_abi::check_vk_result(ctx, res, b"CreateRenderPass\0", true);
    if res != vk_abi::VK_SUCCESS {
        return false;
    }

    let mut gran = vk_abi::VkExtent2D::default();
    if let Some(gran_fn) =
        vk_abi::load_fn::<PfnGetGranularity>(ctx.fns, VkProcSlot::GetRenderAreaGranularity)
    {
        gran_fn(ctx.device, rp, &mut gran);
    }
    *out_render_pass = rp;
    if !out_granularity_w.is_null() {
        *out_granularity_w = gran.width;
    }
    if !out_granularity_h.is_null() {
        *out_granularity_h = gran.height;
    }
    if !out_clear_value_count.is_null() {
        *out_clear_value_count = plan.clear_value_count;
    }
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_core_rp_color_attachment_index(
    attachment_flags: u32,
    stored_color_attachment_index: u32,
    out_index: *mut u32,
) -> bool {
    let (has, idx) =
        render_pass::render_pass_color_attachment_index(attachment_flags, stored_color_attachment_index);
    if !out_index.is_null() {
        *out_index = idx;
    }
    has
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_core_rp_stencil_attachment_index(
    attachment_flags: u32,
    out_index: *mut u32,
) -> bool {
    let (has, idx) = render_pass::render_pass_stencil_attachment_index(attachment_flags);
    if !out_index.is_null() {
        *out_index = idx;
    }
    has
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_core_rp_is_compatible(
    lhs_desc: *const SkiaRsVkAttachmentsDescriptor,
    lhs_flags: u32,
    lhs_self_dep: u32,
    lhs_load_from_resolve: u32,
    rhs_desc: *const SkiaRsVkAttachmentsDescriptor,
    rhs_flags: u32,
    rhs_self_dep: u32,
    rhs_load_from_resolve: u32,
) -> bool {
    if lhs_desc.is_null() || rhs_desc.is_null() {
        return false;
    }
    render_pass::render_pass_is_compatible(
        &*lhs_desc,
        lhs_flags,
        lhs_self_dep,
        LoadFromResolve::from_u32(lhs_load_from_resolve).unwrap_or(LoadFromResolve::No),
        &*rhs_desc,
        rhs_flags,
        rhs_self_dep,
        LoadFromResolve::from_u32(rhs_load_from_resolve).unwrap_or(LoadFromResolve::No),
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_core_rp_equal_load_store_ops(
    attachment_flags: u32,
    desc: *const SkiaRsVkAttachmentsDescriptor,
    color_ops: SkiaRsVkLoadStoreOps,
    resolve_ops: SkiaRsVkLoadStoreOps,
    stencil_ops: SkiaRsVkLoadStoreOps,
) -> bool {
    !desc.is_null()
        && render_pass::render_pass_equal_load_store_ops(
            attachment_flags,
            &*desc,
            color_ops,
            resolve_ops,
            stencil_ops,
        )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_core_rp_gen_key(
    attachment_flags: u32,
    desc: *const SkiaRsVkAttachmentsDescriptor,
    self_dep_flags: u32,
    load_from_resolve: u32,
    external_render_pass: u64,
) -> SkiaRsVkRenderPassKeyWords {
    let default_desc = AttachmentsDescriptor::new();
    let d = if desc.is_null() { &default_desc } else { &*desc };
    render_pass::render_pass_gen_key(
        attachment_flags,
        d,
        self_dep_flags,
        LoadFromResolve::from_u32(load_from_resolve).unwrap_or(LoadFromResolve::No),
        external_render_pass,
    )
}

// ============================================================================
// 7. Sampler & SamplerYcbcrConversion — Direct `vkCreateSampler*`
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_core_create_ycbcr_conversion(
    ctx: *const SkiaRsVkDeviceCtx,
    create_info: *const c_void,
    out_conversion: *mut u64,
) -> bool {
    if ctx.is_null() || create_info.is_null() || out_conversion.is_null() {
        return false;
    }
    let ctx = &*ctx;
    type PfnCreateYcbcr =
        unsafe extern "system" fn(*mut c_void, *const c_void, *const c_void, *mut u64) -> i32;
    let Some(create_fn) =
        vk_abi::load_fn::<PfnCreateYcbcr>(ctx.fns, VkProcSlot::CreateSamplerYcbcrConversion)
    else {
        return false;
    };
    let mut conv = 0u64;
    let res = create_fn(ctx.device, create_info, ptr::null(), &mut conv);
    vk_abi::check_vk_result(ctx, res, b"CreateSamplerYcbcrConversion\0", true);
    if res != vk_abi::VK_SUCCESS {
        return false;
    }
    *out_conversion = conv;
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_core_create_sampler(
    ctx: *const SkiaRsVkDeviceCtx,
    filter_mode: u32,
    mipmap_mode: u8,
    wrap_x: u8,
    wrap_y: u8,
    is_aniso: bool,
    max_aniso: i32,
    caps_max_sampler_anisotropy: f32,
    use_mipmaps: bool,
    ycbcr_conversion: u64,
    has_required_ycbcr_filter: bool,
    required_ycbcr_filter: u32,
    out_sampler: *mut u64,
) -> bool {
    if ctx.is_null() || out_sampler.is_null() {
        return false;
    }
    let ctx = &*ctx;
    type PfnCreateSampler = unsafe extern "system" fn(
        *mut c_void,
        *const vk_abi::VkSamplerCreateInfo,
        *const c_void,
        *mut u64,
    ) -> i32;
    let Some(create_fn) = vk_abi::load_fn::<PfnCreateSampler>(ctx.fns, VkProcSlot::CreateSampler)
    else {
        return false;
    };
    let plan = sampler::plan_vk_sampler_create(
        filter_mode,
        SamplerMipmapMode::from_u8(mipmap_mode).unwrap_or(SamplerMipmapMode::None),
        SamplerWrapMode::from_u8(wrap_x).unwrap_or(SamplerWrapMode::Clamp),
        SamplerWrapMode::from_u8(wrap_y).unwrap_or(SamplerWrapMode::Clamp),
        is_aniso,
        max_aniso,
        caps_max_sampler_anisotropy,
        use_mipmaps,
        ycbcr_conversion != 0,
        has_required_ycbcr_filter,
        required_ycbcr_filter,
    );
    let ycbcr_info = vk_abi::VkSamplerYcbcrConversionInfo {
        s_type: vk_abi::VK_STRUCTURE_TYPE_SAMPLER_YCBCR_CONVERSION_INFO,
        p_next: ptr::null(),
        conversion: ycbcr_conversion,
    };
    let info = vk_abi::VkSamplerCreateInfo {
        s_type: vk_abi::VK_STRUCTURE_TYPE_SAMPLER_CREATE_INFO,
        p_next: if ycbcr_conversion != 0 {
            (&ycbcr_info as *const _) as *const c_void
        } else {
            ptr::null()
        },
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
    let mut s = 0u64;
    let res = create_fn(ctx.device, &info, ptr::null(), &mut s);
    vk_abi::check_vk_result(ctx, res, b"CreateSampler\0", true);
    if res != vk_abi::VK_SUCCESS {
        return false;
    }
    *out_sampler = s;
    true
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_generate_ycbcr_conversion_key(
    vk_format: u32,
    external_format: u64,
    model: u32,
    range: u32,
    x_chroma_offset: u32,
    y_chroma_offset: u32,
    chroma_filter: u32,
    force_explicit_reconstruction: u32,
    comp_r: u32,
    comp_g: u32,
    comp_b: u32,
    comp_a: u32,
) -> SkiaRsVkYcbcrConversionKey {
    sampler::generate_ycbcr_conversion_key(
        vk_format,
        external_format,
        model,
        range,
        x_chroma_offset,
        y_chroma_offset,
        chroma_filter,
        force_explicit_reconstruction,
        comp_r,
        comp_g,
        comp_b,
        comp_a,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_next_sampler_unique_id() -> u32 {
    sampler::next_sampler_unique_id()
}

// ============================================================================
// 8. Semaphore & Descriptors — Direct `vkCreate*` / `vkAllocateDescriptorSets`
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_core_create_semaphore(
    ctx: *const SkiaRsVkDeviceCtx,
    out_semaphore: *mut u64,
) -> bool {
    if ctx.is_null() || out_semaphore.is_null() {
        return false;
    }
    let ctx = &*ctx;
    type PfnCreateSem = unsafe extern "system" fn(
        *mut c_void,
        *const vk_abi::VkSemaphoreCreateInfo,
        *const c_void,
        *mut u64,
    ) -> i32;
    let Some(create_fn) = vk_abi::load_fn::<PfnCreateSem>(ctx.fns, VkProcSlot::CreateSemaphore)
    else {
        return false;
    };
    let info = vk_abi::VkSemaphoreCreateInfo {
        s_type: vk_abi::VK_STRUCTURE_TYPE_SEMAPHORE_CREATE_INFO,
        p_next: ptr::null(),
        flags: 0,
    };
    let mut sem = 0u64;
    let res = create_fn(ctx.device, &info, ptr::null(), &mut sem);
    vk_abi::check_vk_result(ctx, res, b"CreateSemaphore\0", true);
    if res != vk_abi::VK_SUCCESS {
        return false;
    }
    *out_semaphore = sem;
    true
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_plan_semaphore_wrap(
    wrap_type: u32,
    ownership: u32,
) -> SkiaRsVkSemaphoreWrapPlan {
    descriptor::plan_semaphore_wrap(wrap_type, ownership)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_core_create_descriptor_pool(
    ctx: *const SkiaRsVkDeviceCtx,
    desc_type: u32,
    count: u32,
    out_pool: *mut u64,
) -> bool {
    if ctx.is_null() || out_pool.is_null() {
        return false;
    }
    let ctx = &*ctx;
    type PfnCreatePool = unsafe extern "system" fn(
        *mut c_void,
        *const vk_abi::VkDescriptorPoolCreateInfo,
        *const c_void,
        *mut u64,
    ) -> i32;
    let Some(create_fn) =
        vk_abi::load_fn::<PfnCreatePool>(ctx.fns, VkProcSlot::CreateDescriptorPool)
    else {
        return false;
    };
    let pool_size = vk_abi::VkDescriptorPoolSize {
        desc_type,
        descriptor_count: count,
    };
    let info = vk_abi::VkDescriptorPoolCreateInfo {
        s_type: vk_abi::VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO,
        p_next: ptr::null(),
        flags: 0,
        max_sets: count,
        pool_size_count: 1,
        p_pool_sizes: &pool_size,
    };
    let mut pool = 0u64;
    let res = create_fn(ctx.device, &info, ptr::null(), &mut pool);
    vk_abi::check_vk_result(ctx, res, b"CreateDescriptorPool\0", true);
    if res != vk_abi::VK_SUCCESS {
        return false;
    }
    *out_pool = pool;
    true
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_descriptor_pool_is_compatible(
    pool_type: u32,
    pool_count: u32,
    req_type: u32,
    req_count: u32,
) -> bool {
    descriptor::descriptor_pool_is_compatible(pool_type, pool_count, req_type, req_count)
}

/// Directly builds `VkDescriptorSetLayoutBinding[]` + `VkDescriptorSetLayoutCreateInfo`,
/// calls `vkCreateDescriptorSetLayout`, and computes `desc_count_per_set`.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_core_create_descriptor_set_layout(
    ctx: *const SkiaRsVkDeviceCtx,
    desc_type: u32,
    uniform_binding: u32,
    visibilities: *const u32,
    immutable_sampler_handles: *const u64,
    count: usize,
    ycbcr_desc_count: u32,
    out_layout: *mut u64,
    out_desc_count_per_set: *mut u32,
) -> bool {
    if ctx.is_null() || out_layout.is_null() || out_desc_count_per_set.is_null() {
        return false;
    }
    let ctx = &*ctx;
    type PfnCreateDsl = unsafe extern "system" fn(
        *mut c_void,
        *const vk_abi::VkDescriptorSetLayoutCreateInfo,
        *const c_void,
        *mut u64,
    ) -> i32;
    let Some(create_fn) =
        vk_abi::load_fn::<PfnCreateDsl>(ctx.fns, VkProcSlot::CreateDescriptorSetLayout)
    else {
        return false;
    };

    let vis = if count > 0 && !visibilities.is_null() {
        slice::from_raw_parts(visibilities, count)
    } else {
        &[]
    };
    let samplers = if count > 0 && !immutable_sampler_handles.is_null() {
        slice::from_raw_parts(immutable_sampler_handles, count)
    } else {
        &[]
    };

    const VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER: u32 = 1;
    const VK_DESCRIPTOR_TYPE_UNIFORM_TEXEL_BUFFER: u32 = 4;
    const VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER: u32 = 6;

    let mut bindings: Vec<vk_abi::VkDescriptorSetLayoutBinding> = Vec::new();
    let mut has_imm: Vec<bool> = Vec::new();

    if desc_type == VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER
        || desc_type == VK_DESCRIPTOR_TYPE_UNIFORM_TEXEL_BUFFER
    {
        bindings.reserve(vis.len());
        has_imm.reserve(vis.len());
        for i in 0..vis.len() {
            let imm_ptr = if desc_type == VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER
                && i < samplers.len()
                && samplers[i] != 0
            {
                has_imm.push(true);
                &samplers[i] as *const u64
            } else {
                has_imm.push(false);
                ptr::null()
            };
            bindings.push(vk_abi::VkDescriptorSetLayoutBinding {
                binding: i as u32,
                descriptor_type: desc_type,
                descriptor_count: 1,
                stage_flags: descriptor::visibility_to_vk_stage_flags(vis[i]),
                p_immutable_samplers: imm_ptr,
            });
        }
        *out_desc_count_per_set =
            descriptor::compute_descriptor_count_per_set(desc_type, &has_imm, ycbcr_desc_count);
    } else {
        let binding_idx = if desc_type == VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER {
            uniform_binding
        } else {
            0
        };
        let stage_flags = descriptor::visibility_to_vk_stage_flags(vis.first().copied().unwrap_or(0));
        bindings.push(vk_abi::VkDescriptorSetLayoutBinding {
            binding: binding_idx,
            descriptor_type: desc_type,
            descriptor_count: 1,
            stage_flags,
            p_immutable_samplers: ptr::null(),
        });
        *out_desc_count_per_set = descriptor::compute_descriptor_count_per_set(desc_type, &[], 0);
    }

    let info = vk_abi::VkDescriptorSetLayoutCreateInfo {
        s_type: vk_abi::VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO,
        p_next: ptr::null(),
        flags: 0,
        binding_count: bindings.len() as u32,
        p_bindings: if bindings.is_empty() { ptr::null() } else { bindings.as_ptr() },
    };
    let mut layout = 0u64;
    let res = create_fn(ctx.device, &info, ptr::null(), &mut layout);
    vk_abi::check_vk_result(ctx, res, b"CreateDescriptorSetLayout\0", true);
    if res != vk_abi::VK_SUCCESS {
        return false;
    }
    *out_layout = layout;
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_core_allocate_descriptor_set(
    ctx: *const SkiaRsVkDeviceCtx,
    pool: u64,
    layout: u64,
    must_leak_on_error: bool,
    out_ds: *mut u64,
    out_should_leak_pool: *mut bool,
) -> bool {
    if !out_should_leak_pool.is_null() {
        *out_should_leak_pool = false;
    }
    if ctx.is_null() || out_ds.is_null() {
        return false;
    }
    let ctx = &*ctx;
    type PfnAllocDs = unsafe extern "system" fn(
        *mut c_void,
        *const vk_abi::VkDescriptorSetAllocateInfo,
        *mut u64,
    ) -> i32;
    let Some(alloc_fn) =
        vk_abi::load_fn::<PfnAllocDs>(ctx.fns, VkProcSlot::AllocateDescriptorSets)
    else {
        return false;
    };
    let info = vk_abi::VkDescriptorSetAllocateInfo {
        s_type: vk_abi::VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO,
        p_next: ptr::null(),
        descriptor_pool: pool,
        descriptor_set_count: 1,
        p_set_layouts: &layout,
    };
    let mut ds = 0u64;
    let res = alloc_fn(ctx.device, &info, &mut ds);
    vk_abi::check_vk_result(ctx, res, b"AllocateDescriptorSets\0", true);
    if res != vk_abi::VK_SUCCESS {
        if !out_should_leak_pool.is_null() {
            *out_should_leak_pool =
                descriptor::should_leak_descriptor_pool_on_alloc_error(must_leak_on_error, res);
        }
        return false;
    }
    *out_ds = ds;
    true
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_advance_descriptor_pool_count(
    max_descriptors: u32,
    current_descriptor_count: u32,
    desc_count_per_set: u32,
    has_pool: bool,
) -> SkiaRsVkDescriptorAllocStep {
    descriptor::advance_descriptor_pool_count(
        max_descriptors,
        current_descriptor_count,
        desc_count_per_set,
        has_pool,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_descriptor_manager_is_zero_sampler(
    desc_type: u32,
    binding_visibilities_len: usize,
) -> bool {
    descriptor::descriptor_manager_is_zero_sampler(desc_type, binding_visibilities_len)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_core_descriptor_manager_is_compatible(
    manager_desc_type: u32,
    req_desc_type: u32,
    manager_visibilities: *const u32,
    manager_sampler_ptrs: *const usize,
    manager_len: usize,
    req_visibilities: *const u32,
    req_sampler_ptrs: *const usize,
    req_len: usize,
) -> bool {
    let mgr_vis = if manager_len > 0 && !manager_visibilities.is_null() {
        slice::from_raw_parts(manager_visibilities, manager_len)
    } else {
        &[]
    };
    let mgr_samp = if manager_len > 0 && !manager_sampler_ptrs.is_null() {
        slice::from_raw_parts(manager_sampler_ptrs, manager_len)
    } else {
        &[]
    };
    let req_vis = if req_len > 0 && !req_visibilities.is_null() {
        slice::from_raw_parts(req_visibilities, req_len)
    } else {
        &[]
    };
    let req_samp = if req_len > 0 && !req_sampler_ptrs.is_null() {
        slice::from_raw_parts(req_sampler_ptrs, req_len)
    } else {
        &[]
    };
    descriptor::descriptor_manager_is_compatible(
        manager_desc_type,
        req_desc_type,
        mgr_vis,
        mgr_samp,
        req_vis,
        req_samp,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_core_get_phys_dev_props(
    vk_fns: *const c_void,
    phys_dev: *mut c_void,
    out_props: *mut c_void,
    out_mem_props: *mut c_void,
) {
    if vk_fns.is_null() || phys_dev.is_null() {
        return;
    }
    type Pfn = unsafe extern "system" fn(*mut c_void, *mut c_void);
    if !out_props.is_null() {
        if let Some(f) = vk_abi::load_fn::<Pfn>(vk_fns, VkProcSlot::GetPhysicalDeviceProperties) {
            f(phys_dev, out_props);
        }
    }
    if !out_mem_props.is_null() {
        if let Some(f) =
            vk_abi::load_fn::<Pfn>(vk_fns, VkProcSlot::GetPhysicalDeviceMemoryProperties)
        {
            f(phys_dev, out_mem_props);
        }
    }
}
