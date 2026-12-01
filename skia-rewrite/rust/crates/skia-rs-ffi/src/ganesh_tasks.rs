//! C++/Rust FFI exports for Phase 4A Module P4.12 (`skia-rs-ganesh-tasks`).
//!
//! Thin `extern "C"` wrappers prefixed `skia_rs_ganesh_tasks_*` delegating all
//! RenderTask lifecycle/planning, topological sorting, task clustering, OpsRenderPass
//! state validation & pattern chunking, OpFlushState/DrawingManager orchestration,
//! Context configuration/characterization/PM-UPM verification, and DDL LRU/init
//! logic to `#![forbid(unsafe_code)]` crate `skia-rs-ganesh-tasks`.

use core::ffi::{c_char, c_void};
use core::slice;
use std::ffi::CStr;

use skia_rs_ganesh_tasks::cluster::{self, ClusterTaskInfo};
use skia_rs_ganesh_tasks::contexts::{
    self, AlphaType, BackendApi, CharacterizationPreCheckInput, ContextEnable,
};
use skia_rs_ganesh_tasks::ddl::{self, DdlRecorderInitInput, ProgramInfoLruMap};
use skia_rs_ganesh_tasks::drawing_manager::{self, DagTaskValidateInfo};
use skia_rs_ganesh_tasks::flush_state;
use skia_rs_ganesh_tasks::ops_render_pass::{
    self, BindPipelinePreCheck, DrawPipelineStatus,
};
use skia_rs_ganesh_tasks::render_task::{
    self, ExpectedOutcome, SurfaceDependencyInput,
};
use skia_rs_ganesh_tasks::topo_sort;
use skia_rs_geometry::IRect;

/// Callback invoked by Rust to deliver a UTF-8 string slice to C++.
pub type FfiStrCallback = extern "C" fn(ctx: *mut c_void, data: *const c_char, len: usize);

#[inline]
unsafe fn cstr_to_str<'a>(p: *const c_char) -> &'a str {
    if p.is_null() {
        ""
    } else {
        CStr::from_ptr(p).to_str().unwrap_or("")
    }
}

#[inline]
fn emit_str(cb: Option<FfiStrCallback>, ctx: *mut c_void, s: &str) {
    if let Some(f) = cb {
        f(ctx, s.as_ptr() as *const c_char, s.len());
    }
}

#[inline]
fn irect_from_4(r: &[i32; 4]) -> IRect {
    IRect::make_ltrb(r[0], r[1], r[2], r[3])
}

#[inline]
fn irect_to_4(r: IRect) -> [i32; 4] {
    [r.left, r.top, r.right, r.bottom]
}

