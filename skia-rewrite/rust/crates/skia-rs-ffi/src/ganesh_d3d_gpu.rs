//! C++/Rust FFI bindings for `skia-rs-ganesh-d3d-gpu` (`P6B.6`: 11 Ganesh Direct3D 12
//! GPU execution files: GrD3DGpu, GrD3DCommandList, GrD3DCommandSignature,
//! GrD3DDirectContext, GrD3DOpsRenderPass, GrD3DPipelineState, GrD3DPipelineStateBuilder,
//! GrD3DPipelineStateDataManager, GrD3DRenderTarget, GrD3DResourceProvider, GrD3DSemaphore).

use std::ffi::c_char;
use std::ptr;
use std::slice;

use skia_rs_ganesh_d3d_gpu::{
    command_list::{self, CommandListState, PendingResourceBarrier},
    command_signature::{self, CommandSignaturePlan},
    d3d_constants::{
        BlendCoeff, BlendEquation, CommandListSubmitResult, GrLoadOp, GrSurfaceOrigin,
        GrVertexAttribType, SamplerFilter, SamplerMipmapMode, SamplerWrapMode, ShaderProgramKind,
    },
    gpu_exec::{
        self, ClearMipFootprintDims, GpuSubmissionTracker, GpuTextureDescPlan, MipmapGenSetupPlan,
        MipmapLevelStep, SemaphoreCreatePlan, SubmitDirectActionPlan, UploadMipStep,
    },
    ops_render_pass::{self, D3dRect, D3dViewport, FRect, IRect, OpsBeginPlan},
    pipeline_builder::{
        self, BlendDescPlan, ConstantDataUploadPlan, DepthStencilDescPlan, GraphicsPsoMetaPlan,
        InputElementSpec, RasterizerDescPlan, RtUniformsUpdate, StencilFaceInput,
        StencilOpDescPlan, VertexAttribInput,
    },
    render_target::{self, WrappedRenderTargetPlan},
    resource_provider::{self, DescriptorTableLruCache, PipelineCacheStats, SamplerDescPlan},
};

// ============================================================================
// Owned UTF-16 buffer helper
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dGpuUtf16Buf {
    pub ptr: *mut u16,
    pub len: usize,
    pub cap: usize,
}

impl GaneshD3dGpuUtf16Buf {
    fn from_vec(mut v: Vec<u16>) -> Self {
        let out = Self {
            ptr: v.as_mut_ptr(),
            len: v.len(),
            cap: v.capacity(),
        };
        std::mem::forget(v);
        out
    }

