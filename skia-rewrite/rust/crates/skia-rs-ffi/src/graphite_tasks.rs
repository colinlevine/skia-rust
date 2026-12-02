//! C++/Rust FFI exports for Phase 4B Module P4.23 (`skia-rs-graphite-tasks`).
//!
//! Thin `extern "C"` wrappers delegating all algorithmic logic to `#![forbid(unsafe_code)]`
//! crate `skia_rs_graphite_tasks`.

use core::ffi::{c_char, c_void, CStr};
use core::ptr;
use core::slice;

use skia_rs_geometry::{IPoint, IRect, ISize};
use skia_rs_gpu_shared::data_utils::TextureCompressionType;
use skia_rs_gpu_shared::swizzle::Swizzle;

use skia_rs_graphite_tasks::command_buffer;
use skia_rs_graphite_tasks::compute::{
    self, BindingIndexAssigner, ComputeResourceDesc, ComputeResourceType, DataFlow, ResourcePolicy,
    SlotResourceKind,
};
use skia_rs_graphite_tasks::draw_context;
use skia_rs_graphite_tasks::draw_list::{self, SortKey};
use skia_rs_graphite_tasks::draw_list_layer;
use skia_rs_graphite_tasks::draw_writer::{self, BufferBinding};
use skia_rs_graphite_tasks::queue_manager;
use skia_rs_graphite_tasks::render_pass_desc::{
    AttachmentDesc, RenderPassDesc, RenderPassMakeParams,
};
use skia_rs_graphite_tasks::tasks::{self, ComputeTaskStep};
use skia_rs_graphite_tasks::types::{
    AttachmentSizePolicy, BarrierType, DstReadStrategy, LoadOp, PrimitiveType, SampleCount,
    StoreOp, TaskStatus, INVALID_GEN_ID,
};
use skia_rs_graphite_tasks::work_submission::{self, GpuStats};

// ============================================================================
// Helpers & FFI POD structs
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct FfiIRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl From<FfiIRect> for IRect {
    #[inline]
    fn from(r: FfiIRect) -> Self {
        Self {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        }
    }
}

