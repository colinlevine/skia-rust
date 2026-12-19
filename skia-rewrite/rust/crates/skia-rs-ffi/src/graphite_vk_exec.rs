//! C++/Rust FFI exports for Phase 4B Module P4.26 (`skia-rs-graphite-vk-exec`)
//! plus direct `VulkanInterface::fFunctions` execution (`gr_exec_vk_abi`).
//!
//! All `unsafe` FFI and raw `PFN_vk*` calls live strictly in `skia-rs-ffi`;
//! logic crate `skia_rs_graphite_vk_exec` remains `#![forbid(unsafe_code)]`.

use core::ffi::{c_char, c_void};
use core::ptr;
use core::slice;

use skia_rs_gpu_shared::blend::{BlendCoeff, BlendEquation};
use skia_rs_gpu_vk_shared::interface::VkProcSlot;
use skia_rs_graphite_vk_core::utils::{self as vk_core_utils, DescriptorDataInput as CoreDescInput};
use skia_rs_graphite_vk_exec::command_buffer::{
    self, BarrierType, IRect, ImageLayoutTransition, ImageStateUpdateDecision,
};
use skia_rs_graphite_vk_exec::compute_pipeline::{self, ComputeResourceType};
use skia_rs_graphite_vk_exec::descriptor_pool::{
    self, DescriptorDataDesc, DescriptorType,
};
use skia_rs_graphite_vk_exec::graphics_pipeline::{
    self, CompareOp, DepthStencilInput, PipelineDynamicSnapshot, PrimitiveType, StencilFace,
    StencilOp, VertexAttribType,
};
use skia_rs_graphite_vk_exec::precompile_shader;
use skia_rs_graphite_vk_exec::queue_manager;
use skia_rs_graphite_vk_exec::resource_provider;
use skia_rs_graphite_vk_exec::spirv_transforms::{self, SpirvTransformOptions};

use crate::gpu_vk_shared::{vk_abi, SkiaRsVkDeviceCtx};

// ============================================================================
// Internal Vulkan C ABI Structs for Graphite Exec (Skipped by gen-ffi-headers)
// ============================================================================

mod gr_exec_vk_abi {
    use core::ffi::c_void;

    use crate::gpu_vk_shared::vk_abi::VkPipelineShaderStageCreateInfo;

    pub const VK_STRUCTURE_TYPE_QUERY_POOL_CREATE_INFO: u32 = 11;
    pub const VK_STRUCTURE_TYPE_COMPUTE_PIPELINE_CREATE_INFO: u32 = 29;
    pub const VK_STRUCTURE_TYPE_PIPELINE_LIBRARY_CREATE_INFO_KHR: u32 = 1000290000;
    pub const VK_STRUCTURE_TYPE_GRAPHICS_PIPELINE_LIBRARY_CREATE_INFO_EXT: u32 = 1000320002;

    pub const VK_PIPELINE_CREATE_LIBRARY_BIT_KHR: u32 = 0x0000_0800;
    pub const VK_GRAPHICS_PIPELINE_LIBRARY_VERTEX_INPUT_INTERFACE_BIT_EXT: u32 = 0x0000_0001;
    pub const VK_GRAPHICS_PIPELINE_LIBRARY_PRE_RASTERIZATION_SHADERS_BIT_EXT: u32 = 0x0000_0002;
    pub const VK_GRAPHICS_PIPELINE_LIBRARY_FRAGMENT_SHADER_BIT_EXT: u32 = 0x0000_0004;
    pub const VK_GRAPHICS_PIPELINE_LIBRARY_FRAGMENT_OUTPUT_INTERFACE_BIT_EXT: u32 = 0x0000_0008;

    pub const VK_QUERY_TYPE_OCCLUSION: u32 = 0;
    pub const VK_QUERY_TYPE_TIMESTAMP: u32 = 2;
    pub const VK_QUERY_CONTROL_PRECISE_BIT: u32 = 1;
    pub const VK_QUERY_RESULT_64_BIT: u32 = 1;
    pub const VK_QUERY_RESULT_WAIT_BIT: u32 = 2;

    pub const VK_STENCIL_FACE_FRONT_BIT: u32 = 1;
    pub const VK_STENCIL_FACE_BACK_BIT: u32 = 2;
    pub const VK_STENCIL_FACE_FRONT_AND_BACK: u32 = 3;

    pub const VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT: u32 = 0x0000_0001;
    pub const VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT: u32 = 0x0000_0080;
    pub const VK_PIPELINE_STAGE_TRANSFER_BIT: u32 = 0x0000_1000;
    pub const VK_PIPELINE_STAGE_BOTTOM_OF_PIPE_BIT: u32 = 0x0000_2000;

    pub const VK_SHADER_STAGE_VERTEX_BIT: u32 = 0x0000_0001;
    pub const VK_SHADER_STAGE_FRAGMENT_BIT: u32 = 0x0000_0010;
    pub const VK_SHADER_STAGE_COMPUTE_BIT: u32 = 0x0000_0020;

    pub const VK_DESCRIPTOR_TYPE_INPUT_ATTACHMENT: u32 = 10;
    pub const VK_IMAGE_LAYOUT_GENERAL: u32 = 1;
    pub const VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL: u32 = 6;
    pub const VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL: u32 = 7;
    pub const VK_IMAGE_ASPECT_COLOR_BIT: u32 = 1;
    pub const VK_PIPELINE_BIND_POINT_GRAPHICS: u32 = 0;
    pub const VK_SUBPASS_CONTENTS_INLINE: u32 = 0;
    pub const VK_COMMAND_BUFFER_LEVEL_PRIMARY: u32 = 0;
    pub const VK_COMMAND_BUFFER_USAGE_ONE_TIME_SUBMIT_BIT: u32 = 1;
    pub const VK_INDEX_TYPE_UINT16: u32 = 0;
    pub const VK_DEPENDENCY_BY_REGION_BIT: u32 = 1;
    pub const VK_FRAME_BOUNDARY_FRAME_END_BIT_EXT: u32 = 1;
    pub const VK_NOT_READY: i32 = 1;
    pub const VK_TIMEOUT: i32 = 2;

    #[repr(C)]
    pub struct VkComputePipelineCreateInfo {
        pub s_type: u32,
        pub p_next: *const c_void,
        pub flags: u32,
        pub stage: VkPipelineShaderStageCreateInfo,
        pub layout: u64,
        pub base_pipeline_handle: u64,
        pub base_pipeline_index: i32,
    }

    #[repr(C)]
    pub struct VkPipelineLibraryCreateInfoKHR {
        pub s_type: u32,
        pub p_next: *const c_void,
        pub library_count: u32,
        pub p_libraries: *const u64,
    }

    #[repr(C)]
    pub struct VkGraphicsPipelineLibraryCreateInfoEXT {
        pub s_type: u32,
        pub p_next: *const c_void,
        pub flags: u32,
    }

    #[repr(C)]
    pub struct VkQueryPoolCreateInfo {
        pub s_type: u32,
        pub p_next: *const c_void,
        pub flags: u32,
        pub query_type: u32,
        pub query_count: u32,
        pub pipeline_statistics: u32,
    }
}