// ============================================================================
// 1. RenderTask & Concrete Leaf RenderTasks
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_tasks_create_unique_id() -> u32 {
    render_task::create_unique_id()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_tasks_buffer_task_initial_flags() -> u32 {
    render_task::buffer_task_initial_flags()
}

#[repr(C)]
pub struct FfiMakeClosedPlan {
    pub mark_msaa_dirty: bool,
    pub mark_mipmaps_dirty: bool,
    pub close_and_attach_resolve_task: bool,
    pub new_flags: u32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tasks_plan_make_closed(
    current_flags: u32,
    outcome_target_dirty: bool,
    target_requires_manual_msaa_resolve: bool,
    target_is_mipmapped_texture: bool,
    has_texture_resolve_task: bool,
    out_plan: *mut FfiMakeClosedPlan,
) {
    if out_plan.is_null() {
        return;
    }
    let p = render_task::plan_make_closed(
        current_flags,
        ExpectedOutcome::from_bool(outcome_target_dirty),
        target_requires_manual_msaa_resolve,
        target_is_mipmapped_texture,
        has_texture_resolve_task,
    );
    *out_plan = FfiMakeClosedPlan {
        mark_msaa_dirty: p.mark_msaa_dirty,
        mark_mipmaps_dirty: p.mark_mipmaps_dirty,
        close_and_attach_resolve_task: p.close_and_attach_resolve_task,
        new_flags: p.new_flags,
    };
}

#[repr(C)]
pub struct FfiSurfaceDependencyInput {
    pub is_self_read: bool,
    pub has_depended_on_task: bool,
    pub already_depends_on_task: bool,
    pub depended_on_is_resolve_task: bool,
    pub depended_on_is_atlas: bool,
    pub requires_manual_msaa_resolve: bool,
    pub is_msaa_dirty: bool,
    pub requested_mipmapped: bool,
    pub is_texture_proxy: bool,
    pub texture_is_mipmapped: bool,
    pub texture_mipmaps_dirty: bool,
    pub texture_is_deferred: bool,
    pub has_existing_resolve_task: bool,
}

#[repr(C)]
pub struct FfiSurfaceDependencyPlan {
    pub is_noop: bool,
    pub close_depended_on_task: bool,
    pub resolve_flags: u32,
    pub allocate_resolve_task: bool,
    pub route_to_resolve_task: bool,
    pub add_deferred_proxy: bool,
    pub assert_deferred_proxy_present: bool,
    pub add_task_dependency: bool,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tasks_plan_surface_dependency(
    inp: *const FfiSurfaceDependencyInput,
    out_plan: *mut FfiSurfaceDependencyPlan,
) {
    if inp.is_null() || out_plan.is_null() {
        return;
    }
    let i = &*inp;
    let p = render_task::plan_surface_dependency(SurfaceDependencyInput {
        is_self_read: i.is_self_read,
        has_depended_on_task: i.has_depended_on_task,
        already_depends_on_task: i.already_depends_on_task,
        depended_on_is_resolve_task: i.depended_on_is_resolve_task,
        depended_on_is_atlas: i.depended_on_is_atlas,
        requires_manual_msaa_resolve: i.requires_manual_msaa_resolve,
        is_msaa_dirty: i.is_msaa_dirty,
        requested_mipmapped: i.requested_mipmapped,
        is_texture_proxy: i.is_texture_proxy,
        texture_is_mipmapped: i.texture_is_mipmapped,
        texture_mipmaps_dirty: i.texture_mipmaps_dirty,
        texture_is_deferred: i.texture_is_deferred,
        has_existing_resolve_task: i.has_existing_resolve_task,
    });
    *out_plan = FfiSurfaceDependencyPlan {
        is_noop: p.is_noop,
        close_depended_on_task: p.close_depended_on_task,
        resolve_flags: p.resolve_flags,
        allocate_resolve_task: p.allocate_resolve_task,
        route_to_resolve_task: p.route_to_resolve_task,
        add_deferred_proxy: p.add_deferred_proxy,
        assert_deferred_proxy_present: p.assert_deferred_proxy_present,
        add_task_dependency: p.add_task_dependency,
    };
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tasks_slice_contains_id(
    ids: *const u64,
    len: usize,
    needle: u64,
) -> bool {
    if ids.is_null() || len == 0 {
        return false;
    }
    render_task::slice_contains_id(slice::from_raw_parts(ids, len), needle)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tasks_replace_first_id(
    ids: *mut u64,
    len: usize,
    to_replace: u64,
    replace_with: u64,
) -> bool {
    if ids.is_null() || len == 0 {
        return false;
    }
    render_task::replace_first_id(slice::from_raw_parts_mut(ids, len), to_replace, replace_with)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tasks_make_native_irect(
    bottom_left_origin: bool,
    surface_height: i32,
    dev_rect4: *const i32,
    out_rect4: *mut i32,
) {
    if dev_rect4.is_null() || out_rect4.is_null() {
        return;
    }
    let dev = irect_from_4(&*(dev_rect4 as *const [i32; 4]));
    let res = render_task::make_native_irect(bottom_left_origin, surface_height, dev);
    *(out_rect4 as *mut [i32; 4]) = irect_to_4(res);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tasks_validate_copy_rects(
    dst_width: i32,
    dst_height: i32,
    dst_rect4: *const i32,
    src_width: i32,
    src_height: i32,
    src_rect4: *const i32,
) -> bool {
    if dst_rect4.is_null() || src_rect4.is_null() {
        return false;
    }
    let dr = irect_from_4(&*(dst_rect4 as *const [i32; 4]));
    let sr = irect_from_4(&*(src_rect4 as *const [i32; 4]));
    render_task::validate_copy_rects(dst_width, dst_height, dr, src_width, src_height, sr)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tasks_compute_copy_native_rects(
    bottom_left_origin: bool,
    src_height: i32,
    src_rect4: *const i32,
    dst_height: i32,
    dst_rect4: *const i32,
    out_src4: *mut i32,
    out_dst4: *mut i32,
) {
    if src_rect4.is_null() || dst_rect4.is_null() || out_src4.is_null() || out_dst4.is_null() {
        return;
    }
    let sr = irect_from_4(&*(src_rect4 as *const [i32; 4]));
    let dr = irect_from_4(&*(dst_rect4 as *const [i32; 4]));
    let (ns, nd) =
        render_task::compute_copy_native_rects(bottom_left_origin, src_height, sr, dst_height, dr);
    *(out_src4 as *mut [i32; 4]) = irect_to_4(ns);
    *(out_dst4 as *mut [i32; 4]) = irect_to_4(nd);
}

#[repr(C)]
pub struct FfiResolveAddProxyPlan {
    pub has_existing: bool,
    pub existing_index: usize,
    pub delta_flags: u32,
    pub merged_flags: u32,
    pub capture_msaa_dirty_rect: bool,
    pub mark_mipmaps_clean: bool,
    pub attach_new_proxy: bool,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tasks_plan_resolve_add_proxy(
    has_existing: bool,
    existing_index: usize,
    existing_flags: u32,
    requested_flags: u32,
    out_plan: *mut FfiResolveAddProxyPlan,
) {
    if out_plan.is_null() {
        return;
    }
    let existing = if has_existing {
        Some((existing_index, existing_flags))
    } else {
        None
    };
    let p = render_task::plan_resolve_add_proxy(existing, requested_flags);
    *out_plan = FfiResolveAddProxyPlan {
        has_existing: p.existing_index.is_some(),
        existing_index: p.existing_index.unwrap_or(0),
        delta_flags: p.delta_flags,
        merged_flags: p.merged_flags,
        capture_msaa_dirty_rect: p.capture_msaa_dirty_rect,
        mark_mipmaps_clean: p.mark_mipmaps_clean,
        attach_new_proxy: p.attach_new_proxy,
    };
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_tasks_clear_msaa_resolve_flag(flags: u32) -> u32 {
    render_task::clear_msaa_resolve_flag(flags)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_tasks_clear_mipmap_resolve_flag(flags: u32) -> u32 {
    render_task::clear_mipmap_resolve_flag(flags)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tasks_format_render_task_dump(
    label: *const c_char,
    indent: *const c_char,
    task_name: *const c_char,
    unique_id: u32,
    target_dumps: *const *const c_char,
    target_count: usize,
    print_dependencies: bool,
    dep_ids: *const u32,
    dep_count: usize,
    dependent_ids: *const u32,
    dependent_count: usize,
    close: bool,
    cb: Option<FfiStrCallback>,
    ctx: *mut c_void,
) {
    let label_s = cstr_to_str(label);
    let indent_s = cstr_to_str(indent);
    let name_s = cstr_to_str(task_name);
    let mut targets: Vec<&str> = Vec::with_capacity(target_count);
    if !target_dumps.is_null() {
        for &p in slice::from_raw_parts(target_dumps, target_count) {
            targets.push(cstr_to_str(p));
        }
    }
    let deps = if dep_ids.is_null() || dep_count == 0 {
        &[][..]
    } else {
        slice::from_raw_parts(dep_ids, dep_count)
    };
    let dependents = if dependent_ids.is_null() || dependent_count == 0 {
        &[][..]
    } else {
        slice::from_raw_parts(dependent_ids, dependent_count)
    };
    let formatted = render_task::format_render_task_dump(
        label_s,
        indent_s,
        name_s,
        unique_id,
        &targets,
        print_dependencies,
        deps,
        dependents,
        close,
    );
    emit_str(cb, ctx, &formatted);
}

// ============================================================================
// 2. TopoSort & Cluster
// ============================================================================

/// Callback returning the number of dependencies of node `node_idx` in the partition.
pub type FfiDepCountCb = extern "C" fn(ctx: *mut c_void, node_idx: usize) -> usize;

/// Callback returning the local partition index of dependency `dep_pos` of `node_idx`,
/// or `usize::MAX` if that dependency was already output in an earlier partition.
pub type FfiDepGetCb = extern "C" fn(ctx: *mut c_void, node_idx: usize, dep_pos: usize) -> usize;

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tasks_topo_sort_partition(
    node_count: usize,
    offset: u32,
    dep_count_cb: Option<FfiDepCountCb>,
    dep_get_cb: Option<FfiDepGetCb>,
    ctx: *mut c_void,
    out_assigned_indices: *mut u32,
    out_order: *mut usize,
) -> bool {
    if node_count == 0 {
        return true;
    }
    let (Some(count_fn), Some(get_fn)) = (dep_count_cb, dep_get_cb) else {
        return false;
    };
    let res = topo_sort::topo_sort_partition(node_count, offset, |node_idx| {
        let cnt = count_fn(ctx, node_idx);
        let mut deps = Vec::with_capacity(cnt);
        for d in 0..cnt {
            deps.push(get_fn(ctx, node_idx, d));
        }
        deps
    });
    if !out_assigned_indices.is_null() {
        slice::from_raw_parts_mut(out_assigned_indices, node_count)
            .copy_from_slice(&res.assigned_indices);
    }
    if !out_order.is_null() {
        slice::from_raw_parts_mut(out_order, node_count).copy_from_slice(&res.order);
    }
    res.succeeded
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FfiClusterTaskInfo {
    pub num_targets: usize,
    pub first_target_id: u64,
}

/// Callback returning whether `depender_idx` depends on `dependee_idx` (read/write or formal).
pub type FfiDependsOnCb =
    extern "C" fn(ctx: *mut c_void, depender_idx: usize, dependee_idx: usize) -> bool;

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tasks_cluster_render_tasks(
    tasks: *const FfiClusterTaskInfo,
    count: usize,
    depends_on_cb: Option<FfiDependsOnCb>,
    ctx: *mut c_void,
    out_order: *mut usize,
) -> bool {
    if count == 0 || tasks.is_null() {
        return false;
    }
    let raw = slice::from_raw_parts(tasks, count);
    let infos: Vec<ClusterTaskInfo> = raw
        .iter()
        .map(|t| ClusterTaskInfo {
            num_targets: t.num_targets,
            first_target_id: t.first_target_id,
        })
        .collect();
    let res = cluster::cluster_render_tasks(&infos, |depender, dependee| {
        depends_on_cb.map_or(false, |f| f(ctx, depender, dependee))
    });
    if !out_order.is_null() {
        slice::from_raw_parts_mut(out_order, count).copy_from_slice(&res.order);
    }
    res.did_reorder
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tasks_validate_clustered_order(
    count: usize,
    order: *const usize,
    dep_count_cb: Option<FfiDepCountCb>,
    dep_get_cb: Option<FfiDepGetCb>,
    ctx: *mut c_void,
) -> bool {
    if count == 0 {
        return true;
    }
    if order.is_null() {
        return false;
    }
    let (Some(count_fn), Some(get_fn)) = (dep_count_cb, dep_get_cb) else {
        return false;
    };
    let ord = slice::from_raw_parts(order, count);
    cluster::validate_clustered_order(count, ord, |node_idx| {
        let cnt = count_fn(ctx, node_idx);
        let mut deps = Vec::with_capacity(cnt);
        for d in 0..cnt {
            deps.push(get_fn(ctx, node_idx, d));
        }
        deps
    })
}

// ============================================================================
// 3. GrOpsRenderPass
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_tasks_check_bind_pipeline_attributes(
    num_vertex_attributes: i32,
    max_vertex_attributes: i32,
) -> bool {
    ops_render_pass::check_bind_pipeline_attributes(num_vertex_attributes, max_vertex_attributes)
        == BindPipelinePreCheck::Proceed
}

#[repr(C)]
pub struct FfiBoundDynamicStates {
    pub scissor: i32,
    pub texture_binding: i32,
    pub has_index_buffer: bool,
    pub instance_buffer: i32,
    pub vertex_buffer: i32,
    pub pipeline_status: i32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tasks_compute_bound_dynamic_states(
    scissor_test_enabled: bool,
    has_textures: bool,
    has_instance_attributes: bool,
    has_vertex_attributes: bool,
    out_states: *mut FfiBoundDynamicStates,
) {
    if out_states.is_null() {
        return;
    }
    let s = ops_render_pass::compute_bound_dynamic_states(
        scissor_test_enabled,
        has_textures,
        has_instance_attributes,
        has_vertex_attributes,
    );
    *out_states = FfiBoundDynamicStates {
        scissor: s.scissor as i32,
        texture_binding: s.texture_binding as i32,
        has_index_buffer: s.has_index_buffer,
        instance_buffer: s.instance_buffer as i32,
        vertex_buffer: s.vertex_buffer as i32,
        pipeline_status: s.pipeline_status as i32,
    };
}

#[repr(C)]
pub struct FfiPrepareToDrawDecision {
    pub ok: bool,
    pub inc_failed_draws: bool,
    pub issue_xfer_barrier: bool,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tasks_plan_prepare_to_draw(
    pipeline_status: i32,
    xfer_barrier_type: i32,
    out_decision: *mut FfiPrepareToDrawDecision,
) {
    if out_decision.is_null() {
        return;
    }
    let d = ops_render_pass::plan_prepare_to_draw(
        DrawPipelineStatus::from_i32(pipeline_status),
        xfer_barrier_type,
    );
    *out_decision = FfiPrepareToDrawDecision {
        ok: d.ok,
        inc_failed_draws: d.inc_failed_draws,
        issue_xfer_barrier: d.issue_xfer_barrier,
    };
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_tasks_should_polyfill_draw_indirect(
    native_draw_indirect_support: bool,
) -> bool {
    ops_render_pass::should_polyfill_draw_indirect(native_draw_indirect_support)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_tasks_should_polyfill_draw_indexed_indirect(
    native_draw_indirect_support: bool,
    native_draw_indexed_indirect_is_broken: bool,
) -> bool {
    ops_render_pass::should_polyfill_draw_indexed_indirect(
        native_draw_indirect_support,
        native_draw_indexed_indirect_is_broken,
    )
}

/// Callback invoked for each chunk of `GrOpsRenderPass::drawIndexPattern`.
/// Returns `false` to abort immediately (matching early-return on `drawIndexed` failure).
pub type FfiIndexPatternChunkCb = extern "C" fn(
    ctx: *mut c_void,
    index_count: i32,
    base_index: i32,
    min_index_value: u16,
    max_index_value: u16,
    base_vertex: i32,
) -> bool;

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_tasks_plan_index_pattern_draws(
    pattern_index_count: i32,
    pattern_repeat_count: i32,
    max_pattern_repetitions_in_index_buffer: i32,
    pattern_vertex_count: i32,
    base_vertex: i32,
    cb: Option<FfiIndexPatternChunkCb>,
    ctx: *mut c_void,
) -> bool {
    let chunks = ops_render_pass::plan_index_pattern_draws(
        pattern_index_count,
        pattern_repeat_count,
        max_pattern_repetitions_in_index_buffer,
        pattern_vertex_count,
        base_vertex,
    );
    if let Some(f) = cb {
        for c in chunks {
            if !f(
                ctx,
                c.index_count,
                c.base_index,
                c.min_index_value,
                c.max_index_value,
                c.base_vertex,
            ) {
                return false;
            }
        }
    }
    true
}

// ============================================================================
// 4. GrOpFlushState / GrOnFlushResourceProvider / GrMeshDrawTarget
// ============================================================================

#[repr(C)]
pub struct FfiDeferredUploadWritePlan {
    pub can_write: bool,
    pub needs_conversion_buffer: bool,
    pub tight_row_bytes: usize,
    pub temp_buffer_bytes: usize,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tasks_plan_deferred_upload_write(
    has_dst_proxy: bool,
    has_dst_surface: bool,
    surface_supports_write_pixels: bool,
    src_color_type: i32,
    supported_write_color_type: i32,
    supported_write_bpp: usize,
    rect_width: i32,
    rect_height: i32,
    src_row_bytes: usize,
    write_pixels_row_bytes_support: bool,
    out_plan: *mut FfiDeferredUploadWritePlan,
) {
    if out_plan.is_null() {
        return;
    }
    let p = flush_state::plan_deferred_upload_write(
        has_dst_proxy,
        has_dst_surface,
        surface_supports_write_pixels,
        src_color_type,
        supported_write_color_type,
        supported_write_bpp,
        rect_width,
        rect_height,
        src_row_bytes,
        write_pixels_row_bytes_support,
    );
    *out_plan = FfiDeferredUploadWritePlan {
        can_write: p.can_write,
        needs_conversion_buffer: p.needs_conversion_buffer,
        tight_row_bytes: p.tight_row_bytes,
        temp_buffer_bytes: p.temp_buffer_bytes,
    };
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_tasks_classify_mesh_draw(
    has_index_buffer: bool,
    pattern_repeat_count: i32,
) -> i32 {
    flush_state::classify_mesh_draw(has_index_buffer, pattern_repeat_count) as i32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_tasks_should_skip_draw_after_uploads(
    draw_upload_failure: bool,
    deferred_upload_failed: bool,
) -> bool {
    flush_state::should_skip_draw_after_uploads(draw_upload_failure, deferred_upload_failed)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_tasks_put_back_indices_bytes(index_count: i32) -> usize {
    flush_state::put_back_indices_bytes(index_count)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_tasks_put_back_vertices_bytes(
    vertices: i32,
    vertex_stride: usize,
) -> usize {
    flush_state::put_back_vertices_bytes(vertices, vertex_stride)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_tasks_vertex_writer_byte_size(
    count: i32,
    element_size: usize,
) -> usize {
    flush_state::vertex_writer_byte_size(count, element_size)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_tasks_plan_instantiate_proxy(
    has_direct_context: bool,
    is_lazy: bool,
) -> i32 {
    flush_state::plan_instantiate_proxy(has_direct_context, is_lazy) as i32
}

// ============================================================================
// 5. GrDrawingManager
// ============================================================================

/// Callback receiving each DAG partition `[start, end)` and optional trailing blocker index.
pub type FfiDagPartitionCb = extern "C" fn(
    ctx: *mut c_void,
    start: usize,
    end: usize,
    has_trailing_blocker: bool,
    trailing_blocker: usize,
);

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tasks_compute_dag_partitions(
    dag_len: usize,
    blocker_indices: *const i32,
    blocker_count: usize,
    cb: Option<FfiDagPartitionCb>,
    ctx: *mut c_void,
) {
    let blockers = if blocker_indices.is_null() || blocker_count == 0 {
        &[][..]
    } else {
        slice::from_raw_parts(blocker_indices, blocker_count)
    };
    let partitions = drawing_manager::compute_dag_partitions(dag_len, blockers);
    if let Some(f) = cb {
        for p in partitions {
            f(
                ctx,
                p.start,
                p.end,
                p.trailing_blocker.is_some(),
                p.trailing_blocker.unwrap_or(0),
            );
        }
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_tasks_can_short_circuit_flush(
    proxies_empty: bool,
    num_semaphores: usize,
    has_finished_proc: bool,
    has_finished_with_stats_proc: bool,
    access_is_no_access: bool,
    has_new_state: bool,
) -> bool {
    drawing_manager::can_short_circuit_flush(
        proxies_empty,
        num_semaphores,
        has_finished_proc,
        has_finished_with_stats_proc,
        access_is_no_access,
        has_new_state,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_tasks_cpu_buffer_cache_max_buffers(
    prefer_client_side_dynamic_buffers: bool,
) -> i32 {
    drawing_manager::cpu_buffer_cache_max_buffers(prefer_client_side_dynamic_buffers)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_tasks_should_abandon_on_flush_failure(
    all_tasks_successful: bool,
    only_promise_instantiation_failed: bool,
) -> bool {
    drawing_manager::should_abandon_on_flush_failure(
        all_tasks_successful,
        only_promise_instantiation_failed,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_tasks_should_submit_mid_flush(
    num_render_tasks_executed: i32,
    current_submit_render_pass_count: i32,
) -> bool {
    drawing_manager::should_submit_mid_flush(
        num_render_tasks_executed,
        current_submit_render_pass_count,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tasks_adjust_blockers_on_insert_before_last(
    dag_len_before: usize,
    blocker_indices: *mut i32,
    blocker_count: usize,
) -> bool {
    if blocker_indices.is_null() || blocker_count == 0 {
        return false;
    }
    drawing_manager::adjust_blockers_on_insert_before_last(
        dag_len_before,
        slice::from_raw_parts_mut(blocker_indices, blocker_count),
    )
}

#[repr(C)]
pub struct FfiResolveAndMipmapPlan {
    pub resolve_msaa: bool,
    pub regenerate_mipmaps: bool,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tasks_plan_resolve_and_mipmap(
    is_instantiated: bool,
    requires_manual_msaa_resolve: bool,
    is_msaa_dirty: bool,
    is_texture_proxy: bool,
    mipmaps_are_dirty: bool,
    out_plan: *mut FfiResolveAndMipmapPlan,
) {
    if out_plan.is_null() {
        return;
    }
    let p = drawing_manager::plan_resolve_and_mipmap(
        is_instantiated,
        requires_manual_msaa_resolve,
        is_msaa_dirty,
        is_texture_proxy,
        mipmaps_are_dirty,
    );
    *out_plan = FfiResolveAndMipmapPlan {
        resolve_msaa: p.resolve_msaa,
        regenerate_mipmaps: p.regenerate_mipmaps,
    };
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_tasks_should_create_texture_resolve_task(
    requires_manual_msaa_resolve: bool,
    is_msaa_dirty: bool,
    has_last_task: bool,
    last_task_is_closed: bool,
) -> bool {
    drawing_manager::should_create_texture_resolve_task(
        requires_manual_msaa_resolve,
        is_msaa_dirty,
        has_last_task,
        last_task_is_closed,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_tasks_plan_wait_task_placement(
    has_active_ops_task: bool,
    active_ops_task_target_matches_proxy: bool,
) -> i32 {
    drawing_manager::plan_wait_task_placement(
        has_active_ops_task,
        active_ops_task_target_matches_proxy,
    ) as i32
}

#[repr(C)]
pub struct FfiDdlReplayTargetDirtyPlan {
    pub mark_msaa_dirty: bool,
    pub native_msaa_dirty_rect: [i32; 4],
    pub mark_mipmaps_dirty: bool,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tasks_plan_ddl_replay_target_dirty(
    ddl_target_msaa_dirty: bool,
    ddl_origin_bottom_left: bool,
    ddl_backing_store_height: i32,
    ddl_msaa_dirty_rect4: *const i32,
    new_dest_is_mipmapped_texture: bool,
    out_plan: *mut FfiDdlReplayTargetDirtyPlan,
) {
    if ddl_msaa_dirty_rect4.is_null() || out_plan.is_null() {
        return;
    }
    let rect = irect_from_4(&*(ddl_msaa_dirty_rect4 as *const [i32; 4]));
    let p = drawing_manager::plan_ddl_replay_target_dirty(
        ddl_target_msaa_dirty,
        ddl_origin_bottom_left,
        ddl_backing_store_height,
        rect,
        new_dest_is_mipmapped_texture,
    );
    *out_plan = FfiDdlReplayTargetDirtyPlan {
        mark_msaa_dirty: p.mark_msaa_dirty,
        native_msaa_dirty_rect: irect_to_4(p.native_msaa_dirty_rect),
        mark_mipmaps_dirty: p.mark_mipmaps_dirty,
    };
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FfiDagTaskValidateInfo {
    pub is_active_ops_task: bool,
    pub is_closed: bool,
    pub is_active_resolve_task: bool,
    pub is_atlas: bool,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tasks_validate_dag_state(
    has_active_ops_task: bool,
    tasks: *const FfiDagTaskValidateInfo,
    count: usize,
) -> bool {
    let slice_ref = if tasks.is_null() || count == 0 {
        &[][..]
    } else {
        slice::from_raw_parts(tasks, count)
    };
    let infos: Vec<DagTaskValidateInfo> = slice_ref
        .iter()
        .map(|t| DagTaskValidateInfo {
            is_active_ops_task: t.is_active_ops_task,
            is_closed: t.is_closed,
            is_active_resolve_task: t.is_active_resolve_task,
            is_atlas: t.is_atlas,
        })
        .collect();
    drawing_manager::validate_dag_state(has_active_ops_task, &infos)
}

// ============================================================================
// 6. Contexts (Base, ThreadSafeProxy, Image, Recording, Direct, Priv)
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_tasks_next_thread_safe_proxy_id() -> u32 {
    contexts::next_thread_safe_proxy_id()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_tasks_next_direct_context_id() -> u32 {
    contexts::next_direct_context_id()
}

#[repr(C)]
pub struct FfiCharacterizationPreCheckInput {
    pub backend_format_valid: bool,
    pub format_backend: u32,
    pub width: i32,
    pub height: i32,
    pub max_render_target_size: i32,
    pub mipmap_support: bool,
    pub requested_mipmapped: bool,
    pub will_use_gl_fbo0: bool,
    pub is_textureable: bool,
    pub vk_rt_supports_input_attachment: bool,
    pub for_vulkan_secondary_cb: bool,
}

#[repr(C)]
pub struct FfiCharacterizationPreCheckResult {
    pub valid: bool,
    pub effective_mipmapped: bool,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tasks_precheck_characterization(
    inp: *const FfiCharacterizationPreCheckInput,
    out_res: *mut FfiCharacterizationPreCheckResult,
) {
    if inp.is_null() || out_res.is_null() {
        return;
    }
    let i = &*inp;
    let r = contexts::precheck_characterization(CharacterizationPreCheckInput {
        backend_format_valid: i.backend_format_valid,
        format_backend: BackendApi::from_u32(i.format_backend),
        width: i.width,
        height: i.height,
        max_render_target_size: i.max_render_target_size,
        mipmap_support: i.mipmap_support,
        requested_mipmapped: i.requested_mipmapped,
        will_use_gl_fbo0: i.will_use_gl_fbo0,
        is_textureable: i.is_textureable,
        vk_rt_supports_input_attachment: i.vk_rt_supports_input_attachment,
        for_vulkan_secondary_cb: i.for_vulkan_secondary_cb,
    });
    *out_res = FfiCharacterizationPreCheckResult {
        valid: r.valid,
        effective_mipmapped: r.effective_mipmapped,
    };
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_tasks_postcheck_characterization(
    color_type_and_format_compatible: bool,
    format_renderable: bool,
    resolved_sample_cnt: i32,
    is_textureable: bool,
    format_texturable: bool,
    is_vulkan_backend: bool,
    vulkan_characterization_valid: bool,
) -> bool {
    contexts::postcheck_characterization(
        color_type_and_format_compatible,
        format_renderable,
        resolved_sample_cnt,
        is_textureable,
        format_texturable,
        is_vulkan_backend,
        vulkan_characterization_valid,
    )
}

#[repr(C)]
pub struct FfiRecordingContextInitConfig {
    pub gpu_path_renderers_mask: u32,
    pub reduce_ops_task_splitting: bool,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tasks_solve_recording_context_init(
    initial_gpu_path_renderers: u32,
    disable_distance_field_paths: bool,
    caps_avoid_reordering_render_tasks: bool,
    opt_reduce_ops_task_splitting: i32,
    out_cfg: *mut FfiRecordingContextInitConfig,
) {
    if out_cfg.is_null() {
        return;
    }
    let c = contexts::solve_recording_context_init(
        initial_gpu_path_renderers,
        disable_distance_field_paths,
        caps_avoid_reordering_render_tasks,
        ContextEnable::from_i32(opt_reduce_ops_task_splitting),
    );
    *out_cfg = FfiRecordingContextInitConfig {
        gpu_path_renderers_mask: c.gpu_path_renderers_mask,
        reduce_ops_task_splitting: c.reduce_ops_task_splitting,
    };
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_tasks_format_recording_context_stats(
    num_path_masks_generated: i32,
    num_path_mask_cache_hits: i32,
    cb: Option<FfiStrCallback>,
    ctx: *mut c_void,
) {
    let s = contexts::format_recording_context_stats(
        num_path_masks_generated,
        num_path_mask_cache_hits,
    );
    emit_str(cb, ctx, &s);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tasks_format_dmsaa_stats_dump(
    num_render_passes: i32,
    num_multisample_render_passes: i32,
    trigger_names: *const *const c_char,
    trigger_counts: *const i32,
    trigger_len: usize,
    cb: Option<FfiStrCallback>,
    ctx: *mut c_void,
) {
    let mut triggers: Vec<(&str, i32)> = Vec::with_capacity(trigger_len);
    if !trigger_names.is_null() && !trigger_counts.is_null() && trigger_len > 0 {
        let names = slice::from_raw_parts(trigger_names, trigger_len);
        let counts = slice::from_raw_parts(trigger_counts, trigger_len);
        for i in 0..trigger_len {
            triggers.push((cstr_to_str(names[i]), counts[i]));
        }
    }
    let s = contexts::format_dmsaa_stats_dump(
        num_render_passes,
        num_multisample_render_passes,
        &triggers,
    );
    emit_str(cb, ctx, &s);
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_tasks_plan_make_sc(
    abandoned: bool,
    is_render_target_proxy: bool,
    alpha_type: i32,
) -> i32 {
    contexts::plan_make_sc(abandoned, is_render_target_proxy, AlphaType::from_i32(alpha_type))
        as i32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_tasks_sfc_uses_draw_context(alpha_type: i32) -> bool {
    contexts::sfc_uses_draw_context(AlphaType::from_i32(alpha_type))
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_tasks_allow_glyph_atlas_multitexturing(
    option_allow_multiple: i32,
    float_is_32_bits: bool,
    integer_support: bool,
) -> bool {
    contexts::allow_glyph_atlas_multitexturing(
        ContextEnable::from_i32(option_allow_multiple),
        float_is_32_bits,
        integer_support,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_tasks_should_delete_backend_texture(
    abandoned: bool,
    backend: u32,
    backend_tex_valid: bool,
) -> bool {
    contexts::should_delete_backend_texture(abandoned, BackendApi::from_u32(backend), backend_tex_valid)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_tasks_should_reset_gl_texture_bindings(
    abandoned: bool,
    backend: u32,
) -> bool {
    contexts::should_reset_gl_texture_bindings(abandoned, BackendApi::from_u32(backend))
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_tasks_should_sync_outstanding_gpu_work(
    has_gpu: bool,
    abandoned: bool,
    should_execute_while_abandoned: bool,
) -> bool {
    contexts::should_sync_outstanding_gpu_work(has_gpu, abandoned, should_execute_while_abandoned)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_tasks_validate_update_backend_texture_levels(
    has_src_data: bool,
    num_levels: i32,
    has_mipmaps: bool,
    computed_mip_level_count: i32,
) -> bool {
    contexts::validate_update_backend_texture_levels(
        has_src_data,
        num_levels,
        has_mipmaps,
        computed_mip_level_count,
    )
}

#[repr(C)]
pub struct FfiFlushFailureProcsPlan {
    pub call_submitted_proc_false: bool,
    pub call_finished_with_stats_proc: bool,
    pub call_finished_proc: bool,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tasks_plan_flush_info_failure_procs(
    has_submitted_proc: bool,
    has_finished_with_stats_proc: bool,
    has_finished_proc: bool,
    out_plan: *mut FfiFlushFailureProcsPlan,
) {
    if out_plan.is_null() {
        return;
    }
    let p = contexts::plan_flush_info_failure_procs(
        has_submitted_proc,
        has_finished_with_stats_proc,
        has_finished_proc,
    );
    *out_plan = FfiFlushFailureProcsPlan {
        call_submitted_proc_false: p.call_submitted_proc_false,
        call_finished_with_stats_proc: p.call_finished_with_stats_proc,
        call_finished_proc: p.call_finished_proc,
    };
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tasks_fill_pm_upm_test_pattern(
    dst: *mut u32,
    len_u32: usize,
) {
    if dst.is_null() || len_u32 == 0 {
        return;
    }
    contexts::fill_pm_upm_test_pattern(slice::from_raw_parts_mut(dst, len_u32));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tasks_verify_pm_upm_round_trip(
    first_read: *const u32,
    second_read: *const u32,
    len_u32: usize,
) -> bool {
    if first_read.is_null() || second_read.is_null() || len_u32 == 0 {
        return false;
    }
    contexts::verify_pm_upm_round_trip(
        slice::from_raw_parts(first_read, len_u32),
        slice::from_raw_parts(second_read, len_u32),
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tasks_get_to_premul_sksl(
    out_len: *mut usize,
) -> *const c_char {
    if !out_len.is_null() {
        *out_len = contexts::TO_PREMUL_SKSL.len();
    }
    contexts::TO_PREMUL_SKSL.as_ptr() as *const c_char
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tasks_get_to_unpremul_sksl(
    out_len: *mut usize,
) -> *const c_char {
    if !out_len.is_null() {
        *out_len = contexts::TO_UNPREMUL_SKSL.len();
    }
    contexts::TO_UNPREMUL_SKSL.as_ptr() as *const c_char
}

// ============================================================================
// 7. DDL (GrDDLContext, GrDDLTask, GrDeferredDisplayList, Recorder)
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_tasks_backend_supports_ddl_program_recording(
    backend: u32,
) -> bool {
    ddl::backend_supports_ddl_program_recording(BackendApi::from_u32(backend))
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_tasks_ddl_program_map_new() -> *mut c_void {
    Box::into_raw(Box::new(ProgramInfoLruMap::with_default_capacity())) as *mut c_void
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tasks_ddl_program_map_free(handle: *mut c_void) {
    if !handle.is_null() {
        drop(Box::from_raw(handle as *mut ProgramInfoLruMap));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tasks_ddl_program_map_add(
    handle: *mut c_void,
    desc_bytes: *const u8,
    desc_len: usize,
    program_info_ptr: usize,
) -> bool {
    if handle.is_null() || desc_bytes.is_null() {
        return false;
    }
    let map = &mut *(handle as *mut ProgramInfoLruMap);
    let key = slice::from_raw_parts(desc_bytes, desc_len);
    map.add(key, program_info_ptr)
}

/// Callback invoked for each entry in `ProgramInfoLruMap` in head-to-tail LRU order.
pub type FfiDdlProgramMapEntryCb = extern "C" fn(
    ctx: *mut c_void,
    desc_bytes: *const u8,
    desc_len: usize,
    program_info_ptr: usize,
);

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tasks_ddl_program_map_foreach(
    handle: *const c_void,
    cb: Option<FfiDdlProgramMapEntryCb>,
    ctx: *mut c_void,
) {
    if handle.is_null() {
        return;
    }
    let map = &*(handle as *const ProgramInfoLruMap);
    if let Some(f) = cb {
        for (k, v) in map.iter_head_to_tail() {
            f(ctx, k.as_ptr(), k.len(), v);
        }
    }
}

#[repr(C)]
pub struct FfiDdlRecorderInitInput {
    pub characterization_valid: bool,
    pub backend: u32,
    pub uses_gl_fbo0: bool,
    pub is_textureable: bool,
    pub vk_rt_supports_input_attachment: bool,
    pub vulkan_secondary_cb_compatible: bool,
    pub bottom_left_origin: bool,
    pub sample_count: i32,
    pub caps_msaa_resolves_automatically: bool,
}

#[repr(C)]
pub struct FfiDdlRecorderInitPlan {
    pub valid: bool,
    pub surface_flags: u32,
    pub include_texture_info: bool,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_tasks_plan_ddl_recorder_init(
    inp: *const FfiDdlRecorderInitInput,
    out_plan: *mut FfiDdlRecorderInitPlan,
) {
    if inp.is_null() || out_plan.is_null() {
        return;
    }
    let i = &*inp;
    let p = ddl::plan_ddl_recorder_init(DdlRecorderInitInput {
        characterization_valid: i.characterization_valid,
        backend: BackendApi::from_u32(i.backend),
        uses_gl_fbo0: i.uses_gl_fbo0,
        is_textureable: i.is_textureable,
        vk_rt_supports_input_attachment: i.vk_rt_supports_input_attachment,
        vulkan_secondary_cb_compatible: i.vulkan_secondary_cb_compatible,
        bottom_left_origin: i.bottom_left_origin,
        sample_count: i.sample_count,
        caps_msaa_resolves_automatically: i.caps_msaa_resolves_automatically,
    });
    *out_plan = FfiDdlRecorderInitPlan {
        valid: p.valid,
        surface_flags: p.surface_flags,
        include_texture_info: p.include_texture_info,
    };
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_tasks_program_iterator_can_compile(
    has_direct_context: bool,
    index: i32,
    program_data_count: usize,
) -> bool {
    ddl::program_iterator_can_compile(has_direct_context, index, program_data_count)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_tasks_program_iterator_done(
    index: i32,
    program_data_count: usize,
) -> bool {
    ddl::program_iterator_done(index, program_data_count)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_tasks_format_ddl_subtask_label(
    index: i32,
    total: i32,
    cb: Option<FfiStrCallback>,
    ctx: *mut c_void,
) {
    let s = ddl::format_ddl_subtask_label(index, total);
    emit_str(cb, ctx, &s);
}
