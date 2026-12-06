//! C++/Rust FFI exports for Phase 4B Module P4.24 (`skia-rs-graphite-device`).

use core::ffi::{c_char, CStr};
use core::{ptr, slice};

use skia_rs_color::image_info::{AlphaType, ColorType};
use skia_rs_geometry::{IPoint, IRect, ISize, M44, Rect};
use skia_rs_gpu_shared::blend::BlendMode;
use skia_rs_gpu_shared::swizzle::Swizzle;
use skia_rs_gpu_text::GpuMaskFormat;
use skia_rs_graphite_core::texture_format::TextureFormat;
use skia_rs_graphite_core::types::BackendApi;
use skia_rs_graphite_geom::rect::GraphiteRect;
use skia_rs_graphite_geom::transform::{Transform, TransformType};

use skia_rs_graphite_device::atlas::{self, ClipKeyElementInput, CompactPlotState, CompactionAction};
use skia_rs_graphite_device::clip_stack::{self, ClipOp, ClipState, SimplifyResult};
use skia_rs_graphite_device::context_recorder;
use skia_rs_graphite_device::context_utils::{
    self, ComputeResourceDecl, ComputeResourceType, Coverage, DstReadStrategy,
};
use skia_rs_graphite_device::device::{
    self, DRRectDecision, PathRendererStrategy, SafeIntersectionTreeSet, StrokeCap, StrokeStyleKind,
};
use skia_rs_graphite_device::surface_image::{self, RescaleMode};
use skia_rs_graphite_device::text_atlas::{self, GlyphInstanceData, TextAtlasConfig};