impl From<IRect> for FfiIRect {
    #[inline]
    fn from(r: IRect) -> Self {
        Self {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct FfiIPoint {
    pub x: i32,
    pub y: i32,
}

impl From<FfiIPoint> for IPoint {
    #[inline]
    fn from(p: FfiIPoint) -> Self {
        Self { x: p.x, y: p.y }
    }
}

impl From<IPoint> for FfiIPoint {
    #[inline]
    fn from(p: IPoint) -> Self {
        Self { x: p.x, y: p.y }
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct FfiISize {
    pub width: i32,
    pub height: i32,
}

impl From<FfiISize> for ISize {
    #[inline]
    fn from(s: FfiISize) -> Self {
        Self {
            width: s.width,
            height: s.height,
        }
    }
}

impl From<ISize> for FfiISize {
    #[inline]
    fn from(s: ISize) -> Self {
        Self {
            width: s.width,
            height: s.height,
        }
    }
}

unsafe fn write_str_to_c(s: &str, out_buf: *mut u8, out_cap: usize) -> usize {
    let bytes = s.as_bytes();
    if !out_buf.is_null() && out_cap > 0 {
        let n = bytes.len().min(out_cap);
        ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, n);
    }
    bytes.len()
}

unsafe fn cstr_to_str<'a>(p: *const c_char) -> &'a str {
    if p.is_null() {
        ""
    } else {
        CStr::from_ptr(p).to_str().unwrap_or("")
    }
}

// ============================================================================
// 1. RenderPassDesc (`src/gpu/graphite/RenderPassDesc.cpp`)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiAttachmentDesc {
    pub format: u8,
    pub load_op: u8,
    pub store_op: u8,
    pub sample_count: u8,
}

impl FfiAttachmentDesc {
    fn to_rust(self) -> AttachmentDesc {
        AttachmentDesc {
            format: self.format,
            load_op: LoadOp::from_u8(self.load_op).unwrap_or(LoadOp::Discard),
            store_op: StoreOp::from_u8(self.store_op).unwrap_or(StoreOp::Discard),
            sample_count: SampleCount::from_u8(self.sample_count).unwrap_or(SampleCount::S1),
        }
    }

    fn from_rust(a: AttachmentDesc) -> Self {
        Self {
            format: a.format,
            load_op: a.load_op as u8,
            store_op: a.store_op as u8,
            sample_count: a.sample_count as u8,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiRenderPassDesc {
    pub color_attachment: FfiAttachmentDesc,
    pub color_resolve_attachment: FfiAttachmentDesc,
    pub depth_stencil_attachment: FfiAttachmentDesc,
    pub write_swizzle_key: u16,
    pub sample_count: u8,
    pub dst_read_strategy: u8,
    pub clear_color: [f32; 4],
    pub clear_depth: f32,
    pub clear_stencil: u32,
}

impl FfiRenderPassDesc {
    fn to_rust(self) -> RenderPassDesc {
        RenderPassDesc {
            color_attachment: self.color_attachment.to_rust(),
            color_resolve_attachment: self.color_resolve_attachment.to_rust(),
            depth_stencil_attachment: self.depth_stencil_attachment.to_rust(),
            write_swizzle: Swizzle::from_key(self.write_swizzle_key),
            sample_count: SampleCount::from_u8(self.sample_count).unwrap_or(SampleCount::S1),
            dst_read_strategy: DstReadStrategy::from_u8(self.dst_read_strategy)
                .unwrap_or(DstReadStrategy::NoneRequired),
            clear_color: self.clear_color,
            clear_depth: self.clear_depth,
            clear_stencil: self.clear_stencil,
        }
    }

    fn from_rust(d: RenderPassDesc) -> Self {
        Self {
            color_attachment: FfiAttachmentDesc::from_rust(d.color_attachment),
            color_resolve_attachment: FfiAttachmentDesc::from_rust(d.color_resolve_attachment),
            depth_stencil_attachment: FfiAttachmentDesc::from_rust(d.depth_stencil_attachment),
            write_swizzle_key: d.write_swizzle.as_key(),
            sample_count: d.sample_count as u8,
            dst_read_strategy: d.dst_read_strategy as u8,
            clear_color: d.clear_color,
            clear_depth: d.clear_depth,
            clear_stencil: d.clear_stencil,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiRenderPassMakeParams {
    pub color_format: u8,
    pub target_sample_count: u8,
    pub compatible_msaa_sample_count: u8,
    pub msaa_render_to_single_sampled: bool,
    pub avoid_depth_mode: bool,
    pub load_op: u8,
    pub store_op: u8,
    pub dst_read_strategy: u8,
    pub depth_stencil_flags: u32,
    pub clear_color: [f32; 4],
    pub requires_msaa: bool,
    pub write_swizzle_key: u16,
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_tasks_attachment_is_compatible(
    desc: FfiAttachmentDesc,
    view_format: u8,
    sample_count: u8,
) -> bool {
    let sc = SampleCount::from_u8(sample_count).unwrap_or(SampleCount::S1);
    desc.to_rust().is_compatible(view_format, sc)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_tasks_attachment_to_string(
    desc: FfiAttachmentDesc,
    format_name: *const c_char,
    out_buf: *mut u8,
    out_cap: usize,
) -> usize {
    let name = cstr_to_str(format_name);
    let s = desc.to_rust().to_string_with_name(name);
    write_str_to_c(&s, out_buf, out_cap)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_tasks_render_pass_desc_make(
    params: *const FfiRenderPassMakeParams,
    ds_format_cb: Option<extern "C" fn(*mut c_void, u32) -> u8>,
    cb_ctx: *mut c_void,
    out_desc: *mut FfiRenderPassDesc,
) {
    if params.is_null() || out_desc.is_null() {
        return;
    }
    let p = &*params;
    let rust_params = RenderPassMakeParams {
        color_format: p.color_format,
        target_sample_count: SampleCount::from_u8(p.target_sample_count)
            .unwrap_or(SampleCount::S1),
        compatible_msaa_sample_count: SampleCount::from_u8(p.compatible_msaa_sample_count)
            .unwrap_or(SampleCount::S1),
        msaa_render_to_single_sampled: p.msaa_render_to_single_sampled,
        avoid_depth_mode: p.avoid_depth_mode,
        load_op: LoadOp::from_u8(p.load_op).unwrap_or(LoadOp::Discard),
        store_op: StoreOp::from_u8(p.store_op).unwrap_or(StoreOp::Store),
        depth_stencil_flags: p.depth_stencil_flags,
        clear_color: p.clear_color,
        requires_msaa: p.requires_msaa,
        write_swizzle: Swizzle::from_key(p.write_swizzle_key),
        dst_read_strategy: DstReadStrategy::from_u8(p.dst_read_strategy)
            .unwrap_or(DstReadStrategy::NoneRequired),
    };
    let desc = RenderPassDesc::make(rust_params, |flags| {
        if let Some(cb) = ds_format_cb {
            cb(cb_ctx, flags)
        } else {
            0
        }
    });
    *out_desc = FfiRenderPassDesc::from_rust(desc);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_tasks_render_pass_desc_to_string(
    desc: *const FfiRenderPassDesc,
    color_name: *const c_char,
    resolve_name: *const c_char,
    ds_name: *const c_char,
    out_buf: *mut u8,
    out_cap: usize,
) -> usize {
    if desc.is_null() {
        return 0;
    }
    let s = (*desc).to_rust().to_string_with_names(
        cstr_to_str(color_name),
        cstr_to_str(resolve_name),
        cstr_to_str(ds_name),
    );
    write_str_to_c(&s, out_buf, out_cap)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_tasks_render_pass_desc_to_pipeline_label(
    desc: *const FfiRenderPassDesc,
    color_name: *const c_char,
    ds_name: *const c_char,
    out_buf: *mut u8,
    out_cap: usize,
) -> usize {
    if desc.is_null() {
        return 0;
    }
    let s = (*desc)
        .to_rust()
        .to_pipeline_label_with_names(cstr_to_str(color_name), cstr_to_str(ds_name));
    write_str_to_c(&s, out_buf, out_cap)
}

// ============================================================================
// 2. CommandBuffer (`src/gpu/graphite/CommandBuffer.cpp`)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiRenderPassPlan {
    pub skip_pass: bool,
    pub render_area_bounds: FfiIRect,
    pub dst_read_bounds: FfiIRect,
    pub viewport: FfiIRect,
    pub total_commands: i32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_tasks_cb_set_replay_translation_and_clip(
    translation: FfiIPoint,
    clip: FfiIRect,
    render_target_bounds: FfiIRect,
    out_rt_bounds: *mut FfiIRect,
) -> bool {
    let res = command_buffer::compute_replay_translation_and_clip(
        translation.into(),
        clip.into(),
        render_target_bounds.into(),
    );
    if !out_rt_bounds.is_null() {
        *out_rt_bounds = res.render_target_bounds.into();
    }
    res.has_intersection
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_tasks_cb_plan_render_pass(
    draw_pass_bounds: *const FfiIRect,
    draw_pass_cmd_counts: *const i32,
    draw_pass_count: usize,
    color_load_op: u8,
    render_target_bounds: FfiIRect,
    replay_translation: FfiIPoint,
    dst_read_bounds_in: FfiIRect,
    has_dst_copy: bool,
    dst_copy_dims: FfiISize,
    viewport_dims: FfiISize,
    out_plan: *mut FfiRenderPassPlan,
) {
    if out_plan.is_null() {
        return;
    }
    let mut bounds_vec = Vec::with_capacity(draw_pass_count);
    let mut counts_vec = Vec::with_capacity(draw_pass_count);
    if !draw_pass_bounds.is_null() && !draw_pass_cmd_counts.is_null() && draw_pass_count > 0 {
        let bs = slice::from_raw_parts(draw_pass_bounds, draw_pass_count);
        let cs = slice::from_raw_parts(draw_pass_cmd_counts, draw_pass_count);
        for i in 0..draw_pass_count {
            bounds_vec.push(IRect::from(bs[i]));
            counts_vec.push(cs[i]);
        }
    }
    let plan = command_buffer::plan_render_pass(
        &bounds_vec,
        &counts_vec,
        LoadOp::from_u8(color_load_op).unwrap_or(LoadOp::Load),
        render_target_bounds.into(),
        replay_translation.into(),
        dst_read_bounds_in.into(),
        if has_dst_copy {
            Some(dst_copy_dims.into())
        } else {
            None
        },
        viewport_dims.into(),
    );
    *out_plan = FfiRenderPassPlan {
        skip_pass: plan.skip_pass,
        render_area_bounds: plan.render_area_bounds.into(),
        dst_read_bounds: plan.dst_read_bounds.into(),
        viewport: plan.viewport.into(),
        total_commands: plan.total_commands,
    };
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_tasks_cb_validate_copy_t2t(
    src_protected: bool,
    dst_protected: bool,
) -> bool {
    command_buffer::validate_copy_texture_to_texture(src_protected, dst_protected)
}

// ============================================================================
// 3. GpuWorkSubmission (`src/gpu/graphite/GpuWorkSubmission.cpp`)
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_graphite_tasks_submission_is_finished(
    backend_is_finished: bool,
    has_async_map_counter: bool,
    async_map_counter_unique: bool,
) -> bool {
    work_submission::is_submission_finished(
        backend_is_finished,
        has_async_map_counter,
        async_map_counter_unique,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_tasks_submission_merge_gpu_stats(
    has_unprotected: bool,
    unprotected: GpuStats,
    has_protected: bool,
    protected: GpuStats,
    out_stats: *mut GpuStats,
) -> bool {
    let merged = work_submission::merge_gpu_stats(
        if has_unprotected {
            Some(unprotected)
        } else {
            None
        },
        if has_protected { Some(protected) } else { None },
    );
    match merged {
        Some(s) => {
            if !out_stats.is_null() {
                *out_stats = s;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_tasks_submission_finished_proc_action(
    success: bool,
    has_stats: bool,
) -> u32 {
    work_submission::decide_finished_proc_action(success, has_stats) as u32
}

// ============================================================================
// 4. QueueManager (`src/gpu/graphite/QueueManager.cpp`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_tasks_qm_filter_gpu_stats_flags(
    requested: u32,
    supported: u32,
    out_active: *mut u32,
    out_unsupported: *mut u32,
) {
    let f = queue_manager::filter_gpu_stats_flags(requested, supported);
    if !out_active.is_null() {
        *out_active = f.active;
    }
    if !out_unsupported.is_null() {
        *out_unsupported = f.unsupported;
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_tasks_qm_check_recording_order(
    recorder_id: u32,
    has_prev: bool,
    prev_id: u32,
    unique_id: u32,
) -> bool {
    if recorder_id == INVALID_GEN_ID {
        return true;
    }
    !has_prev || unique_id == prev_id.wrapping_add(1)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_tasks_qm_decide_submit(
    has_unprotected_cb: bool,
    has_protected_cb: bool,
    has_callback: bool,
    has_outstanding_submissions: bool,
) -> u32 {
    queue_manager::decide_submit_disposition(
        has_unprotected_cb,
        has_protected_cb,
        has_callback,
        has_outstanding_submissions,
    ) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_tasks_qm_has_pending_work(
    has_unprotected_cb: bool,
    has_protected_cb: bool,
) -> bool {
    queue_manager::has_pending_gpu_work(has_unprotected_cb, has_protected_cb)
}

// ============================================================================
// 5. ComputeStep & DispatchGroup (`src/gpu/graphite/compute/*.cpp`)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiComputeResourceDesc {
    pub res_type: u32,
    pub flow: u32,
    pub policy: u32,
    pub slot: i32,
}

impl FfiComputeResourceDesc {
    fn to_rust(self) -> ComputeResourceDesc {
        ComputeResourceDesc {
            res_type: ComputeResourceType::from_u32(self.res_type)
                .unwrap_or(ComputeResourceType::StorageBuffer),
            flow: DataFlow::from_u32(self.flow).unwrap_or(DataFlow::Private),
            policy: ResourcePolicy::from_u32(self.policy).unwrap_or(ResourcePolicy::None),
            slot: self.slot,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiBindingAssigner {
    pub separate_sampler: bool,
    pub textures_use_distinct_idx_ranges: bool,
    pub buffer_or_global_index: u32,
    pub tex_index: u32,
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_tasks_compute_step_next_id() -> u32 {
    compute::next_compute_step_id()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_tasks_compute_step_validate_slots(
    descs: *const FfiComputeResourceDesc,
    count: usize,
) -> bool {
    if descs.is_null() || count == 0 {
        return true;
    }
    let slice = slice::from_raw_parts(descs, count);
    let rust_descs: Vec<ComputeResourceDesc> = slice.iter().map(|d| d.to_rust()).collect();
    compute::validate_compute_step_slots(&rust_descs)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_tasks_dispatch_plan_resource_slot_action(
    desc: FfiComputeResourceDesc,
    existing_slot_kind: u32,
) -> u32 {
    let kind = SlotResourceKind::from_u32(existing_slot_kind).unwrap_or(SlotResourceKind::Empty);
    compute::plan_resource_slot_action(desc.to_rust(), kind) as u32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_tasks_dispatch_assigner_next_sampler(
    assigner: *mut FfiBindingAssigner,
) -> u32 {
    if assigner.is_null() {
        return 0;
    }
    let a = &mut *assigner;
    let mut state = BindingIndexAssigner {
        separate_sampler: a.separate_sampler,
        textures_use_distinct_idx_ranges: a.textures_use_distinct_idx_ranges,
        buffer_or_global_index: a.buffer_or_global_index,
        tex_index: a.tex_index,
    };
    let idx = state.next_sampler_binding_index();
    a.buffer_or_global_index = state.buffer_or_global_index;
    a.tex_index = state.tex_index;
    idx
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_tasks_dispatch_assigner_next_buffer(
    assigner: *mut FfiBindingAssigner,
) -> u32 {
    if assigner.is_null() {
        return 0;
    }
    let a = &mut *assigner;
    let mut state = BindingIndexAssigner {
        separate_sampler: a.separate_sampler,
        textures_use_distinct_idx_ranges: a.textures_use_distinct_idx_ranges,
        buffer_or_global_index: a.buffer_or_global_index,
        tex_index: a.tex_index,
    };
    let idx = state.next_buffer_binding_index();
    a.buffer_or_global_index = state.buffer_or_global_index;
    a.tex_index = state.tex_index;
    idx
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_tasks_dispatch_assigner_next_texture(
    assigner: *mut FfiBindingAssigner,
) -> u32 {
    if assigner.is_null() {
        return 0;
    }
    let a = &mut *assigner;
    let mut state = BindingIndexAssigner {
        separate_sampler: a.separate_sampler,
        textures_use_distinct_idx_ranges: a.textures_use_distinct_idx_ranges,
        buffer_or_global_index: a.buffer_or_global_index,
        tex_index: a.tex_index,
    };
    let idx = state.next_texture_binding_index();
    a.buffer_or_global_index = state.buffer_or_global_index;
    a.tex_index = state.tex_index;
    idx
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_tasks_dispatch_should_append_pipeline(
    has_last: bool,
    last_unique_id: u32,
    step_unique_id: u32,
) -> bool {
    compute::should_append_compute_pipeline(
        if has_last { Some(last_unique_id) } else { None },
        step_unique_id,
    )
}

// ============================================================================
// 6. DrawContext (`src/gpu/graphite/draw/DrawContext.cpp`)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiDrawContextFlushPlan {
    pub should_snap_pass: bool,
    pub ds_flags: u32,
    pub draw_pass_dst_read_strategy: u8,
    pub needs_dst_copy: bool,
    pub dst_copy_bounds: FfiIRect,
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_tasks_draw_context_validate_make(
    has_target: bool,
    alpha_type: i32,
    allow_unpremul: bool,
    is_renderable: bool,
    color_type_format_compatible: bool,
) -> bool {
    draw_context::validate_draw_context_make(
        has_target,
        alpha_type,
        allow_unpremul,
        is_renderable,
        color_type_format_compatible,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_tasks_draw_context_compute_barrier(
    dst_read_strategy: u8,
    usage: u8,
    supports_hw_advanced_blend: bool,
    advanced_blends_require_barrier: bool,
) -> u8 {
    let strat = DstReadStrategy::from_u8(dst_read_strategy).unwrap_or(DstReadStrategy::NoneRequired);
    draw_context::compute_barrier_before_draws(
        strat,
        usage,
        supports_hw_advanced_blend,
        advanced_blends_require_barrier,
    ) as u8
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_tasks_draw_context_plan_flush(
    modifies_target: bool,
    render_step_count: i32,
    avoid_depth: bool,
    initial_ds_flags: u32,
    draws_read_dst: bool,
    ctx_dst_read_strategy: u8,
    dst_read_bounds_round_out: FfiIRect,
    out_plan: *mut FfiDrawContextFlushPlan,
) {
    if out_plan.is_null() {
        return;
    }
    let strat =
        DstReadStrategy::from_u8(ctx_dst_read_strategy).unwrap_or(DstReadStrategy::NoneRequired);
    let plan = draw_context::plan_draw_context_flush(
        modifies_target,
        render_step_count,
        avoid_depth,
        initial_ds_flags,
        draws_read_dst,
        strat,
        dst_read_bounds_round_out.into(),
    );
    *out_plan = FfiDrawContextFlushPlan {
        should_snap_pass: plan.should_snap_pass,
        ds_flags: plan.ds_flags,
        draw_pass_dst_read_strategy: plan.draw_pass_dst_read_strategy as u8,
        needs_dst_copy: plan.needs_dst_copy,
        dst_copy_bounds: plan.dst_copy_bounds.into(),
    };
}

// ============================================================================
// 7. DrawList, DrawListLayer & DrawPass
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiDrawStepStatePlan {
    pub pipeline_change: bool,
    pub texture_bindings_change: bool,
    pub state_change: bool,
    pub writer_transition: u32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_tasks_draw_list_sort_keys(
    keys: *mut SortKey,
    count: usize,
) {
    if keys.is_null() || count <= 1 {
        return;
    }
    let slice = slice::from_raw_parts_mut(keys, count);
    draw_list::sort_draw_keys(slice);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_tasks_draw_list_plan_step(
    pipeline_index: u32,
    last_pipeline: u32,
    uniform_binding_change: bool,
    texture_binding_tracker_changed: bool,
    rebind_textures_on_pipeline_change: bool,
    texture_binding_index: u32,
    invalid_texture_index: u32,
    has_new_scissor: bool,
    barrier_before_draws: u8,
    paint_order_bits: u16,
    prior_paint_order_bits: u16,
    out_plan: *mut FfiDrawStepStatePlan,
) {
    if out_plan.is_null() {
        return;
    }
    let barrier = BarrierType::from_u8(barrier_before_draws).unwrap_or(BarrierType::None);
    let plan = draw_list::plan_draw_list_step(
        pipeline_index,
        last_pipeline,
        uniform_binding_change,
        texture_binding_tracker_changed,
        rebind_textures_on_pipeline_change,
        texture_binding_index,
        invalid_texture_index,
        has_new_scissor,
        barrier,
        paint_order_bits,
        prior_paint_order_bits,
    );
    *out_plan = FfiDrawStepStatePlan {
        pipeline_change: plan.pipeline_change,
        texture_bindings_change: plan.texture_bindings_change,
        state_change: plan.state_change,
        writer_transition: plan.writer_transition as u32,
    };
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_tasks_draw_list_layer_plan_step(
    bindings_are_invariant: bool,
    pipeline_index: u32,
    last_pipeline: u32,
    uniform_binding_change: bool,
    texture_binding_tracker_changed: bool,
    rebind_textures_on_pipeline_change: bool,
    texture_binding_index: u32,
    invalid_texture_index: u32,
    has_new_scissor: bool,
    barrier_before_draws: u8,
    start_of_layer: bool,
    out_plan: *mut FfiDrawStepStatePlan,
) {
    if out_plan.is_null() {
        return;
    }
    let barrier = BarrierType::from_u8(barrier_before_draws).unwrap_or(BarrierType::None);
    let plan = draw_list::plan_draw_list_layer_step(
        bindings_are_invariant,
        pipeline_index,
        last_pipeline,
        uniform_binding_change,
        texture_binding_tracker_changed,
        rebind_textures_on_pipeline_change,
        texture_binding_index,
        invalid_texture_index,
        has_new_scissor,
        barrier,
        start_of_layer,
    );
    *out_plan = FfiDrawStepStatePlan {
        pipeline_change: plan.pipeline_change,
        texture_bindings_change: plan.texture_bindings_change,
        state_change: plan.state_change,
        writer_transition: plan.writer_transition as u32,
    };
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiDrawLayerMasks {
    pub test_mask: u32,
    pub base_layer_mask: u32,
    pub depends_on_dst: bool,
    pub can_jump_to_early_layer: bool,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_tasks_draw_list_layer_compute_masks(
    renderer_ds_flags: u32,
    paint_id_valid: bool,
    usage: u8,
    avoid_depth: bool,
    barrier_before_draws: u8,
    num_render_steps: i32,
    out_masks: *mut FfiDrawLayerMasks,
) {
    if out_masks.is_null() {
        return;
    }
    let barrier = BarrierType::from_u8(barrier_before_draws).unwrap_or(BarrierType::None);
    let m = draw_list_layer::compute_draw_layer_masks(
        renderer_ds_flags,
        paint_id_valid,
        usage,
        avoid_depth,
        barrier,
        num_render_steps,
    );
    *out_masks = FfiDrawLayerMasks {
        test_mask: m.test_mask,
        base_layer_mask: m.base_layer_mask,
        depends_on_dst: m.depends_on_dst,
        can_jump_to_early_layer: m.can_jump_to_early_layer,
    };
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_tasks_draw_list_layer_compute_step_mask(
    base_layer_mask: u32,
    step_ds_flags: u32,
    step_performs_shading: bool,
    paint_id_valid: bool,
) -> u32 {
    draw_list_layer::compute_step_layer_mask(
        base_layer_mask,
        step_ds_flags,
        step_performs_shading,
        paint_id_valid,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_tasks_draw_pass_is_proxy_ready(
    is_instantiated: bool,
    is_lazy: bool,
) -> bool {
    draw_list::is_sampled_proxy_ready(is_instantiated, is_lazy)
}

// ============================================================================
// 8. DrawWriter (`src/gpu/graphite/draw/DrawWriter.cpp`)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiDrawWriterFlushPlan {
    pub skipped: bool,
    pub zero_pad_count: u32,
    pub zero_pad_bytes: u32,
    pub bind_append: bool,
    pub new_bound_append: BufferBinding,
    pub bind_static: bool,
    pub new_bound_static: BufferBinding,
    pub bind_indices: bool,
    pub new_bound_indices: BufferBinding,
    pub emit_barrier: u8,
    pub draw_kind: u32,
    pub primitive_type: u8,
    pub base_index: u32,
    pub index_or_vertex_count: u32,
    pub base_vertex: u32,
    pub base_instance: u32,
    pub instance_count: u32,
    pub clear_template_count: bool,
    pub append_offset_delta: u32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_tasks_draw_writer_plan_flush(
    render_state: u8,
    primitive_type: u8,
    barrier_to_issue: u8,
    static_stride: u32,
    append_stride: u32,
    template_count: u32,
    pending_count: u32,
    append_data: BufferBinding,
    static_data: BufferBinding,
    indices: BufferBinding,
    bound_append: BufferBinding,
    bound_static: BufferBinding,
    bound_indices: BufferBinding,
    out_plan: *mut FfiDrawWriterFlushPlan,
) {
    if out_plan.is_null() {
        return;
    }
    let prim = PrimitiveType::from_u8(primitive_type).unwrap_or(PrimitiveType::Triangles);
    let barrier = BarrierType::from_u8(barrier_to_issue).unwrap_or(BarrierType::None);
    let p = draw_writer::plan_draw_writer_flush(
        render_state,
        prim,
        barrier,
        static_stride,
        append_stride,
        template_count,
        pending_count,
        append_data,
        static_data,
        indices,
        bound_append,
        bound_static,
        bound_indices,
    );
    *out_plan = FfiDrawWriterFlushPlan {
        skipped: p.skipped,
        zero_pad_count: p.zero_pad_count,
        zero_pad_bytes: p.zero_pad_bytes,
        bind_append: p.bind_append,
        new_bound_append: p.new_bound_append,
        bind_static: p.bind_static,
        new_bound_static: p.new_bound_static,
        bind_indices: p.bind_indices,
        new_bound_indices: p.new_bound_indices,
        emit_barrier: p.emit_barrier as u8,
        draw_kind: p.draw_kind as u32,
        primitive_type: p.primitive_type as u8,
        base_index: p.base_index,
        index_or_vertex_count: p.index_or_vertex_count,
        base_vertex: p.base_vertex,
        base_instance: p.base_instance,
        instance_count: p.instance_count,
        clear_template_count: p.clear_template_count,
        append_offset_delta: p.append_offset_delta,
    };
}

// ============================================================================
// 9. Graphite Tasks (`src/gpu/graphite/task/*.cpp`)
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_graphite_tasks_clear_buffers_status(all_succeeded: bool) -> u32 {
    tasks::clear_buffers_status(all_succeeded) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_tasks_sync_to_cpu_status(ok: bool) -> u32 {
    tasks::synchronize_to_cpu_status(ok) as u32
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiComputeTaskStep {
    pub is_child_task: bool,
    pub index_or_start: usize,
    pub count: usize,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_tasks_compute_task_plan_steps(
    has_child_task: *const bool,
    group_count: usize,
    out_steps: *mut FfiComputeTaskStep,
    out_cap: usize,
) -> usize {
    if has_child_task.is_null() || group_count == 0 {
        return 0;
    }
    let flags = slice::from_raw_parts(has_child_task, group_count);
    let steps = tasks::plan_compute_task_steps(flags);
    if !out_steps.is_null() && out_cap > 0 {
        let n = steps.len().min(out_cap);
        for (i, step) in steps.iter().take(n).enumerate() {
            let ffi_step = match *step {
                ComputeTaskStep::ComputePass { start, count } => FfiComputeTaskStep {
                    is_child_task: false,
                    index_or_start: start,
                    count,
                },
                ComputeTaskStep::ChildTask { index } => FfiComputeTaskStep {
                    is_child_task: true,
                    index_or_start: index,
                    count: 1,
                },
            };
            *out_steps.add(i) = ffi_step;
        }
    }
    steps.len()
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_tasks_copy_t2t_validate(
    has_src: bool,
    has_dst: bool,
    src_format: u8,
    dst_format: u8,
) -> bool {
    tasks::validate_copy_texture_to_texture_task(has_src, has_dst, src_format, dst_format)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_tasks_copy_b2b_validate_bounds(
    src_size: usize,
    src_offset: usize,
    dst_size: usize,
    dst_offset: usize,
    copy_size: usize,
) -> bool {
    tasks::validate_copy_buffer_to_buffer_bounds(
        src_size, src_offset, dst_size, dst_offset, copy_size,
    )
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiDrawTaskPrepareDecision {
    pub mark_resource_in_use: bool,
    pub discard_already_prepared: bool,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_tasks_draw_task_prepare_decision(
    pending_read_count: i32,
    already_prepared: bool,
    out: *mut FfiDrawTaskPrepareDecision,
) {
    if out.is_null() {
        return;
    }
    let d = tasks::decide_draw_task_prepare(pending_read_count, already_prepared);
    *out = FfiDrawTaskPrepareDecision {
        mark_resource_in_use: d.mark_resource_in_use,
        discard_already_prepared: d.discard_already_prepared,
    };
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiRenderPassTaskAddCommandsPlan {
    pub replay_translation: FfiIPoint,
    pub replay_clip: FfiIRect,
    pub msaa_size: FfiISize,
    pub resolve_offset: FfiIPoint,
    pub render_target_bounds: FfiIRect,
    pub adjusted_replay_translation: FfiIPoint,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_tasks_render_pass_task_plan_add_commands(
    target_is_replay_target: bool,
    replay_translation_in: FfiIPoint,
    replay_clip_in: FfiIRect,
    target_size: FfiISize,
    draw_bounds: FfiIRect,
    has_resolve_attachment: bool,
    color_load_op: u8,
    policy: u8,
    out_plan: *mut FfiRenderPassTaskAddCommandsPlan,
) {
    if out_plan.is_null() {
        return;
    }
    let plan = tasks::plan_render_pass_task_add_commands(
        target_is_replay_target,
        replay_translation_in.into(),
        replay_clip_in.into(),
        target_size.into(),
        draw_bounds.into(),
        has_resolve_attachment,
        LoadOp::from_u8(color_load_op).unwrap_or(LoadOp::Load),
        AttachmentSizePolicy::from_u8(policy).unwrap_or(AttachmentSizePolicy::Exact),
    );
    *out_plan = FfiRenderPassTaskAddCommandsPlan {
        replay_translation: plan.replay_translation.into(),
        replay_clip: plan.replay_clip.into(),
        msaa_size: plan.msaa_size.into(),
        resolve_offset: plan.resolve_offset.into(),
        render_target_bounds: plan.render_target_bounds.into(),
        adjusted_replay_translation: plan.adjusted_replay_translation.into(),
    };
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_tasks_render_pass_task_depth_dims(
    base_dims: FfiISize,
    policy: u8,
) -> FfiISize {
    let pol = AttachmentSizePolicy::from_u8(policy).unwrap_or(AttachmentSizePolicy::Exact);
    tasks::compute_depth_stencil_dimensions(base_dims.into(), pol).into()
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_tasks_task_list_finish(
    total_count: usize,
    discard_count: usize,
    failed: bool,
) -> u32 {
    let agg = tasks::TaskListAggregator {
        total_count,
        discard_count,
        failed,
    };
    agg.finish() as u32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_tasks_task_list_find_last_non_null(
    present: *const bool,
    count: usize,
) -> i32 {
    if present.is_null() || count == 0 {
        return -1;
    }
    let slice = slice::from_raw_parts(present, count);
    tasks::find_last_non_null_index(slice)
        .map(|i| i as i32)
        .unwrap_or(-1)
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiLevelOffsetRowBytes {
    pub offset: usize,
    pub row_bytes: usize,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_tasks_upload_compute_combined_buffer_size(
    required_transfer_buffer_alignment: usize,
    texture_data_row_bytes_alignment: usize,
    bytes_per_block: usize,
    compression_type: i32,
    mip_level_count: usize,
    base_dimensions: FfiISize,
    out_levels: *mut FfiLevelOffsetRowBytes,
    out_levels_cap: usize,
    out_levels_len: *mut usize,
    out_combined_size: *mut usize,
    out_min_alignment: *mut usize,
) {
    let ct = TextureCompressionType::from_i32(compression_type)
        .unwrap_or(TextureCompressionType::None);
    let plan = tasks::compute_combined_buffer_size(
        required_transfer_buffer_alignment,
        texture_data_row_bytes_alignment,
        bytes_per_block,
        ct,
        mip_level_count,
        base_dimensions.into(),
    );
    if !out_combined_size.is_null() {
        *out_combined_size = plan.combined_buffer_size;
    }
    if !out_min_alignment.is_null() {
        *out_min_alignment = plan.min_transfer_buffer_alignment;
    }
    if !out_levels_len.is_null() {
        *out_levels_len = plan.level_offsets_and_row_bytes.len();
    }
    if !out_levels.is_null() && out_levels_cap > 0 {
        let n = plan.level_offsets_and_row_bytes.len().min(out_levels_cap);
        for (i, &(offset, row_bytes)) in plan.level_offsets_and_row_bytes.iter().take(n).enumerate()
        {
            *out_levels.add(i) = FfiLevelOffsetRowBytes { offset, row_bytes };
        }
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_tasks_upload_validate_source(
    dst_rect: FfiIRect,
    dst_is_fully_lazy: bool,
    dst_dimensions: FfiISize,
    dst_mipmapped: bool,
    mip_level_count: usize,
) -> bool {
    tasks::validate_upload_source_params(
        dst_rect.into(),
        dst_is_fully_lazy,
        dst_dimensions.into(),
        dst_mipmapped,
        mip_level_count,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_tasks_upload_plan_compressed_levels(
    compression_type: i32,
    dimensions: FfiISize,
    mipmapped: bool,
    data_size: usize,
    out_levels: *mut FfiLevelOffsetRowBytes,
    out_levels_cap: usize,
    out_levels_len: *mut usize,
) -> bool {
    let ct = TextureCompressionType::from_i32(compression_type)
        .unwrap_or(TextureCompressionType::None);
    let Some(layouts) =
        tasks::plan_compressed_upload_levels(ct, dimensions.into(), mipmapped, data_size)
    else {
        if !out_levels_len.is_null() {
            *out_levels_len = 0;
        }
        return false;
    };
    if !out_levels_len.is_null() {
        *out_levels_len = layouts.len();
    }
    if !out_levels.is_null() && out_levels_cap > 0 {
        let n = layouts.len().min(out_levels_cap);
        for (i, l) in layouts.iter().take(n).enumerate() {
            *out_levels.add(i) = FfiLevelOffsetRowBytes {
                offset: l.src_offset,
                row_bytes: l.row_bytes,
            };
        }
    }
    true
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_tasks_upload_can_attempt_on_host(
    xfer_is_identity: bool,
    is_instantiated: bool,
    texture_can_upload_on_host: bool,
    proxy_is_unique: bool,
) -> bool {
    tasks::can_attempt_upload_on_host(
        xfer_is_identity,
        is_instantiated,
        texture_can_upload_on_host,
        proxy_is_unique,
    )
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiPlannedMipCopy {
    pub block_dims: FfiISize,
    pub buffer_offset: usize,
    pub buffer_row_bytes: usize,
    pub dst_rect: FfiIRect,
    pub mip_level: u32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_tasks_upload_plan_mip_copies(
    dst_rect: FfiIRect,
    compression_type: i32,
    align_compressed_to_block_dims: bool,
    base_buffer_offset: usize,
    levels: *const FfiLevelOffsetRowBytes,
    level_count: usize,
    out_copies: *mut FfiPlannedMipCopy,
    out_copies_cap: usize,
) -> usize {
    if levels.is_null() || level_count == 0 {
        return 0;
    }
    let ct = TextureCompressionType::from_i32(compression_type)
        .unwrap_or(TextureCompressionType::None);
    let lvls = slice::from_raw_parts(levels, level_count);
    let pairs: Vec<(usize, usize)> = lvls.iter().map(|l| (l.offset, l.row_bytes)).collect();
    let copies = tasks::plan_upload_instance_mip_copies(
        dst_rect.into(),
        ct,
        align_compressed_to_block_dims,
        base_buffer_offset,
        &pairs,
    );
    if !out_copies.is_null() && out_copies_cap > 0 {
        let n = copies.len().min(out_copies_cap);
        for (i, c) in copies.iter().take(n).enumerate() {
            *out_copies.add(i) = FfiPlannedMipCopy {
                block_dims: c.block_dims.into(),
                buffer_offset: c.buffer_offset,
                buffer_row_bytes: c.buffer_row_bytes,
                dst_rect: c.dst_rect.into(),
                mip_level: c.mip_level,
            };
        }
    }
    copies.len()
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiTransformedReplayCopy {
    pub has_intersection: bool,
    pub buffer_offset: usize,
    pub rect: FfiIRect,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_tasks_upload_transform_replay_copy(
    orig_rect: FfiIRect,
    orig_buffer_offset: usize,
    buffer_row_bytes: usize,
    bytes_per_block: usize,
    replay_translation: FfiIPoint,
    replay_clip: FfiIRect,
    texture_dimensions: FfiISize,
    out: *mut FfiTransformedReplayCopy,
) {
    if out.is_null() {
        return;
    }
    let t = tasks::transform_replay_upload_copy(
        orig_rect.into(),
        orig_buffer_offset,
        buffer_row_bytes,
        bytes_per_block,
        replay_translation.into(),
        replay_clip.into(),
        texture_dimensions.into(),
    );
    *out = FfiTransformedReplayCopy {
        has_intersection: t.has_intersection,
        buffer_offset: t.buffer_offset,
        rect: t.rect.into(),
    };
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_tasks_status_from_bool(ok: bool) -> u32 {
    if ok {
        TaskStatus::Success as u32
    } else {
        TaskStatus::Fail as u32
    }
}