    fn empty() -> Self {
        Self {
            ptr: ptr::null_mut(),
            len: 0,
            cap: 0,
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_d3d_gpu_free_utf16(buf: GaneshD3dGpuUtf16Buf) {
    if !buf.ptr.is_null() && buf.cap > 0 {
        drop(Vec::from_raw_parts(buf.ptr, buf.len, buf.cap));
    }
}

// ============================================================================
// 1. GrD3DCommandSignature (`GrD3DCommandSignature.cpp`)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dGpuCommandSignaturePlan {
    pub argument_type: u32,
    pub vertex_buffer_slot: u32,
    pub byte_stride: u32,
    pub num_argument_descs: u32,
    pub node_mask: u32,
}

impl From<CommandSignaturePlan> for GaneshD3dGpuCommandSignaturePlan {
    fn from(p: CommandSignaturePlan) -> Self {
        Self {
            argument_type: p.argument_type,
            vertex_buffer_slot: p.vertex_buffer_slot,
            byte_stride: p.byte_stride,
            num_argument_descs: p.num_argument_descs,
            node_mask: p.node_mask,
        }
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_gpu_plan_command_signature(
    for_indexed: bool,
    slot: u32,
) -> GaneshD3dGpuCommandSignaturePlan {
    command_signature::plan_command_signature(for_indexed, slot).into()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_gpu_command_signature_is_compatible(
    stored_indexed: bool,
    stored_slot: u32,
    req_indexed: bool,
    req_slot: u32,
) -> bool {
    command_signature::command_signature_is_compatible(
        stored_indexed,
        stored_slot,
        req_indexed,
        req_slot,
    )
}

// ============================================================================
// 2. GrD3DCommandList (`GrD3DCommandList.cpp`)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dGpuPendingBarrier {
    pub barrier_type: u32,
    pub flags: u32,
    pub resource_ptr: usize,
    pub resource_after_ptr: usize,
    pub subresource: u32,
    pub state_before: u32,
    pub state_after: u32,
}

impl From<PendingResourceBarrier> for GaneshD3dGpuPendingBarrier {
    fn from(b: PendingResourceBarrier) -> Self {
        Self {
            barrier_type: b.barrier_type,
            flags: b.flags,
            resource_ptr: b.resource_ptr,
            resource_after_ptr: b.resource_after_ptr,
            subresource: b.subresource,
            state_before: b.state_before,
            state_after: b.state_after,
        }
    }
}

pub struct GaneshD3dGpuCommandListState {
    inner: CommandListState,
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_gpu_cmdlist_state_create(
    resolve_subregion_supported: bool,
) -> *mut GaneshD3dGpuCommandListState {
    Box::into_raw(Box::new(GaneshD3dGpuCommandListState {
        inner: CommandListState::new(resolve_subregion_supported),
    }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_d3d_gpu_cmdlist_state_destroy(
    state: *mut GaneshD3dGpuCommandListState,
) {
    if !state.is_null() {
        drop(Box::from_raw(state));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_d3d_gpu_cmdlist_push_transition_barrier(
    state: *mut GaneshD3dGpuCommandListState,
    resource_ptr: usize,
    subresource: u32,
    state_before: u32,
    state_after: u32,
) {
    if let Some(s) = state.as_mut() {
        s.inner
            .push_transition_barrier(resource_ptr, subresource, state_before, state_after);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_d3d_gpu_cmdlist_push_uav_barrier(
    state: *mut GaneshD3dGpuCommandListState,
    uav_resource_ptr: usize,
) {
    if let Some(s) = state.as_mut() {
        s.inner.push_uav_barrier(uav_resource_ptr);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_d3d_gpu_cmdlist_push_aliasing_barrier(
    state: *mut GaneshD3dGpuCommandListState,
    before_ptr: usize,
    after_ptr: usize,
) {
    if let Some(s) = state.as_mut() {
        s.inner.push_aliasing_barrier(before_ptr, after_ptr);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_d3d_gpu_cmdlist_barrier_count(
    state: *const GaneshD3dGpuCommandListState,
) -> usize {
    state.as_ref().map_or(0, |s| s.inner.pending_barriers().len())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_d3d_gpu_cmdlist_drain_barriers(
    state: *mut GaneshD3dGpuCommandListState,
    out_barriers: *mut GaneshD3dGpuPendingBarrier,
    max_count: usize,
) -> usize {
    let Some(s) = state.as_mut() else {
        return 0;
    };
    let n = s.inner.pending_barriers().len().min(max_count);
    if !out_barriers.is_null() && n > 0 {
        let dst = slice::from_raw_parts_mut(out_barriers, n);
        for (i, b) in s.inner.pending_barriers().iter().take(n).enumerate() {
            dst[i] = (*b).into();
        }
    }
    s.inner.clear_barriers();
    n
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_d3d_gpu_cmdlist_reset(
    state: *mut GaneshD3dGpuCommandListState,
) {
    if let Some(s) = state.as_mut() {
        s.inner.reset();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_d3d_gpu_cmdlist_try_bind_pipeline(
    state: *mut GaneshD3dGpuCommandListState,
    pipeline_ptr: usize,
) -> bool {
    state
        .as_mut()
        .map_or(false, |s| s.inner.try_bind_pipeline(pipeline_ptr))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_d3d_gpu_cmdlist_try_bind_graphics_root_sig(
    state: *mut GaneshD3dGpuCommandListState,
    root_sig_ptr: usize,
) -> bool {
    state
        .as_mut()
        .map_or(false, |s| s.inner.try_bind_graphics_root_signature(root_sig_ptr))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_d3d_gpu_cmdlist_try_bind_compute_root_sig(
    state: *mut GaneshD3dGpuCommandListState,
    root_sig_ptr: usize,
) -> bool {
    state
        .as_mut()
        .map_or(false, |s| s.inner.try_bind_compute_root_signature(root_sig_ptr))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_d3d_gpu_cmdlist_try_bind_vertex_buffers(
    state: *mut GaneshD3dGpuCommandListState,
    vb_ptr: usize,
    vb_stride: usize,
    ib_ptr: usize,
    ib_stride: usize,
) -> bool {
    state.as_mut().map_or(false, |s| {
        s.inner
            .try_bind_vertex_buffers(vb_ptr, vb_stride, ib_ptr, ib_stride)
    })
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_d3d_gpu_cmdlist_try_bind_index_buffer(
    state: *mut GaneshD3dGpuCommandListState,
    index_buf_ptr: usize,
) -> bool {
    state
        .as_mut()
        .map_or(false, |s| s.inner.try_bind_index_buffer(index_buf_ptr))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_d3d_gpu_cmdlist_try_bind_graphics_cbv(
    state: *mut GaneshD3dGpuCommandListState,
    root_param_index: u32,
    gpu_addr: u64,
) -> bool {
    state
        .as_mut()
        .map_or(false, |s| s.inner.try_bind_graphics_cbv(root_param_index, gpu_addr))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_d3d_gpu_cmdlist_try_bind_compute_cbv(
    state: *mut GaneshD3dGpuCommandListState,
    root_param_index: u32,
    gpu_addr: u64,
) -> bool {
    state
        .as_mut()
        .map_or(false, |s| s.inner.try_bind_compute_cbv(root_param_index, gpu_addr))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_d3d_gpu_cmdlist_try_bind_graphics_desc_table(
    state: *mut GaneshD3dGpuCommandListState,
    root_param_index: u32,
    base_gpu_descriptor: u64,
) -> bool {
    state.as_mut().map_or(false, |s| {
        s.inner
            .try_bind_graphics_desc_table(root_param_index, base_gpu_descriptor)
    })
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_d3d_gpu_cmdlist_try_bind_compute_desc_table(
    state: *mut GaneshD3dGpuCommandListState,
    root_param_index: u32,
    base_gpu_descriptor: u64,
) -> bool {
    state.as_mut().map_or(false, |s| {
        s.inner
            .try_bind_compute_desc_table(root_param_index, base_gpu_descriptor)
    })
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_d3d_gpu_cmdlist_try_bind_descriptor_heaps(
    state: *mut GaneshD3dGpuCommandListState,
    srv_heap_ptr: usize,
    sampler_heap_ptr: usize,
) -> bool {
    state.as_mut().map_or(false, |s| {
        s.inner
            .try_bind_descriptor_heaps(srv_heap_ptr, sampler_heap_ptr)
    })
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_gpu_plan_copy_buffer_to_buffer(
    dst_size: u64,
    src_size: u64,
    num_bytes: u64,
) -> i32 {
    command_list::plan_copy_buffer_to_buffer(dst_size, src_size, num_bytes) as i32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_gpu_plan_copy_texture_to_texture(
    subresource_index: u32,
) -> i32 {
    command_list::plan_copy_texture_to_texture(subresource_index) as i32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_gpu_plan_resolve_subresource(
    resolve_subregion_supported: bool,
    query_interface_succeeded: bool,
) -> i32 {
    command_list::plan_resolve_subresource(resolve_subregion_supported, query_interface_succeeded)
        as i32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_gpu_should_release_tracked_resources(
    tracked_resources_len: usize,
    tracked_recycled_len: usize,
) -> bool {
    command_list::should_release_tracked_resources(tracked_resources_len, tracked_recycled_len)
}

// ============================================================================
// 3. GrD3DPipelineStateBuilder / PipelineState / DataManager
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dGpuVertexAttribInput {
    pub cpu_type: i32,
    pub offset: u32,
    pub is_instance: bool,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dGpuInputElementSpec {
    pub semantic_index: u32,
    pub format: u32,
    pub input_slot: u32,
    pub aligned_byte_offset: u32,
    pub input_slot_class: u32,
    pub instance_data_step_rate: u32,
}

impl From<InputElementSpec> for GaneshD3dGpuInputElementSpec {
    fn from(s: InputElementSpec) -> Self {
        Self {
            semantic_index: s.semantic_index,
            format: s.format,
            input_slot: s.input_slot,
            aligned_byte_offset: s.aligned_byte_offset,
            input_slot_class: s.input_slot_class,
            instance_data_step_rate: s.instance_data_step_rate,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dGpuBlendDescPlan {
    pub alpha_to_coverage_enable: bool,
    pub independent_blend_enable: bool,
    pub blend_enable: bool,
    pub src_blend: u32,
    pub dest_blend: u32,
    pub blend_op: u32,
    pub src_blend_alpha: u32,
    pub dest_blend_alpha: u32,
    pub blend_op_alpha: u32,
    pub render_target_write_mask: u8,
}

impl From<BlendDescPlan> for GaneshD3dGpuBlendDescPlan {
    fn from(b: BlendDescPlan) -> Self {
        Self {
            alpha_to_coverage_enable: b.alpha_to_coverage_enable,
            independent_blend_enable: b.independent_blend_enable,
            blend_enable: b.blend_enable,
            src_blend: b.src_blend,
            dest_blend: b.dest_blend,
            blend_op: b.blend_op,
            src_blend_alpha: b.src_blend_alpha,
            dest_blend_alpha: b.dest_blend_alpha,
            blend_op_alpha: b.blend_op_alpha,
            render_target_write_mask: b.render_target_write_mask,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dGpuRasterizerDescPlan {
    pub fill_mode: u32,
    pub cull_mode: u32,
    pub front_counter_clockwise: bool,
    pub depth_bias: i32,
    pub depth_bias_clamp: f32,
    pub slope_scaled_depth_bias: f32,
    pub depth_clip_enable: bool,
    pub multisample_enable: bool,
    pub antialiased_line_enable: bool,
    pub forced_sample_count: u32,
    pub conservative_raster: u32,
}

impl From<RasterizerDescPlan> for GaneshD3dGpuRasterizerDescPlan {
    fn from(r: RasterizerDescPlan) -> Self {
        Self {
            fill_mode: r.fill_mode,
            cull_mode: r.cull_mode,
            front_counter_clockwise: r.front_counter_clockwise,
            depth_bias: r.depth_bias,
            depth_bias_clamp: r.depth_bias_clamp,
            slope_scaled_depth_bias: r.slope_scaled_depth_bias,
            depth_clip_enable: r.depth_clip_enable,
            multisample_enable: r.multisample_enable,
            antialiased_line_enable: r.antialiased_line_enable,
            forced_sample_count: r.forced_sample_count,
            conservative_raster: r.conservative_raster,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dGpuStencilFaceInput {
    pub test_mask: u8,
    pub write_mask: u8,
    pub fail_op: u8,
    pub pass_op: u8,
    pub test: u16,
}

impl From<GaneshD3dGpuStencilFaceInput> for StencilFaceInput {
    fn from(f: GaneshD3dGpuStencilFaceInput) -> Self {
        Self {
            test_mask: f.test_mask,
            write_mask: f.write_mask,
            fail_op: f.fail_op,
            pass_op: f.pass_op,
            test: f.test,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dGpuStencilOpDescPlan {
    pub stencil_fail_op: u32,
    pub stencil_depth_fail_op: u32,
    pub stencil_pass_op: u32,
    pub stencil_func: u32,
}

impl From<StencilOpDescPlan> for GaneshD3dGpuStencilOpDescPlan {
    fn from(s: StencilOpDescPlan) -> Self {
        Self {
            stencil_fail_op: s.stencil_fail_op,
            stencil_depth_fail_op: s.stencil_depth_fail_op,
            stencil_pass_op: s.stencil_pass_op,
            stencil_func: s.stencil_func,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dGpuDepthStencilDescPlan {
    pub depth_enable: bool,
    pub depth_write_mask: u32,
    pub depth_func: u32,
    pub stencil_enable: bool,
    pub stencil_read_mask: u8,
    pub stencil_write_mask: u8,
    pub front_face: GaneshD3dGpuStencilOpDescPlan,
    pub back_face: GaneshD3dGpuStencilOpDescPlan,
}

impl From<DepthStencilDescPlan> for GaneshD3dGpuDepthStencilDescPlan {
    fn from(d: DepthStencilDescPlan) -> Self {
        Self {
            depth_enable: d.depth_enable,
            depth_write_mask: d.depth_write_mask,
            depth_func: d.depth_func,
            stencil_enable: d.stencil_enable,
            stencil_read_mask: d.stencil_read_mask,
            stencil_write_mask: d.stencil_write_mask,
            front_face: d.front_face.into(),
            back_face: d.back_face.into(),
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dGpuGraphicsPsoMetaPlan {
    pub sample_mask: u32,
    pub ib_strip_cut_value: u32,
    pub primitive_topology_type: u32,
    pub num_render_targets: u32,
    pub rtv_format: u32,
    pub dsv_format: u32,
    pub sample_count: u32,
    pub sample_quality: u32,
    pub node_mask: u32,
    pub flags: u32,
}

impl From<GraphicsPsoMetaPlan> for GaneshD3dGpuGraphicsPsoMetaPlan {
    fn from(m: GraphicsPsoMetaPlan) -> Self {
        Self {
            sample_mask: m.sample_mask,
            ib_strip_cut_value: m.ib_strip_cut_value,
            primitive_topology_type: m.primitive_topology_type,
            num_render_targets: m.num_render_targets,
            rtv_format: m.rtv_format,
            dsv_format: m.dsv_format,
            sample_count: m.sample_count,
            sample_quality: m.sample_quality,
            node_mask: m.node_mask,
            flags: m.flags,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dGpuHlslCompilePlan {
    pub target_profile: *const c_char,
    pub entry_point: *const c_char,
    pub compile_flags: u32,
    pub is_valid: bool,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dGpuRtUniformsUpdate {
    pub changed: bool,
    pub rt_adjust: [f32; 4],
    pub rt_flip: [f32; 2],
}

impl From<RtUniformsUpdate> for GaneshD3dGpuRtUniformsUpdate {
    fn from(u: RtUniformsUpdate) -> Self {
        Self {
            changed: u.changed,
            rt_adjust: u.rt_adjust,
            rt_flip: u.rt_flip,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dGpuConstantUploadPlan {
    pub needs_upload: bool,
    pub aligned_size: usize,
    pub cached_address: u64,
}

impl From<ConstantDataUploadPlan> for GaneshD3dGpuConstantUploadPlan {
    fn from(p: ConstantDataUploadPlan) -> Self {
        Self {
            needs_upload: p.needs_upload,
            aligned_size: p.aligned_size,
            cached_address: p.cached_address,
        }
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_gpu_attrib_type_to_dxgi_format(attrib_type: i32) -> u32 {
    GrVertexAttribType::from_i32(attrib_type)
        .map(pipeline_builder::attrib_type_to_dxgi_format)
        .unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_d3d_gpu_build_vertex_input_layout(
    attribs_ptr: *const GaneshD3dGpuVertexAttribInput,
    attrib_count: usize,
    out_elements: *mut GaneshD3dGpuInputElementSpec,
) -> usize {
    if attribs_ptr.is_null() || out_elements.is_null() || attrib_count == 0 {
        return 0;
    }
    let inputs: Vec<VertexAttribInput> = slice::from_raw_parts(attribs_ptr, attrib_count)
        .iter()
        .map(|a| VertexAttribInput {
            cpu_type: a.cpu_type,
            offset: a.offset,
            is_instance: a.is_instance,
        })
        .collect();
    let built = pipeline_builder::build_vertex_input_layout(&inputs);
    let dst = slice::from_raw_parts_mut(out_elements, built.len());
    for (i, elem) in built.iter().enumerate() {
        dst[i] = (*elem).into();
    }
    built.len()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_gpu_build_blend_desc(
    equation: u8,
    src_coeff: u8,
    dst_coeff: u8,
    writes_color: bool,
) -> GaneshD3dGpuBlendDescPlan {
    pipeline_builder::build_blend_desc(
        BlendEquation::from_u8(equation),
        BlendCoeff::from_u8(src_coeff),
        BlendCoeff::from_u8(dst_coeff),
        writes_color,
    )
    .into()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_gpu_build_rasterizer_desc(
    caps_wireframe_mode: bool,
    pipeline_wireframe: bool,
    multisample_enable: bool,
) -> GaneshD3dGpuRasterizerDescPlan {
    pipeline_builder::build_rasterizer_desc(
        caps_wireframe_mode,
        pipeline_wireframe,
        multisample_enable,
    )
    .into()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_gpu_build_depth_stencil_desc(
    stencil_disabled: bool,
    two_sided: bool,
    front_face: GaneshD3dGpuStencilFaceInput,
    back_face: GaneshD3dGpuStencilFaceInput,
) -> GaneshD3dGpuDepthStencilDescPlan {
    pipeline_builder::build_depth_stencil_desc(
        stencil_disabled,
        two_sided,
        front_face.into(),
        back_face.into(),
    )
    .into()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_gpu_plan_graphics_pso_meta(
    primitive_type: u8,
    rt_format: u32,
    dsv_format: u32,
    num_samples: u32,
    sample_quality_pattern: u32,
) -> GaneshD3dGpuGraphicsPsoMetaPlan {
    pipeline_builder::plan_graphics_pso_meta(
        primitive_type,
        rt_format,
        dsv_format,
        num_samples,
        sample_quality_pattern,
    )
    .into()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_gpu_plan_hlsl_compile(
    program_kind: i8,
    is_debug: bool,
) -> GaneshD3dGpuHlslCompilePlan {
    match ShaderProgramKind::from_i8(program_kind) {
        Some(kind) => {
            let p = pipeline_builder::plan_hlsl_compile(kind, is_debug);
            GaneshD3dGpuHlslCompilePlan {
                target_profile: p.target_profile.as_ptr() as *const c_char,
                entry_point: p.entry_point.as_ptr() as *const c_char,
                compile_flags: p.compile_flags,
                is_valid: p.is_valid,
            }
        }
        None => GaneshD3dGpuHlslCompilePlan {
            target_profile: ptr::null(),
            entry_point: ptr::null(),
            compile_flags: 0,
            is_valid: false,
        },
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_gpu_plan_shader_cache_load(shader_type_tag: u32) -> i32 {
    pipeline_builder::plan_shader_cache_load(shader_type_tag) as i32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_gpu_select_shader_cache_store_tag(cache_sksl: bool) -> u32 {
    pipeline_builder::select_shader_cache_store_tag(cache_sksl)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_gpu_secondary_color_qualifier() -> *const c_char {
    pipeline_builder::SECONDARY_COLOR_LAYOUT_QUALIFIER.as_ptr() as *const c_char
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_gpu_compute_rt_uniforms(
    prev_width: i32,
    prev_height: i32,
    prev_origin: i32,
    width: i32,
    height: i32,
    origin: i32,
) -> GaneshD3dGpuRtUniformsUpdate {
    pipeline_builder::compute_rt_uniforms(
        prev_width,
        prev_height,
        prev_origin,
        width,
        height,
        GrSurfaceOrigin::from_i32(origin),
    )
    .into()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_gpu_plan_constant_upload(
    uniforms_dirty: bool,
    uniform_size: u32,
    cached_address: u64,
) -> GaneshD3dGpuConstantUploadPlan {
    pipeline_builder::plan_constant_data_upload(uniforms_dirty, uniform_size, cached_address).into()
}

// ============================================================================
// 4. GrD3DOpsRenderPass (`GrD3DOpsRenderPass.cpp`)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dGpuIRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl From<GaneshD3dGpuIRect> for IRect {
    fn from(r: GaneshD3dGpuIRect) -> Self {
        Self::new(r.left, r.top, r.right, r.bottom)
    }
}

impl From<IRect> for GaneshD3dGpuIRect {
    fn from(r: IRect) -> Self {
        Self {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        }
    }
}

impl From<D3dRect> for GaneshD3dGpuIRect {
    fn from(r: D3dRect) -> Self {
        Self {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dGpuFRect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl From<GaneshD3dGpuFRect> for FRect {
    fn from(r: GaneshD3dGpuFRect) -> Self {
        Self {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dGpuViewport {
    pub top_left_x: f32,
    pub top_left_y: f32,
    pub width: f32,
    pub height: f32,
    pub min_depth: f32,
    pub max_depth: f32,
}

impl From<D3dViewport> for GaneshD3dGpuViewport {
    fn from(v: D3dViewport) -> Self {
        Self {
            top_left_x: v.top_left_x,
            top_left_y: v.top_left_y,
            width: v.width,
            height: v.height,
            min_depth: v.min_depth,
            max_depth: v.max_depth,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dGpuOpsBeginPlan {
    pub use_msaa_resource: bool,
    pub clear_color_rtv: bool,
    pub clear_color: [f32; 4],
    pub transition_stencil_depth_write: bool,
    pub clear_stencil_dsv: bool,
}

impl From<OpsBeginPlan> for GaneshD3dGpuOpsBeginPlan {
    fn from(p: OpsBeginPlan) -> Self {
        Self {
            use_msaa_resource: p.use_msaa_resource,
            clear_color_rtv: p.clear_color_rtv,
            clear_color: p.clear_color,
            transition_stencil_depth_write: p.transition_stencil_depth_write,
            clear_stencil_dsv: p.clear_stencil_dsv,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dGpuBlendFactor {
    pub rgba: [f32; 4],
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dGpuStencilRefPlan {
    pub should_set: bool,
    pub stencil_ref: u32,
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_gpu_ops_plan_begin(
    rt_num_samples: i32,
    has_stencil_attachment: bool,
    color_load_op: i32,
    clear_r: f32,
    clear_g: f32,
    clear_b: f32,
    clear_a: f32,
    stencil_load_op: i32,
) -> GaneshD3dGpuOpsBeginPlan {
    ops_render_pass::plan_ops_render_pass_begin(
        rt_num_samples,
        has_stencil_attachment,
        GrLoadOp::from_i32(color_load_op),
        [clear_r, clear_g, clear_b, clear_a],
        GrLoadOp::from_i32(stencil_load_op),
    )
    .into()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_gpu_ops_primitive_topology(primitive_type: u8) -> u32 {
    ops_render_pass::raw_primitive_type_to_d3d_topology(primitive_type)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_gpu_ops_compute_blend_factor(
    src_coeff: u8,
    dst_coeff: u8,
    const_r: f32,
    const_g: f32,
    const_b: f32,
    const_a: f32,
    write_swizzle_key: u16,
) -> GaneshD3dGpuBlendFactor {
    GaneshD3dGpuBlendFactor {
        rgba: ops_render_pass::compute_blend_factor(
            BlendCoeff::from_u8(src_coeff),
            BlendCoeff::from_u8(dst_coeff),
            [const_r, const_g, const_b, const_a],
            write_swizzle_key,
        ),
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_gpu_ops_compute_stencil_ref(
    stencil_disabled: bool,
    two_sided: bool,
    single_sided_ref: u32,
    ccw_face_ref: u32,
) -> GaneshD3dGpuStencilRefPlan {
    match ops_render_pass::compute_stencil_ref(
        stencil_disabled,
        two_sided,
        single_sided_ref,
        ccw_face_ref,
    ) {
        Some(v) => GaneshD3dGpuStencilRefPlan {
            should_set: true,
            stencil_ref: v,
        },
        None => GaneshD3dGpuStencilRefPlan {
            should_set: false,
            stencil_ref: 0,
        },
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_gpu_ops_compute_scissor_rect(
    rt_height: i32,
    origin: i32,
    scissor: GaneshD3dGpuIRect,
) -> GaneshD3dGpuIRect {
    ops_render_pass::compute_d3d_scissor_rect(
        rt_height,
        GrSurfaceOrigin::from_i32(origin),
        scissor.into(),
    )
    .into()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_gpu_ops_compute_combined_scissor_rect(
    rt_height: i32,
    origin: i32,
    pipeline_bounds: GaneshD3dGpuIRect,
    scissor: GaneshD3dGpuIRect,
) -> GaneshD3dGpuIRect {
    ops_render_pass::compute_combined_scissor_rect(
        rt_height,
        GrSurfaceOrigin::from_i32(origin),
        pipeline_bounds.into(),
        scissor.into(),
    )
    .into()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_gpu_ops_compute_viewport(
    rt_width: i32,
    rt_height: i32,
) -> GaneshD3dGpuViewport {
    ops_render_pass::compute_d3d_viewport(rt_width, rt_height).into()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_gpu_ops_compute_clear_rect(
    scissor_enabled: bool,
    scissor_rect: GaneshD3dGpuIRect,
    surface_width: i32,
    surface_height: i32,
    origin: i32,
) -> GaneshD3dGpuIRect {
    ops_render_pass::compute_d3d_clear_rect(
        scissor_enabled,
        scissor_rect.into(),
        surface_width,
        surface_height,
        GrSurfaceOrigin::from_i32(origin),
    )
    .into()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_gpu_ops_compute_stencil_clip_clear_value(
    stencil_bit_count: i32,
    inside_stencil_mask: bool,
) -> u8 {
    ops_render_pass::compute_stencil_clip_clear_value(stencil_bit_count, inside_stencil_mask)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_gpu_ops_compute_pipeline_bounds(
    pass_bounds: GaneshD3dGpuIRect,
    draw_bounds: GaneshD3dGpuFRect,
    dst_read_bounds: GaneshD3dGpuIRect,
) -> GaneshD3dGpuIRect {
    ops_render_pass::compute_pipeline_bounds(
        pass_bounds.into(),
        draw_bounds.into(),
        dst_read_bounds.into(),
    )
    .into()
}

// ============================================================================
// 5. GrD3DRenderTarget (`GrD3DRenderTarget.cpp`)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dGpuWrappedRtPlan {
    pub is_valid: bool,
    pub needs_msaa_surface: bool,
    pub msaa_clear_color: [f32; 4],
}

impl From<WrappedRenderTargetPlan> for GaneshD3dGpuWrappedRtPlan {
    fn from(p: WrappedRenderTargetPlan) -> Self {
        Self {
            is_valid: p.is_valid,
            needs_msaa_surface: p.needs_msaa_surface,
            msaa_clear_color: p.msaa_clear_color,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dGpuRtKeyWords {
    pub words: [u32; 4],
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dGpuRtLabelsUtf16 {
    pub primary_or_msaa: GaneshD3dGpuUtf16Buf,
    pub resolve: GaneshD3dGpuUtf16Buf,
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_gpu_plan_wrapped_rt(
    sample_cnt: i32,
    wrapped_texture_sample_cnt: i32,
) -> GaneshD3dGpuWrappedRtPlan {
    render_target::plan_wrapped_render_target(sample_cnt, wrapped_texture_sample_cnt).into()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_gpu_rt_gen_key(
    dxgi_format: u32,
    num_samples: u32,
    stencil_dxgi_format: u32,
    sample_quality_pattern: u32,
) -> GaneshD3dGpuRtKeyWords {
    GaneshD3dGpuRtKeyWords {
        words: render_target::gen_render_target_key(
            dxgi_format,
            num_samples,
            stencil_dxgi_format,
            sample_quality_pattern,
        ),
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_d3d_gpu_rt_format_labels_utf16(
    label_utf8_ptr: *const u8,
    label_utf8_len: usize,
    has_msaa: bool,
) -> GaneshD3dGpuRtLabelsUtf16 {
    if label_utf8_ptr.is_null() || label_utf8_len == 0 {
        return GaneshD3dGpuRtLabelsUtf16 {
            primary_or_msaa: GaneshD3dGpuUtf16Buf::empty(),
            resolve: GaneshD3dGpuUtf16Buf::empty(),
        };
    }
    let bytes = slice::from_raw_parts(label_utf8_ptr, label_utf8_len);
    let (a, b) = render_target::format_render_target_labels_utf16(bytes, has_msaa);
    GaneshD3dGpuRtLabelsUtf16 {
        primary_or_msaa: GaneshD3dGpuUtf16Buf::from_vec(a),
        resolve: GaneshD3dGpuUtf16Buf::from_vec(b),
    }
}

// ============================================================================
// 6. GrD3DResourceProvider (`GrD3DResourceProvider.cpp`)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dGpuSamplerDescPlan {
    pub filter: u32,
    pub max_lod: f32,
    pub max_anisotropy: u32,
    pub address_mode_u: u32,
    pub address_mode_v: u32,
}

impl From<SamplerDescPlan> for GaneshD3dGpuSamplerDescPlan {
    fn from(p: SamplerDescPlan) -> Self {
        Self {
            filter: p.filter,
            max_lod: p.max_lod,
            max_anisotropy: p.max_anisotropy,
            address_mode_u: p.address_mode_u,
            address_mode_v: p.address_mode_v,
        }
    }
}

pub struct GaneshD3dGpuDescTableLru {
    inner: DescriptorTableLruCache,
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_gpu_desc_table_lru_create(
    capacity: usize,
) -> *mut GaneshD3dGpuDescTableLru {
    Box::into_raw(Box::new(GaneshD3dGpuDescTableLru {
        inner: DescriptorTableLruCache::new(capacity),
    }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_d3d_gpu_desc_table_lru_destroy(
    lru: *mut GaneshD3dGpuDescTableLru,
) {
    if !lru.is_null() {
        drop(Box::from_raw(lru));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_d3d_gpu_desc_table_lru_find(
    lru: *mut GaneshD3dGpuDescTableLru,
    handles_ptr: *const usize,
    handles_len: usize,
    out_token: *mut u64,
) -> bool {
    let Some(cache) = lru.as_mut() else {
        return false;
    };
    let slice = if handles_ptr.is_null() || handles_len == 0 {
        &[]
    } else {
        slice::from_raw_parts(handles_ptr, handles_len)
    };
    match cache.inner.find(slice) {
        Some(tok) => {
            if !out_token.is_null() {
                *out_token = tok;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_d3d_gpu_desc_table_lru_insert(
    lru: *mut GaneshD3dGpuDescTableLru,
    handles_ptr: *const usize,
    handles_len: usize,
    token: u64,
    out_evicted_token: *mut u64,
) -> bool {
    let Some(cache) = lru.as_mut() else {
        return false;
    };
    let vec = if handles_ptr.is_null() || handles_len == 0 {
        Vec::new()
    } else {
        slice::from_raw_parts(handles_ptr, handles_len).to_vec()
    };
    match cache.inner.insert(vec, token) {
        Some(evicted) => {
            if !out_evicted_token.is_null() {
                *out_evicted_token = evicted;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_d3d_gpu_desc_table_lru_release(
    lru: *mut GaneshD3dGpuDescTableLru,
) {
    if let Some(cache) = lru.as_mut() {
        let _ = cache.inner.release();
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_gpu_plan_sampler_desc(
    wrap_x: u8,
    wrap_y: u8,
    filter: i32,
    mipmap_mode: i32,
    is_aniso: bool,
    max_aniso: u32,
) -> GaneshD3dGpuSamplerDescPlan {
    resource_provider::plan_sampler_desc(
        SamplerWrapMode::from_u8(wrap_x),
        SamplerWrapMode::from_u8(wrap_y),
        SamplerFilter::from_i32(filter),
        SamplerMipmapMode::from_i32(mipmap_mode),
        is_aniso,
        max_aniso,
    )
    .into()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_gpu_plan_constant_upload_size(size: usize) -> usize {
    resource_provider::plan_constant_upload_size(size)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_gpu_compute_constant_gpu_address(
    base_gpu_addr: u64,
    slice_offset: usize,
) -> u64 {
    resource_provider::compute_constant_gpu_address(base_gpu_addr, slice_offset)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_gpu_mipmap_compute_shader_hlsl() -> *const c_char {
    resource_provider::MIPMAP_COMPUTE_SHADER_HLSL.as_ptr() as *const c_char
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_gpu_pipeline_cache_miss_percent(
    total_requests: u64,
    cache_misses: u64,
) -> f32 {
    let stats = PipelineCacheStats {
        total_requests,
        cache_misses,
    };
    stats.miss_percent()
}

// ============================================================================
// 7. GrD3DGpu & GrD3DSemaphore (`GrD3DGpu.cpp`, `GrD3DSemaphore.cpp`)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dGpuSemaphorePlan {
    pub initial_fence_value: u64,
    pub fence_flags: u32,
    pub signal_value: u64,
}

impl From<SemaphoreCreatePlan> for GaneshD3dGpuSemaphorePlan {
    fn from(p: SemaphoreCreatePlan) -> Self {
        Self {
            initial_fence_value: p.initial_fence_value,
            fence_flags: p.fence_flags,
            signal_value: p.signal_value,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dGpuSubmitActionPlan {
    pub return_value: bool,
    pub mark_pipeline_uniforms_dirty: bool,
    pub signal_fence: bool,
    pub new_fence_value: u64,
    pub enqueue_outstanding: bool,
    pub wait_for_queue: bool,
    pub replace_current_command_list: bool,
    pub check_finished_command_lists: bool,
}

impl From<SubmitDirectActionPlan> for GaneshD3dGpuSubmitActionPlan {
    fn from(p: SubmitDirectActionPlan) -> Self {
        Self {
            return_value: p.return_value,
            mark_pipeline_uniforms_dirty: p.mark_pipeline_uniforms_dirty,
            signal_fence: p.signal_fence,
            new_fence_value: p.new_fence_value,
            enqueue_outstanding: p.enqueue_outstanding,
            wait_for_queue: p.wait_for_queue,
            replace_current_command_list: p.replace_current_command_list,
            check_finished_command_lists: p.check_finished_command_lists,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dGpuTextureDescPlan {
    pub is_valid: bool,
    pub dimension: u32,
    pub alignment: u64,
    pub width: u64,
    pub height: u32,
    pub depth_or_array_size: u16,
    pub mip_levels: u16,
    pub format: u32,
    pub sample_count: u32,
    pub sample_quality: u32,
    pub layout: u32,
    pub flags: u32,
    pub initial_state: u32,
    pub has_clear_value: bool,
    pub clear_color: [f32; 4],
}

impl From<GpuTextureDescPlan> for GaneshD3dGpuTextureDescPlan {
    fn from(p: GpuTextureDescPlan) -> Self {
        Self {
            is_valid: p.is_valid,
            dimension: p.dimension,
            alignment: p.alignment,
            width: p.width,
            height: p.height,
            depth_or_array_size: p.depth_or_array_size,
            mip_levels: p.mip_levels,
            format: p.format,
            sample_count: p.sample_count,
            sample_quality: p.sample_quality,
            layout: p.layout,
            flags: p.flags,
            initial_state: p.initial_state,
            has_clear_value: p.has_clear_value,
            clear_color: p.clear_color,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dGpuMipmapGenSetupPlan {
    pub strategy: i32,
    pub uav_format: u32,
    pub uav_flags: u32,
    pub uav_layout: u32,
}

impl From<MipmapGenSetupPlan> for GaneshD3dGpuMipmapGenSetupPlan {
    fn from(p: MipmapGenSetupPlan) -> Self {
        Self {
            strategy: p.strategy as i32,
            uav_format: p.uav_format,
            uav_flags: p.uav_flags,
            uav_layout: p.uav_layout,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dGpuMipmapLevelStep {
    pub src_mip: u32,
    pub dst_mip: u32,
    pub width: u32,
    pub height: u32,
    pub inverse_width: f32,
    pub inverse_height: f32,
    pub sample_mode: u32,
    pub dispatch_x: u32,
    pub dispatch_y: u32,
}

impl From<MipmapLevelStep> for GaneshD3dGpuMipmapLevelStep {
    fn from(s: MipmapLevelStep) -> Self {
        Self {
            src_mip: s.src_mip,
            dst_mip: s.dst_mip,
            width: s.width,
            height: s.height,
            inverse_width: s.inverse_width,
            inverse_height: s.inverse_height,
            sample_mode: s.sample_mode,
            dispatch_x: s.dispatch_x,
            dispatch_y: s.dispatch_y,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dGpuClearMipDims {
    pub width: u32,
    pub height: u32,
    pub depth: u32,
}

impl From<ClearMipFootprintDims> for GaneshD3dGpuClearMipDims {
    fn from(d: ClearMipFootprintDims) -> Self {
        Self {
            width: d.width,
            height: d.height,
            depth: d.depth,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dGpuUploadMipStep {
    pub width: u32,
    pub height: u32,
    pub trim_row_bytes: usize,
}

impl From<UploadMipStep> for GaneshD3dGpuUploadMipStep {
    fn from(s: UploadMipStep) -> Self {
        Self {
            width: s.width,
            height: s.height,
            trim_row_bytes: s.trim_row_bytes,
        }
    }
}

pub struct GaneshD3dGpuSubmissionTracker {
    inner: GpuSubmissionTracker,
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_gpu_submission_tracker_create(
) -> *mut GaneshD3dGpuSubmissionTracker {
    Box::into_raw(Box::new(GaneshD3dGpuSubmissionTracker {
        inner: GpuSubmissionTracker::new(),
    }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_d3d_gpu_submission_tracker_destroy(
    tracker: *mut GaneshD3dGpuSubmissionTracker,
) {
    if !tracker.is_null() {
        drop(Box::from_raw(tracker));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_d3d_gpu_submission_on_submitted(
    tracker: *mut GaneshD3dGpuSubmissionTracker,
    submit_result: i32,
    force_sync: bool,
    command_list_id: u64,
) -> GaneshD3dGpuSubmitActionPlan {
    let Some(t) = tracker.as_mut() else {
        return GaneshD3dGpuSubmitActionPlan {
            return_value: false,
            mark_pipeline_uniforms_dirty: false,
            signal_fence: false,
            new_fence_value: 0,
            enqueue_outstanding: false,
            wait_for_queue: false,
            replace_current_command_list: false,
            check_finished_command_lists: false,
        };
    };
    t.inner
        .on_command_list_submitted(
            CommandListSubmitResult::from_i32(submit_result),
            force_sync,
            command_list_id,
        )
        .into()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_d3d_gpu_submission_needs_wait(
    tracker: *const GaneshD3dGpuSubmissionTracker,
    completed_fence_value: u64,
) -> bool {
    tracker
        .as_ref()
        .map_or(false, |t| t.inner.needs_wait_for_queue(completed_fence_value))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_d3d_gpu_submission_current_fence(
    tracker: *const GaneshD3dGpuSubmissionTracker,
) -> u64 {
    tracker.as_ref().map_or(0, |t| t.inner.current_fence_value())
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_gpu_plan_semaphore_create() -> GaneshD3dGpuSemaphorePlan {
    gpu_exec::plan_semaphore_create().into()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_gpu_compute_mipmap_level_count(
    width: i32,
    height: i32,
    mipmapped: bool,
) -> u32 {
    gpu_exec::compute_mipmap_level_count(width, height, mipmapped)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_gpu_plan_create_d3d_texture(
    width: i32,
    height: i32,
    dxgi_format: u32,
    renderable: bool,
    mip_level_count: i32,
) -> GaneshD3dGpuTextureDescPlan {
    gpu_exec::plan_create_d3d_texture(width, height, dxgi_format, renderable, mip_level_count).into()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_gpu_plan_backend_surface_texture(
    dxgi_format: u32,
    width: i32,
    height: i32,
    texturable: bool,
    renderable: bool,
    mipmapped: bool,
    sample_cnt: i32,
    is_protected: bool,
    protected_context: bool,
    is_format_texturable: bool,
    is_format_renderable_1x: bool,
) -> GaneshD3dGpuTextureDescPlan {
    gpu_exec::plan_backend_surface_texture(
        dxgi_format,
        width,
        height,
        texturable,
        renderable,
        mipmapped,
        sample_cnt,
        is_protected,
        protected_context,
        is_format_texturable,
        is_format_renderable_1x,
    )
    .into()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_gpu_compute_new_texture_mipmap_status(
    mip_level_count: i32,
    is_compressed_with_data: bool,
) -> i32 {
    gpu_exec::compute_new_texture_mipmap_status(mip_level_count, is_compressed_with_data) as i32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_gpu_validate_wrap_backend_texture(
    has_resource: bool,
    is_format_texturable: bool,
    sample_count: u32,
    is_protected: bool,
) -> bool {
    gpu_exec::validate_wrap_backend_texture(
        has_resource,
        is_format_texturable,
        sample_count,
        is_protected,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_gpu_validate_wrap_renderable_backend_texture(
    has_resource: bool,
    is_format_texturable: bool,
    texture_sample_count: u32,
    is_format_renderable: bool,
    is_protected: bool,
) -> bool {
    gpu_exec::validate_wrap_renderable_backend_texture(
        has_resource,
        is_format_texturable,
        texture_sample_count,
        is_format_renderable,
        is_protected,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_gpu_validate_wrap_backend_rt(
    has_resource: bool,
    is_format_renderable: bool,
    is_protected: bool,
) -> bool {
    gpu_exec::validate_wrap_backend_render_target(has_resource, is_format_renderable, is_protected)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_gpu_plan_copy_surface(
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
) -> i32 {
    gpu_exec::plan_copy_surface(
        dst_w,
        dst_h,
        src_w,
        src_h,
        src_protected,
        dst_protected,
        dst_format,
        dst_sample_cnt,
        src_format,
        src_sample_cnt,
    ) as i32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_gpu_is_transfer_offset_aligned(offset: usize) -> bool {
    gpu_exec::is_transfer_offset_aligned(offset)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_gpu_is_testing_only_backend_texture(
    has_resource: bool,
    resource_flags: u32,
) -> bool {
    gpu_exec::is_testing_only_backend_texture(has_resource, resource_flags)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_gpu_plan_mipmap_gen_setup(
    original_format: u32,
    original_flags: u32,
    original_layout: u32,
    is_format_texturable: bool,
    mipmap_support: bool,
    is_format_uav: bool,
    standard_swizzle_supported: bool,
) -> GaneshD3dGpuMipmapGenSetupPlan {
    gpu_exec::plan_mipmap_gen_setup(
        original_format,
        original_flags,
        original_layout,
        is_format_texturable,
        mipmap_support,
        is_format_uav,
        standard_swizzle_supported,
    )
    .into()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_d3d_gpu_plan_mipmap_level_steps(
    base_width: i32,
    base_height: i32,
    level_count: u32,
    out_steps: *mut GaneshD3dGpuMipmapLevelStep,
    max_steps: usize,
) -> usize {
    let steps = gpu_exec::plan_mipmap_level_steps(base_width, base_height, level_count);
    let n = steps.len().min(max_steps);
    if !out_steps.is_null() && n > 0 {
        let dst = slice::from_raw_parts_mut(out_steps, n);
        for (i, s) in steps.iter().take(n).enumerate() {
            dst[i] = (*s).into();
        }
    }
    n
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_d3d_gpu_compute_clear_mip_dims(
    base_width: u32,
    base_height: u32,
    mip_level_count: u32,
    out_dims: *mut GaneshD3dGpuClearMipDims,
    max_dims: usize,
) -> usize {
    let dims = gpu_exec::compute_clear_mip_dims(base_width, base_height, mip_level_count);
    let n = dims.len().min(max_dims);
    if !out_dims.is_null() && n > 0 {
        let dst = slice::from_raw_parts_mut(out_dims, n);
        for (i, d) in dims.iter().take(n).enumerate() {
            dst[i] = (*d).into();
        }
    }
    n
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_d3d_gpu_plan_upload_mip_steps(
    rect_width: i32,
    rect_height: i32,
    bpp: usize,
    mip_level_count: i32,
    out_steps: *mut GaneshD3dGpuUploadMipStep,
    max_steps: usize,
) -> usize {
    let steps = gpu_exec::plan_upload_mip_steps(rect_width, rect_height, bpp, mip_level_count);
    let n = steps.len().min(max_steps);
    if !out_steps.is_null() && n > 0 {
        let dst = slice::from_raw_parts_mut(out_steps, n);
        for (i, s) in steps.iter().take(n).enumerate() {
            dst[i] = (*s).into();
        }
    }
    n
}