// ============================================================================
// Common FFI POD types & helpers
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct FfiIPoint { pub x: i32, pub y: i32 }
impl From<FfiIPoint> for IPoint { #[inline] fn from(p: FfiIPoint) -> Self { Self { x: p.x, y: p.y } } }
impl From<IPoint> for FfiIPoint { #[inline] fn from(p: IPoint) -> Self { Self { x: p.x, y: p.y } } }

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct FfiISize { pub width: i32, pub height: i32 }
impl From<FfiISize> for ISize { #[inline] fn from(s: FfiISize) -> Self { Self { width: s.width, height: s.height } } }
impl From<ISize> for FfiISize { #[inline] fn from(s: ISize) -> Self { Self { width: s.width, height: s.height } } }

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct FfiIRect { pub left: i32, pub top: i32, pub right: i32, pub bottom: i32 }
impl From<FfiIRect> for IRect {
    #[inline] fn from(r: FfiIRect) -> Self { Self { left: r.left, top: r.top, right: r.right, bottom: r.bottom } }
}
impl From<IRect> for FfiIRect {
    #[inline] fn from(r: IRect) -> Self { Self { left: r.left, top: r.top, right: r.right, bottom: r.bottom } }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct FfiRect { pub left: f32, pub top: f32, pub right: f32, pub bottom: f32 }
impl From<FfiRect> for Rect {
    #[inline] fn from(r: FfiRect) -> Self { Self { left: r.left, top: r.top, right: r.right, bottom: r.bottom } }
}
impl From<Rect> for FfiRect {
    #[inline] fn from(r: Rect) -> Self { Self { left: r.left, top: r.top, right: r.right, bottom: r.bottom } }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct FfiGraphiteRect { pub vals: [f32; 4] }
impl From<FfiGraphiteRect> for GraphiteRect { #[inline] fn from(r: FfiGraphiteRect) -> Self { Self { vals: r.vals } } }
impl From<GraphiteRect> for FfiGraphiteRect { #[inline] fn from(r: GraphiteRect) -> Self { Self { vals: r.vals } } }

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiTransform {
    pub m: [f32; 16],
    pub inv_m: [f32; 16],
    pub typ: u32,
    pub min_scale_factor: f32,
    pub max_scale_factor: f32,
}

#[inline]
unsafe fn read_transform(p: *const FfiTransform) -> Transform {
    if p.is_null() {
        Transform::identity()
    } else {
        let t = &*p;
        Transform {
            m: M44 { mat: t.m },
            inv_m: M44 { mat: t.inv_m },
            typ: TransformType::from_u32(t.typ),
            min_scale_factor: t.min_scale_factor,
            max_scale_factor: t.max_scale_factor,
        }
    }
}

#[inline]
fn stroke_cap(c: u8) -> StrokeCap {
    match c { 1 => StrokeCap::Round, 2 => StrokeCap::Square, _ => StrokeCap::Butt }
}

unsafe fn write_str_to_c(s: &str, out_buf: *mut u8, out_cap: usize) -> usize {
    let bytes = s.as_bytes();
    if !out_buf.is_null() && out_cap > 0 {
        ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, bytes.len().min(out_cap));
    }
    bytes.len()
}

unsafe fn cstr_to_str<'a>(p: *const c_char) -> &'a str {
    if p.is_null() { "" } else { CStr::from_ptr(p).to_str().unwrap_or("") }
}

unsafe fn bytes_to_str<'a>(p: *const u8, len: usize) -> &'a str {
    if p.is_null() || len == 0 { "" } else { core::str::from_utf8(slice::from_raw_parts(p, len)).unwrap_or("") }
}

// ============================================================================
// 1. Context, Recorder, Recording
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_next_context_id() -> u32 { context_recorder::next_context_id() }
#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_next_recorder_id() -> u32 { context_recorder::next_recorder_id() }
#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_set_disable_small_size_read_cpu_fallback(disable: bool) {
    context_recorder::set_disable_small_size_read_cpu_fallback(disable);
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiSubmitSyncResult { pub effective_sync_to_cpu: bool, pub unsupported_sync_warning: bool }

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_resolve_submit_sync(requested_sync: bool, allow_cpu_sync: bool) -> FfiSubmitSyncResult {
    let (effective_sync_to_cpu, unsupported_sync_warning) = context_recorder::resolve_submit_sync(requested_sync, allow_cpu_sync);
    FfiSubmitSyncResult { effective_sync_to_cpu, unsupported_sync_warning }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_validate_async_params(
    has_src: bool, is_protected: bool, src_dims: FfiISize, src_rect: FfiIRect, dst_info_valid: bool,
) -> bool {
    context_recorder::validate_async_params(has_src, is_protected, src_dims.into(), src_rect.into(), dst_info_valid)
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiAsyncReadConversionPlan {
    pub require_conversion: bool,
    pub try_gpu_conversion: bool,
    pub should_attempt_copy_as_draw: bool,
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_plan_async_read_conversion(
    has_view: bool, is_copyable_src: bool, src_rect_dims: FfiISize, is_bottom_left: bool,
    has_xfer_fn: bool, xfer_is_identity: bool,
) -> FfiAsyncReadConversionPlan {
    let p = context_recorder::plan_async_read_conversion(
        has_view, is_copyable_src, src_rect_dims.into(), is_bottom_left, has_xfer_fn, xfer_is_identity,
    );
    FfiAsyncReadConversionPlan {
        require_conversion: p.require_conversion,
        try_gpu_conversion: p.try_gpu_conversion,
        should_attempt_copy_as_draw: p.should_attempt_copy_as_draw,
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct FfiPixelTransferPlan {
    pub valid: bool,
    pub row_bytes: usize,
    pub buffer_size: usize,
    pub copy_rect: FfiIRect,
    pub flip_y: bool,
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_plan_pixel_transfer(
    format: u8, src_dims: FfiISize, src_rect: FfiIRect, is_bottom_left: bool,
    aligned_row_bytes: usize, transfer_buffer_alignment: usize,
) -> FfiPixelTransferPlan {
    let Some(tf) = TextureFormat::from_u8(format) else { return FfiPixelTransferPlan::default(); };
    match context_recorder::plan_pixel_transfer(
        tf, src_dims.into(), src_rect.into(), is_bottom_left, aligned_row_bytes, transfer_buffer_alignment,
    ) {
        Some(p) => FfiPixelTransferPlan {
            valid: true, row_bytes: p.row_bytes, buffer_size: p.buffer_size,
            copy_rect: p.copy_rect.into(), flip_y: p.flip_y,
        },
        None => FfiPixelTransferPlan::default(),
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_device_build_yuv420_plane_matrices(
    base_m: *const f32, out_y: *mut f32, out_u: *mut f32, out_v: *mut f32,
) {
    if base_m.is_null() || out_y.is_null() || out_u.is_null() || out_v.is_null() { return; }
    let mut base = [0.0f32; 20];
    base.copy_from_slice(slice::from_raw_parts(base_m, 20));
    let (ym, um, vm) = context_recorder::build_yuv420_plane_matrices(&base);
    ptr::copy_nonoverlapping(ym.as_ptr(), out_y, 20);
    ptr::copy_nonoverlapping(um.as_ptr(), out_u, 20);
    ptr::copy_nonoverlapping(vm.as_ptr(), out_v, 20);
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_yuv420_uv_dimensions(ya_dims: FfiISize) -> FfiISize {
    context_recorder::yuv420_uv_dimensions(ya_dims.into()).into()
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_validate_deferred_target(
    surface_mipmapped: bool, target_mipmapped: bool, target_is_fully_lazy: bool,
    target_dims: FfiISize, surface_dims: FfiISize, target_translation: FfiIPoint, target_clip: FfiIRect,
) -> u8 {
    context_recorder::validate_deferred_target(
        surface_mipmapped, target_mipmapped, target_is_fully_lazy,
        target_dims.into(), surface_dims.into(), target_translation.into(), target_clip.into(),
    ) as u8
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_validate_update_backend_texture(
    tex_valid: bool, backend_matches: bool, has_src_data: bool, num_levels: i32, dims: FfiISize, mipmapped: bool,
) -> bool {
    context_recorder::validate_update_backend_texture(tex_valid, backend_matches, has_src_data, num_levels, dims.into(), mipmapped)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_recording_order_id(require_ordered_recordings: bool, recorder_unique_id: u32) -> u32 {
    context_recorder::recording_order_id(require_ordered_recordings, recorder_unique_id)
}

// ============================================================================
// 2. ContextUtils
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_can_use_hardware_blending(
    dst_read_strategy: u8, supports_hardware_advanced_blending: bool, dual_source_blending_support: bool,
    target_format: u8, blend_mode: i32, coverage: u8,
) -> bool {
    context_utils::can_use_hardware_blending(
        DstReadStrategy::from_u8(dst_read_strategy).unwrap_or(DstReadStrategy::NoneRequired),
        supports_hardware_advanced_blending, dual_source_blending_support,
        TextureFormat::from_u8(target_format).unwrap_or(TextureFormat::Unsupported),
        BlendMode::from_i32(blend_mode).unwrap_or(BlendMode::SrcOver),
        Coverage::from_u8(coverage).unwrap_or(Coverage::None),
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_device_collect_intrinsic_uniforms(
    ndc_y_axis_points_down: bool, viewport: FfiIRect, dst_read_bounds: FfiIRect,
    out_vp_uniform: *mut f32, out_dst_uniform: *mut f32,
) {
    let (vp, dst) = context_utils::collect_intrinsic_uniforms(ndc_y_axis_points_down, viewport.into(), dst_read_bounds.into());
    if !out_vp_uniform.is_null() { ptr::copy_nonoverlapping(vp.as_ptr(), out_vp_uniform, 4); }
    if !out_dst_uniform.is_null() { ptr::copy_nonoverlapping(dst.as_ptr(), out_dst_uniform, 4); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_device_emit_sampler_layout(
    separate_texture_and_sampler_binding: bool, texture_sampler_set_idx: i32, binding: *mut i32,
    out_buf: *mut u8, out_cap: usize,
) -> usize {
    let mut b = if binding.is_null() { 0 } else { *binding };
    let s = context_utils::emit_sampler_layout(separate_texture_and_sampler_binding, texture_sampler_set_idx, &mut b);
    if !binding.is_null() { *binding = b; }
    write_str_to_c(&s, out_buf, out_cap)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_device_get_pipeline_label(
    render_pass_label: *const u8, render_pass_len: usize,
    render_step_name: *const u8, render_step_len: usize,
    paint_id_str: *const u8, paint_id_len: usize,
    out_buf: *mut u8, out_cap: usize,
) -> usize {
    let label = context_utils::get_pipeline_label(
        bytes_to_str(render_pass_label, render_pass_len),
        bytes_to_str(render_step_name, render_step_len),
        bytes_to_str(paint_id_str, paint_id_len),
    );
    write_str_to_c(&label, out_buf, out_cap)
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiComputeResourceDecl { pub resource_type: u8, pub sksl_ptr: *const u8, pub sksl_len: usize }

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_device_build_compute_sksl(
    local_size_x: u32, local_size_y: u32, local_size_z: u32,
    resources_ptr: *const FfiComputeResourceDecl, resources_len: usize,
    compute_sksl_ptr: *const u8, compute_sksl_len: usize,
    separate_texture_and_sampler_binding: bool, compute_uses_distinct_idx_ranges_for_textures: bool,
    backend_api: u32, out_buf: *mut u8, out_cap: usize,
) -> usize {
    let decls: Vec<_> = if !resources_ptr.is_null() && resources_len > 0 {
        slice::from_raw_parts(resources_ptr, resources_len).iter().map(|r| ComputeResourceDecl {
            resource_type: ComputeResourceType::from_u8(r.resource_type).unwrap_or(ComputeResourceType::UniformBuffer),
            sksl: bytes_to_str(r.sksl_ptr, r.sksl_len),
        }).collect()
    } else {
        Vec::new()
    };
    let res = context_utils::build_compute_sksl(
        local_size_x, local_size_y, local_size_z, &decls,
        bytes_to_str(compute_sksl_ptr, compute_sksl_len),
        separate_texture_and_sampler_binding, compute_uses_distinct_idx_ranges_for_textures,
        BackendApi::from_u32(backend_api).unwrap_or(BackendApi::Unsupported),
    );
    write_str_to_c(&res, out_buf, out_cap)
}

// ============================================================================
// 3. Device
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_strategy_requires_msaa_target(strategy: u8) -> bool {
    PathRendererStrategy::from_u8(strategy).is_some_and(|s| s.requires_msaa_target())
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiSnapRectResult { pub rect: FfiGraphiteRect, pub stroke_width: f32 }

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_device_snap_rect_to_pixels(
    local_to_device: *const FfiTransform, rect: FfiGraphiteRect, has_stroke_width: bool, stroke_width: f32,
) -> FfiSnapRectResult {
    let t = read_transform(local_to_device);
    let (out_rect, out_sw) = device::snap_rect_to_pixels(&t, rect.into(), has_stroke_width.then_some(stroke_width));
    FfiSnapRectResult { rect: out_rect.into(), stroke_width: out_sw.unwrap_or(stroke_width) }
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiSnapSrcDstResult { pub src_rect: FfiRect, pub dst_rect: FfiRect }

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_device_snap_src_and_dst_rect_to_pixels(
    local_to_device: *const FfiTransform, src_rect: FfiRect, dst_rect: FfiRect,
) -> FfiSnapSrcDstResult {
    let t = read_transform(local_to_device);
    let (s, d) = device::snap_src_and_dst_rect_to_pixels(&t, src_rect.into(), dst_rect.into());
    FfiSnapSrcDstResult { src_rect: s.into(), dst_rect: d.into() }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_device_compute_inner_fill_bounds(
    candidate_rect: FfiGraphiteRect, local_to_device: *const FfiTransform,
) -> FfiGraphiteRect {
    device::compute_inner_fill_bounds(candidate_rect.into(), &read_transform(local_to_device)).into()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_device_is_pixel_aligned(r: FfiGraphiteRect, t: *const FfiTransform) -> bool {
    device::is_pixel_aligned(r.into(), &read_transform(t))
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_is_simple_shape(
    is_flood_fill: bool, is_inverted: bool, is_rect: bool, is_rrect: bool, is_line: bool,
    rrect_all_corners_circular: bool, style: i32,
) -> bool {
    device::is_simple_shape(
        is_flood_fill, is_inverted, is_rect, is_rrect, is_line, rrect_all_corners_circular,
        StrokeStyleKind::from_i32(style).unwrap_or(StrokeStyleKind::Fill),
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_is_arc_oval_fast_path(
    has_path_effect: bool, sweep_angle: f32, is_fill_style: bool, is_stroke_style: bool, cap: u8, is_wedge: bool,
) -> bool {
    device::is_arc_oval_fast_path(has_path_effect, sweep_angle, is_fill_style, is_stroke_style, stroke_cap(cap), is_wedge)
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct FfiDRRectDecision {
    pub kind: u8,
    pub join: u8,
    pub rect: FfiRect,
    pub radii: [[f32; 2]; 4],
    pub stroke_width: f32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_device_analyze_drrect(
    outer_rect: FfiRect, outer_is_rect: bool, outer_radii: *const [f32; 2],
    inner_rect: FfiRect, inner_is_rect: bool, inner_radii: *const [f32; 2],
    local_to_device: *const FfiTransform,
) -> FfiDRRectDecision {
    let (mut o_rad, mut i_rad) = ([[0.0f32; 2]; 4], [[0.0f32; 2]; 4]);
    if !outer_radii.is_null() { o_rad.copy_from_slice(slice::from_raw_parts(outer_radii, 4)); }
    if !inner_radii.is_null() { i_rad.copy_from_slice(slice::from_raw_parts(inner_radii, 4)); }
    match device::analyze_drrect(
        outer_rect.into(), outer_is_rect, o_rad, inner_rect.into(), inner_is_rect, i_rad,
        &read_transform(local_to_device),
    ) {
        DRRectDecision::FillRect(r) => FfiDRRectDecision { kind: 0, rect: r.into(), ..Default::default() },
        DRRectDecision::StrokeRect { rect, stroke_width, join } =>
            FfiDRRectDecision { kind: 1, join: join as u8, rect: rect.into(), stroke_width, ..Default::default() },
        DRRectDecision::StrokeRRect { rect, radii, stroke_width, join } =>
            FfiDRRectDecision { kind: 2, join: join as u8, rect: rect.into(), radii, stroke_width },
        DRRectDecision::ClipAndDraw => FfiDRRectDecision { kind: 3, ..Default::default() },
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_choose_msaa_renderer(
    style: i32, is_convex: bool, is_inverted: bool, is_path: bool, path_verb_count: i32, draw_bounds: FfiGraphiteRect,
) -> u8 {
    device::choose_msaa_renderer(
        StrokeStyleKind::from_i32(style).unwrap_or(StrokeStyleKind::Fill),
        is_convex, is_inverted, is_path, path_verb_count, draw_bounds.into(),
    ) as u8
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_device_can_use_circular_arc_renderer(
    sweep_angle: f32, oval_w: f32, oval_h: f32, is_wedge: bool, local_to_device: *const FfiTransform,
    draw_bounds: FfiGraphiteRect, style: i32, cap: u8,
) -> bool {
    device::can_use_circular_arc_renderer(
        sweep_angle, oval_w, oval_h, is_wedge, &read_transform(local_to_device), draw_bounds.into(),
        StrokeStyleKind::from_i32(style).unwrap_or(StrokeStyleKind::Fill), stroke_cap(cap),
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_device_choose_edge_aa_quad_renderer(
    is_rect: bool, edge_flags: u8, quad_bounds: FfiGraphiteRect, local_to_device: *const FfiTransform,
) -> u8 {
    device::choose_edge_aa_quad_renderer(is_rect, edge_flags, quad_bounds.into(), &read_transform(local_to_device)) as u8
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_choose_path_strategy_renderer(
    strategy: u8, compute_atlas_suitable: bool, atlased_path_count: i32, min_path_size_for_msaa: f32,
    draw_bounds: FfiGraphiteRect, sparse_strips_enabled: bool, style: i32,
    is_convex: bool, is_inverted: bool, is_path: bool, path_verb_count: i32,
) -> u8 {
    device::choose_path_strategy_renderer(
        PathRendererStrategy::from_u8(strategy).unwrap_or(PathRendererStrategy::TessellationAndSmallAtlas),
        compute_atlas_suitable, atlased_path_count, min_path_size_for_msaa, draw_bounds.into(),
        sparse_strips_enabled, StrokeStyleKind::from_i32(style).unwrap_or(StrokeStyleKind::Fill),
        is_convex, is_inverted, is_path, path_verb_count,
    ) as u8
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_needs_flush_before_draw(
    pending_render_steps: i32, num_new_render_steps: i32, clip_elements_to_record: i32, dst_read_strategy: u8,
) -> bool {
    device::needs_flush_before_draw(
        pending_render_steps, num_new_render_steps, clip_elements_to_record,
        DstReadStrategy::from_u8(dst_read_strategy).unwrap_or(DstReadStrategy::NoneRequired),
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_exceeds_single_pass_render_steps(
    num_new_render_steps: i32, effective_clip_count: i32,
) -> bool {
    device::exceeds_single_pass_render_steps(num_new_render_steps, effective_clip_count)
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiClampImageSetResult { pub clamped_src: FfiRect, pub clamped_dst: FfiRect, pub local_matrix_9: [f32; 9] }

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_clamp_image_set_src_dst(
    image_bounds: FfiRect, src_rect: FfiRect, dst_rect: FfiRect,
) -> FfiClampImageSetResult {
    let (s, d, m) = device::clamp_image_set_src_dst(image_bounds.into(), src_rect.into(), dst_rect.into());
    FfiClampImageSetResult { clamped_src: s.into(), clamped_dst: d.into(), local_matrix_9: m.mat }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_intersection_tree_set_new() -> *mut SafeIntersectionTreeSet {
    Box::into_raw(Box::new(SafeIntersectionTreeSet::new()))
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_device_intersection_tree_set_free(ptr: *mut SafeIntersectionTreeSet) {
    if !ptr.is_null() { drop(Box::from_raw(ptr)); }
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_device_intersection_tree_set_add(
    ptr: *mut SafeIntersectionTreeSet, draw_order: u16, rect: FfiGraphiteRect,
) -> u16 {
    if ptr.is_null() { 0 } else { (*ptr).add(draw_order, rect.into()) }
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_device_intersection_tree_set_reset(ptr: *mut SafeIntersectionTreeSet) {
    if !ptr.is_null() { (*ptr).reset(); }
}

// ============================================================================
// 4. ClipStack & ClipAtlasManager
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_next_clip_gen_id() -> u32 { clip_stack::next_clip_gen_id() }

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_subtract_rect(a: FfiGraphiteRect, b: FfiGraphiteRect, exact: bool) -> FfiGraphiteRect {
    clip_stack::subtract_rect(a.into(), b.into(), exact).into()
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_snap_scissor(a: FfiGraphiteRect, device_bounds: FfiGraphiteRect) -> FfiGraphiteRect {
    clip_stack::snap_scissor(a.into(), device_bounds.into()).into()
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_clipped_edges(shape: FfiGraphiteRect, other: FfiGraphiteRect) -> u8 {
    clip_stack::clipped_edges(shape.into(), other.into())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_device_oriented_bbox_intersection(
    a: FfiGraphiteRect, a_xform: *const FfiTransform, b: FfiGraphiteRect, b_xform: *const FfiTransform,
) -> bool {
    clip_stack::oriented_bbox_intersection(a.into(), &read_transform(a_xform), b.into(), &read_transform(b_xform))
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_simplify_clip_pair(
    op_a: i32, op_b: i32, a_intersects_b: bool, a_contains_b: bool, b_contains_a: bool,
) -> u8 {
    clip_stack::simplify_clip_pair(
        ClipOp::from_i32(op_a).unwrap_or(ClipOp::Intersect),
        ClipOp::from_i32(op_b).unwrap_or(ClipOp::Intersect),
        || a_intersects_b, || a_contains_b, || b_contains_a,
    ) as u8
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_simplify_result_to_draw_influence(res: u8) -> u8 {
    let sr = match res { 0 => SimplifyResult::Empty, 1 => SimplifyResult::AOnly, 2 => SimplifyResult::BOnly, _ => SimplifyResult::Both };
    clip_stack::simplify_result_to_draw_influence(sr) as u8
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct FfiAnalyticClipParams {
    pub valid: bool,
    pub rect: FfiRect,
    pub radii: [f32; 4],
    pub xform: [f32; 4],
    pub inverted: bool,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_device_can_apply_analytic_clip(
    is_rect: bool, is_rrect: bool, inverted: bool, shape_rect: FfiRect,
    radii_xy: *const [f32; 2], local_to_device: *const FfiTransform,
) -> FfiAnalyticClipParams {
    let mut rad = [[0.0f32; 2]; 4];
    if !radii_xy.is_null() { rad.copy_from_slice(slice::from_raw_parts(radii_xy, 4)); }
    match clip_stack::can_apply_analytic_clip(is_rect, is_rrect, inverted, shape_rect.into(), rad, &read_transform(local_to_device)) {
        Some(p) => FfiAnalyticClipParams { valid: true, rect: p.rect.into(), radii: p.radii, xform: p.xform, inverted: p.inverted },
        None => FfiAnalyticClipParams::default(),
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct FfiClipElementDrawBounds { pub valid: bool, pub scissor: FfiGraphiteRect, pub draw_bounds: FfiGraphiteRect }

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_compute_clip_element_draw_bounds(
    op: i32, usage_bounds: FfiGraphiteRect, outer_bounds: FfiGraphiteRect, device_bounds: FfiGraphiteRect,
) -> FfiClipElementDrawBounds {
    match clip_stack::compute_clip_element_draw_bounds(
        ClipOp::from_i32(op).unwrap_or(ClipOp::Intersect),
        usage_bounds.into(), outer_bounds.into(), device_bounds.into(),
    ) {
        Some((scissor, draw_bounds)) => FfiClipElementDrawBounds { valid: true, scissor: scissor.into(), draw_bounds: draw_bounds.into() },
        None => FfiClipElementDrawBounds::default(),
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_compute_conservative_clip_bounds(
    state: u8, op: i32, outer_bounds: FfiGraphiteRect, inner_bounds: FfiGraphiteRect, device_bounds: FfiGraphiteRect,
) -> FfiGraphiteRect {
    let st = match state {
        0 => ClipState::Empty, 1 => ClipState::WideOpen, 2 => ClipState::DeviceRect,
        3 => ClipState::DeviceRRect, _ => ClipState::Complex,
    };
    clip_stack::compute_conservative_clip_bounds(
        st, ClipOp::from_i32(op).unwrap_or(ClipOp::Intersect),
        outer_bounds.into(), inner_bounds.into(), device_bounds.into(),
    ).into()
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_clip_atlas_initial_alpha(first_op: i32) -> u8 {
    clip_stack::clip_atlas_initial_alpha(ClipOp::from_i32(first_op).unwrap_or(ClipOp::Intersect))
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiClipAtlasElementDrawParams { pub alpha: u8, pub invert: bool }

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_clip_atlas_element_draw_params(op: i32, is_first: bool) -> FfiClipAtlasElementDrawParams {
    let (alpha, invert) = clip_stack::clip_atlas_element_draw_params(ClipOp::from_i32(op).unwrap_or(ClipOp::Intersect), is_first);
    FfiClipAtlasElementDrawParams { alpha, invert }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_clip_atlas_subset_pos(
    locator_top_left: FfiIPoint, entry_bounds: FfiIRect, key_bounds: FfiIRect,
) -> FfiIPoint {
    clip_stack::clip_atlas_subset_pos(locator_top_left.into(), entry_bounds.into(), key_bounds.into()).into()
}

// ============================================================================
// 5. AtlasProvider, DrawAtlas, PathAtlas, RasterPathAtlas, ComputePathAtlas
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_atlas_texture_pool_key(width: u16, height: u16, color_type: i32, identifier: u16) -> u64 {
    atlas::atlas_texture_pool_key(width, height, color_type, identifier)
}
#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_next_atlas_id() -> u32 { atlas::next_atlas_id() }
#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_next_plot_id() -> u32 { atlas::next_plot_id() }
#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_next_entry_id(entry_id: i32) -> i32 { atlas::next_entry_id(entry_id) }

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_device_copy_atlas_pixels(
    dst: *mut u8, dst_row_bytes: usize, src: *const u8, src_row_bytes: usize,
    width: i32, height: i32, bytes_per_pixel: usize, bgra_is_native: bool,
) {
    if dst.is_null() || src.is_null() || width <= 0 || height <= 0 { return; }
    let h = height as usize;
    atlas::copy_atlas_pixels(
        slice::from_raw_parts_mut(dst, dst_row_bytes * h), dst_row_bytes,
        slice::from_raw_parts(src, src_row_bytes * h), src_row_bytes,
        width, height, bytes_per_pixel, bgra_is_native,
    );
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_aligned_dirty_rect(dirty: FfiIRect) -> FfiIRect {
    atlas::aligned_dirty_rect(dirty.into()).into()
}
#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_plot_data_offset(local_x: i32, local_y: i32, plot_width: i32, bpp: usize) -> usize {
    atlas::plot_data_offset(local_x, local_y, plot_width, bpp)
}
#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_token_in_interval(token: u64, start: u64, end: u64) -> bool {
    atlas::token_in_interval(token, start, end)
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiCompactPlotState {
    pub page_index: u32,
    pub plot_index: u32,
    pub last_use_token: u64,
    pub flushes_since_last_used: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiCompactionAction { pub kind: u8, pub free_data: bool, pub page_index: u32, pub plot_index: u32 }

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_device_plan_atlas_compaction(
    plots_ptr: *const FfiCompactPlotState, page_counts_ptr: *const usize, num_active_pages: usize,
    num_plots_per_page: u32, prev_flush_token: u64, start_token_for_next_flush: u64,
    flushes_since_last_use: i32, out_new_flushes_since_last_use: *mut i32,
    out_actions: *mut FfiCompactionAction, out_cap: usize,
) -> usize {
    let mut pages = Vec::with_capacity(num_active_pages);
    if !plots_ptr.is_null() && !page_counts_ptr.is_null() && num_active_pages > 0 {
        let counts = slice::from_raw_parts(page_counts_ptr, num_active_pages);
        let all_plots = slice::from_raw_parts(plots_ptr, counts.iter().sum());
        let mut offset = 0usize;
        for &c in counts {
            pages.push(all_plots[offset..offset + c].iter().map(|p| CompactPlotState {
                page_index: p.page_index, plot_index: p.plot_index,
                last_use_token: p.last_use_token, flushes_since_last_used: p.flushes_since_last_used,
            }).collect());
            offset += c;
        }
    }
    let plan = atlas::plan_atlas_compaction(
        &pages, num_plots_per_page, prev_flush_token, start_token_for_next_flush, flushes_since_last_use,
    );
    if !out_new_flushes_since_last_use.is_null() { *out_new_flushes_since_last_use = plan.new_flushes_since_last_use; }
    if !out_actions.is_null() && out_cap > 0 {
        for (i, &a) in plan.actions.iter().take(out_cap).enumerate() {
            let ffi_a = match a {
                CompactionAction::ResetFlushesSinceLastUsed { page_index, plot_index } =>
                    FfiCompactionAction { kind: 0, free_data: false, page_index, plot_index },
                CompactionAction::IncFlushesSinceLastUsed { page_index, plot_index } =>
                    FfiCompactionAction { kind: 1, free_data: false, page_index, plot_index },
                CompactionAction::EvictPlot { page_index, plot_index, free_data } =>
                    FfiCompactionAction { kind: 2, free_data, page_index, plot_index },
                CompactionAction::DeactivateLastPage =>
                    FfiCompactionAction { kind: 3, free_data: false, page_index: 0, plot_index: 0 },
            };
            ptr::write(out_actions.add(i), ffi_a);
        }
    }
    plan.actions.len()
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiU32Pair { pub width: u32, pub height: u32 }

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_compute_path_atlas_dimensions(
    requested_width: u32, requested_height: u32, max_path_atlas_texture_size: i32, max_texture_size: i32,
) -> FfiU32Pair {
    let (width, height) = atlas::compute_path_atlas_dimensions(
        requested_width, requested_height, max_path_atlas_texture_size, max_texture_size,
    );
    FfiU32Pair { width, height }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct FfiPathMaskBoundsResult {
    pub valid: bool,
    pub mask_bounds: FfiIRect,
    pub mask_size: FfiISize,
    pub clipped_mask_origin: FfiIPoint,
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_compute_path_mask_bounds(
    transformed_shape_bounds: FfiGraphiteRect, scissor: FfiIRect,
) -> FfiPathMaskBoundsResult {
    match atlas::compute_path_mask_bounds(transformed_shape_bounds.into(), scissor.into()) {
        Some(r) => FfiPathMaskBoundsResult {
            valid: true, mask_bounds: r.mask_bounds.into(), mask_size: r.mask_size.into(),
            clipped_mask_origin: r.clipped_mask_origin.into(),
        },
        None => FfiPathMaskBoundsResult::default(),
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_is_small_raster_path(mask_bounds: FfiIRect) -> bool {
    atlas::is_small_raster_path(mask_bounds.into())
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiTransformKeyWords { pub words: [u32; 4], pub frac_bits: u32 }

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_encode_transform_key(
    sx: f32, sy: f32, kx: f32, ky: f32, tx: f32, ty: f32, ignore_frac_translate: bool,
) -> FfiTransformKeyWords {
    let (words, frac_bits) = atlas::encode_transform_key(sx, sy, kx, ky, tx, ty, ignore_frac_translate);
    FfiTransformKeyWords { words, frac_bits }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_device_build_path_mask_key_header(
    mask_origin: FfiIPoint, mask_size: FfiISize, sx: f32, sy: f32, kx: f32, ky: f32, tx: f32, ty: f32,
    stroke_style: u32, cap: u32, join: u32, stroke_width: f32, stroke_miter: f32,
    ignore_frac_translate: bool, out_words: *mut u32, out_cap: usize,
) -> usize {
    let hdr = atlas::build_path_mask_key_header(
        mask_origin.into(), mask_size.into(), sx, sy, kx, ky, tx, ty,
        stroke_style, cap, join, stroke_width, stroke_miter, ignore_frac_translate,
    );
    if !out_words.is_null() && out_cap > 0 {
        ptr::copy_nonoverlapping(hdr.as_ptr(), out_words, hdr.len().min(out_cap));
    }
    hdr.len()
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiClipKeyElementInput {
    pub transform_type: u32,
    pub mapped_bounds: FfiGraphiteRect,
    pub sx: f32, pub sy: f32, pub kx: f32, pub ky: f32, pub tx: f32, pub ty: f32,
    pub op: u32,
    pub shape_key_size: u16,
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiClipMaskKeyPlan {
    pub uses_path_key: bool,
    pub has_packed_bounds: bool,
    pub total_key_size: u16,
    pub num_elements: u32,
    pub key_bounds: FfiIRect,
    pub element_headers: [[u32; 7]; 2],
    pub packed_bounds: [u32; 2],
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_device_plan_clip_mask_key(
    elements_ptr: *const FfiClipKeyElementInput, elements_len: usize,
    mask_device_bounds: FfiIRect, include_bounds: bool, ignore_frac_translate: bool,
) -> FfiClipMaskKeyPlan {
    let elems: Vec<_> = if !elements_ptr.is_null() && elements_len > 0 {
        slice::from_raw_parts(elements_ptr, elements_len).iter().map(|e| ClipKeyElementInput {
            transform_type: TransformType::from_u32(e.transform_type),
            mapped_bounds: e.mapped_bounds.into(),
            sx: e.sx, sy: e.sy, kx: e.kx, ky: e.ky, tx: e.tx, ty: e.ty,
            op: e.op, shape_key_size: e.shape_key_size,
        }).collect()
    } else {
        Vec::new()
    };
    let plan = atlas::plan_clip_mask_key(&elems, mask_device_bounds.into(), include_bounds, ignore_frac_translate);
    let mut headers = [[0u32; 7]; 2];
    let n = plan.element_headers.len().min(2);
    for (i, h) in plan.element_headers.iter().take(n).enumerate() { headers[i] = *h; }
    let (has_packed_bounds, packed_bounds) = plan.packed_bounds.map_or((false, [0, 0]), |pb| (true, pb));
    FfiClipMaskKeyPlan {
        uses_path_key: plan.uses_path_key, has_packed_bounds, total_key_size: plan.total_key_size,
        num_elements: n as u32, key_bounds: plan.key_bounds.into(), element_headers: headers, packed_bounds,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_is_suitable_for_compute_atlasing(
    atlas_width: u32, atlas_height: u32, transformed_shape_bounds: FfiGraphiteRect, clip_bounds: FfiGraphiteRect,
) -> bool {
    atlas::is_suitable_for_compute_atlasing(atlas_width, atlas_height, transformed_shape_bounds.into(), clip_bounds.into())
}

// ============================================================================
// 6. Text Atlas & GlyphData
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiTextAtlasConfig { pub argb_dimensions: FfiISize, pub max_texture_size: i32 }

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_text_atlas_config_new(max_texture_size: i32, max_bytes: usize) -> FfiTextAtlasConfig {
    let c = TextAtlasConfig::new(max_texture_size, max_bytes);
    FfiTextAtlasConfig { argb_dimensions: c.argb_dimensions.into(), max_texture_size: c.max_texture_size }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_text_atlas_config_atlas_dimensions(cfg: FfiTextAtlasConfig, mask_format: i32) -> FfiISize {
    let c = TextAtlasConfig { argb_dimensions: cfg.argb_dimensions.into(), max_texture_size: cfg.max_texture_size };
    c.atlas_dimensions(GpuMaskFormat::from_i32(mask_format).unwrap_or(GpuMaskFormat::A8)).into()
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_text_atlas_config_plot_dimensions(cfg: FfiTextAtlasConfig, mask_format: i32) -> FfiISize {
    let c = TextAtlasConfig { argb_dimensions: cfg.argb_dimensions.into(), max_texture_size: cfg.max_texture_size };
    c.plot_dimensions(GpuMaskFormat::from_i32(mask_format).unwrap_or(GpuMaskFormat::A8)).into()
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_allow_text_multitexturing(
    allow_multiple_atlas_textures: bool, float_is_32_bits: bool, integer_support: bool,
) -> bool {
    text_atlas::allow_text_multitexturing(allow_multiple_atlas_textures, float_is_32_bits, integer_support)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_resolve_mask_format(format: i32, rgb565_supported: bool) -> i32 {
    text_atlas::resolve_mask_format(GpuMaskFormat::from_i32(format).unwrap_or(GpuMaskFormat::A8), rgb565_supported) as i32
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct FfiGlyphAtlasPaddingSize { pub valid: bool, pub padding: i32, pub padded_width: i32, pub padded_height: i32 }

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_compute_glyph_atlas_padding_and_size(
    src_padding: i32, is_sdf: bool, glyph_width: i32, glyph_height: i32,
) -> FfiGlyphAtlasPaddingSize {
    match text_atlas::compute_glyph_atlas_padding_and_size(src_padding, is_sdf, glyph_width, glyph_height) {
        Some((padding, padded_width, padded_height)) => FfiGlyphAtlasPaddingSize { valid: true, padding, padded_width, padded_height },
        None => FfiGlyphAtlasPaddingSize::default(),
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_device_pack_glyph_image(
    src: *const u8, glyph_width: usize, glyph_height: usize, src_row_bytes: usize,
    glyph_mask_format: u8, expected_mask_format: i32, dst: *mut u8, dst_row_bytes: usize, bgra_is_native: bool,
) -> bool {
    if src.is_null() || dst.is_null() || glyph_width == 0 || glyph_height == 0 { return false; }
    text_atlas::pack_glyph_image(
        slice::from_raw_parts(src, src_row_bytes * glyph_height), glyph_width, glyph_height, src_row_bytes,
        glyph_mask_format, GpuMaskFormat::from_i32(expected_mask_format).unwrap_or(GpuMaskFormat::A8),
        slice::from_raw_parts_mut(dst, dst_row_bytes * glyph_height), dst_row_bytes, bgra_is_native,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_pack_glyph_instance(
    uv0: u16, uv1: u16, uv2: u16, uv3: u16, left: f32, top: f32, flags: u16, ssbo_index: u32, depth: f32,
) -> GlyphInstanceData {
    text_atlas::pack_glyph_instance([uv0, uv1, uv2, uv3], [left, top], flags, ssbo_index, depth)
}

// ============================================================================
// 7. Surface, Image & TextureUtils
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_validate_backend_texture(
    tex_valid: bool, width: i32, height: i32, color_info_valid: bool, caps_allows_usage: bool,
    color_type: i32, view_format: u8,
) -> bool {
    surface_image::validate_backend_texture(
        tex_valid, width, height, color_info_valid, caps_allows_usage,
        ColorType::from_i32(color_type).unwrap_or(ColorType::Unknown),
        TextureFormat::from_u8(view_format).unwrap_or(TextureFormat::Unsupported),
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_wrap_surface_default_color_type(view_format: u8) -> i32 {
    surface_image::wrap_surface_default_color_type(TextureFormat::from_u8(view_format).unwrap_or(TextureFormat::Unsupported)) as i32
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiResolvedWrapTextureFormat { pub color_type: i32, pub alpha_type: i32, pub swizzle_key: u16 }

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_resolve_wrap_texture_format(format: u8, requested_at: i32) -> FfiResolvedWrapTextureFormat {
    let r = surface_image::resolve_wrap_texture_format(
        TextureFormat::from_u8(format).unwrap_or(TextureFormat::Unsupported),
        AlphaType::from_i32(requested_at).unwrap_or(AlphaType::Unknown),
    );
    FfiResolvedWrapTextureFormat { color_type: r.color_type as i32, alpha_type: r.alpha_type as i32, swizzle_key: r.swizzle.as_key() }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct FfiSwizzleResult { pub valid: bool, pub swizzle_key: u16 }

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_validate_wrap_device_override(
    override_ct: i32, override_at: i32, device_at: i32, format: u8,
) -> FfiSwizzleResult {
    match surface_image::validate_wrap_device_override(
        ColorType::from_i32(override_ct).unwrap_or(ColorType::Unknown),
        AlphaType::from_i32(override_at).unwrap_or(AlphaType::Unknown),
        AlphaType::from_i32(device_at).unwrap_or(AlphaType::Unknown),
        TextureFormat::from_u8(format).unwrap_or(TextureFormat::Unsupported),
    ) {
        Some(swiz) => FfiSwizzleResult { valid: true, swizzle_key: swiz.as_key() },
        None => FfiSwizzleResult::default(),
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_renderable_colortype(src_ct: i32, dst_ct: i32) -> i32 {
    surface_image::renderable_colortype(
        ColorType::from_i32(src_ct).unwrap_or(ColorType::Unknown),
        ColorType::from_i32(dst_ct).unwrap_or(ColorType::Unknown),
    ) as i32
}
#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_renderable_alphatype(src_at: i32, dst_at: i32) -> i32 {
    surface_image::renderable_alphatype(
        AlphaType::from_i32(src_at).unwrap_or(AlphaType::Unknown),
        AlphaType::from_i32(dst_at).unwrap_or(AlphaType::Unknown),
    ) as i32
}
#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_final_alphatype(src_at: i32, rendered_at: i32) -> i32 {
    surface_image::final_alphatype(
        AlphaType::from_i32(src_at).unwrap_or(AlphaType::Unknown),
        AlphaType::from_i32(rendered_at).unwrap_or(AlphaType::Unknown),
    ) as i32
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_valid_client_provided_image(
    has_client_image: bool, is_graphite_backed: bool, dims_match: bool, alpha_type_matches: bool,
    orig_channels: u32, client_channels: u32, is_top_left: bool,
) -> bool {
    surface_image::valid_client_provided_image(
        has_client_image, is_graphite_backed, dims_match, alpha_type_matches, orig_channels, client_channels, is_top_left,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_compute_texture_size(
    dimensions: FfiISize, format: u8, sample_count: u8, mipmapped: bool,
) -> usize {
    surface_image::compute_texture_size(
        dimensions.into(), TextureFormat::from_u8(format).unwrap_or(TextureFormat::Unsupported), sample_count, mipmapped,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_compute_shader_coverage_mask_target_format(alpha8_is_storage: bool) -> i32 {
    surface_image::compute_shader_coverage_mask_target_format(alpha8_is_storage) as i32
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_compute_next_rescale_step(
    cur_width: f32, cur_height: f32, final_size: FfiISize, mode: i32,
) -> FfiISize {
    surface_image::compute_next_rescale_step(
        cur_width, cur_height, final_size.into(), RescaleMode::from_i32(mode).unwrap_or(RescaleMode::Linear),
    ).into()
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiMipmapStep { pub mip_level: i32, pub src_size: FfiISize, pub dst_size: FfiISize }

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_device_compute_mipmap_level_sizes(
    base_size: FfiISize, out_steps: *mut FfiMipmapStep, out_cap: usize,
) -> usize {
    let levels = surface_image::compute_mipmap_level_sizes(base_size.into());
    if !out_steps.is_null() && out_cap > 0 {
        for (i, &(mip_level, src_size, dst_size)) in levels.iter().take(out_cap).enumerate() {
            ptr::write(out_steps.add(i), FfiMipmapStep { mip_level, src_size: src_size.into(), dst_size: dst_size.into() });
        }
    }
    levels.len()
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiYuvaScaleResult { pub status: u8, pub new_dims: FfiISize }

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_compute_yuva_scale_dimensions(
    width: i32, height: i32, max_texture_size: i32, limit_to_max_texture_size: bool,
) -> FfiYuvaScaleResult {
    match surface_image::compute_yuva_scale_dimensions(width, height, max_texture_size, limit_to_max_texture_size) {
        Ok(None) => FfiYuvaScaleResult { status: 0, new_dims: FfiISize { width, height } },
        Ok(Some(dims)) => FfiYuvaScaleResult { status: 1, new_dims: dims.into() },
        Err(()) => FfiYuvaScaleResult { status: 2, new_dims: FfiISize::default() },
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_yuva_channel_swizzle(
    plane_swizzle_key: u16, plane_format: u8, channel: usize,
) -> u16 {
    surface_image::yuva_channel_swizzle(
        Swizzle::from_key(plane_swizzle_key),
        TextureFormat::from_u8(plane_format).unwrap_or(TextureFormat::Unsupported),
        channel,
    ).as_key()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_device_chained_label(
    base_ptr: *const u8, base_len: usize, for_empty: *const c_char, for_concat: *const c_char,
    out_buf: *mut u8, out_cap: usize,
) -> usize {
    let s = surface_image::chained_label(bytes_to_str(base_ptr, base_len), cstr_to_str(for_empty), cstr_to_str(for_concat));
    write_str_to_c(&s, out_buf, out_cap)
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct FfiGraphiteBackedSampling { pub mipmapped: bool, pub sampling_override: u8 }

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_resolve_graphite_backed_sampling(
    area: i64, requested_mipmapped: bool, is_graphite_backed: bool, is_texturable: bool,
    result_has_mipmaps: bool, is_aniso: bool,
) -> FfiGraphiteBackedSampling {
    let (mipmapped, ov) = surface_image::resolve_graphite_backed_sampling(
        area, requested_mipmapped, is_graphite_backed, is_texturable, result_has_mipmaps, is_aniso,
    );
    FfiGraphiteBackedSampling { mipmapped, sampling_override: ov as u8 }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_device_can_return_self_for_subset(
    image_bounds: FfiIRect, subset: FfiIRect, require_mipmapped: bool, has_mipmaps: bool, is_dynamic: bool,
) -> bool {
    surface_image::can_return_self_for_subset(image_bounds.into(), subset.into(), require_mipmapped, has_mipmaps, is_dynamic)
}