unsafe fn create_dsl_direct(
    c: &SkiaRsVkDeviceCtx,
    descs: &[CoreDescInput],
    imm_samplers: &[u64],
) -> u64 {
    type PfnCreateDsl = unsafe extern "system" fn(
        *mut c_void,
        *const vk_abi::VkDescriptorSetLayoutCreateInfo,
        *const c_void,
        *mut u64,
    ) -> i32;
    let Some(func) = vk_abi::load_fn::<PfnCreateDsl>(c.fns, VkProcSlot::CreateDescriptorSetLayout)
    else {
        return 0;
    };
    let planned = vk_core_utils::plan_descriptor_set_layout_bindings(descs);
    let mut bindings = Vec::with_capacity(planned.len());
    for p in &planned {
        let idx = p.source_index as usize;
        let imm_ptr = if idx < imm_samplers.len() && imm_samplers[idx] != 0 {
            &imm_samplers[idx] as *const u64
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
    let mut layout = 0u64;
    let res = func(c.device, &ci, ptr::null(), &mut layout);
    vk_abi::check_vk_result(c, res, b"CreateDescriptorSetLayout\0", true);
    if res == vk_abi::VK_SUCCESS {
        layout
    } else {
        0
    }
}

unsafe fn destroy_dsl_direct(c: &SkiaRsVkDeviceCtx, layout: u64) {
    if layout == 0 {
        return;
    }
    type PfnDestroyDsl = unsafe extern "system" fn(*mut c_void, u64, *const c_void);
    if let Some(f) =
        vk_abi::load_fn::<PfnDestroyDsl>(c.fns, VkProcSlot::DestroyDescriptorSetLayout)
    {
        f(c.device, layout, ptr::null());
    }
}

unsafe fn destroy_shader_module_direct(c: &SkiaRsVkDeviceCtx, module: u64) {
    if module == 0 {
        return;
    }
    type PfnDestroyMod = unsafe extern "system" fn(*mut c_void, u64, *const c_void);
    if let Some(f) = vk_abi::load_fn::<PfnDestroyMod>(c.fns, VkProcSlot::DestroyShaderModule) {
        f(c.device, module, ptr::null());
    }
}

unsafe fn destroy_pipeline_layout_direct(c: &SkiaRsVkDeviceCtx, layout: u64) {
    if layout == 0 {
        return;
    }
    type PfnDestroyPl = unsafe extern "system" fn(*mut c_void, u64, *const c_void);
    if let Some(f) = vk_abi::load_fn::<PfnDestroyPl>(c.fns, VkProcSlot::DestroyPipelineLayout) {
        f(c.device, layout, ptr::null());
    }
}

unsafe fn destroy_pipeline_direct(c: &SkiaRsVkDeviceCtx, pipeline: u64) {
    if pipeline == 0 {
        return;
    }
    type PfnDestroyP = unsafe extern "system" fn(*mut c_void, u64, *const c_void);
    if let Some(f) = vk_abi::load_fn::<PfnDestroyP>(c.fns, VkProcSlot::DestroyPipeline) {
        f(c.device, pipeline, ptr::null());
    }
}

unsafe fn create_graphics_pipeline_direct(
    c: &SkiaRsVkDeviceCtx,
    pipeline_cache: u64,
    supports_cache_control: bool,
    ci: &mut vk_abi::VkGraphicsPipelineCreateInfo,
    out_compile_required: &mut bool,
) -> u64 {
    type PfnCreateGfx = unsafe extern "system" fn(
        *mut c_void,
        u64,
        u32,
        *const vk_abi::VkGraphicsPipelineCreateInfo,
        *const c_void,
        *mut u64,
    ) -> i32;
    let Some(func) = vk_abi::load_fn::<PfnCreateGfx>(c.fns, VkProcSlot::CreateGraphicsPipelines)
    else {
        return 0;
    };

    let mut pipeline = 0u64;
    let mut result = vk_abi::VK_PIPELINE_COMPILE_REQUIRED;
    if supports_cache_control {
        ci.flags |= vk_abi::VK_PIPELINE_CREATE_FAIL_ON_PIPELINE_COMPILE_REQUIRED_BIT;
        result = func(c.device, pipeline_cache, 1, ci, ptr::null(), &mut pipeline);
        vk_abi::check_vk_result(c, result, b"CreateGraphicsPipelines\0", false);
    }
    if result == vk_abi::VK_PIPELINE_COMPILE_REQUIRED {
        ci.flags &= !vk_abi::VK_PIPELINE_CREATE_FAIL_ON_PIPELINE_COMPILE_REQUIRED_BIT;
        result = func(c.device, pipeline_cache, 1, ci, ptr::null(), &mut pipeline);
        vk_abi::check_vk_result(c, result, b"CreateGraphicsPipelines\0", true);
        if result == vk_abi::VK_SUCCESS {
            *out_compile_required = true;
        }
    }
    if result == vk_abi::VK_SUCCESS {
        pipeline
    } else {
        0
    }
}

// ============================================================================
// 1. VulkanSpirvTransforms & PrecompileShader
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_transform_spirv(
    words_in: *const u32,
    len_in: usize,
    multisample_input_load: bool,
    out_ptr: *mut *mut u32,
    out_len: *mut usize,
) -> bool {
    if out_ptr.is_null() || out_len.is_null() {
        return false;
    }
    let slice_in = if words_in.is_null() || len_in == 0 {
        &[]
    } else {
        slice::from_raw_parts(words_in, len_in)
    };
    let out = spirv_transforms::transform_spirv(
        slice_in,
        SpirvTransformOptions {
            multisample_input_load,
        },
    );
    let boxed = out.into_boxed_slice();
    let len = boxed.len();
    *out_ptr = Box::into_raw(boxed) as *mut u32;
    *out_len = len;
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_free_u32_slice(ptr: *mut u32, len: usize) {
    if !ptr.is_null() {
        drop(Box::from_raw(ptr::slice_from_raw_parts_mut(ptr, len)));
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiVulkanYcbcrPrecompilePlan {
    pub valid: bool,
    pub raw: bool,
    pub wrap_in_local_matrix: bool,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_plan_ycbcr_precompile_shader(
    ycbcr_info_is_valid: bool,
    out: *mut FfiVulkanYcbcrPrecompilePlan,
) -> bool {
    if out.is_null() {
        return false;
    }
    let p = precompile_shader::plan_vulkan_ycbcr_precompile_shader(ycbcr_info_is_valid);
    *out = FfiVulkanYcbcrPrecompilePlan {
        valid: p.valid,
        raw: p.raw,
        wrap_in_local_matrix: p.wrap_in_local_matrix,
    };
    true
}

// ============================================================================
// 2. VulkanDescriptorPool & VulkanDescriptorSet (Direct Vulkan)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiDescriptorDataInput {
    pub desc_type: u8,
    pub stage_flags: u8,
    pub binding_index: i32,
    pub count: u32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_create_descriptor_pool(
    ctx: *const SkiaRsVkDeviceCtx,
    descs: *const FfiDescriptorDataInput,
    desc_count: usize,
    num_sets: u32,
    out_pool: *mut u64,
) -> bool {
    if ctx.is_null() || descs.is_null() || desc_count == 0 || num_sets == 0 || out_pool.is_null() {
        return false;
    }
    *out_pool = 0;
    let inputs = slice::from_raw_parts(descs, desc_count);
    let mut rust_descs = Vec::with_capacity(inputs.len());
    for d in inputs {
        let Some(dt) = DescriptorType::from_u8(d.desc_type) else {
            return false;
        };
        rust_descs.push(DescriptorDataDesc {
            desc_type: dt,
            count: d.count,
            binding_index: d.binding_index,
            stage_flags: d.stage_flags,
        });
    }
    let Some(sizes) = descriptor_pool::consolidate_pool_sizes(&rust_descs, num_sets) else {
        return false;
    };
    let vk_sizes: Vec<vk_abi::VkDescriptorPoolSize> = sizes
        .iter()
        .map(|s| vk_abi::VkDescriptorPoolSize {
            desc_type: s.vk_type,
            descriptor_count: s.descriptor_count,
        })
        .collect();
    let c = &*ctx;
    type PfnCreatePool = unsafe extern "system" fn(
        *mut c_void,
        *const vk_abi::VkDescriptorPoolCreateInfo,
        *const c_void,
        *mut u64,
    ) -> i32;
    let Some(func) = vk_abi::load_fn::<PfnCreatePool>(c.fns, VkProcSlot::CreateDescriptorPool)
    else {
        return false;
    };
    let ci = vk_abi::VkDescriptorPoolCreateInfo {
        s_type: vk_abi::VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO,
        p_next: ptr::null(),
        flags: 0,
        max_sets: num_sets,
        pool_size_count: vk_sizes.len() as u32,
        p_pool_sizes: vk_sizes.as_ptr(),
    };
    let mut pool = 0u64;
    let res = func(c.device, &ci, ptr::null(), &mut pool);
    vk_abi::check_vk_result(c, res, b"CreateDescriptorPool\0", true);
    if res != vk_abi::VK_SUCCESS {
        return false;
    }
    *out_pool = pool;
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_destroy_descriptor_pool(
    ctx: *const SkiaRsVkDeviceCtx,
    pool: u64,
    layout: u64,
) {
    if ctx.is_null() {
        return;
    }
    let c = &*ctx;
    if pool != 0 {
        type PfnDestroyPool = unsafe extern "system" fn(*mut c_void, u64, *const c_void);
        if let Some(f) = vk_abi::load_fn::<PfnDestroyPool>(c.fns, VkProcSlot::DestroyDescriptorPool)
        {
            f(c.device, pool, ptr::null());
        }
    }
    destroy_dsl_direct(c, layout);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_allocate_descriptor_set(
    ctx: *const SkiaRsVkDeviceCtx,
    pool: u64,
    layout: u64,
    must_leak_on_error: bool,
    out_set: *mut u64,
    out_should_leak: *mut bool,
) -> bool {
    if !out_should_leak.is_null() {
        *out_should_leak = false;
    }
    if ctx.is_null() || pool == 0 || out_set.is_null() {
        return false;
    }
    *out_set = 0;
    let c = &*ctx;
    type PfnAllocDs = unsafe extern "system" fn(
        *mut c_void,
        *const vk_abi::VkDescriptorSetAllocateInfo,
        *mut u64,
    ) -> i32;
    let Some(func) = vk_abi::load_fn::<PfnAllocDs>(c.fns, VkProcSlot::AllocateDescriptorSets)
    else {
        return false;
    };
    let ai = vk_abi::VkDescriptorSetAllocateInfo {
        s_type: vk_abi::VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO,
        p_next: ptr::null(),
        descriptor_pool: pool,
        descriptor_set_count: 1,
        p_set_layouts: &layout,
    };
    let mut set = 0u64;
    let res = func(c.device, &ai, &mut set);
    vk_abi::check_vk_result(c, res, b"AllocateDescriptorSets\0", true);
    if res != vk_abi::VK_SUCCESS {
        if !out_should_leak.is_null() {
            *out_should_leak =
                descriptor_pool::should_leak_descriptor_pool_on_error(must_leak_on_error, res);
        }
        return false;
    }
    *out_set = set;
    true
}

// ============================================================================
// 3. VulkanComputePipeline (Direct Vulkan)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiComputeBindingPlan {
    pub desc_type: u8,
    pub stage_flags: u8,
    pub binding_index: i32,
    pub count: u32,
    pub buffer_access_flags: u32,
}

/// Returns 0 on success, 1 on unsupported resource type, 2 on Vulkan error.
/// Always destroys `shader_module` before returning.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_create_compute_pipeline(
    ctx: *const SkiaRsVkDeviceCtx,
    pipeline_cache: u64,
    shader_module: u64,
    resource_types: *const u8,
    res_count: usize,
    use_subgroups: bool,
    out_plans: *mut FfiComputeBindingPlan,
    out_pipeline: *mut u64,
    out_layout: *mut u64,
) -> i32 {
    if ctx.is_null() || resource_types.is_null() || out_plans.is_null()
        || out_pipeline.is_null() || out_layout.is_null()
    {
        return 2;
    }
    *out_pipeline = 0;
    *out_layout = 0;
    let c = &*ctx;

    let raw = slice::from_raw_parts(resource_types, res_count);
    let mut types = Vec::with_capacity(res_count);
    for &v in raw {
        let Some(rt) = ComputeResourceType::from_u8(v) else {
            destroy_shader_module_direct(c, shader_module);
            return 1;
        };
        types.push(rt);
    }
    let plans = compute_pipeline::plan_compute_bindings(&types);
    let mut core_descs = Vec::with_capacity(plans.len());
    for (i, p) in plans.iter().enumerate() {
        *out_plans.add(i) = FfiComputeBindingPlan {
            desc_type: p.descriptor_type as u8,
            stage_flags: p.stage_flags,
            binding_index: p.binding_index,
            count: p.count,
            buffer_access_flags: p.buffer_access_flags,
        };
        core_descs.push(CoreDescInput {
            descriptor_type: p.descriptor_type as u8,
            pipeline_stage_flags: p.stage_flags,
            count: p.count,
            binding_index: p.binding_index,
        });
    }

    let dsl = create_dsl_direct(c, &core_descs, &[]);
    if dsl == 0 {
        destroy_shader_module_direct(c, shader_module);
        return 2;
    }

    type PfnCreatePl = unsafe extern "system" fn(
        *mut c_void,
        *const vk_abi::VkPipelineLayoutCreateInfo,
        *const c_void,
        *mut u64,
    ) -> i32;
    let Some(create_pl) = vk_abi::load_fn::<PfnCreatePl>(c.fns, VkProcSlot::CreatePipelineLayout)
    else {
        destroy_dsl_direct(c, dsl);
        destroy_shader_module_direct(c, shader_module);
        return 2;
    };
    let pl_ci = vk_abi::VkPipelineLayoutCreateInfo {
        s_type: vk_abi::VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO,
        p_next: ptr::null(),
        flags: 0,
        set_layout_count: 1,
        p_set_layouts: &dsl,
        push_constant_range_count: 0,
        p_push_constant_ranges: ptr::null(),
    };
    let mut pipeline_layout = 0u64;
    let pl_res = create_pl(c.device, &pl_ci, ptr::null(), &mut pipeline_layout);
    vk_abi::check_vk_result(c, pl_res, b"CreatePipelineLayout\0", true);
    destroy_dsl_direct(c, dsl);
    if pl_res != vk_abi::VK_SUCCESS {
        destroy_shader_module_direct(c, shader_module);
        return 2;
    }

    type PfnCreateComp = unsafe extern "system" fn(
        *mut c_void,
        u64,
        u32,
        *const gr_exec_vk_abi::VkComputePipelineCreateInfo,
        *const c_void,
        *mut u64,
    ) -> i32;
    let Some(create_comp) =
        vk_abi::load_fn::<PfnCreateComp>(c.fns, VkProcSlot::CreateComputePipelines)
    else {
        destroy_shader_module_direct(c, shader_module);
        destroy_pipeline_layout_direct(c, pipeline_layout);
        return 2;
    };
    let cp_ci = gr_exec_vk_abi::VkComputePipelineCreateInfo {
        s_type: gr_exec_vk_abi::VK_STRUCTURE_TYPE_COMPUTE_PIPELINE_CREATE_INFO,
        p_next: ptr::null(),
        flags: 0,
        stage: vk_abi::VkPipelineShaderStageCreateInfo {
            s_type: vk_abi::VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO,
            p_next: ptr::null(),
            flags: compute_pipeline::compute_stage_create_flags(use_subgroups),
            stage: gr_exec_vk_abi::VK_SHADER_STAGE_COMPUTE_BIT,
            module: shader_module,
            p_name: b"main\0".as_ptr() as *const c_char,
            p_specialization_info: ptr::null(),
        },
        layout: pipeline_layout,
        base_pipeline_handle: 0,
        base_pipeline_index: 0,
    };
    let mut pipeline = 0u64;
    let cp_res = create_comp(c.device, pipeline_cache, 1, &cp_ci, ptr::null(), &mut pipeline);
    vk_abi::check_vk_result(c, cp_res, b"CreateComputePipelines\0", true);
    destroy_shader_module_direct(c, shader_module);
    if cp_res != vk_abi::VK_SUCCESS {
        destroy_pipeline_layout_direct(c, pipeline_layout);
        return 2;
    }

    *out_pipeline = pipeline;
    *out_layout = pipeline_layout;
    0
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_destroy_compute_pipeline(
    ctx: *const SkiaRsVkDeviceCtx,
    pipeline: u64,
    layout: u64,
) {
    if ctx.is_null() {
        return;
    }
    let c = &*ctx;
    destroy_pipeline_direct(c, pipeline);
    destroy_pipeline_layout_direct(c, layout);
}

// ============================================================================
// 4. VulkanGraphicsPipeline (Direct Vulkan)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiVertexBindingDesc {
    pub binding: u32,
    pub stride: u32,
    pub input_rate: u32,
    pub divisor: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiVertexAttributeDesc {
    pub location: u32,
    pub binding: u32,
    pub vk_format: u32,
    pub offset: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiStencilFace {
    pub stencil_fail_op: u8,
    pub depth_fail_op: u8,
    pub depth_stencil_pass_op: u8,
    pub compare_op: u8,
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiDepthStencilInput {
    pub depth_enabled: bool,
    pub depth_write_enabled: bool,
    pub depth_compare_op: u8,
    pub stencil_enabled: bool,
    pub read_mask: u32,
    pub write_mask: u32,
    pub reference_value: u32,
    pub front_face: FfiStencilFace,
    pub back_face: FfiStencilFace,
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiPipelineDynamicSnapshot {
    pub primitive_type: u8,
    pub has_paint_param_attributes: bool,
    pub render_step_id: u32,
    pub depth_stencil: FfiDepthStencilInput,
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiGraphicsPipelineCreateParams {
    pub pipeline_cache: u64,
    pub layout: u64,
    pub render_pass: u64,
    pub subpass_index: u32,
    pub vs_module: u64,
    pub fs_module: u64,
    pub primitive_type: u8,
    pub append_input_rate: u32,
    pub sample_count_vk: u32,
    pub blend_equation: u8,
    pub blend_src_coeff: u8,
    pub blend_dst_coeff: u8,
    pub blend_writes_color: bool,
    pub depth_stencil: FfiDepthStencilInput,
    pub use_basic_dynamic_state: bool,
    pub use_vertex_input_dynamic_state: bool,
    pub use_pipeline_libraries: bool,
    pub want_shaders_pipeline: bool,
    pub supports_roaa: bool,
    pub supports_cache_control: bool,
    pub supports_protected_access: bool,
    pub protected_support: bool,
}

fn to_rust_stencil_face(f: FfiStencilFace) -> StencilFace {
    StencilFace {
        stencil_fail_op: StencilOp::from_u8(f.stencil_fail_op).unwrap_or(StencilOp::Keep),
        depth_fail_op: StencilOp::from_u8(f.depth_fail_op).unwrap_or(StencilOp::Keep),
        depth_stencil_pass_op: StencilOp::from_u8(f.depth_stencil_pass_op)
            .unwrap_or(StencilOp::Keep),
        compare_op: CompareOp::from_u8(f.compare_op).unwrap_or(CompareOp::Always),
    }
}

fn to_rust_depth_stencil_input(i: FfiDepthStencilInput) -> DepthStencilInput {
    DepthStencilInput {
        depth_enabled: i.depth_enabled,
        depth_write_enabled: i.depth_write_enabled,
        depth_compare_op: CompareOp::from_u8(i.depth_compare_op).unwrap_or(CompareOp::Always),
        stencil_enabled: i.stencil_enabled,
        read_mask: i.read_mask,
        write_mask: i.write_mask,
        reference_value: i.reference_value,
        front_face: to_rust_stencil_face(i.front_face),
        back_face: to_rust_stencil_face(i.back_face),
    }
}

fn to_rust_snapshot(s: FfiPipelineDynamicSnapshot) -> PipelineDynamicSnapshot {
    PipelineDynamicSnapshot {
        primitive_type: PrimitiveType::from_u8(s.primitive_type).unwrap_or(PrimitiveType::Triangles),
        depth_stencil: to_rust_depth_stencil_input(s.depth_stencil),
        render_step_id: s.render_step_id,
        has_paint_param_attributes: s.has_paint_param_attributes,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_create_graphics_pipeline_layout(
    ctx: *const SkiaRsVkDeviceCtx,
    push_const_size: u32,
    push_const_stages: u32,
    storage_buffer_support: bool,
    has_combined_uniforms: bool,
    storage_stage_flags: u8,
    num_tex_samplers: u32,
    load_msaa_from_resolve: bool,
    immutable_samplers: *const u64,
    immutable_count: usize,
    out_layout: *mut u64,
) -> bool {
    if ctx.is_null() || out_layout.is_null() {
        return false;
    }
    *out_layout = 0;
    let c = &*ctx;
    let mut set_layouts = [0u64; 4];

    // Set 0: Dst as input attachment
    let input_att_desc = [CoreDescInput {
        descriptor_type: DescriptorType::InputAttachment as u8,
        pipeline_stage_flags: 0x2, // FragmentShader
        count: 1,
        binding_index: 0,
    }];
    set_layouts[0] = create_dsl_direct(c, &input_att_desc, &[]);
    if set_layouts[0] == 0 {
        return false;
    }

    // Set 1: Uniform/Storage buffers
    let ubo_plan = graphics_pipeline::build_uniform_descriptor_plan(
        storage_buffer_support,
        has_combined_uniforms,
        storage_stage_flags,
    );
    let ubo_descs: Vec<CoreDescInput> = ubo_plan
        .iter()
        .map(|d| CoreDescInput {
            descriptor_type: d.desc_type as u8,
            pipeline_stage_flags: d.stage_flags,
            count: d.count,
            binding_index: d.binding_index,
        })
        .collect();
    set_layouts[1] = create_dsl_direct(c, &ubo_descs, &[]);

    // Set 2: Texture/samplers
    let n_tex = num_tex_samplers as usize;
    let mut tex_descs = Vec::with_capacity(n_tex);
    let mut tex_imms = Vec::with_capacity(n_tex);
    let imm_slice = if immutable_samplers.is_null() || immutable_count == 0 {
        &[]
    } else {
        slice::from_raw_parts(immutable_samplers, immutable_count)
    };
    for i in 0..n_tex {
        tex_descs.push(CoreDescInput {
            descriptor_type: DescriptorType::CombinedTextureSampler as u8,
            pipeline_stage_flags: 0x2, // FragmentShader
            count: 1,
            binding_index: i as i32,
        });
        tex_imms.push(if i < imm_slice.len() { imm_slice[i] } else { 0 });
    }
    set_layouts[2] = create_dsl_direct(c, &tex_descs, &tex_imms);

    // Set 3: Load MSAA from resolve input attachment (or mock empty)
    set_layouts[3] = if load_msaa_from_resolve {
        create_dsl_direct(c, &input_att_desc, &[])
    } else {
        create_dsl_direct(c, &[], &[])
    };

    if set_layouts[2] == 0 || set_layouts[3] == 0 {
        for &l in &set_layouts {
            destroy_dsl_direct(c, l);
        }
        return false;
    }

    type PfnCreatePl = unsafe extern "system" fn(
        *mut c_void,
        *const vk_abi::VkPipelineLayoutCreateInfo,
        *const c_void,
        *mut u64,
    ) -> i32;
    let Some(create_pl) = vk_abi::load_fn::<PfnCreatePl>(c.fns, VkProcSlot::CreatePipelineLayout)
    else {
        for &l in &set_layouts {
            destroy_dsl_direct(c, l);
        }
        return false;
    };

    let pc_range = vk_abi::VkPushConstantRange {
        stage_flags: push_const_stages,
        offset: 0,
        size: push_const_size,
    };
    let pl_ci = vk_abi::VkPipelineLayoutCreateInfo {
        s_type: vk_abi::VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO,
        p_next: ptr::null(),
        flags: 0,
        set_layout_count: 4,
        p_set_layouts: set_layouts.as_ptr(),
        push_constant_range_count: if push_const_size > 0 { 1 } else { 0 },
        p_push_constant_ranges: if push_const_size > 0 {
            &pc_range
        } else {
            ptr::null()
        },
    };
    let mut layout = 0u64;
    let res = create_pl(c.device, &pl_ci, ptr::null(), &mut layout);
    vk_abi::check_vk_result(c, res, b"CreatePipelineLayout\0", true);
    for &l in &set_layouts {
        destroy_dsl_direct(c, l);
    }
    if res != vk_abi::VK_SUCCESS {
        return false;
    }
    *out_layout = layout;
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_create_graphics_pipeline(
    ctx: *const SkiaRsVkDeviceCtx,
    params: *const FfiGraphicsPipelineCreateParams,
    static_attrs: *const u8,
    static_count: usize,
    append_attrs: *const u8,
    append_count: usize,
    out_dyn_bindings: *mut FfiVertexBindingDesc,
    out_dyn_binding_cap: usize,
    out_dyn_binding_len: *mut usize,
    out_dyn_attribs: *mut FfiVertexAttributeDesc,
    out_dyn_attrib_cap: usize,
    out_dyn_attrib_len: *mut usize,
    out_pipeline: *mut u64,
    out_shaders_pipeline: *mut u64,
    out_compile_was_required: *mut bool,
) -> bool {
    if ctx.is_null() || params.is_null() || out_pipeline.is_null() {
        return false;
    }
    *out_pipeline = 0;
    if !out_shaders_pipeline.is_null() {
        *out_shaders_pipeline = 0;
    }
    if !out_compile_was_required.is_null() {
        *out_compile_was_required = false;
    }
    let c = &*ctx;
    let p = &*params;

    // 1. Vertex input state
    let mut s_vec = Vec::with_capacity(static_count);
    if static_count > 0 && !static_attrs.is_null() {
        for &v in slice::from_raw_parts(static_attrs, static_count) {
            s_vec.push(VertexAttribType::from_u8(v).unwrap_or(VertexAttribType::Float));
        }
    }
    let mut a_vec = Vec::with_capacity(append_count);
    if append_count > 0 && !append_attrs.is_null() {
        for &v in slice::from_raw_parts(append_attrs, append_count) {
            a_vec.push(VertexAttribType::from_u8(v).unwrap_or(VertexAttribType::Float));
        }
    }
    let vi_plan = graphics_pipeline::compute_vertex_input_state(p.append_input_rate, &s_vec, &a_vec);

    let mut vk_bindings = Vec::new();
    let mut vk_attribs = Vec::new();
    if p.use_vertex_input_dynamic_state {
        if !out_dyn_binding_len.is_null() {
            *out_dyn_binding_len = vi_plan.bindings.len();
        }
        if !out_dyn_bindings.is_null() {
            for (i, b) in vi_plan.bindings.iter().take(out_dyn_binding_cap).enumerate() {
                *out_dyn_bindings.add(i) = FfiVertexBindingDesc {
                    binding: b.binding,
                    stride: b.stride,
                    input_rate: b.input_rate,
                    divisor: b.divisor,
                };
            }
        }
        if !out_dyn_attrib_len.is_null() {
            *out_dyn_attrib_len = vi_plan.attributes.len();
        }
        if !out_dyn_attribs.is_null() {
            for (i, a) in vi_plan.attributes.iter().take(out_dyn_attrib_cap).enumerate() {
                *out_dyn_attribs.add(i) = FfiVertexAttributeDesc {
                    location: a.location,
                    binding: a.binding,
                    vk_format: a.vk_format,
                    offset: a.offset,
                };
            }
        }
    } else {
        for b in &vi_plan.bindings {
            vk_bindings.push(vk_abi::VkVertexInputBindingDescription {
                binding: b.binding,
                stride: b.stride,
                input_rate: b.input_rate,
            });
        }
        for a in &vi_plan.attributes {
            vk_attribs.push(vk_abi::VkVertexInputAttributeDescription {
                location: a.location,
                binding: a.binding,
                format: a.vk_format,
                offset: a.offset,
            });
        }
    }

    let vertex_input_info = vk_abi::VkPipelineVertexInputStateCreateInfo {
        s_type: vk_abi::VK_STRUCTURE_TYPE_PIPELINE_VERTEX_INPUT_STATE_CREATE_INFO,
        p_next: ptr::null(),
        flags: 0,
        vertex_binding_description_count: vk_bindings.len() as u32,
        p_vertex_binding_descriptions: vk_bindings.as_ptr(),
        vertex_attribute_description_count: vk_attribs.len() as u32,
        p_vertex_attribute_descriptions: vk_attribs.as_ptr(),
    };

    // 2. Input assembly
    let pt = PrimitiveType::from_u8(p.primitive_type).unwrap_or(PrimitiveType::Triangles);
    let input_assembly = vk_abi::VkPipelineInputAssemblyStateCreateInfo {
        s_type: vk_abi::VK_STRUCTURE_TYPE_PIPELINE_INPUT_ASSEMBLY_STATE_CREATE_INFO,
        p_next: ptr::null(),
        flags: 0,
        topology: graphics_pipeline::input_assembly_topology(p.use_basic_dynamic_state, pt),
        primitive_restart_enable: 0,
    };

    // 3. Depth/stencil
    let ds_desc = graphics_pipeline::build_depth_stencil_state(
        p.use_basic_dynamic_state,
        to_rust_depth_stencil_input(p.depth_stencil),
    );
    let mk_stencil = |s: graphics_pipeline::VkStencilOpStateDesc| vk_abi::VkStencilOpState {
        fail_op: s.fail_op,
        pass_op: s.pass_op,
        depth_fail_op: s.depth_fail_op,
        compare_op: s.compare_op,
        compare_mask: s.compare_mask,
        write_mask: s.write_mask,
        reference: s.reference,
    };
    let depth_stencil = if p.use_basic_dynamic_state {
        vk_abi::VkPipelineDepthStencilStateCreateInfo {
            s_type: vk_abi::VK_STRUCTURE_TYPE_PIPELINE_DEPTH_STENCIL_STATE_CREATE_INFO,
            p_next: ptr::null(),
            flags: 0,
            depth_test_enable: 0,
            depth_write_enable: 0,
            depth_compare_op: 0,
            depth_bounds_test_enable: 0,
            stencil_test_enable: 0,
            front: vk_abi::VkStencilOpState::default(),
            back: vk_abi::VkStencilOpState::default(),
            min_depth_bounds: 0.0,
            max_depth_bounds: 0.0,
        }
    } else {
        vk_abi::VkPipelineDepthStencilStateCreateInfo {
            s_type: vk_abi::VK_STRUCTURE_TYPE_PIPELINE_DEPTH_STENCIL_STATE_CREATE_INFO,
            p_next: ptr::null(),
            flags: 0,
            depth_test_enable: ds_desc.depth_test_enable as u32,
            depth_write_enable: ds_desc.depth_write_enable as u32,
            depth_compare_op: ds_desc.depth_compare_op,
            depth_bounds_test_enable: ds_desc.depth_bounds_test_enable as u32,
            stencil_test_enable: ds_desc.stencil_test_enable as u32,
            front: if ds_desc.stencil_test_enable {
                mk_stencil(ds_desc.front)
            } else {
                vk_abi::VkStencilOpState::default()
            },
            back: if ds_desc.stencil_test_enable {
                mk_stencil(ds_desc.back)
            } else {
                vk_abi::VkStencilOpState::default()
            },
            min_depth_bounds: ds_desc.min_depth_bounds,
            max_depth_bounds: ds_desc.max_depth_bounds,
        }
    };

    // 4. Viewport/scissor & multisample
    let viewport = vk_abi::VkPipelineViewportStateCreateInfo {
        s_type: vk_abi::VK_STRUCTURE_TYPE_PIPELINE_VIEWPORT_STATE_CREATE_INFO,
        p_next: ptr::null(),
        flags: 0,
        viewport_count: 1,
        p_viewports: ptr::null(),
        scissor_count: 1,
        p_scissors: ptr::null(),
    };
    let multisample = vk_abi::VkPipelineMultisampleStateCreateInfo {
        s_type: vk_abi::VK_STRUCTURE_TYPE_PIPELINE_MULTISAMPLE_STATE_CREATE_INFO,
        p_next: ptr::null(),
        flags: 0,
        rasterization_samples: p.sample_count_vk,
        sample_shading_enable: 0,
        min_sample_shading: 0.0,
        p_sample_mask: ptr::null(),
        alpha_to_coverage_enable: 0,
        alpha_to_one_enable: 0,
    };

    // 5. Color blend
    let cb_desc = graphics_pipeline::build_color_blend_state(
        BlendEquation::from_u8(p.blend_equation).unwrap_or(BlendEquation::Illegal),
        BlendCoeff::from_u8(p.blend_src_coeff).unwrap_or(BlendCoeff::Illegal),
        BlendCoeff::from_u8(p.blend_dst_coeff).unwrap_or(BlendCoeff::Illegal),
        p.blend_writes_color,
        p.supports_roaa,
    );
    let cb_att = vk_abi::VkPipelineColorBlendAttachmentState {
        blend_enable: cb_desc.blend_enable as u32,
        src_color_blend_factor: if cb_desc.blend_enable { cb_desc.src_color_blend_factor } else { 0 },
        dst_color_blend_factor: if cb_desc.blend_enable { cb_desc.dst_color_blend_factor } else { 0 },
        color_blend_op: if cb_desc.blend_enable { cb_desc.color_blend_op } else { 0 },
        src_alpha_blend_factor: if cb_desc.blend_enable { cb_desc.src_alpha_blend_factor } else { 0 },
        dst_alpha_blend_factor: if cb_desc.blend_enable { cb_desc.dst_alpha_blend_factor } else { 0 },
        alpha_blend_op: if cb_desc.blend_enable { cb_desc.alpha_blend_op } else { 0 },
        color_write_mask: cb_desc.color_write_mask,
    };
    let color_blend = vk_abi::VkPipelineColorBlendStateCreateInfo {
        s_type: vk_abi::VK_STRUCTURE_TYPE_PIPELINE_COLOR_BLEND_STATE_CREATE_INFO,
        p_next: ptr::null(),
        flags: cb_desc.color_blend_create_flags,
        logic_op_enable: 0,
        logic_op: 0,
        attachment_count: 1,
        p_attachments: &cb_att,
        blend_constants: [0.0; 4],
    };

    // 6. Rasterization
    let rast_desc = graphics_pipeline::build_raster_state(false);
    let raster = vk_abi::VkPipelineRasterizationStateCreateInfo {
        s_type: vk_abi::VK_STRUCTURE_TYPE_PIPELINE_RASTERIZATION_STATE_CREATE_INFO,
        p_next: ptr::null(),
        flags: 0,
        depth_clamp_enable: 0,
        rasterizer_discard_enable: 0,
        polygon_mode: rast_desc.polygon_mode,
        cull_mode: rast_desc.cull_mode,
        front_face: rast_desc.front_face,
        depth_bias_enable: 0,
        depth_bias_constant_factor: 0.0,
        depth_bias_clamp: 0.0,
        depth_bias_slope_factor: 0.0,
        line_width: rast_desc.line_width,
    };

    // 7. Shader stages & dynamic states
    let stages = [
        vk_abi::VkPipelineShaderStageCreateInfo {
            s_type: vk_abi::VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO,
            p_next: ptr::null(),
            flags: 0,
            stage: gr_exec_vk_abi::VK_SHADER_STAGE_VERTEX_BIT,
            module: p.vs_module,
            p_name: b"main\0".as_ptr() as *const c_char,
            p_specialization_info: ptr::null(),
        },
        vk_abi::VkPipelineShaderStageCreateInfo {
            s_type: vk_abi::VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO,
            p_next: ptr::null(),
            flags: 0,
            stage: gr_exec_vk_abi::VK_SHADER_STAGE_FRAGMENT_BIT,
            module: p.fs_module,
            p_name: b"main\0".as_ptr() as *const c_char,
            p_specialization_info: ptr::null(),
        },
    ];
    let dyn_states = graphics_pipeline::build_dynamic_states(
        p.use_basic_dynamic_state,
        p.use_vertex_input_dynamic_state,
    );
    let dynamic_info = vk_abi::VkPipelineDynamicStateCreateInfo {
        s_type: vk_abi::VK_STRUCTURE_TYPE_PIPELINE_DYNAMIC_STATE_CREATE_INFO,
        p_next: ptr::null(),
        flags: 0,
        dynamic_state_count: dyn_states.len() as u32,
        p_dynamic_states: dyn_states.as_ptr(),
    };

    let prot_flags = graphics_pipeline::pipeline_protected_access_flags(
        p.supports_protected_access,
        p.protected_support,
    );

    let mut complete_ci = vk_abi::VkGraphicsPipelineCreateInfo {
        s_type: vk_abi::VK_STRUCTURE_TYPE_GRAPHICS_PIPELINE_CREATE_INFO,
        p_next: ptr::null(),
        flags: prot_flags,
        stage_count: if p.fs_module != 0 { 2 } else { 1 },
        p_stages: stages.as_ptr() as *const c_void,
        p_vertex_input_state: if p.use_vertex_input_dynamic_state {
            ptr::null()
        } else {
            &vertex_input_info
        },
        p_input_assembly_state: &input_assembly,
        p_tessellation_state: ptr::null(),
        p_viewport_state: &viewport,
        p_rasterization_state: &raster,
        p_multisample_state: &multisample,
        p_depth_stencil_state: &depth_stencil,
        p_color_blend_state: &color_blend,
        p_dynamic_state: &dynamic_info,
        layout: p.layout,
        render_pass: p.render_pass,
        subpass: p.subpass_index,
        base_pipeline_handle: 0,
        base_pipeline_index: -1,
    };

    let mut compile_required = false;
    let mut shaders_lib_pipe = 0u64;
    let mut lib_info = gr_exec_vk_abi::VkGraphicsPipelineLibraryCreateInfoEXT {
        s_type: gr_exec_vk_abi::VK_STRUCTURE_TYPE_GRAPHICS_PIPELINE_LIBRARY_CREATE_INFO_EXT,
        p_next: ptr::null(),
        flags: 0,
    };
    let mut shaders_lib_ci = gr_exec_vk_abi::VkPipelineLibraryCreateInfoKHR {
        s_type: gr_exec_vk_abi::VK_STRUCTURE_TYPE_PIPELINE_LIBRARY_CREATE_INFO_KHR,
        p_next: ptr::null(),
        library_count: 1,
        p_libraries: &shaders_lib_pipe,
    };

    if p.want_shaders_pipeline && p.use_pipeline_libraries {
        lib_info.flags = gr_exec_vk_abi::VK_GRAPHICS_PIPELINE_LIBRARY_PRE_RASTERIZATION_SHADERS_BIT_EXT
            | gr_exec_vk_abi::VK_GRAPHICS_PIPELINE_LIBRARY_FRAGMENT_SHADER_BIT_EXT;
        let mut shaders_ci = vk_abi::VkGraphicsPipelineCreateInfo {
            s_type: vk_abi::VK_STRUCTURE_TYPE_GRAPHICS_PIPELINE_CREATE_INFO,
            p_next: (&lib_info as *const gr_exec_vk_abi::VkGraphicsPipelineLibraryCreateInfoEXT)
                as *const c_void,
            flags: prot_flags | gr_exec_vk_abi::VK_PIPELINE_CREATE_LIBRARY_BIT_KHR,
            stage_count: complete_ci.stage_count,
            p_stages: complete_ci.p_stages,
            p_vertex_input_state: ptr::null(),
            p_input_assembly_state: ptr::null(),
            p_tessellation_state: ptr::null(),
            p_viewport_state: complete_ci.p_viewport_state,
            p_rasterization_state: complete_ci.p_rasterization_state,
            p_multisample_state: complete_ci.p_multisample_state,
            p_depth_stencil_state: complete_ci.p_depth_stencil_state,
            p_color_blend_state: ptr::null(),
            p_dynamic_state: complete_ci.p_dynamic_state,
            layout: complete_ci.layout,
            render_pass: complete_ci.render_pass,
            subpass: complete_ci.subpass,
            base_pipeline_handle: 0,
            base_pipeline_index: 0,
        };
        shaders_lib_pipe = create_graphics_pipeline_direct(
            c,
            p.pipeline_cache,
            p.supports_cache_control,
            &mut shaders_ci,
            &mut compile_required,
        );
        if shaders_lib_pipe == 0 {
            return false;
        }
        if !out_shaders_pipeline.is_null() {
            *out_shaders_pipeline = shaders_lib_pipe;
        }
        complete_ci.stage_count = 0;
        complete_ci.p_stages = ptr::null();
        complete_ci.p_viewport_state = ptr::null();
        complete_ci.p_rasterization_state = ptr::null();
        complete_ci.p_depth_stencil_state = ptr::null();

        lib_info.flags = gr_exec_vk_abi::VK_GRAPHICS_PIPELINE_LIBRARY_VERTEX_INPUT_INTERFACE_BIT_EXT
            | gr_exec_vk_abi::VK_GRAPHICS_PIPELINE_LIBRARY_FRAGMENT_OUTPUT_INTERFACE_BIT_EXT;
        lib_info.p_next = ptr::null();
        shaders_lib_ci.p_next =
            (&lib_info as *const gr_exec_vk_abi::VkGraphicsPipelineLibraryCreateInfoEXT)
                as *const c_void;
        shaders_lib_ci.p_libraries = &shaders_lib_pipe;
        complete_ci.p_next =
            (&shaders_lib_ci as *const gr_exec_vk_abi::VkPipelineLibraryCreateInfoKHR)
                as *const c_void;
    }

    let vk_pipeline = create_graphics_pipeline_direct(
        c,
        p.pipeline_cache,
        p.supports_cache_control,
        &mut complete_ci,
        &mut compile_required,
    );
    if !out_compile_was_required.is_null() {
        *out_compile_was_required = compile_required;
    }
    if vk_pipeline == 0 {
        return false;
    }
    *out_pipeline = vk_pipeline;
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_destroy_program_info(
    ctx: *const SkiaRsVkDeviceCtx,
    vs: u64,
    fs: u64,
    layout: u64,
) {
    if ctx.is_null() {
        return;
    }
    let c = &*ctx;
    destroy_shader_module_direct(c, vs);
    destroy_shader_module_direct(c, fs);
    destroy_pipeline_layout_direct(c, layout);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_destroy_graphics_pipeline(
    ctx: *const SkiaRsVkDeviceCtx,
    shaders_pipeline: u64,
    pipeline: u64,
    owns_layout: bool,
    layout: u64,
) {
    if ctx.is_null() {
        return;
    }
    let c = &*ctx;
    destroy_pipeline_direct(c, shaders_pipeline);
    destroy_pipeline_direct(c, pipeline);
    if owns_layout {
        destroy_pipeline_layout_direct(c, layout);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_update_dynamic_state(
    ctx: *const SkiaRsVkDeviceCtx,
    cmd_buf: *mut c_void,
    use_basic_dynamic_state: bool,
    use_vertex_input_dynamic_state: bool,
    current: *const FfiPipelineDynamicSnapshot,
    previous: *const FfiPipelineDynamicSnapshot,
    bindings_2ext: *const c_void,
    binding_count: u32,
    attribs_2ext: *const c_void,
    attrib_count: u32,
) {
    if ctx.is_null() || cmd_buf.is_null() || current.is_null() {
        return;
    }
    if !use_basic_dynamic_state && !use_vertex_input_dynamic_state {
        return;
    }
    let cur = to_rust_snapshot(*current);
    let prev = if previous.is_null() {
        None
    } else {
        Some(to_rust_snapshot(*previous))
    };
    let d = graphics_pipeline::compute_dynamic_state_diff(
        use_basic_dynamic_state,
        use_vertex_input_dynamic_state,
        &cur,
        prev.as_ref(),
    );
    let fns = (*ctx).fns;
    type PfnCmdU32 = unsafe extern "system" fn(*mut c_void, u32);
    type PfnCmdFaceU32 = unsafe extern "system" fn(*mut c_void, u32, u32);
    type PfnCmdStencilOp = unsafe extern "system" fn(*mut c_void, u32, u32, u32, u32, u32);
    type PfnCmdVertInput =
        unsafe extern "system" fn(*mut c_void, u32, *const c_void, u32, *const c_void);

    if d.set_primitive_topology {
        if let Some(f) = vk_abi::load_fn::<PfnCmdU32>(fns, VkProcSlot::CmdSetPrimitiveTopology) {
            f(cmd_buf, d.vk_primitive_topology);
        }
    }
    if d.set_depth_test_enable {
        if let Some(f) = vk_abi::load_fn::<PfnCmdU32>(fns, VkProcSlot::CmdSetDepthTestEnable) {
            f(cmd_buf, d.depth_test_enable as u32);
        }
    }
    if d.set_depth_compare_op {
        if let Some(f) = vk_abi::load_fn::<PfnCmdU32>(fns, VkProcSlot::CmdSetDepthCompareOp) {
            f(cmd_buf, d.vk_depth_compare_op);
        }
    }
    if d.set_depth_write_enable {
        if let Some(f) = vk_abi::load_fn::<PfnCmdU32>(fns, VkProcSlot::CmdSetDepthWriteEnable) {
            f(cmd_buf, d.depth_write_enable as u32);
        }
    }
    if d.set_stencil_test_enable {
        if let Some(f) = vk_abi::load_fn::<PfnCmdU32>(fns, VkProcSlot::CmdSetStencilTestEnable) {
            f(cmd_buf, d.stencil_test_enable as u32);
        }
    }
    if d.set_stencil_compare_mask {
        if let Some(f) =
            vk_abi::load_fn::<PfnCmdFaceU32>(fns, VkProcSlot::CmdSetStencilCompareMask)
        {
            f(cmd_buf, gr_exec_vk_abi::VK_STENCIL_FACE_FRONT_AND_BACK, d.stencil_read_mask);
        }
    }
    if d.set_stencil_write_mask {
        if let Some(f) = vk_abi::load_fn::<PfnCmdFaceU32>(fns, VkProcSlot::CmdSetStencilWriteMask) {
            f(cmd_buf, gr_exec_vk_abi::VK_STENCIL_FACE_FRONT_AND_BACK, d.stencil_write_mask);
        }
    }
    if d.set_stencil_reference {
        if let Some(f) = vk_abi::load_fn::<PfnCmdFaceU32>(fns, VkProcSlot::CmdSetStencilReference) {
            f(cmd_buf, gr_exec_vk_abi::VK_STENCIL_FACE_FRONT_AND_BACK, d.stencil_reference);
        }
    }
    if d.set_front_stencil_op {
        if let Some(f) = vk_abi::load_fn::<PfnCmdStencilOp>(fns, VkProcSlot::CmdSetStencilOp) {
            f(
                cmd_buf,
                gr_exec_vk_abi::VK_STENCIL_FACE_FRONT_BIT,
                d.front_fail_op,
                d.front_pass_op,
                d.front_depth_fail_op,
                d.front_compare_op,
            );
        }
    }
    if d.set_back_stencil_op {
        if let Some(f) = vk_abi::load_fn::<PfnCmdStencilOp>(fns, VkProcSlot::CmdSetStencilOp) {
            f(
                cmd_buf,
                gr_exec_vk_abi::VK_STENCIL_FACE_BACK_BIT,
                d.back_fail_op,
                d.back_pass_op,
                d.back_depth_fail_op,
                d.back_compare_op,
            );
        }
    }
    if d.set_vertex_input {
        if let Some(f) = vk_abi::load_fn::<PfnCmdVertInput>(fns, VkProcSlot::CmdSetVertexInput) {
            f(cmd_buf, binding_count, bindings_2ext, attrib_count, attribs_2ext);
        }
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_vk_exec_main_subpass_index(
    will_load_msaa_from_resolve: bool,
) -> i32 {
    graphics_pipeline::main_subpass_index(will_load_msaa_from_resolve)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_load_msaa_vertex_sksl(
    out_len: *mut usize,
) -> *const u8 {
    let s = graphics_pipeline::LOAD_MSAA_VERTEX_SKSL.as_bytes();
    if !out_len.is_null() {
        *out_len = s.len();
    }
    s.as_ptr()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_load_msaa_fragment_sksl(
    out_len: *mut usize,
) -> *const u8 {
    let s = graphics_pipeline::LOAD_MSAA_FRAGMENT_SKSL.as_bytes();
    if !out_len.is_null() {
        *out_len = s.len();
    }
    s.as_ptr()
}

// ============================================================================
// 5. VulkanCommandBuffer (Direct Vulkan)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_create_cmd_pool_and_buf(
    ctx: *const SkiaRsVkDeviceCtx,
    queue_family_index: u32,
    is_protected: bool,
    out_pool: *mut u64,
    out_cmd_buf: *mut *mut c_void,
) -> bool {
    if ctx.is_null() || out_pool.is_null() || out_cmd_buf.is_null() {
        return false;
    }
    *out_pool = 0;
    *out_cmd_buf = ptr::null_mut();
    let c = &*ctx;
    type PfnCreatePool = unsafe extern "system" fn(
        *mut c_void,
        *const vk_abi::VkCommandPoolCreateInfo,
        *const c_void,
        *mut u64,
    ) -> i32;
    type PfnAllocCmd = unsafe extern "system" fn(
        *mut c_void,
        *const vk_abi::VkCommandBufferAllocateInfo,
        *mut *mut c_void,
    ) -> i32;
    type PfnDestroyPool = unsafe extern "system" fn(*mut c_void, u64, *const c_void);

    let Some(create_pool) = vk_abi::load_fn::<PfnCreatePool>(c.fns, VkProcSlot::CreateCommandPool)
    else {
        return false;
    };
    let Some(alloc_cmd) =
        vk_abi::load_fn::<PfnAllocCmd>(c.fns, VkProcSlot::AllocateCommandBuffers)
    else {
        return false;
    };

    let pool_ci = vk_abi::VkCommandPoolCreateInfo {
        s_type: vk_abi::VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO,
        p_next: ptr::null(),
        flags: command_buffer::command_pool_create_flags(is_protected),
        queue_family_index,
    };
    let mut pool = 0u64;
    let res = create_pool(c.device, &pool_ci, ptr::null(), &mut pool);
    vk_abi::check_vk_result(c, res, b"CreateCommandPool\0", true);
    if res != vk_abi::VK_SUCCESS {
        return false;
    }

    let alloc_ci = vk_abi::VkCommandBufferAllocateInfo {
        s_type: vk_abi::VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO,
        p_next: ptr::null(),
        command_pool: pool,
        level: gr_exec_vk_abi::VK_COMMAND_BUFFER_LEVEL_PRIMARY,
        command_buffer_count: 1,
    };
    let mut cmd_buf: *mut c_void = ptr::null_mut();
    let res2 = alloc_cmd(c.device, &alloc_ci, &mut cmd_buf);
    vk_abi::check_vk_result(c, res2, b"AllocateCommandBuffers\0", true);
    if res2 != vk_abi::VK_SUCCESS {
        if let Some(d) = vk_abi::load_fn::<PfnDestroyPool>(c.fns, VkProcSlot::DestroyCommandPool) {
            d(c.device, pool, ptr::null());
        }
        return false;
    }
    *out_pool = pool;
    *out_cmd_buf = cmd_buf;
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_destroy_cmd_buf_resources(
    ctx: *const SkiaRsVkDeviceCtx,
    cmd_buf: *mut c_void,
    active: bool,
    ts_query_pool: u64,
    occ_query_pool: u64,
    submit_fence: u64,
    cmd_pool: u64,
) {
    if ctx.is_null() {
        return;
    }
    let c = &*ctx;
    type PfnEndCmd = unsafe extern "system" fn(*mut c_void) -> i32;
    type PfnDestroyObj = unsafe extern "system" fn(*mut c_void, u64, *const c_void);

    if active && !cmd_buf.is_null() {
        if let Some(f) = vk_abi::load_fn::<PfnEndCmd>(c.fns, VkProcSlot::EndCommandBuffer) {
            f(cmd_buf);
        }
    }
    if ts_query_pool != 0 {
        if let Some(f) = vk_abi::load_fn::<PfnDestroyObj>(c.fns, VkProcSlot::DestroyQueryPool) {
            f(c.device, ts_query_pool, ptr::null());
        }
    }
    if occ_query_pool != 0 {
        if let Some(f) = vk_abi::load_fn::<PfnDestroyObj>(c.fns, VkProcSlot::DestroyQueryPool) {
            f(c.device, occ_query_pool, ptr::null());
        }
    }
    if submit_fence != 0 {
        if let Some(f) = vk_abi::load_fn::<PfnDestroyObj>(c.fns, VkProcSlot::DestroyFence) {
            f(c.device, submit_fence, ptr::null());
        }
    }
    if cmd_pool != 0 {
        if let Some(f) = vk_abi::load_fn::<PfnDestroyObj>(c.fns, VkProcSlot::DestroyCommandPool) {
            f(c.device, cmd_pool, ptr::null());
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_begin_cmd_buf(
    ctx: *const SkiaRsVkDeviceCtx,
    cmd_buf: *mut c_void,
    use_basic_dynamic_state: bool,
) {
    if ctx.is_null() || cmd_buf.is_null() {
        return;
    }
    let c = &*ctx;
    type PfnBegin =
        unsafe extern "system" fn(*mut c_void, *const vk_abi::VkCommandBufferBeginInfo) -> i32;
    if let Some(f) = vk_abi::load_fn::<PfnBegin>(c.fns, VkProcSlot::BeginCommandBuffer) {
        let bi = vk_abi::VkCommandBufferBeginInfo {
            s_type: vk_abi::VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO,
            p_next: ptr::null(),
            flags: gr_exec_vk_abi::VK_COMMAND_BUFFER_USAGE_ONE_TIME_SUBMIT_BIT,
            p_inheritance_info: ptr::null(),
        };
        let res = f(cmd_buf, &bi);
        vk_abi::check_vk_result(c, res, b"BeginCommandBuffer\0", true);
    }
    if use_basic_dynamic_state {
        type PfnF32 = unsafe extern "system" fn(*mut c_void, f32);
        type Pfn2F32 = unsafe extern "system" fn(*mut c_void, f32, f32);
        type Pfn3F32 = unsafe extern "system" fn(*mut c_void, f32, f32, f32);
        type PfnU32 = unsafe extern "system" fn(*mut c_void, u32);
        if let Some(f) = vk_abi::load_fn::<PfnF32>(c.fns, VkProcSlot::CmdSetLineWidth) {
            f(cmd_buf, 1.0);
        }
        if let Some(f) = vk_abi::load_fn::<Pfn3F32>(c.fns, VkProcSlot::CmdSetDepthBias) {
            f(cmd_buf, 0.0, 0.0, 0.0);
        }
        if let Some(f) = vk_abi::load_fn::<Pfn2F32>(c.fns, VkProcSlot::CmdSetDepthBounds) {
            f(cmd_buf, 0.0, 1.0);
        }
        if let Some(f) = vk_abi::load_fn::<PfnU32>(c.fns, VkProcSlot::CmdSetDepthBoundsTestEnable) {
            f(cmd_buf, 0);
        }
        if let Some(f) = vk_abi::load_fn::<PfnU32>(c.fns, VkProcSlot::CmdSetDepthBiasEnable) {
            f(cmd_buf, 0);
        }
        if let Some(f) = vk_abi::load_fn::<PfnU32>(c.fns, VkProcSlot::CmdSetPrimitiveRestartEnable)
        {
            f(cmd_buf, 0);
        }
        if let Some(f) = vk_abi::load_fn::<PfnU32>(c.fns, VkProcSlot::CmdSetCullMode) {
            f(cmd_buf, 0);
        }
        if let Some(f) = vk_abi::load_fn::<PfnU32>(c.fns, VkProcSlot::CmdSetFrontFace) {
            f(cmd_buf, 0);
        }
        if let Some(f) =
            vk_abi::load_fn::<PfnU32>(c.fns, VkProcSlot::CmdSetRasterizerDiscardEnable)
        {
            f(cmd_buf, 0);
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_end_cmd_buf(
    ctx: *const SkiaRsVkDeviceCtx,
    cmd_buf: *mut c_void,
) {
    if ctx.is_null() || cmd_buf.is_null() {
        return;
    }
    let c = &*ctx;
    type PfnEnd = unsafe extern "system" fn(*mut c_void) -> i32;
    if let Some(f) = vk_abi::load_fn::<PfnEnd>(c.fns, VkProcSlot::EndCommandBuffer) {
        let res = f(cmd_buf);
        vk_abi::check_vk_result(c, res, b"EndCommandBuffer\0", true);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_reset_cmd_pool(
    ctx: *const SkiaRsVkDeviceCtx,
    pool: u64,
) {
    if ctx.is_null() || pool == 0 {
        return;
    }
    let c = &*ctx;
    type PfnReset = unsafe extern "system" fn(*mut c_void, u64, u32) -> i32;
    if let Some(f) = vk_abi::load_fn::<PfnReset>(c.fns, VkProcSlot::ResetCommandPool) {
        let res = f(c.device, pool, 0);
        vk_abi::check_vk_result(c, res, b"ResetCommandPool\0", true);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_start_stats_query(
    ctx: *const SkiaRsVkDeviceCtx,
    cmd_buf: *mut c_void,
    has_elapsed: bool,
    has_occlusion: bool,
    ts_pool_io: *mut u64,
    occ_pool_io: *mut u64,
) -> bool {
    if ctx.is_null() || cmd_buf.is_null() || ts_pool_io.is_null() || occ_pool_io.is_null() {
        return false;
    }
    let c = &*ctx;
    type PfnCreateQp = unsafe extern "system" fn(
        *mut c_void,
        *const gr_exec_vk_abi::VkQueryPoolCreateInfo,
        *const c_void,
        *mut u64,
    ) -> i32;
    type PfnResetQp = unsafe extern "system" fn(*mut c_void, u64, u32, u32);
    type PfnWriteTs = unsafe extern "system" fn(*mut c_void, u32, u64, u32);
    type PfnBeginQ = unsafe extern "system" fn(*mut c_void, u64, u32, u32);

    if has_elapsed {
        if *ts_pool_io == 0 {
            let Some(f) = vk_abi::load_fn::<PfnCreateQp>(c.fns, VkProcSlot::CreateQueryPool) else {
                return false;
            };
            let ci = gr_exec_vk_abi::VkQueryPoolCreateInfo {
                s_type: gr_exec_vk_abi::VK_STRUCTURE_TYPE_QUERY_POOL_CREATE_INFO,
                p_next: ptr::null(),
                flags: 0,
                query_type: gr_exec_vk_abi::VK_QUERY_TYPE_TIMESTAMP,
                query_count: 2,
                pipeline_statistics: 0,
            };
            let res = f(c.device, &ci, ptr::null(), ts_pool_io);
            vk_abi::check_vk_result(c, res, b"CreateQueryPool\0", true);
            if res != vk_abi::VK_SUCCESS {
                return false;
            }
        }
        if let Some(f) = vk_abi::load_fn::<PfnResetQp>(c.fns, VkProcSlot::CmdResetQueryPool) {
            f(cmd_buf, *ts_pool_io, 0, 2);
        }
        if let Some(f) = vk_abi::load_fn::<PfnWriteTs>(c.fns, VkProcSlot::CmdWriteTimestamp) {
            f(cmd_buf, gr_exec_vk_abi::VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT, *ts_pool_io, 0);
        }
    }
    if has_occlusion {
        if *occ_pool_io == 0 {
            let Some(f) = vk_abi::load_fn::<PfnCreateQp>(c.fns, VkProcSlot::CreateQueryPool) else {
                return false;
            };
            let ci = gr_exec_vk_abi::VkQueryPoolCreateInfo {
                s_type: gr_exec_vk_abi::VK_STRUCTURE_TYPE_QUERY_POOL_CREATE_INFO,
                p_next: ptr::null(),
                flags: 0,
                query_type: gr_exec_vk_abi::VK_QUERY_TYPE_OCCLUSION,
                query_count: 1,
                pipeline_statistics: 0,
            };
            let res = f(c.device, &ci, ptr::null(), occ_pool_io);
            vk_abi::check_vk_result(c, res, b"CreateQueryPool\0", true);
            if res != vk_abi::VK_SUCCESS {
                return false;
            }
        }
        if let Some(f) = vk_abi::load_fn::<PfnResetQp>(c.fns, VkProcSlot::CmdResetQueryPool) {
            f(cmd_buf, *occ_pool_io, 0, 1);
        }
        if let Some(f) = vk_abi::load_fn::<PfnBeginQ>(c.fns, VkProcSlot::CmdBeginQuery) {
            f(cmd_buf, *occ_pool_io, 0, gr_exec_vk_abi::VK_QUERY_CONTROL_PRECISE_BIT);
        }
    }
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_end_stats_query(
    ctx: *const SkiaRsVkDeviceCtx,
    cmd_buf: *mut c_void,
    has_elapsed: bool,
    has_occlusion: bool,
    ts_pool: u64,
    occ_pool: u64,
) {
    if ctx.is_null() || cmd_buf.is_null() {
        return;
    }
    let fns = (*ctx).fns;
    type PfnEndQ = unsafe extern "system" fn(*mut c_void, u64, u32);
    type PfnWriteTs = unsafe extern "system" fn(*mut c_void, u32, u64, u32);
    if has_occlusion {
        if let Some(f) = vk_abi::load_fn::<PfnEndQ>(fns, VkProcSlot::CmdEndQuery) {
            f(cmd_buf, occ_pool, 0);
        }
    }
    if has_elapsed {
        if let Some(f) = vk_abi::load_fn::<PfnWriteTs>(fns, VkProcSlot::CmdWriteTimestamp) {
            f(cmd_buf, gr_exec_vk_abi::VK_PIPELINE_STAGE_BOTTOM_OF_PIPE_BIT, ts_pool, 1);
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_read_gpu_stats(
    ctx: *const SkiaRsVkDeviceCtx,
    ts_pool: u64,
    occ_pool: u64,
    valid_bits: u32,
    ts_period: f32,
    out_has_elapsed: *mut bool,
    out_elapsed: *mut u64,
    out_has_occ: *mut bool,
    out_occ: *mut u64,
) {
    if !out_has_elapsed.is_null() {
        *out_has_elapsed = false;
    }
    if !out_has_occ.is_null() {
        *out_has_occ = false;
    }
    if ctx.is_null() {
        return;
    }
    let c = &*ctx;
    type PfnGetResults = unsafe extern "system" fn(
        *mut c_void,
        u64,
        u32,
        u32,
        usize,
        *mut c_void,
        u64,
        u32,
    ) -> i32;
    let Some(get_res) = vk_abi::load_fn::<PfnGetResults>(c.fns, VkProcSlot::GetQueryPoolResults)
    else {
        return;
    };
    let flags = gr_exec_vk_abi::VK_QUERY_RESULT_64_BIT | gr_exec_vk_abi::VK_QUERY_RESULT_WAIT_BIT;

    if ts_pool != 0 {
        let mut ts = [0u64; 2];
        let res = get_res(
            c.device,
            ts_pool,
            0,
            2,
            16,
            ts.as_mut_ptr() as *mut c_void,
            8,
            flags,
        );
        vk_abi::check_vk_result(c, res, b"GetQueryPoolResults\0", true);
        if res == vk_abi::VK_SUCCESS {
            if !out_has_elapsed.is_null() {
                *out_has_elapsed = true;
            }
            if !out_elapsed.is_null() {
                *out_elapsed =
                    command_buffer::compute_elapsed_nanos(ts[0], ts[1], valid_bits, ts_period);
            }
        }
    }
    if occ_pool != 0 {
        let mut occ = 0u64;
        let res = get_res(
            c.device,
            occ_pool,
            0,
            1,
            8,
            (&mut occ as *mut u64) as *mut c_void,
            8,
            flags,
        );
        vk_abi::check_vk_result(c, res, b"GetQueryPoolResults\0", true);
        if res == vk_abi::VK_SUCCESS {
            if !out_has_occ.is_null() {
                *out_has_occ = true;
            }
            if !out_occ.is_null() {
                *out_occ = occ;
            }
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_submit_cmd_buf(
    ctx: *const SkiaRsVkDeviceCtx,
    queue: *mut c_void,
    cmd_buf: *mut c_void,
    fence_io: *mut u64,
    include_fence: bool,
    wait_sems: *const u64,
    wait_count: usize,
    signal_sems: *const u64,
    signal_count: usize,
    is_protected: bool,
    mark_frame_boundary: bool,
    supports_frame_boundary: bool,
    frame_id: u64,
    sleep_after_lost_wait: bool,
) -> bool {
    if ctx.is_null() || queue.is_null() || cmd_buf.is_null() || fence_io.is_null() {
        return false;
    }
    let c = &*ctx;
    type PfnCreateFence = unsafe extern "system" fn(
        *mut c_void,
        *const vk_abi::VkFenceCreateInfo,
        *const c_void,
        *mut u64,
    ) -> i32;
    type PfnResetFences = unsafe extern "system" fn(*mut c_void, u32, *const u64) -> i32;
    type PfnDestroyFence = unsafe extern "system" fn(*mut c_void, u64, *const c_void);
    type PfnQueueSubmit =
        unsafe extern "system" fn(*mut c_void, u32, *const vk_abi::VkSubmitInfo, u64) -> i32;
    type PfnQueueWaitIdle = unsafe extern "system" fn(*mut c_void) -> i32;

    if include_fence {
        if *fence_io == 0 {
            let Some(f) = vk_abi::load_fn::<PfnCreateFence>(c.fns, VkProcSlot::CreateFence) else {
                return false;
            };
            let fi = vk_abi::VkFenceCreateInfo {
                s_type: vk_abi::VK_STRUCTURE_TYPE_FENCE_CREATE_INFO,
                p_next: ptr::null(),
                flags: 0,
            };
            let res = f(c.device, &fi, ptr::null(), fence_io);
            vk_abi::check_vk_result(c, res, b"CreateFence\0", true);
            if res != vk_abi::VK_SUCCESS {
                *fence_io = 0;
                return false;
            }
        } else if let Some(f) = vk_abi::load_fn::<PfnResetFences>(c.fns, VkProcSlot::ResetFences) {
            let res = f(c.device, 1, fence_io);
            vk_abi::check_vk_result(c, res, b"ResetFences\0", true);
        }
    }

    const WAIT_STAGE_MASK: u32 = gr_exec_vk_abi::VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT
        | gr_exec_vk_abi::VK_PIPELINE_STAGE_TRANSFER_BIT;
    let stack_wait_stages = [WAIT_STAGE_MASK; 8];
    let heap_wait_stages = if wait_count > stack_wait_stages.len() {
        vec![WAIT_STAGE_MASK; wait_count]
    } else {
        Vec::new()
    };
    let wait_stages_ptr = if wait_count == 0 {
        ptr::null()
    } else if wait_count <= stack_wait_stages.len() {
        stack_wait_stages.as_ptr()
    } else {
        heap_wait_stages.as_ptr()
    };
    let mut p_next: *const c_void = ptr::null();
    let mut prot_info = vk_abi::VkProtectedSubmitInfo {
        s_type: vk_abi::VK_STRUCTURE_TYPE_PROTECTED_SUBMIT_INFO,
        p_next: ptr::null(),
        protected_submit: 1,
    };
    if is_protected {
        prot_info.p_next = p_next;
        p_next = (&prot_info as *const vk_abi::VkProtectedSubmitInfo) as *const c_void;
    }
    let mut fb_info = vk_abi::VkFrameBoundaryEXT {
        s_type: vk_abi::VK_STRUCTURE_TYPE_FRAME_BOUNDARY_EXT,
        p_next: ptr::null(),
        flags: gr_exec_vk_abi::VK_FRAME_BOUNDARY_FRAME_END_BIT_EXT,
        frame_id,
        image_count: 0,
        p_images: ptr::null(),
        buffer_count: 0,
        p_buffers: ptr::null(),
        tag_name: 0,
        tag_size: 0,
        p_tag: ptr::null(),
    };
    if mark_frame_boundary && supports_frame_boundary {
        fb_info.p_next = p_next;
        p_next = (&fb_info as *const vk_abi::VkFrameBoundaryEXT) as *const c_void;
    }

    let submit_info = vk_abi::VkSubmitInfo {
        s_type: vk_abi::VK_STRUCTURE_TYPE_SUBMIT_INFO,
        p_next,
        wait_semaphore_count: wait_count as u32,
        p_wait_semaphores: if wait_count > 0 { wait_sems } else { ptr::null() },
        p_wait_dst_stage_mask: wait_stages_ptr,
        command_buffer_count: 1,
        p_command_buffers: &cmd_buf,
        signal_semaphore_count: signal_count as u32,
        p_signal_semaphores: if signal_count > 0 {
            signal_sems
        } else {
            ptr::null()
        },
    };
    let Some(submit_fn) = vk_abi::load_fn::<PfnQueueSubmit>(c.fns, VkProcSlot::QueueSubmit) else {
        return false;
    };
    let submit_res = submit_fn(
        queue,
        1,
        &submit_info,
        if include_fence { *fence_io } else { 0 },
    );
    vk_abi::check_vk_result(c, submit_res, b"QueueSubmit\0", true);
    if submit_res != vk_abi::VK_SUCCESS {
        let act = command_buffer::classify_submit_failure(submit_res, sleep_after_lost_wait);
        if act.wait_queue_idle {
            if let Some(f) = vk_abi::load_fn::<PfnQueueWaitIdle>(c.fns, VkProcSlot::QueueWaitIdle) {
                f(queue);
            }
            if act.sleep_1ms {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        }
        if act.destroy_fence && *fence_io != 0 {
            if let Some(f) = vk_abi::load_fn::<PfnDestroyFence>(c.fns, VkProcSlot::DestroyFence) {
                f(c.device, *fence_io, ptr::null());
            }
            *fence_io = 0;
        }
        return false;
    }
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_is_fence_finished(
    ctx: *const SkiaRsVkDeviceCtx,
    fence: u64,
    out_vk_result: *mut i32,
) -> u8 {
    if fence == 0 {
        return 0;
    }
    if ctx.is_null() {
        return 2;
    }
    let c = &*ctx;
    type PfnGetFence = unsafe extern "system" fn(*mut c_void, u64) -> i32;
    let Some(f) = vk_abi::load_fn::<PfnGetFence>(c.fns, VkProcSlot::GetFenceStatus) else {
        return 2;
    };
    let err = f(c.device, fence);
    if !out_vk_result.is_null() {
        *out_vk_result = err;
    }
    // Fast-path VK_NOT_READY locally without invoking check_vk_result callback.
    if err == gr_exec_vk_abi::VK_NOT_READY {
        return command_buffer::FenceStatus::NotReady as u8;
    }
    command_buffer::classify_fence_status(err) as u8
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_wait_for_fence(
    ctx: *const SkiaRsVkDeviceCtx,
    fence: u64,
    sleep_after_lost_wait: bool,
) -> i32 {
    if ctx.is_null() || fence == 0 {
        return vk_abi::VK_SUCCESS;
    }
    let c = &*ctx;
    type PfnWaitFences = unsafe extern "system" fn(*mut c_void, u32, *const u64, u32, u64) -> i32;
    let Some(f) = vk_abi::load_fn::<PfnWaitFences>(c.fns, VkProcSlot::WaitForFences) else {
        return vk_abi::VK_SUCCESS;
    };
    let mut res = gr_exec_vk_abi::VK_TIMEOUT;
    while command_buffer::should_retry_fence_wait(res) {
        res = f(c.device, 1, &fence, 1, u64::MAX);
    }
    if command_buffer::should_sleep_after_fence_wait(res, sleep_after_lost_wait) {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    vk_abi::check_vk_result(c, res, b"WaitForFences\0", false);
    res
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiIRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_begin_render_pass(
    ctx: *const SkiaRsVkDeviceCtx,
    cmd_buf: *mut c_void,
    render_pass: u64,
    framebuffer: u64,
    has_color: bool,
    clear_r: f32,
    clear_g: f32,
    clear_b: f32,
    clear_a: f32,
    has_resolve: bool,
    has_ds: bool,
    clear_depth: f32,
    clear_stencil: u32,
    src_bounds: FfiIRect,
    gran_w: u32,
    gran_h: u32,
    fb_w: i32,
    fb_h: i32,
    out_area: *mut FfiIRect,
) {
    let area = command_buffer::compute_render_area(
        IRect {
            left: src_bounds.left,
            top: src_bounds.top,
            right: src_bounds.right,
            bottom: src_bounds.bottom,
        },
        gran_w,
        gran_h,
        fb_w,
        fb_h,
    );
    if !out_area.is_null() {
        *out_area = FfiIRect {
            left: area.left,
            top: area.top,
            right: area.right,
            bottom: area.bottom,
        };
    }
    if ctx.is_null() || cmd_buf.is_null() {
        return;
    }
    let mut clears = [vk_abi::VkClearValue { color: [0.0; 4] }; 3];
    let mut n_clears = 0u32;
    if has_color {
        clears[n_clears as usize] = vk_abi::VkClearValue {
            color: [clear_r, clear_g, clear_b, clear_a],
        };
        n_clears += 1;
    }
    if has_resolve {
        clears[n_clears as usize] = vk_abi::VkClearValue { color: [0.0; 4] };
        n_clears += 1;
    }
    if has_ds {
        clears[n_clears as usize] = vk_abi::VkClearValue {
            depth_stencil: vk_abi::VkClearDepthStencilValue {
                depth: clear_depth,
                stencil: clear_stencil,
            },
        };
        n_clears += 1;
    }

    type PfnBeginRp =
        unsafe extern "system" fn(*mut c_void, *const vk_abi::VkRenderPassBeginInfo, u32);
    if let Some(f) = vk_abi::load_fn::<PfnBeginRp>((*ctx).fns, VkProcSlot::CmdBeginRenderPass) {
        let bi = vk_abi::VkRenderPassBeginInfo {
            s_type: vk_abi::VK_STRUCTURE_TYPE_RENDER_PASS_BEGIN_INFO,
            p_next: ptr::null(),
            render_pass,
            framebuffer,
            render_area: vk_abi::VkRect2D {
                offset: vk_abi::VkOffset2D {
                    x: area.left,
                    y: area.top,
                },
                extent: vk_abi::VkExtent2D {
                    width: (area.right - area.left) as u32,
                    height: (area.bottom - area.top) as u32,
                },
            },
            clear_value_count: n_clears,
            p_clear_values: clears.as_ptr() as *const c_void,
        };
        f(cmd_buf, &bi, gr_exec_vk_abi::VK_SUBPASS_CONTENTS_INLINE);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_end_render_pass(
    ctx: *const SkiaRsVkDeviceCtx,
    cmd_buf: *mut c_void,
) {
    if ctx.is_null() || cmd_buf.is_null() {
        return;
    }
    type PfnEndRp = unsafe extern "system" fn(*mut c_void);
    if let Some(f) = vk_abi::load_fn::<PfnEndRp>((*ctx).fns, VkProcSlot::CmdEndRenderPass) {
        f(cmd_buf);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_next_subpass(
    ctx: *const SkiaRsVkDeviceCtx,
    cmd_buf: *mut c_void,
) {
    if ctx.is_null() || cmd_buf.is_null() {
        return;
    }
    type PfnNext = unsafe extern "system" fn(*mut c_void, u32);
    if let Some(f) = vk_abi::load_fn::<PfnNext>((*ctx).fns, VkProcSlot::CmdNextSubpass) {
        f(cmd_buf, gr_exec_vk_abi::VK_SUBPASS_CONTENTS_INLINE);
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiDescriptorWriteEntry {
    pub dst_binding: u32,
    pub descriptor_count: u32,
    pub vk_descriptor_type: u32,
    /// 0 = buffer, 1 = image
    pub is_image: bool,
    pub buffer_or_sampler: u64,
    pub offset_or_image_view: u64,
    pub range_or_layout: u64,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_update_desc_set(
    ctx: *const SkiaRsVkDeviceCtx,
    desc_set: u64,
    entries: *const FfiDescriptorWriteEntry,
    count: usize,
) {
    if ctx.is_null() || desc_set == 0 || entries.is_null() || count == 0 {
        return;
    }
    let c = &*ctx;
    type PfnUpdate = unsafe extern "system" fn(
        *mut c_void,
        u32,
        *const vk_abi::VkWriteDescriptorSet,
        u32,
        *const c_void,
    );
    let Some(update_fn) = vk_abi::load_fn::<PfnUpdate>(c.fns, VkProcSlot::UpdateDescriptorSets)
    else {
        return;
    };
    let slice_in = slice::from_raw_parts(entries, count);
    const STACK_CAP: usize = 8;
    if count <= STACK_CAP {
        let mut buf_infos: [vk_abi::VkDescriptorBufferInfo; STACK_CAP] =
            core::array::from_fn(|_| vk_abi::VkDescriptorBufferInfo {
                buffer: 0,
                offset: 0,
                range: 0,
            });
        let mut img_infos: [vk_abi::VkDescriptorImageInfo; STACK_CAP] =
            core::array::from_fn(|_| vk_abi::VkDescriptorImageInfo {
                sampler: 0,
                image_view: 0,
                image_layout: 0,
            });
        let mut writes: [vk_abi::VkWriteDescriptorSet; STACK_CAP] =
            core::array::from_fn(|_| vk_abi::VkWriteDescriptorSet {
                s_type: vk_abi::VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET,
                p_next: ptr::null(),
                dst_set: desc_set,
                dst_binding: 0,
                dst_array_element: 0,
                descriptor_count: 0,
                descriptor_type: 0,
                p_image_info: ptr::null(),
                p_buffer_info: ptr::null(),
                p_texel_buffer_view: ptr::null(),
            });
        let mut bi = 0usize;
        let mut ii = 0usize;
        for (idx, e) in slice_in.iter().enumerate() {
            let (p_img, p_buf) = if e.is_image {
                img_infos[ii] = vk_abi::VkDescriptorImageInfo {
                    sampler: e.buffer_or_sampler,
                    image_view: e.offset_or_image_view,
                    image_layout: e.range_or_layout as u32,
                };
                let p = &img_infos[ii] as *const vk_abi::VkDescriptorImageInfo;
                ii += 1;
                (p, ptr::null())
            } else {
                buf_infos[bi] = vk_abi::VkDescriptorBufferInfo {
                    buffer: e.buffer_or_sampler,
                    offset: e.offset_or_image_view,
                    range: e.range_or_layout,
                };
                let p = &buf_infos[bi] as *const vk_abi::VkDescriptorBufferInfo;
                bi += 1;
                (ptr::null(), p)
            };
            writes[idx].dst_binding = e.dst_binding;
            writes[idx].descriptor_count = e.descriptor_count;
            writes[idx].descriptor_type = e.vk_descriptor_type;
            writes[idx].p_image_info = p_img;
            writes[idx].p_buffer_info = p_buf;
        }
        update_fn(c.device, count as u32, writes.as_ptr(), 0, ptr::null());
        return;
    }

    let mut buf_infos = Vec::with_capacity(count);
    let mut img_infos = Vec::with_capacity(count);
    for e in slice_in {
        if e.is_image {
            img_infos.push(vk_abi::VkDescriptorImageInfo {
                sampler: e.buffer_or_sampler,
                image_view: e.offset_or_image_view,
                image_layout: e.range_or_layout as u32,
            });
        } else {
            buf_infos.push(vk_abi::VkDescriptorBufferInfo {
                buffer: e.buffer_or_sampler,
                offset: e.offset_or_image_view,
                range: e.range_or_layout,
            });
        }
    }
    let mut writes = Vec::with_capacity(count);
    let mut bi = 0usize;
    let mut ii = 0usize;
    for e in slice_in {
        let (p_img, p_buf) = if e.is_image {
            let p = &img_infos[ii] as *const vk_abi::VkDescriptorImageInfo;
            ii += 1;
            (p, ptr::null())
        } else {
            let p = &buf_infos[bi] as *const vk_abi::VkDescriptorBufferInfo;
            bi += 1;
            (ptr::null(), p)
        };
        writes.push(vk_abi::VkWriteDescriptorSet {
            s_type: vk_abi::VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET,
            p_next: ptr::null(),
            dst_set: desc_set,
            dst_binding: e.dst_binding,
            dst_array_element: 0,
            descriptor_count: e.descriptor_count,
            descriptor_type: e.vk_descriptor_type,
            p_image_info: p_img,
            p_buffer_info: p_buf,
            p_texel_buffer_view: ptr::null(),
        });
    }
    update_fn(c.device, writes.len() as u32, writes.as_ptr(), 0, ptr::null());
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_update_and_bind_input_attachment(
    ctx: *const SkiaRsVkDeviceCtx,
    cmd_buf: *mut c_void,
    desc_set: u64,
    image_view: u64,
    pipeline_layout: u64,
    set_idx: u32,
) {
    let entry = FfiDescriptorWriteEntry {
        dst_binding: 0,
        descriptor_count: 1,
        vk_descriptor_type: gr_exec_vk_abi::VK_DESCRIPTOR_TYPE_INPUT_ATTACHMENT,
        is_image: true,
        buffer_or_sampler: 0,
        offset_or_image_view: image_view,
        range_or_layout: gr_exec_vk_abi::VK_IMAGE_LAYOUT_GENERAL as u64,
    };
    skia_rs_graphite_vk_exec_update_desc_set(ctx, desc_set, &entry, 1);
    skia_rs_graphite_vk_exec_cmd_bind_desc_set(
        ctx,
        cmd_buf,
        gr_exec_vk_abi::VK_PIPELINE_BIND_POINT_GRAPHICS,
        pipeline_layout,
        set_idx,
        desc_set,
        ptr::null(),
        0,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_cmd_bind_pipeline(
    ctx: *const SkiaRsVkDeviceCtx,
    cmd_buf: *mut c_void,
    bind_point: u32,
    pipeline: u64,
) {
    if ctx.is_null() || cmd_buf.is_null() {
        return;
    }
    type Pfn = unsafe extern "system" fn(*mut c_void, u32, u64);
    if let Some(f) = vk_abi::load_fn::<Pfn>((*ctx).fns, VkProcSlot::CmdBindPipeline) {
        f(cmd_buf, bind_point, pipeline);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_cmd_bind_desc_set(
    ctx: *const SkiaRsVkDeviceCtx,
    cmd_buf: *mut c_void,
    bind_point: u32,
    layout: u64,
    set_idx: u32,
    desc_set: u64,
    dyn_offsets: *const u32,
    dyn_count: u32,
) {
    if ctx.is_null() || cmd_buf.is_null() {
        return;
    }
    type Pfn = unsafe extern "system" fn(
        *mut c_void,
        u32,
        u64,
        u32,
        u32,
        *const u64,
        u32,
        *const u32,
    );
    if let Some(f) = vk_abi::load_fn::<Pfn>((*ctx).fns, VkProcSlot::CmdBindDescriptorSets) {
        f(cmd_buf, bind_point, layout, set_idx, 1, &desc_set, dyn_count, dyn_offsets);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_cmd_bind_vertex_buffer(
    ctx: *const SkiaRsVkDeviceCtx,
    cmd_buf: *mut c_void,
    binding: u32,
    buffer: u64,
    offset: u64,
) {
    if ctx.is_null() || cmd_buf.is_null() {
        return;
    }
    type Pfn = unsafe extern "system" fn(*mut c_void, u32, u32, *const u64, *const u64);
    if let Some(f) = vk_abi::load_fn::<Pfn>((*ctx).fns, VkProcSlot::CmdBindVertexBuffers) {
        f(cmd_buf, binding, 1, &buffer, &offset);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_cmd_bind_index_buffer(
    ctx: *const SkiaRsVkDeviceCtx,
    cmd_buf: *mut c_void,
    buffer: u64,
    offset: u64,
) {
    if ctx.is_null() || cmd_buf.is_null() {
        return;
    }
    type Pfn = unsafe extern "system" fn(*mut c_void, u64, u64, u32);
    if let Some(f) = vk_abi::load_fn::<Pfn>((*ctx).fns, VkProcSlot::CmdBindIndexBuffer) {
        f(cmd_buf, buffer, offset, gr_exec_vk_abi::VK_INDEX_TYPE_UINT16);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_cmd_set_viewport(
    ctx: *const SkiaRsVkDeviceCtx,
    cmd_buf: *mut c_void,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
) {
    if ctx.is_null() || cmd_buf.is_null() {
        return;
    }
    type Pfn = unsafe extern "system" fn(*mut c_void, u32, u32, *const vk_abi::VkViewport);
    if let Some(f) = vk_abi::load_fn::<Pfn>((*ctx).fns, VkProcSlot::CmdSetViewport) {
        let vp = vk_abi::VkViewport {
            x,
            y,
            width: w,
            height: h,
            min_depth: 0.0,
            max_depth: 1.0,
        };
        f(cmd_buf, 0, 1, &vp);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_cmd_set_scissor(
    ctx: *const SkiaRsVkDeviceCtx,
    cmd_buf: *mut c_void,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
) {
    if ctx.is_null() || cmd_buf.is_null() {
        return;
    }
    type Pfn = unsafe extern "system" fn(*mut c_void, u32, u32, *const vk_abi::VkRect2D);
    if let Some(f) = vk_abi::load_fn::<Pfn>((*ctx).fns, VkProcSlot::CmdSetScissor) {
        let rect = vk_abi::VkRect2D {
            offset: vk_abi::VkOffset2D { x, y },
            extent: vk_abi::VkExtent2D {
                width: w,
                height: h,
            },
        };
        f(cmd_buf, 0, 1, &rect);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_cmd_set_blend_constants(
    ctx: *const SkiaRsVkDeviceCtx,
    cmd_buf: *mut c_void,
    constants: *const f32,
) {
    if ctx.is_null() || cmd_buf.is_null() || constants.is_null() {
        return;
    }
    type Pfn = unsafe extern "system" fn(*mut c_void, *const f32);
    if let Some(f) = vk_abi::load_fn::<Pfn>((*ctx).fns, VkProcSlot::CmdSetBlendConstants) {
        f(cmd_buf, constants);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_cmd_push_constants(
    ctx: *const SkiaRsVkDeviceCtx,
    cmd_buf: *mut c_void,
    layout: u64,
    stage_flags: u32,
    offset: u32,
    size: u32,
    values: *const c_void,
) {
    if ctx.is_null() || cmd_buf.is_null() || !command_buffer::validate_push_constants(offset, size)
    {
        return;
    }
    type Pfn = unsafe extern "system" fn(*mut c_void, u64, u32, u32, u32, *const c_void);
    if let Some(f) = vk_abi::load_fn::<Pfn>((*ctx).fns, VkProcSlot::CmdPushConstants) {
        f(cmd_buf, layout, stage_flags, offset, size, values);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_cmd_draw(
    ctx: *const SkiaRsVkDeviceCtx,
    cmd_buf: *mut c_void,
    vertex_count: u32,
    instance_count: u32,
    first_vertex: u32,
    first_instance: u32,
) {
    if ctx.is_null() || cmd_buf.is_null() {
        return;
    }
    type Pfn = unsafe extern "system" fn(*mut c_void, u32, u32, u32, u32);
    if let Some(f) = vk_abi::load_fn::<Pfn>((*ctx).fns, VkProcSlot::CmdDraw) {
        f(cmd_buf, vertex_count, instance_count, first_vertex, first_instance);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_cmd_draw_indexed(
    ctx: *const SkiaRsVkDeviceCtx,
    cmd_buf: *mut c_void,
    index_count: u32,
    instance_count: u32,
    first_index: u32,
    vertex_offset: i32,
    first_instance: u32,
) {
    if ctx.is_null() || cmd_buf.is_null() {
        return;
    }
    type Pfn = unsafe extern "system" fn(*mut c_void, u32, u32, u32, i32, u32);
    if let Some(f) = vk_abi::load_fn::<Pfn>((*ctx).fns, VkProcSlot::CmdDrawIndexed) {
        f(cmd_buf, index_count, instance_count, first_index, vertex_offset, first_instance);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_cmd_draw_indirect(
    ctx: *const SkiaRsVkDeviceCtx,
    cmd_buf: *mut c_void,
    buffer: u64,
    offset: u64,
    indexed: bool,
) {
    if ctx.is_null() || cmd_buf.is_null() {
        return;
    }
    type Pfn = unsafe extern "system" fn(*mut c_void, u64, u64, u32, u32);
    let slot = if indexed {
        VkProcSlot::CmdDrawIndexedIndirect
    } else {
        VkProcSlot::CmdDrawIndirect
    };
    if let Some(f) = vk_abi::load_fn::<Pfn>((*ctx).fns, slot) {
        f(cmd_buf, buffer, offset, 1, 0);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_cmd_dispatch(
    ctx: *const SkiaRsVkDeviceCtx,
    cmd_buf: *mut c_void,
    x: u32,
    y: u32,
    z: u32,
) {
    if ctx.is_null() || cmd_buf.is_null() {
        return;
    }
    type Pfn = unsafe extern "system" fn(*mut c_void, u32, u32, u32);
    if let Some(f) = vk_abi::load_fn::<Pfn>((*ctx).fns, VkProcSlot::CmdDispatch) {
        f(cmd_buf, x, y, z);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_cmd_dispatch_indirect(
    ctx: *const SkiaRsVkDeviceCtx,
    cmd_buf: *mut c_void,
    buffer: u64,
    offset: u64,
) {
    if ctx.is_null() || cmd_buf.is_null() {
        return;
    }
    type Pfn = unsafe extern "system" fn(*mut c_void, u64, u64);
    if let Some(f) = vk_abi::load_fn::<Pfn>((*ctx).fns, VkProcSlot::CmdDispatchIndirect) {
        f(cmd_buf, buffer, offset);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_cmd_copy_buffer(
    ctx: *const SkiaRsVkDeviceCtx,
    cmd_buf: *mut c_void,
    src_buf: u64,
    dst_buf: u64,
    src_offset: u64,
    dst_offset: u64,
    size: u64,
) {
    if ctx.is_null() || cmd_buf.is_null() {
        return;
    }
    type Pfn = unsafe extern "system" fn(*mut c_void, u64, u64, u32, *const vk_abi::VkBufferCopy);
    if let Some(f) = vk_abi::load_fn::<Pfn>((*ctx).fns, VkProcSlot::CmdCopyBuffer) {
        let region = vk_abi::VkBufferCopy {
            src_offset,
            dst_offset,
            size,
        };
        f(cmd_buf, src_buf, dst_buf, 1, &region);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_cmd_copy_image_to_buffer(
    ctx: *const SkiaRsVkDeviceCtx,
    cmd_buf: *mut c_void,
    src_img: u64,
    dst_buf: u64,
    buf_offset: u64,
    buf_row_bytes: usize,
    bytes_per_block: usize,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
) {
    if ctx.is_null() || cmd_buf.is_null() {
        return;
    }
    type Pfn =
        unsafe extern "system" fn(*mut c_void, u64, u32, u64, u32, *const vk_abi::VkBufferImageCopy);
    if let Some(f) = vk_abi::load_fn::<Pfn>((*ctx).fns, VkProcSlot::CmdCopyImageToBuffer) {
        let region = vk_abi::VkBufferImageCopy {
            buffer_offset: buf_offset,
            buffer_row_length: command_buffer::compute_buffer_row_length(
                buf_row_bytes,
                bytes_per_block,
                1,
            ),
            buffer_image_height: 0,
            image_subresource: vk_abi::VkImageSubresourceLayers {
                aspect_mask: gr_exec_vk_abi::VK_IMAGE_ASPECT_COLOR_BIT,
                mip_level: 0,
                base_array_layer: 0,
                layer_count: 1,
            },
            image_offset: vk_abi::VkOffset3D { x, y, z: 0 },
            image_extent: vk_abi::VkExtent3D {
                width: w,
                height: h,
                depth: 1,
            },
        };
        f(
            cmd_buf,
            src_img,
            gr_exec_vk_abi::VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
            dst_buf,
            1,
            &region,
        );
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiBufferTextureCopyRegion {
    pub buffer_offset: u64,
    pub buffer_row_bytes: usize,
    pub mip_level: u32,
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_cmd_copy_buffer_to_image(
    ctx: *const SkiaRsVkDeviceCtx,
    cmd_buf: *mut c_void,
    src_buf: u64,
    dst_img: u64,
    copies: *const FfiBufferTextureCopyRegion,
    count: usize,
    bytes_per_block: usize,
    one_block_width: i32,
) {
    if ctx.is_null() || cmd_buf.is_null() || copies.is_null() || count == 0 {
        return;
    }
    type Pfn =
        unsafe extern "system" fn(*mut c_void, u64, u64, u32, u32, *const vk_abi::VkBufferImageCopy);
    let Some(f) = vk_abi::load_fn::<Pfn>((*ctx).fns, VkProcSlot::CmdCopyBufferToImage) else {
        return;
    };
    let in_slice = slice::from_raw_parts(copies, count);
    let regions: Vec<vk_abi::VkBufferImageCopy> = in_slice
        .iter()
        .map(|r| vk_abi::VkBufferImageCopy {
            buffer_offset: r.buffer_offset,
            buffer_row_length: command_buffer::compute_buffer_row_length(
                r.buffer_row_bytes,
                bytes_per_block,
                one_block_width,
            ),
            buffer_image_height: 0,
            image_subresource: vk_abi::VkImageSubresourceLayers {
                aspect_mask: gr_exec_vk_abi::VK_IMAGE_ASPECT_COLOR_BIT,
                mip_level: r.mip_level,
                base_array_layer: 0,
                layer_count: 1,
            },
            image_offset: vk_abi::VkOffset3D {
                x: r.x,
                y: r.y,
                z: 0,
            },
            image_extent: vk_abi::VkExtent3D {
                width: r.w,
                height: r.h,
                depth: 1,
            },
        })
        .collect();
    f(
        cmd_buf,
        src_buf,
        dst_img,
        gr_exec_vk_abi::VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
        regions.len() as u32,
        regions.as_ptr(),
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_cmd_copy_image(
    ctx: *const SkiaRsVkDeviceCtx,
    cmd_buf: *mut c_void,
    src_img: u64,
    dst_img: u64,
    sx: i32,
    sy: i32,
    dx: i32,
    dy: i32,
    w: u32,
    h: u32,
    dst_mip: u32,
) {
    if ctx.is_null() || cmd_buf.is_null() {
        return;
    }
    type Pfn =
        unsafe extern "system" fn(*mut c_void, u64, u32, u64, u32, u32, *const vk_abi::VkImageCopy);
    if let Some(f) = vk_abi::load_fn::<Pfn>((*ctx).fns, VkProcSlot::CmdCopyImage) {
        let region = vk_abi::VkImageCopy {
            src_subresource: vk_abi::VkImageSubresourceLayers {
                aspect_mask: gr_exec_vk_abi::VK_IMAGE_ASPECT_COLOR_BIT,
                mip_level: 0,
                base_array_layer: 0,
                layer_count: 1,
            },
            src_offset: vk_abi::VkOffset3D { x: sx, y: sy, z: 0 },
            dst_subresource: vk_abi::VkImageSubresourceLayers {
                aspect_mask: gr_exec_vk_abi::VK_IMAGE_ASPECT_COLOR_BIT,
                mip_level: dst_mip,
                base_array_layer: 0,
                layer_count: 1,
            },
            dst_offset: vk_abi::VkOffset3D { x: dx, y: dy, z: 0 },
            extent: vk_abi::VkExtent3D {
                width: w,
                height: h,
                depth: 1,
            },
        };
        f(
            cmd_buf,
            src_img,
            gr_exec_vk_abi::VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
            dst_img,
            gr_exec_vk_abi::VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
            1,
            &region,
        );
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_cmd_fill_buffer(
    ctx: *const SkiaRsVkDeviceCtx,
    cmd_buf: *mut c_void,
    buffer: u64,
    offset: u64,
    size: u64,
) {
    if ctx.is_null() || cmd_buf.is_null() {
        return;
    }
    type Pfn = unsafe extern "system" fn(*mut c_void, u64, u64, u64, u32);
    if let Some(f) = vk_abi::load_fn::<Pfn>((*ctx).fns, VkProcSlot::CmdFillBuffer) {
        f(cmd_buf, buffer, offset, size, 0);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_cmd_pipeline_barrier(
    ctx: *const SkiaRsVkDeviceCtx,
    cmd_buf: *mut c_void,
    src_stage: u32,
    dst_stage: u32,
    by_region: bool,
    buf_barriers: *const c_void,
    buf_count: u32,
    img_barriers: *const c_void,
    img_count: u32,
) {
    if ctx.is_null() || cmd_buf.is_null() {
        return;
    }
    type Pfn = unsafe extern "system" fn(
        *mut c_void,
        u32,
        u32,
        u32,
        u32,
        *const c_void,
        u32,
        *const c_void,
        u32,
        *const c_void,
    );
    if let Some(f) = vk_abi::load_fn::<Pfn>((*ctx).fns, VkProcSlot::CmdPipelineBarrier) {
        let dep = if by_region {
            gr_exec_vk_abi::VK_DEPENDENCY_BY_REGION_BIT
        } else {
            0
        };
        f(
            cmd_buf,
            src_stage,
            dst_stage,
            dep,
            0,
            ptr::null(),
            buf_count,
            buf_barriers,
            img_count,
            img_barriers,
        );
    }
}

// Pure decision helpers for VulkanCommandBuffer

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiImageStateUpdateDecision {
    pub kind: u8,
    pub new_layout: u32,
    pub new_queue_family_index: u32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_decide_image_state_update(
    current_layout: u32,
    current_queue: u32,
    requested_layout: u32,
    requested_queue: u32,
    out: *mut FfiImageStateUpdateDecision,
) -> bool {
    if out.is_null() {
        return false;
    }
    *out = match command_buffer::decide_image_state_update(
        current_layout,
        current_queue,
        requested_layout,
        requested_queue,
    ) {
        ImageStateUpdateDecision::Invalid => FfiImageStateUpdateDecision {
            kind: 0,
            new_layout: 0,
            new_queue_family_index: 0,
        },
        ImageStateUpdateDecision::ToSpecialQueue {
            new_layout,
            new_queue_family_index,
        } => FfiImageStateUpdateDecision {
            kind: 1,
            new_layout,
            new_queue_family_index,
        },
        ImageStateUpdateDecision::Normal {
            new_layout,
            new_queue_family_index,
        } => FfiImageStateUpdateDecision {
            kind: 2,
            new_layout,
            new_queue_family_index,
        },
    };
    true
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiImageLayoutTransition {
    pub layout: u32,
    pub access_mask: u32,
    pub stage_flags: u32,
}

fn to_ffi_transition(t: ImageLayoutTransition) -> FfiImageLayoutTransition {
    FfiImageLayoutTransition {
        layout: t.layout,
        access_mask: t.access_mask,
        stage_flags: t.stage_flags,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_color_texture_layout(
    rp_reads_dst_as_input: bool,
    out: *mut FfiImageLayoutTransition,
) -> bool {
    if out.is_null() {
        return false;
    }
    *out = to_ffi_transition(command_buffer::color_texture_layout_transition(
        rp_reads_dst_as_input,
    ));
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_resolve_texture_layout(
    load_msaa_from_resolve: bool,
    out: *mut FfiImageLayoutTransition,
) -> bool {
    if out.is_null() {
        return false;
    }
    *out = to_ffi_transition(command_buffer::resolve_texture_layout_transition(
        load_msaa_from_resolve,
    ));
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_depth_stencil_texture_layout(
    out: *mut FfiImageLayoutTransition,
) -> bool {
    if out.is_null() {
        return false;
    }
    *out = to_ffi_transition(command_buffer::depth_stencil_texture_layout_transition());
    true
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiDrawBarrierParams {
    pub src_stage_mask: u32,
    pub dst_stage_mask: u32,
    pub src_access_mask: u32,
    pub dst_access_mask: u32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_draw_barrier_params(
    barrier_type: u8,
    is_input_attachment_read_coherent: bool,
    out: *mut FfiDrawBarrierParams,
) -> bool {
    if out.is_null() {
        return false;
    }
    let Some(bt) = BarrierType::from_u8(barrier_type) else {
        return false;
    };
    let Some(p) = command_buffer::draw_barrier_params(bt, is_input_attachment_read_coherent) else {
        return false;
    };
    *out = FfiDrawBarrierParams {
        src_stage_mask: p.src_stage_mask,
        dst_stage_mask: p.dst_stage_mask,
        src_access_mask: p.src_access_mask,
        dst_access_mask: p.dst_access_mask,
    };
    true
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_vk_exec_uniform_slot_to_buffer_index(slot: u32) -> i32 {
    match command_buffer::uniform_slot_to_buffer_index(slot) {
        Some(idx) => idx as i32,
        None => -1,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_post_copy_buffer_access(
    buffer_usage_flags: u32,
    used_for_cpu_read: bool,
    out_access: *mut u32,
    out_stage: *mut u32,
) -> bool {
    if out_access.is_null() || out_stage.is_null() {
        return false;
    }
    let Some((access, stage)) =
        command_buffer::post_copy_buffer_access(buffer_usage_flags, used_for_cpu_read)
    else {
        return false;
    };
    *out_access = access;
    *out_stage = stage;
    true
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_vk_exec_image_barrier_mip_overlap(
    new_base_mip: u32,
    new_level_count: u32,
    old_base_mip: u32,
    old_level_count: u32,
) -> bool {
    command_buffer::image_barrier_mip_ranges_overlap(
        new_base_mip,
        new_level_count,
        old_base_mip,
        old_level_count,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_vk_exec_decide_clear_buffer(
    offset: usize,
    size: usize,
    buffer_size: usize,
    usage_flags: u32,
) -> u8 {
    command_buffer::decide_clear_buffer(offset, size, buffer_size, usage_flags) as u8
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_vk_exec_resolve_storage_fallback_stage_flags(
    vk_stage_flags: u32,
) -> u32 {
    command_buffer::resolve_storage_fallback_stage_flags(vk_stage_flags)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_compute_dispatch_texture_transition(
    vk_descriptor_type: u32,
    out: *mut FfiImageLayoutTransition,
) -> bool {
    if out.is_null() {
        return false;
    }
    *out = to_ffi_transition(command_buffer::compute_dispatch_texture_transition(
        vk_descriptor_type,
    ));
    true
}

// ============================================================================
// 6. VulkanResourceProvider & VulkanQueueManager
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_create_mock_pipeline_layout(
    ctx: *const SkiaRsVkDeviceCtx,
    push_const_size: u32,
    push_const_stages: u32,
) -> u64 {
    if ctx.is_null() {
        return 0;
    }
    let c = &*ctx;
    let input_desc = [CoreDescInput {
        descriptor_type: DescriptorType::InputAttachment as u8,
        pipeline_stage_flags: 0x2,
        count: 1,
        binding_index: 0,
    }];
    let dsl = create_dsl_direct(c, &input_desc, &[]);
    type PfnCreatePl = unsafe extern "system" fn(
        *mut c_void,
        *const vk_abi::VkPipelineLayoutCreateInfo,
        *const c_void,
        *mut u64,
    ) -> i32;
    let mut layout = 0u64;
    if let Some(create_pl) = vk_abi::load_fn::<PfnCreatePl>(c.fns, VkProcSlot::CreatePipelineLayout)
    {
        let pc = vk_abi::VkPushConstantRange {
            stage_flags: push_const_stages,
            offset: 0,
            size: push_const_size,
        };
        let ci = vk_abi::VkPipelineLayoutCreateInfo {
            s_type: vk_abi::VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO,
            p_next: ptr::null(),
            flags: 0,
            set_layout_count: 1,
            p_set_layouts: &dsl,
            push_constant_range_count: 1,
            p_push_constant_ranges: &pc,
        };
        let res = create_pl(c.device, &ci, ptr::null(), &mut layout);
        vk_abi::check_vk_result(c, res, b"CreatePipelineLayout\0", true);
    }
    destroy_dsl_direct(c, dsl);
    layout
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_destroy_pipeline_layout(
    ctx: *const SkiaRsVkDeviceCtx,
    layout: u64,
) {
    if !ctx.is_null() {
        destroy_pipeline_layout_direct(&*ctx, layout);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_destroy_desc_set_layout(
    ctx: *const SkiaRsVkDeviceCtx,
    layout: u64,
) {
    if !ctx.is_null() {
        destroy_dsl_direct(&*ctx, layout);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_destroy_backend_image(
    ctx: *const SkiaRsVkDeviceCtx,
    image: u64,
    memory_to_free: u64,
) {
    if ctx.is_null() {
        return;
    }
    let c = &*ctx;
    type PfnDestroyObj = unsafe extern "system" fn(*mut c_void, u64, *const c_void);
    if image != 0 {
        if let Some(f) = vk_abi::load_fn::<PfnDestroyObj>(c.fns, VkProcSlot::DestroyImage) {
            f(c.device, image, ptr::null());
        }
    }
    if memory_to_free != 0 {
        if let Some(f) = vk_abi::load_fn::<PfnDestroyObj>(c.fns, VkProcSlot::FreeMemory) {
            f(c.device, memory_to_free, ptr::null());
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_pack_descriptor_key_word(
    desc_type: u8,
    stage_flags: u8,
    binding_index: i32,
    count: u32,
    out_word: *mut u32,
) -> bool {
    if out_word.is_null() {
        return false;
    }
    let Some(w) =
        resource_provider::pack_descriptor_key_word(desc_type, stage_flags, binding_index, count)
    else {
        return false;
    };
    *out_word = w;
    true
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_vk_exec_next_descriptor_pool_size(
    has_current: bool,
    current_size: u32,
) -> u32 {
    resource_provider::next_descriptor_pool_size(if has_current {
        Some(current_size)
    } else {
        None
    })
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_pack_ycbcr_conversion_key(
    non_format_info: u32,
    format: u64,
    out_words: *mut u32,
) -> bool {
    if out_words.is_null() {
        return false;
    }
    let words = resource_provider::pack_ycbcr_conversion_key(non_format_info, format);
    *out_words.add(0) = words[0];
    *out_words.add(1) = words[1];
    *out_words.add(2) = words[2];
    true
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiFramebufferSelection {
    pub main_role: u8,
    pub msaa_is_color: bool,
    pub attachment_count: u8,
    pub attachments: [u8; 3],
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_select_framebuffer_attachments(
    has_color: bool,
    has_resolve: bool,
    has_depth_stencil: bool,
    out: *mut FfiFramebufferSelection,
) -> bool {
    if out.is_null() {
        return false;
    }
    let sel = resource_provider::select_framebuffer_attachments(
        has_color,
        has_resolve,
        has_depth_stencil,
    );
    *out = FfiFramebufferSelection {
        main_role: sel.main_role as u8,
        msaa_is_color: sel.msaa_is_color,
        attachment_count: sel.attachment_count,
        attachments: [
            sel.attachments[0] as u8,
            sel.attachments[1] as u8,
            sel.attachments[2] as u8,
        ],
    };
    true
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_vk_exec_can_create_load_msaa_pipeline(
    has_valid_color_format: bool,
    has_valid_resolve_format: bool,
) -> bool {
    resource_provider::can_create_load_msaa_pipeline(
        has_valid_color_format,
        has_valid_resolve_format,
    )
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiQueueSubmissionPlan {
    pub submit_unprotected: bool,
    pub unprotected_include_fence: bool,
    pub submit_protected: bool,
    pub protected_include_fence: bool,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_plan_queue_submission(
    has_unprotected: bool,
    has_protected: bool,
    out: *mut FfiQueueSubmissionPlan,
) -> bool {
    if out.is_null() {
        return false;
    }
    let Some(plan) = queue_manager::plan_queue_submission(has_unprotected, has_protected) else {
        return false;
    };
    *out = FfiQueueSubmissionPlan {
        submit_unprotected: plan.submit_unprotected,
        unprotected_include_fence: plan.unprotected_include_fence,
        submit_protected: plan.submit_protected,
        protected_include_fence: plan.protected_include_fence,
    };
    true
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_vk_exec_work_submission_is_finished(
    has_unprotected: bool,
    unprotected_finished: bool,
    has_protected: bool,
    protected_finished: bool,
) -> bool {
    queue_manager::work_submission_is_finished(
        has_unprotected,
        unprotected_finished,
        has_protected,
        protected_finished,
    )
}
