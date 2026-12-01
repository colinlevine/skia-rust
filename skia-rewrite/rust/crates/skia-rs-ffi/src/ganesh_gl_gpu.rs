//! C++/Rust FFI exports for Phase 4A Module P4.17 (`skia-rs-ganesh-gl-gpu`).
//!
//! Thin `extern "C"` wrappers delegating all Ganesh OpenGL/EGL resource, VAO, finish-callback,
//! program, uniform, shader-builder, ops-render-pass, and GL GPU state-cache/planning logic to
//! the `#![forbid(unsafe_code)]` crate `skia_rs_ganesh_gl_gpu`.

use core::ffi::{c_char, CStr};
use core::ptr;
use core::slice;

use skia_rs_ganesh_gl_gpu::builders;
use skia_rs_ganesh_gl_gpu::gl_constants::{
    self, AccessPattern, BufferMapType, FenceType, GlFormat, GlStandard, GlVendor, GpuBufferType,
    IRect, InvalidateBufferType, InvalidateFbType, LoadOp, MapBufferType, MsFboType, MultiDrawType,
    NativeRect,
    PrimitiveType, RegenerateMipmapType, ResolveDirection, SamplerFilter, SamplerMipmapMode,
    SamplerWrapMode, StencilOp, StoreOp, SurfaceOrigin, TextureType, TimerQueryType,
    TransferBufferType, TriState,
};
use skia_rs_ganesh_gl_gpu::gpu_state::{
    self, BeginCommandBufferPlan, BindTextureParamsPlan, BlendFlushPlan, CachedBlendState,
    ClearColorPlan, ClearStencilClipPlan, CopyAsDrawXforms, CopySurfacePlan,
    DeleteFboWorkaroundPlan, EndCommandBufferPlan, ManualMipmapPostLevels, NativeRectUpdatePlan,
    NonsamplerStateData, PrepareToDrawPlan, ResetContextPlan, ResolveFboPlan,
    SamplerOverriddenStateData, SubmitToGpuPlan, TriStateTogglePlan, UploadRowLengthPlan,
};
use skia_rs_ganesh_gl_gpu::ops_render_pass::{
    self, BindBuffersPlan, DrawIndexedIndirectCommand, DrawIndexedPlan, DrawIndirectCommand,
    DrawInstancedFlags, RebaseVertexPlan,
};
use skia_rs_ganesh_gl_gpu::programs::{self, RtStateUpdatePlan};
use skia_rs_ganesh_gl_gpu::resources::{
    self, BufferMapPlan, FinishCallbackCleanupPlan, RtBindPlan, RtReleasePlan, RtResolveBindPlan,
};
use skia_rs_ganesh_gl_gpu::vertex_array::{
    self, AttribSetPlan, CachedAttribSlot, EnableVertexArraysPlan,
};
use skia_rs_gpu_shared::blend::{BlendCoeff, BlendEquation};

