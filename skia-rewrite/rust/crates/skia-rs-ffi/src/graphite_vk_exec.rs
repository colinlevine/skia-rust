//! C++/Rust FFI exports for Phase 4B Module P4.26 (`skia-rs-graphite-vk-exec`).
//!
//! Thin `extern "C"` wrappers delegating all algorithmic logic to `#![forbid(unsafe_code)]`
//! crate `skia_rs_graphite_vk_exec`.

use core::ptr;
use core::slice;

use skia_rs_gpu_shared::blend::{BlendCoeff, BlendEquation};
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

// ============================================================================
// 1. VulkanSpirvTransforms (`src/gpu/graphite/vk/VulkanSpirvTransforms.cpp`)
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
    let raw = Box::into_raw(boxed) as *mut u32;
    *out_ptr = raw;
    *out_len = len;
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_free_u32_slice(ptr: *mut u32, len: usize) {
    if !ptr.is_null() {
        let slice_ptr = ptr::slice_from_raw_parts_mut(ptr, len);
        drop(Box::from_raw(slice_ptr));
    }
}

// ============================================================================
// 2. VulkanDescriptorPool & VulkanDescriptorSet
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiDescriptorDataInput {
    pub desc_type: u8,
    pub stage_flags: u8,
    pub binding_index: i32,
    pub count: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiDescriptorPoolSize {
    pub vk_type: u32,
    pub descriptor_count: u32,
}

/// Returns `true` on success and writes consolidated pool sizes into `out_sizes` (up to `out_cap`),
/// setting `*out_len`. Returns `false` if validation fails (empty, num_sets == 0, or exceeds
/// `kMaxNumDescriptors`).
#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_consolidate_pool_sizes(
    descs: *const FfiDescriptorDataInput,
    desc_count: usize,
    num_sets: u32,
    out_sizes: *mut FfiDescriptorPoolSize,
    out_cap: usize,
    out_len: *mut usize,
) -> bool {
    if descs.is_null() || out_len.is_null() {
        return false;
    }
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
    *out_len = sizes.len();
    if !out_sizes.is_null() {
        let n = sizes.len().min(out_cap);
        for (i, s) in sizes.iter().take(n).enumerate() {
            *out_sizes.add(i) = FfiDescriptorPoolSize {
                vk_type: s.vk_type,
                descriptor_count: s.descriptor_count,
            };
        }
    }
    true
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_vk_exec_should_leak_pool_on_error(
    must_leak_on_error: bool,
    vk_result: i32,
) -> bool {
    descriptor_pool::should_leak_descriptor_pool_on_error(must_leak_on_error, vk_result)
}

// ============================================================================
// 3. VulkanComputePipeline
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

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_plan_compute_bindings(
    resource_types: *const u8,
    count: usize,
    out_plans: *mut FfiComputeBindingPlan,
    out_cap: usize,
) -> bool {
    if resource_types.is_null() || out_plans.is_null() || out_cap < count {
        return false;
    }
    let raw = slice::from_raw_parts(resource_types, count);
    let mut types = Vec::with_capacity(count);
    for &v in raw {
        let Some(rt) = ComputeResourceType::from_u8(v) else {
            return false;
        };
        types.push(rt);
    }
    let plans = compute_pipeline::plan_compute_bindings(&types);
    for (i, p) in plans.iter().enumerate() {
        *out_plans.add(i) = FfiComputeBindingPlan {
            desc_type: p.descriptor_type as u8,
            stage_flags: p.stage_flags,
            binding_index: p.binding_index,
            count: p.count,
            buffer_access_flags: p.buffer_access_flags,
        };
    }
    true
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_vk_exec_compute_stage_flags(use_subgroups: bool) -> u32 {
    compute_pipeline::compute_stage_create_flags(use_subgroups)
}

// ============================================================================
// 4. VulkanGraphicsPipeline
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

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_compute_vertex_input_state(
    append_input_rate: u32,
    static_attrs: *const u8,
    static_count: usize,
    append_attrs: *const u8,
    append_count: usize,
    out_bindings: *mut FfiVertexBindingDesc,
    out_binding_cap: usize,
    out_binding_len: *mut usize,
    out_attribs: *mut FfiVertexAttributeDesc,
    out_attrib_cap: usize,
    out_attrib_len: *mut usize,
) -> bool {
    if out_binding_len.is_null() || out_attrib_len.is_null() {
        return false;
    }
    let mut s_vec = Vec::with_capacity(static_count);
    if static_count > 0 {
        if static_attrs.is_null() {
            return false;
        }
        for &v in slice::from_raw_parts(static_attrs, static_count) {
            let Some(t) = VertexAttribType::from_u8(v) else {
                return false;
            };
            s_vec.push(t);
        }
    }
    let mut a_vec = Vec::with_capacity(append_count);
    if append_count > 0 {
        if append_attrs.is_null() {
            return false;
        }
        for &v in slice::from_raw_parts(append_attrs, append_count) {
            let Some(t) = VertexAttribType::from_u8(v) else {
                return false;
            };
            a_vec.push(t);
        }
    }
    let plan = graphics_pipeline::compute_vertex_input_state(append_input_rate, &s_vec, &a_vec);
    *out_binding_len = plan.bindings.len();
    *out_attrib_len = plan.attributes.len();

    if !out_bindings.is_null() {
        let n = plan.bindings.len().min(out_binding_cap);
        for (i, b) in plan.bindings.iter().take(n).enumerate() {
            *out_bindings.add(i) = FfiVertexBindingDesc {
                binding: b.binding,
                stride: b.stride,
                input_rate: b.input_rate,
                divisor: b.divisor,
            };
        }
    }
    if !out_attribs.is_null() {
        let n = plan.attributes.len().min(out_attrib_cap);
        for (i, a) in plan.attributes.iter().take(n).enumerate() {
            *out_attribs.add(i) = FfiVertexAttributeDesc {
                location: a.location,
                binding: a.binding,
                vk_format: a.vk_format,
                offset: a.offset,
            };
        }
    }
    true
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_vk_exec_primitive_type_to_vk_topology(
    primitive_type: u8,
) -> u32 {
    let pt = PrimitiveType::from_u8(primitive_type).unwrap_or(PrimitiveType::Triangles);
    graphics_pipeline::primitive_type_to_vk_topology(pt)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_vk_exec_input_assembly_topology(
    use_basic_dynamic_state: bool,
    primitive_type: u8,
) -> u32 {
    let pt = PrimitiveType::from_u8(primitive_type).unwrap_or(PrimitiveType::Triangles);
    graphics_pipeline::input_assembly_topology(use_basic_dynamic_state, pt)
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
pub struct FfiVkStencilOpState {
    pub fail_op: u32,
    pub pass_op: u32,
    pub depth_fail_op: u32,
    pub compare_op: u32,
    pub compare_mask: u32,
    pub write_mask: u32,
    pub reference: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiDepthStencilStateDesc {
    pub depth_test_enable: bool,
    pub depth_write_enable: bool,
    pub depth_compare_op: u32,
    pub depth_bounds_test_enable: bool,
    pub stencil_test_enable: bool,
    pub front: FfiVkStencilOpState,
    pub back: FfiVkStencilOpState,
    pub min_depth_bounds: f32,
    pub max_depth_bounds: f32,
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

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_build_depth_stencil_state(
    use_basic_dynamic_state: bool,
    input: *const FfiDepthStencilInput,
    out: *mut FfiDepthStencilStateDesc,
) -> bool {
    if input.is_null() || out.is_null() {
        return false;
    }
    let desc = graphics_pipeline::build_depth_stencil_state(
        use_basic_dynamic_state,
        to_rust_depth_stencil_input(*input),
    );
    *out = FfiDepthStencilStateDesc {
        depth_test_enable: desc.depth_test_enable,
        depth_write_enable: desc.depth_write_enable,
        depth_compare_op: desc.depth_compare_op,
        depth_bounds_test_enable: desc.depth_bounds_test_enable,
        stencil_test_enable: desc.stencil_test_enable,
        front: FfiVkStencilOpState {
            fail_op: desc.front.fail_op,
            pass_op: desc.front.pass_op,
            depth_fail_op: desc.front.depth_fail_op,
            compare_op: desc.front.compare_op,
            compare_mask: desc.front.compare_mask,
            write_mask: desc.front.write_mask,
            reference: desc.front.reference,
        },
        back: FfiVkStencilOpState {
            fail_op: desc.back.fail_op,
            pass_op: desc.back.pass_op,
            depth_fail_op: desc.back.depth_fail_op,
            compare_op: desc.back.compare_op,
            compare_mask: desc.back.compare_mask,
            write_mask: desc.back.write_mask,
            reference: desc.back.reference,
        },
        min_depth_bounds: desc.min_depth_bounds,
        max_depth_bounds: desc.max_depth_bounds,
    };
    true
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiColorBlendStateDesc {
    pub blend_enable: bool,
    pub src_color_blend_factor: u32,
    pub dst_color_blend_factor: u32,
    pub color_blend_op: u32,
    pub src_alpha_blend_factor: u32,
    pub dst_alpha_blend_factor: u32,
    pub alpha_blend_op: u32,
    pub color_write_mask: u32,
    pub color_blend_create_flags: u32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_build_color_blend_state(
    equation: u8,
    src_coeff: u8,
    dst_coeff: u8,
    writes_color: bool,
    supports_rasterization_order_color_access: bool,
    out: *mut FfiColorBlendStateDesc,
) -> bool {
    if out.is_null() {
        return false;
    }
    let eq = BlendEquation::from_u8(equation).unwrap_or(BlendEquation::Illegal);
    let src = BlendCoeff::from_u8(src_coeff).unwrap_or(BlendCoeff::Illegal);
    let dst = BlendCoeff::from_u8(dst_coeff).unwrap_or(BlendCoeff::Illegal);
    let desc = graphics_pipeline::build_color_blend_state(
        eq,
        src,
        dst,
        writes_color,
        supports_rasterization_order_color_access,
    );
    *out = FfiColorBlendStateDesc {
        blend_enable: desc.blend_enable,
        src_color_blend_factor: desc.src_color_blend_factor,
        dst_color_blend_factor: desc.dst_color_blend_factor,
        color_blend_op: desc.color_blend_op,
        src_alpha_blend_factor: desc.src_alpha_blend_factor,
        dst_alpha_blend_factor: desc.dst_alpha_blend_factor,
        alpha_blend_op: desc.alpha_blend_op,
        color_write_mask: desc.color_write_mask,
        color_blend_create_flags: desc.color_blend_create_flags,
    };
    true
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiRasterizationStateDesc {
    pub polygon_mode: u32,
    pub cull_mode: u32,
    pub front_face: u32,
    pub line_width: f32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_build_raster_state(
    is_wireframe: bool,
    out: *mut FfiRasterizationStateDesc,
) -> bool {
    if out.is_null() {
        return false;
    }
    let r = graphics_pipeline::build_raster_state(is_wireframe);
    *out = FfiRasterizationStateDesc {
        polygon_mode: r.polygon_mode,
        cull_mode: r.cull_mode,
        front_face: r.front_face,
        line_width: r.line_width,
    };
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_build_dynamic_states(
    use_basic_dynamic_state: bool,
    use_vertex_input_dynamic_state: bool,
    out_states: *mut u32,
    out_cap: usize,
) -> u32 {
    let states = graphics_pipeline::build_dynamic_states(
        use_basic_dynamic_state,
        use_vertex_input_dynamic_state,
    );
    if !out_states.is_null() {
        let n = states.len().min(out_cap);
        ptr::copy_nonoverlapping(states.as_ptr(), out_states, n);
    }
    states.len() as u32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_build_uniform_descriptor_plan(
    storage_buffer_support: bool,
    has_combined_uniforms: bool,
    storage_stage_flags: u8,
    out_descs: *mut FfiDescriptorDataInput,
    out_cap: usize,
) -> usize {
    let plan = graphics_pipeline::build_uniform_descriptor_plan(
        storage_buffer_support,
        has_combined_uniforms,
        storage_stage_flags,
    );
    if !out_descs.is_null() {
        let n = plan.len().min(out_cap);
        for (i, d) in plan.iter().take(n).enumerate() {
            *out_descs.add(i) = FfiDescriptorDataInput {
                desc_type: d.desc_type as u8,
                stage_flags: d.stage_flags,
                binding_index: d.binding_index,
                count: d.count,
            };
        }
    }
    plan.len()
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_vk_exec_pipeline_protected_access_flags(
    supports_pipeline_protected_access: bool,
    protected_support: bool,
) -> u32 {
    graphics_pipeline::pipeline_protected_access_flags(
        supports_pipeline_protected_access,
        protected_support,
    )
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
pub struct FfiDynamicStateDiff {
    pub set_primitive_topology: bool,
    pub vk_primitive_topology: u32,
    pub set_depth_test_enable: bool,
    pub depth_test_enable: bool,
    pub set_depth_compare_op: bool,
    pub vk_depth_compare_op: u32,
    pub set_depth_write_enable: bool,
    pub depth_write_enable: bool,
    pub set_stencil_test_enable: bool,
    pub stencil_test_enable: bool,
    pub set_stencil_compare_mask: bool,
    pub stencil_read_mask: u32,
    pub set_stencil_write_mask: bool,
    pub stencil_write_mask: u32,
    pub set_stencil_reference: bool,
    pub stencil_reference: u32,
    pub set_front_stencil_op: bool,
    pub front_fail_op: u32,
    pub front_pass_op: u32,
    pub front_depth_fail_op: u32,
    pub front_compare_op: u32,
    pub set_back_stencil_op: bool,
    pub back_fail_op: u32,
    pub back_pass_op: u32,
    pub back_depth_fail_op: u32,
    pub back_compare_op: u32,
    pub set_vertex_input: bool,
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
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_compute_dynamic_state_diff(
    use_basic_dynamic_state: bool,
    use_vertex_input_dynamic_state: bool,
    current: *const FfiPipelineDynamicSnapshot,
    previous: *const FfiPipelineDynamicSnapshot,
    out: *mut FfiDynamicStateDiff,
) -> bool {
    if current.is_null() || out.is_null() {
        return false;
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
    *out = FfiDynamicStateDiff {
        set_primitive_topology: d.set_primitive_topology,
        vk_primitive_topology: d.vk_primitive_topology,
        set_depth_test_enable: d.set_depth_test_enable,
        depth_test_enable: d.depth_test_enable,
        set_depth_compare_op: d.set_depth_compare_op,
        vk_depth_compare_op: d.vk_depth_compare_op,
        set_depth_write_enable: d.set_depth_write_enable,
        depth_write_enable: d.depth_write_enable,
        set_stencil_test_enable: d.set_stencil_test_enable,
        stencil_test_enable: d.stencil_test_enable,
        set_stencil_compare_mask: d.set_stencil_compare_mask,
        stencil_read_mask: d.stencil_read_mask,
        set_stencil_write_mask: d.set_stencil_write_mask,
        stencil_write_mask: d.stencil_write_mask,
        set_stencil_reference: d.set_stencil_reference,
        stencil_reference: d.stencil_reference,
        set_front_stencil_op: d.set_front_stencil_op,
        front_fail_op: d.front_fail_op,
        front_pass_op: d.front_pass_op,
        front_depth_fail_op: d.front_depth_fail_op,
        front_compare_op: d.front_compare_op,
        set_back_stencil_op: d.set_back_stencil_op,
        back_fail_op: d.back_fail_op,
        back_pass_op: d.back_pass_op,
        back_depth_fail_op: d.back_depth_fail_op,
        back_compare_op: d.back_compare_op,
        set_vertex_input: d.set_vertex_input,
    };
    true
}

// ============================================================================
// 5. VulkanCommandBuffer
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_graphite_vk_exec_command_pool_create_flags(is_protected: bool) -> u32 {
    command_buffer::command_pool_create_flags(is_protected)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_vk_exec_compute_elapsed_nanos(
    start_ts: u64,
    end_ts: u64,
    valid_bits: u32,
    timestamp_period: f32,
) -> u64 {
    command_buffer::compute_elapsed_nanos(start_ts, end_ts, valid_bits, timestamp_period)
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiImageStateUpdateDecision {
    /// 0 = Invalid, 1 = ToSpecialQueue, 2 = Normal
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
    let dec = command_buffer::decide_image_state_update(
        current_layout,
        current_queue,
        requested_layout,
        requested_queue,
    );
    *out = match dec {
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

#[no_mangle]
pub extern "C" fn skia_rs_graphite_vk_exec_classify_fence_status(vk_result: i32) -> u8 {
    command_buffer::classify_fence_status(vk_result) as u8
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiSubmitFailureAction {
    pub wait_queue_idle: bool,
    pub sleep_1ms: bool,
    pub destroy_fence: bool,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_classify_submit_failure(
    vk_result: i32,
    sleep_after_lost_device_wait: bool,
    out: *mut FfiSubmitFailureAction,
) -> bool {
    if out.is_null() {
        return false;
    }
    let act = command_buffer::classify_submit_failure(vk_result, sleep_after_lost_device_wait);
    *out = FfiSubmitFailureAction {
        wait_queue_idle: act.wait_queue_idle,
        sleep_1ms: act.sleep_1ms,
        destroy_fence: act.destroy_fence,
    };
    true
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_vk_exec_should_retry_fence_wait(vk_result: i32) -> bool {
    command_buffer::should_retry_fence_wait(vk_result)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_vk_exec_should_sleep_after_fence_wait(
    vk_result: i32,
    sleep_after_lost_device_wait: bool,
) -> bool {
    command_buffer::should_sleep_after_fence_wait(vk_result, sleep_after_lost_device_wait)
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
pub struct FfiIRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_exec_compute_render_area(
    src: FfiIRect,
    granularity_width: u32,
    granularity_height: u32,
    max_width: i32,
    max_height: i32,
    out: *mut FfiIRect,
) -> bool {
    if out.is_null() {
        return false;
    }
    let r = command_buffer::compute_render_area(
        IRect {
            left: src.left,
            top: src.top,
            right: src.right,
            bottom: src.bottom,
        },
        granularity_width,
        granularity_height,
        max_width,
        max_height,
    );
    *out = FfiIRect {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    };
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
pub extern "C" fn skia_rs_graphite_vk_exec_compute_buffer_row_length(
    buffer_row_bytes: usize,
    bytes_per_block: usize,
    one_block_width: i32,
) -> u32 {
    command_buffer::compute_buffer_row_length(buffer_row_bytes, bytes_per_block, one_block_width)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_vk_exec_validate_push_constants(offset: u32, size: u32) -> bool {
    command_buffer::validate_push_constants(offset, size)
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
// 6. VulkanResourceProvider
// ============================================================================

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

// ============================================================================
// 7. VulkanQueueManager
// ============================================================================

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

// ============================================================================
// 8. VulkanPrecompileShader (`src/gpu/graphite/vk/precompile/VulkanPrecompileShader.cpp`)
// ============================================================================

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