// ============================================================================
// 1. Resources (`GrGLAttachment`, `GrGLBuffer`, `GrGLTexture`, `GrGLRenderTarget`,
//    `GrGLTextureRenderTarget`, `GrGLSemaphore`, `GrGLFinishCallbacks`)
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_msaa_rb_storage(ms_fbo_type: u32) -> u32 {
    resources::plan_msaa_renderbuffer_storage(MsFboType::from_u32(ms_fbo_type)) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_stencil_rb_storage(
    sample_cnt: i32,
    ms_fbo_type: u32,
) -> u32 {
    resources::plan_stencil_renderbuffer_storage(sample_cnt, MsFboType::from_u32(ms_fbo_type))
        as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_can_create_buffer(
    transfer_buffer_type: u32,
    intended_type: u32,
) -> bool {
    let Some(bt) = GpuBufferType::from_u32(intended_type) else {
        return false;
    };
    resources::can_create_gl_buffer(TransferBufferType::from_u32(transfer_buffer_type), bt)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_buffer_usage_enum(
    buffer_type: u32,
    access_pattern: u32,
    transfer_buffer_type: u32,
) -> u32 {
    let bt = GpuBufferType::from_u32(buffer_type).unwrap_or(GpuBufferType::Vertex);
    let ap = AccessPattern::from_u32(access_pattern).unwrap_or(AccessPattern::Dynamic);
    resources::buffer_usage_enum(bt, ap, TransferBufferType::from_u32(transfer_buffer_type))
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_buffer_target_enum(
    buffer_type: u32,
    transfer_buffer_type: u32,
) -> u32 {
    let bt = GpuBufferType::from_u32(buffer_type).unwrap_or(GpuBufferType::Vertex);
    resources::buffer_target_enum(bt, TransferBufferType::from_u32(transfer_buffer_type))
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_buffer_map(
    map_buffer_type: u32,
    invalidate_buffer_type: u32,
    map_type: u32,
) -> BufferMapPlan {
    resources::plan_buffer_map(
        MapBufferType::from_u32(map_buffer_type),
        InvalidateBufferType::from_u32(invalidate_buffer_type),
        BufferMapType::from_u32(map_type),
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_buffer_unmap(map_buffer_type: u32) -> u32 {
    resources::plan_buffer_unmap(MapBufferType::from_u32(map_buffer_type)) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_buffer_update_invalidate(
    preserve: bool,
    invalidate_buffer_type: u32,
) -> u32 {
    resources::plan_buffer_update_invalidate(
        preserve,
        InvalidateBufferType::from_u32(invalidate_buffer_type),
    ) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_texture_type_from_target(target: u32) -> i32 {
    match gl_constants::texture_type_from_target(target) {
        Some(ty) => ty as i32,
        None => -1,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_target_from_texture_type(texture_type: u32) -> u32 {
    gl_constants::target_from_texture_type(TextureType::from_u32(texture_type)).unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_should_delete_texture_on_release(
    tex_id: u32,
    is_borrowed: bool,
) -> bool {
    resources::should_delete_texture_on_release(tex_id, is_borrowed)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_stencil_bits_to_format(stencil_bits: i32) -> u32 {
    resources::stencil_bits_to_gl_format(stencil_bits) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_rt_is_fbo0_flag(
    multisample_fbo_id: u32,
    single_sample_fbo_id: u32,
) -> bool {
    resources::rt_is_fbo0_flag(multisample_fbo_id, single_sample_fbo_id)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_rt_can_attempt_stencil(
    is_owned: bool,
    num_samples: i32,
    use_multisample_fbo: bool,
) -> bool {
    resources::rt_can_attempt_stencil(is_owned, num_samples, use_multisample_fbo)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_rt_samples_not_in_texture(
    total_memory_samples_per_pixel: i32,
    has_texture: bool,
) -> i32 {
    resources::rt_samples_not_in_texture(total_memory_samples_per_pixel, has_texture)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_ensure_dynamic_msaa(
    multisample_fbo_id: u32,
    internal_sample_count: i32,
    msaa_resolves_automatically: bool,
    has_texture: bool,
) -> u32 {
    resources::plan_ensure_dynamic_msaa(
        multisample_fbo_id,
        internal_sample_count,
        msaa_resolves_automatically,
        has_texture,
    ) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_rt_bind_internal(
    single_sample_fbo_id: u32,
    multisample_fbo_id: u32,
    use_multisample_fbo: bool,
    dmsaa_r2t_is_multisample: bool,
    bind_texture0_when_changing_msaa: bool,
    rt_num_samples: i32,
    internal_msaa_count: i32,
    needs_stencil_bind: bool,
    has_stencil_attachment: bool,
    stencil_is_packed_depth_stencil: bool,
) -> RtBindPlan {
    resources::plan_rt_bind_internal(
        single_sample_fbo_id,
        multisample_fbo_id,
        use_multisample_fbo,
        dmsaa_r2t_is_multisample,
        bind_texture0_when_changing_msaa,
        rt_num_samples,
        internal_msaa_count,
        needs_stencil_bind,
        has_stencil_attachment,
        stencil_is_packed_depth_stencil,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_rt_bind_for_resolve(
    direction: u8,
) -> RtResolveBindPlan {
    resources::plan_rt_bind_for_resolve(ResolveDirection::from_u8(direction))
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_rt_release(
    is_borrowed: bool,
    single_sample_fbo_id: u32,
    multisample_fbo_id: u32,
    ms_color_rb_id: u32,
) -> RtReleasePlan {
    resources::plan_rt_release(
        is_borrowed,
        single_sample_fbo_id,
        multisample_fbo_id,
        ms_color_rb_id,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_should_delete_semaphore_sync(
    has_sync: bool,
    is_owned: bool,
) -> bool {
    resources::should_delete_semaphore_sync(has_sync, is_owned)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_finish_cb_check_cleanup(
    has_sync: bool,
    timer_query: i32,
) -> FinishCallbackCleanupPlan {
    resources::plan_finish_callback_check_cleanup(has_sync, timer_query)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_finish_cb_call_all_cleanup(
    do_delete: bool,
    has_sync: bool,
    timer_query: i32,
) -> FinishCallbackCleanupPlan {
    resources::plan_finish_callback_call_all_cleanup(do_delete, has_sync, timer_query)
}

// ============================================================================
// 2. Vertex Array (`GrGLVertexArray`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gl_gpu_plan_attrib_set(
    current: *const CachedAttribSlot,
    is_cpu_buffer: bool,
    cpu_data_addr: usize,
    gpu_buffer_unique_id: u32,
    cpu_type: u32,
    gpu_type: i32,
    gpu_type_is_float: bool,
    stride: i32,
    offset_in_bytes: usize,
    divisor: i32,
    draw_instanced_support: bool,
    out_plan: *mut AttribSetPlan,
) -> bool {
    if current.is_null() || out_plan.is_null() {
        return false;
    }
    match vertex_array::plan_attrib_set(
        &*current,
        is_cpu_buffer,
        cpu_data_addr,
        gpu_buffer_unique_id,
        cpu_type,
        gpu_type,
        gpu_type_is_float,
        stride,
        offset_in_bytes,
        divisor,
        draw_instanced_support,
    ) {
        Some(plan) => {
            ptr::write(out_plan, plan);
            true
        }
        None => false,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_enable_vertex_arrays(
    enable_state_is_valid: bool,
    cur_num_enabled: i32,
    total_attrib_count: i32,
    desired_enabled_count: i32,
    use_primitive_restart_cap: bool,
    cur_primitive_restart_enabled: bool,
    desired_primitive_restart: bool,
) -> EnableVertexArraysPlan {
    vertex_array::plan_enable_vertex_arrays(
        enable_state_is_valid,
        cur_num_enabled,
        total_attrib_count,
        desired_enabled_count,
        use_primitive_restart_cap,
        cur_primitive_restart_enabled,
        desired_primitive_restart,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gl_gpu_plan_vao_bind_index_buffer(
    is_cpu_buffer: bool,
    current_index_buffer_uid: u32,
    new_gpu_buffer_uid: u32,
    out_new_uid: *mut u32,
) -> u32 {
    let (action, next_uid) = vertex_array::plan_vao_bind_index_buffer(
        is_cpu_buffer,
        current_index_buffer_uid,
        new_gpu_buffer_uid,
    );
    if !out_new_uid.is_null() {
        *out_new_uid = next_uid;
    }
    action as u32
}

// ============================================================================
// 3. Programs, Uniforms, DataManager, ProgramCache & Builders
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gl_gpu_valid_uniform_name(name: *const c_char) -> bool {
    if name.is_null() {
        return false;
    }
    match CStr::from_ptr(name).to_str() {
        Ok(s) => programs::valid_uniform_name(s),
        Err(_) => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gl_gpu_uniform_name_prefix(name: *const c_char) -> u8 {
    if name.is_null() {
        return b'u';
    }
    match CStr::from_ptr(name).to_str() {
        Ok(s) => programs::uniform_name_prefix(s),
        Err(_) => b'u',
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_should_bind_uniform_locations(
    bind_uniform_location_support: bool,
) -> bool {
    programs::should_bind_uniform_locations(bind_uniform_location_support)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_should_get_uniform_locations(
    bind_uniform_location_support: bool,
    force: bool,
) -> bool {
    programs::should_get_uniform_locations(bind_uniform_location_support, force)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_uniform_location_is_active(location: i32) -> bool {
    programs::uniform_location_is_active(location)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_sampler_unit_for_index(index: i32, start_unit: i32) -> i32 {
    programs::sampler_unit_for_index(index, start_unit)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_rt_state_update(
    cached_origin: i32,
    cached_width: i32,
    cached_height: i32,
    new_origin: i32,
    new_width: i32,
    new_height: i32,
) -> RtStateUpdatePlan {
    programs::plan_rt_state_update(
        cached_origin,
        cached_width,
        cached_height,
        SurfaceOrigin::from_i32(new_origin),
        new_width,
        new_height,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_program_cache_lookup(
    entry_exists: bool,
    has_compiled_program: bool,
) -> u32 {
    programs::plan_program_cache_lookup(entry_exists, has_compiled_program) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_should_add_rt_flip_uniform(
    rt_flip_uniform: u8,
    can_use_frag_coord: bool,
) -> bool {
    builders::should_add_rt_flip_uniform(rt_flip_uniform, can_use_frag_coord)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_should_set_binary_retrievable_hint(
    program_binary_support: bool,
    program_parameter_support: bool,
    has_persistent_cache: bool,
    has_precompiled_program: bool,
) -> bool {
    builders::should_set_binary_retrievable_hint(
        program_binary_support,
        program_parameter_support,
        has_persistent_cache,
        has_precompiled_program,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_classify_persistent_cache_tag(tag: u32) -> u32 {
    builders::classify_persistent_cache_tag(tag) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_can_load_program_binary(
    program_binary_support: bool,
    reader_valid: bool,
    length: i32,
    format_is_valid: bool,
) -> bool {
    builders::can_load_program_binary(program_binary_support, reader_valid, length, format_is_valid)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_should_store_in_persistent_cache(
    was_cached: bool,
    has_precompiled_program: bool,
    has_persistent_cache: bool,
) -> bool {
    builders::should_store_in_persistent_cache(
        was_cached,
        has_precompiled_program,
        has_persistent_cache,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_cache_store_kind(
    has_persistent_cache: bool,
    program_binary_support: bool,
    is_sksl: bool,
) -> u32 {
    builders::plan_cache_store_kind(has_persistent_cache, program_binary_support, is_sksl) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_precompile_accepts_tag(tag: u32) -> bool {
    builders::precompile_accepts_cache_tag(tag)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gl_gpu_format_link_error_shaders(
    is_debug: bool,
    sksl_vs: *const c_char,
    sksl_fs: *const c_char,
    glsl_vs: *const c_char,
    glsl_fs: *const c_char,
    out_buf: *mut u8,
    out_cap: usize,
) -> usize {
    let opt_str = |p: *const c_char| -> Option<&str> {
        if p.is_null() {
            None
        } else {
            CStr::from_ptr(p).to_str().ok()
        }
    };
    let formatted = builders::format_link_error_shaders(
        is_debug,
        opt_str(sksl_vs),
        opt_str(sksl_fs),
        opt_str(glsl_vs),
        opt_str(glsl_fs),
    );
    let bytes = formatted.as_bytes();
    if !out_buf.is_null() && out_cap > 0 {
        let to_copy = bytes.len().min(out_cap);
        ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, to_copy);
    }
    bytes.len()
}

// ============================================================================
// 4. OpsRenderPass (`GrGLOpsRenderPass`)
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_dmsaa_load_store_bounds(
    origin: i32,
    rt_width: i32,
    rt_height: i32,
    content_bounds: IRect,
    resolves_must_be_full_size: bool,
) -> NativeRect {
    ops_render_pass::dmsaa_load_store_bounds(
        SurfaceOrigin::from_i32(origin),
        rt_width,
        rt_height,
        content_bounds,
        resolves_must_be_full_size,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_begin_dmsaa_load(
    use_multisample_fbo: bool,
    color_load_op: u32,
    has_dynamic_msaa_attachment: bool,
    can_resolve_single_to_msaa: bool,
) -> u32 {
    ops_render_pass::plan_begin_dmsaa_load(
        use_multisample_fbo,
        LoadOp::from_u32(color_load_op),
        has_dynamic_msaa_attachment,
        can_resolve_single_to_msaa,
    ) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_should_end_dmsaa_resolve(
    use_multisample_fbo: bool,
    color_store_op: u32,
    has_dynamic_msaa_attachment: bool,
) -> bool {
    ops_render_pass::should_end_dmsaa_resolve(
        use_multisample_fbo,
        StoreOp::from_u32(color_store_op),
        has_dynamic_msaa_attachment,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_compute_pipeline_bounds(
    rt_width: i32,
    rt_height: i32,
    has_dst_read_bounds: bool,
    dst_read_bounds: IRect,
) -> IRect {
    ops_render_pass::compute_pipeline_bounds(
        rt_width,
        rt_height,
        has_dst_read_bounds,
        dst_read_bounds,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_bind_buffers(
    base_vertex_base_instance_support: bool,
    draw_arrays_base_vertex_is_broken: bool,
    has_index_buffer: bool,
    has_instance_buffer: bool,
    instance_buffer_is_cpu: bool,
    has_vertex_buffer: bool,
    vertex_buffer_is_cpu: bool,
) -> BindBuffersPlan {
    ops_render_pass::plan_bind_buffers(
        base_vertex_base_instance_support,
        draw_arrays_base_vertex_is_broken,
        has_index_buffer,
        has_instance_buffer,
        instance_buffer_is_cpu,
        has_vertex_buffer,
        vertex_buffer_is_cpu,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_rebase_vertex_for_draw_arrays(
    has_vertex_buffer: bool,
    vertex_buffer_is_cpu: bool,
    draw_arrays_base_vertex_is_broken: bool,
    base_vertex: i32,
) -> RebaseVertexPlan {
    ops_render_pass::plan_rebase_vertex_for_draw_arrays(
        has_vertex_buffer,
        vertex_buffer_is_cpu,
        draw_arrays_base_vertex_is_broken,
        base_vertex,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_compute_index_buffer_address(
    has_index_buffer: bool,
    index_buffer_is_cpu: bool,
    cpu_data_addr: usize,
    base_index: i32,
) -> usize {
    ops_render_pass::compute_index_buffer_address(
        has_index_buffer,
        index_buffer_is_cpu,
        cpu_data_addr,
        base_index,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_compute_indirect_buffer_address(
    is_cpu_buffer: bool,
    cpu_data_addr: usize,
    offset: usize,
) -> usize {
    ops_render_pass::compute_indirect_buffer_address(is_cpu_buffer, cpu_data_addr, offset)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_draw_indexed(
    base_vertex_base_instance_support: bool,
    has_vertex_buffer: bool,
    vertex_buffer_is_cpu: bool,
    base_vertex: i32,
    draw_range_elements_support: bool,
) -> DrawIndexedPlan {
    ops_render_pass::plan_draw_indexed(
        base_vertex_base_instance_support,
        has_vertex_buffer,
        vertex_buffer_is_cpu,
        base_vertex,
        draw_range_elements_support,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_draw_instanced_flags(
    base_vertex_base_instance_support: bool,
    has_vertex_buffer: bool,
    vertex_buffer_is_cpu: bool,
    has_instance_buffer: bool,
    instance_buffer_is_cpu: bool,
    base_vertex: i32,
) -> DrawInstancedFlags {
    ops_render_pass::plan_draw_instanced_flags(
        base_vertex_base_instance_support,
        has_vertex_buffer,
        vertex_buffer_is_cpu,
        has_instance_buffer,
        instance_buffer_is_cpu,
        base_vertex,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_indirect_draw_strategy(
    multi_draw_type: u32,
    draw_count: i32,
) -> u32 {
    ops_render_pass::plan_indirect_draw_strategy(MultiDrawType::from_u32(multi_draw_type), draw_count)
        as u32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gl_gpu_unpack_indirect_arrays_batch(
    cmds: *const DrawIndirectCommand,
    count: usize,
    firsts: *mut i32,
    counts: *mut i32,
    instance_counts: *mut i32,
    base_instances: *mut u32,
) -> usize {
    if cmds.is_null()
        || firsts.is_null()
        || counts.is_null()
        || instance_counts.is_null()
        || base_instances.is_null()
        || count == 0
    {
        return 0;
    }
    let n = count.min(ops_render_pass::MAX_ANGLE_WEBGL_MULTI_DRAW_BATCH);
    ops_render_pass::unpack_indirect_arrays_batch(
        slice::from_raw_parts(cmds, n),
        slice::from_raw_parts_mut(firsts, n),
        slice::from_raw_parts_mut(counts, n),
        slice::from_raw_parts_mut(instance_counts, n),
        slice::from_raw_parts_mut(base_instances, n),
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gl_gpu_unpack_indexed_indirect_batch(
    cmds: *const DrawIndexedIndirectCommand,
    count: usize,
    has_index_buffer: bool,
    index_buffer_is_cpu: bool,
    cpu_index_addr: usize,
    counts: *mut i32,
    indices_addrs: *mut usize,
    instance_counts: *mut i32,
    base_vertices: *mut i32,
    base_instances: *mut u32,
) -> usize {
    if cmds.is_null()
        || counts.is_null()
        || indices_addrs.is_null()
        || instance_counts.is_null()
        || base_vertices.is_null()
        || base_instances.is_null()
        || count == 0
    {
        return 0;
    }
    let n = count.min(ops_render_pass::MAX_ANGLE_WEBGL_MULTI_DRAW_BATCH);
    ops_render_pass::unpack_indexed_indirect_batch(
        slice::from_raw_parts(cmds, n),
        has_index_buffer,
        index_buffer_is_cpu,
        cpu_index_addr,
        slice::from_raw_parts_mut(counts, n),
        slice::from_raw_parts_mut(indices_addrs, n),
        slice::from_raw_parts_mut(instance_counts, n),
        slice::from_raw_parts_mut(base_vertices, n),
        slice::from_raw_parts_mut(base_instances, n),
    )
}

// ============================================================================
// 5. GrGLDirectContext & GrGLGpu State Caching and Planning
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_random_oom_filter_error(
    current_error: u32,
    rand_u32: u32,
) -> u32 {
    gpu_state::random_oom_filter_error(current_error, rand_u32)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_target_to_binding_index(target: u32) -> i32 {
    match gl_constants::target_to_binding_index(target) {
        Some(idx) => idx as i32,
        None => -1,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_filter_to_gl_mag_filter(filter: u32) -> u32 {
    gl_constants::filter_to_gl_mag_filter(SamplerFilter::from_u32(filter))
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_filter_to_gl_min_filter(filter: u32, mm: u32) -> u32 {
    gl_constants::filter_to_gl_min_filter(
        SamplerFilter::from_u32(filter),
        SamplerMipmapMode::from_u32(mm),
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_wrap_mode_to_gl_wrap(wrap: u32) -> u32 {
    gl_constants::wrap_mode_to_gl_wrap(SamplerWrapMode::from_u32(wrap))
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_stencil_op_to_gl(op: u8) -> u32 {
    gl_constants::stencil_op_to_gl(StencilOp::from_u8(op).unwrap_or(StencilOp::Keep))
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_reset_context(
    reset_bits: u32,
    gl_standard: u32,
    is_core_profile: bool,
    imaging_support: bool,
    fb_fetch_requires_enable_per_sample: bool,
    client_can_disable_multisample: bool,
    ensure_prev_fbo_not_deleted: bool,
    tried_create_complete_fbo: bool,
    write_pixels_row_bytes_support: bool,
    transfer_pixels_to_row_bytes_support: bool,
    read_pixels_row_bytes_support: bool,
    pack_flip_y_support: bool,
) -> ResetContextPlan {
    gpu_state::plan_reset_context(
        reset_bits,
        GlStandard::from_u32(gl_standard),
        is_core_profile,
        imaging_support,
        fb_fetch_requires_enable_per_sample,
        client_can_disable_multisample,
        ensure_prev_fbo_not_deleted,
        tried_create_complete_fbo,
        write_pixels_row_bytes_support,
        transfer_pixels_to_row_bytes_support,
        read_pixels_row_bytes_support,
        pack_flip_y_support,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gl_gpu_plan_blend_and_color_write(
    current: *const CachedBlendState,
    equation: u8,
    src_coeff: u8,
    dst_coeff: u8,
    blend_constant: *const f32,
    writes_color: bool,
    write_swizzle_key: u16,
    never_disable_color_writes: bool,
    vendor: u32,
    must_reset_blend_func_between_dual_source_and_disable: bool,
) -> BlendFlushPlan {
    let cur = if current.is_null() {
        CachedBlendState::invalidated()
    } else {
        *current
    };
    let bc = if blend_constant.is_null() {
        [0.0; 4]
    } else {
        let s = slice::from_raw_parts(blend_constant, 4);
        [s[0], s[1], s[2], s[3]]
    };
    gpu_state::plan_blend_and_color_write(
        &cur,
        BlendEquation::from_u8(equation).unwrap_or(BlendEquation::Illegal),
        BlendCoeff::from_u8(src_coeff).unwrap_or(BlendCoeff::Illegal),
        BlendCoeff::from_u8(dst_coeff).unwrap_or(BlendCoeff::Illegal),
        bc,
        writes_color,
        write_swizzle_key,
        never_disable_color_writes,
        GlVendor::from_u32(vendor),
        must_reset_blend_func_between_dual_source_and_disable,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gl_gpu_plan_clear_color(
    cached: *const f32,
    desired: *const f32,
    clear_to_boundary_values_is_broken: bool,
) -> ClearColorPlan {
    let c = if cached.is_null() {
        [f32::NAN; 4]
    } else {
        let s = slice::from_raw_parts(cached, 4);
        [s[0], s[1], s[2], s[3]]
    };
    let d = if desired.is_null() {
        [0.0; 4]
    } else {
        let s = slice::from_raw_parts(desired, 4);
        [s[0], s[1], s[2], s[3]]
    };
    gpu_state::plan_clear_color(c, d, clear_to_boundary_values_is_broken)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_tri_state_toggle(
    current: u8,
    desired_enable: bool,
) -> TriStateTogglePlan {
    gpu_state::plan_tri_state_toggle(TriState::from_u8(current), desired_enable)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_native_rect_update(
    cached: NativeRect,
    rect: IRect,
    rt_height: i32,
    origin: i32,
) -> NativeRectUpdatePlan {
    gpu_state::plan_native_rect_update(cached, rect, rt_height, SurfaceOrigin::from_i32(origin))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gl_gpu_convert_window_rects(
    origin: i32,
    rt_height: i32,
    rects: *const IRect,
    count: usize,
    out_native: *mut NativeRect,
) -> usize {
    if rects.is_null() || out_native.is_null() || count == 0 {
        return 0;
    }
    gpu_state::convert_window_rects(
        SurfaceOrigin::from_i32(origin),
        rt_height,
        slice::from_raw_parts(rects, count),
        slice::from_raw_parts_mut(out_native, count),
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_window_rects_mode_to_gl(is_exclusive: bool) -> u32 {
    gpu_state::window_rects_mode_to_gl(is_exclusive)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gl_gpu_plan_bind_texture_params(
    filter: u32,
    mipmap_mode: u32,
    wrap_x: u32,
    wrap_y: u32,
    requested_max_aniso: i32,
    mipmap_support: bool,
    tex_has_mipmaps: bool,
    tex_max_mipmap_level: i32,
    tex_is_external: bool,
    param_reset_timestamp: u64,
    gpu_reset_timestamp: u64,
    use_sampler_objects: bool,
    must_set_any_tex_param_to_enable_mipmapping: bool,
    mipmap_lod_control_support: bool,
    clamp_to_border_support: bool,
    aniso_support: bool,
    max_texture_max_anisotropy: f32,
    texture_swizzle_support: bool,
    gl_standard: u32,
    mipmap_level_control_support: bool,
    dont_set_base_or_max_level_for_external: bool,
    old_sampler: *const SamplerOverriddenStateData,
    old_nonsampler: *const NonsamplerStateData,
    out_plan: *mut BindTextureParamsPlan,
) -> bool {
    if old_sampler.is_null() || old_nonsampler.is_null() || out_plan.is_null() {
        return false;
    }
    let plan = gpu_state::plan_bind_texture_params(
        SamplerFilter::from_u32(filter),
        SamplerMipmapMode::from_u32(mipmap_mode),
        SamplerWrapMode::from_u32(wrap_x),
        SamplerWrapMode::from_u32(wrap_y),
        requested_max_aniso,
        mipmap_support,
        tex_has_mipmaps,
        tex_max_mipmap_level,
        tex_is_external,
        param_reset_timestamp,
        gpu_reset_timestamp,
        use_sampler_objects,
        must_set_any_tex_param_to_enable_mipmapping,
        mipmap_lod_control_support,
        clamp_to_border_support,
        aniso_support,
        max_texture_max_anisotropy,
        texture_swizzle_support,
        GlStandard::from_u32(gl_standard),
        mipmap_level_control_support,
        dont_set_base_or_max_level_for_external,
        &*old_sampler,
        &*old_nonsampler,
    );
    ptr::write(out_plan, plan);
    true
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_begin_command_buffer(
    tiled_rendering_support: bool,
    origin: i32,
    rt_height: i32,
    bounds: IRect,
    color_load_op: u32,
    stencil_load_op: u32,
    stencil_store_op: u32,
) -> BeginCommandBufferPlan {
    gpu_state::plan_begin_command_buffer(
        tiled_rendering_support,
        SurfaceOrigin::from_i32(origin),
        rt_height,
        bounds,
        LoadOp::from_u32(color_load_op),
        LoadOp::from_u32(stencil_load_op),
        StoreOp::from_u32(stencil_store_op),
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_end_command_buffer(
    invalidate_fb_type: u32,
    tiled_rendering_support: bool,
    is_fbo0: bool,
    color_store_op: u32,
    stencil_load_op: u32,
    stencil_store_op: u32,
) -> EndCommandBufferPlan {
    gpu_state::plan_end_command_buffer(
        InvalidateFbType::from_u32(invalidate_fb_type),
        tiled_rendering_support,
        is_fbo0,
        StoreOp::from_u32(color_store_op),
        LoadOp::from_u32(stencil_load_op),
        StoreOp::from_u32(stencil_store_op),
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_clear_stencil_clip(
    stencil_bit_count: i32,
    inside_stencil_mask: bool,
) -> ClearStencilClipPlan {
    gpu_state::plan_clear_stencil_clip(stencil_bit_count, inside_stencil_mask)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_resolve_render_fbos(
    ms_fbo_type: u32,
    invalidate_fb_type: u32,
    resolve_direction: u8,
    invalidate_read_buffer_after_blit: bool,
    read_fbo_is_fbo0: bool,
) -> ResolveFboPlan {
    gpu_state::plan_resolve_render_fbos(
        MsFboType::from_u32(ms_fbo_type),
        InvalidateFbType::from_u32(invalidate_fb_type),
        ResolveDirection::from_u8(resolve_direction),
        invalidate_read_buffer_after_blit,
        read_fbo_is_fbo0,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_prepare_to_draw(
    prim_type: u8,
    last_prim_valid: bool,
    last_prim_type: u8,
    requires_cull_face_toggle: bool,
) -> PrepareToDrawPlan {
    let prim = PrimitiveType::from_u8(prim_type).unwrap_or(PrimitiveType::Triangles);
    let last = PrimitiveType::from_u8(last_prim_type).unwrap_or(PrimitiveType::Triangles);
    gpu_state::plan_prepare_to_draw(prim, last_prim_valid, last, requires_cull_face_toggle)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_copy_surface(
    dst_is_rt: bool,
    scaling_copy: bool,
    can_copy_as_draw: bool,
    can_copy_tex_sub_image: bool,
    can_blit_framebuffer: bool,
) -> CopySurfacePlan {
    gpu_state::plan_copy_surface(
        dst_is_rt,
        scaling_copy,
        can_copy_as_draw,
        can_copy_tex_sub_image,
        can_blit_framebuffer,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_rt_has_msaa_render_buffer(
    num_samples: i32,
    uses_msaa_render_buffers: bool,
    is_msaa_fbo0: bool,
) -> bool {
    gpu_state::rt_has_msaa_render_buffer(num_samples, uses_msaa_render_buffers, is_msaa_fbo0)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_compute_copy_as_draw_xforms(
    dst_w: i32,
    dst_h: i32,
    dst_rect: IRect,
    src_w: i32,
    src_h: i32,
    src_rect: IRect,
    src_is_rectangle_tex: bool,
) -> CopyAsDrawXforms {
    gpu_state::compute_copy_as_draw_xforms(
        dst_w,
        dst_h,
        dst_rect,
        src_w,
        src_h,
        src_rect,
        src_is_rectangle_tex,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_texture_to_copy_program_idx(texture_type: u32) -> i32 {
    gpu_state::texture_to_copy_program_idx(TextureType::from_u32(texture_type))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gl_gpu_compute_mipmap_texcoord_xform(
    width: i32,
    height: i32,
    out_xform: *mut f32,
) {
    if out_xform.is_null() {
        return;
    }
    let v = gpu_state::compute_mipmap_texcoord_xform(width, height);
    ptr::copy_nonoverlapping(v.as_ptr(), out_xform, 4);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gl_gpu_copy_program_sksl_body(
    is_fragment: bool,
    out_ptr: *mut *const u8,
    out_len: *mut usize,
) {
    let (vs, fs) = gpu_state::copy_program_sksl_bodies();
    let s = if is_fragment { fs } else { vs };
    if !out_ptr.is_null() {
        *out_ptr = s.as_ptr();
    }
    if !out_len.is_null() {
        *out_len = s.len();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_gl_gpu_mipmap_program_sksl_body(
    prog_idx: i32,
    is_fragment: bool,
    out_ptr: *mut *const u8,
    out_len: *mut usize,
) {
    let (vs, fs) = gpu_state::mipmap_program_sksl_bodies(prog_idx);
    let s = if is_fragment { fs } else { vs };
    if !out_ptr.is_null() {
        *out_ptr = s.as_ptr();
    }
    if !out_len.is_null() {
        *out_len = s.len();
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_mipmap_program_num_taps(prog_idx: i32) -> i32 {
    gpu_state::mipmap_program_num_taps(prog_idx)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_validate_backend_texture(
    has_info: bool,
    tex_id: u32,
    raw_format: u32,
    gl_format: u32,
    target: u32,
    is_protected: bool,
    supports_protected: bool,
    external_texture_support: bool,
    rectangle_texture_support: bool,
    skip_rect_support_check: bool,
    compressed_only: bool,
) -> bool {
    gpu_state::validate_backend_texture(
        has_info,
        tex_id,
        raw_format,
        GlFormat::from_u32(gl_format),
        target,
        is_protected,
        supports_protected,
        external_texture_support,
        rectangle_texture_support,
        skip_rect_support_check,
        compressed_only,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_create_texture_target(
    texture_type: u32,
    mip_level_count: i32,
    rectangle_texture_support: bool,
) -> u32 {
    gpu_state::plan_create_texture_target(
        TextureType::from_u32(texture_type),
        mip_level_count,
        rectangle_texture_support,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_create_texture_clear_strategy(
    level_clear_mask: u32,
    clear_texture_support: bool,
    can_format_be_fbo_color_attachment: bool,
    perform_color_clears_as_draws: bool,
) -> u32 {
    gpu_state::plan_create_texture_clear_strategy(
        level_clear_mask,
        clear_texture_support,
        can_format_be_fbo_color_attachment,
        perform_color_clears_as_draws,
    ) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_create_rt_msaa_mode(
    gl_format: u32,
    sample_count: i32,
    ms_fbo_type: u32,
    uses_implicit_msaa_resolve: bool,
) -> u32 {
    gpu_state::plan_create_rt_msaa_mode(
        GlFormat::from_u32(gl_format),
        sample_count,
        MsFboType::from_u32(ms_fbo_type),
        uses_implicit_msaa_resolve,
    ) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_upload_tex_row_length(
    write_pixels_row_bytes_support: bool,
    row_bytes: usize,
    trim_row_bytes: usize,
    bpp: usize,
    restore_gl_row_length: bool,
) -> UploadRowLengthPlan {
    gpu_state::plan_upload_tex_row_length(
        write_pixels_row_bytes_support,
        row_bytes,
        trim_row_bytes,
        bpp,
        restore_gl_row_length,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_compute_read_pixels_row_width(
    rect_width: i32,
    row_bytes: usize,
    bpp: usize,
) -> i32 {
    gpu_state::compute_read_pixels_row_width(rect_width, row_bytes, bpp)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_should_unbind_xfer_buffer(
    transfer_buffer_type: u32,
    buffer_zero_known_bound: bool,
) -> bool {
    gpu_state::should_unbind_xfer_buffer(
        TransferBufferType::from_u32(transfer_buffer_type),
        buffer_zero_known_bound,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_complete_fbo_rb_format(rgba8_renderable: bool) -> u32 {
    gpu_state::complete_fbo_renderbuffer_format(rgba8_renderable)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_delete_fbo_workarounds(
    fbo_id: u32,
    bound_draw_fbo: u32,
    has_unflushed_queries: bool,
    flush_queries_before_delete: bool,
    unbind_attachments_on_bound_delete: bool,
    ensure_prev_fbo_not_deleted: bool,
) -> DeleteFboWorkaroundPlan {
    gpu_state::plan_delete_framebuffer_workarounds(
        fbo_id,
        bound_draw_fbo,
        has_unflushed_queries,
        flush_queries_before_delete,
        unbind_attachments_on_bound_delete,
        ensure_prev_fbo_not_deleted,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_submit_to_gpu(
    sync_cpu: bool,
    has_finish_callbacks: bool,
    fence_sync_support: bool,
    skip_error_checks: bool,
) -> SubmitToGpuPlan {
    gpu_state::plan_submit_to_gpu(
        sync_cpu,
        has_finish_callbacks,
        fence_sync_support,
        skip_error_checks,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_sync_object_wait_signaled(wait_result: u32) -> bool {
    gpu_state::sync_object_wait_signaled(wait_result)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_should_read_timer_query_result(
    available: u32,
    timer_query_type: u32,
    disjoint: i32,
) -> bool {
    gpu_state::should_read_timer_query_result(
        available,
        TimerQueryType::from_u32(timer_query_type),
        disjoint,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_should_use_sync_for_query_flush(fence_type: u32) -> bool {
    gpu_state::should_use_sync_for_query_flush(FenceType::from_u32(fence_type))
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_testing_rt_storage(
    sample_cnt: i32,
    uses_msaa_render_buffers: bool,
    format: u32,
    bgra8_rb_internal_format: u32,
) -> u32 {
    gpu_state::plan_testing_rt_storage(
        sample_cnt,
        uses_msaa_render_buffers,
        GlFormat::from_u32(format),
        bgra8_rb_internal_format,
    ) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_gl_gpu_plan_manual_mipmap_post_levels(
    level_count: i32,
    regen_type: u32,
) -> ManualMipmapPostLevels {
    gpu_state::plan_manual_mipmap_post_levels(
        level_count,
        RegenerateMipmapType::from_u32(regen_type),
    )
}
