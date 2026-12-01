//! FFI exports for `skia-rs-ganesh-surface` (Phase 4A.13: 23 Ganesh surface/clip/blur/device/image files).

use skia_rs_ganesh_surface::{
    blur_utils::{
        self, BlurStyle, DrawRectData, TileMode, BLUR_RRECT_MAX_DIVISIONS,
    },
    clip_stack::{self, ClipOp, ClipState, RegionOp},
    device,
    images::{self, ImageTexGenPolicy},
    surface::{self, BackendHandleAccess, CharacterizationCompatInput},
    surface_context::{
        self, AsyncReadState, AsyncSubmitStatus, ReadPixelsPlanInput, RescaleMode,
        SurfaceClearInput, SurfaceOrigin, WritePixelsPlanInput,
    },
    surface_draw_context::{self, AaType},
};
use skia_rs_geometry::{IRect, ISize, Matrix, Point, Rect};
use std::slice;

#[inline]
unsafe fn matrix_from_f9(m9: *const f32) -> Matrix {
    let mut m = Matrix::identity();
    if !m9.is_null() {
        let s = slice::from_raw_parts(m9, 9);
        m.set9(&[s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7], s[8]]);
    }
    m
}

#[inline]
unsafe fn write_matrix_f9(m: &Matrix, out_m9: *mut f32) {
    if !out_m9.is_null() {
        let dst = slice::from_raw_parts_mut(out_m9, 9);
        dst.copy_from_slice(&m.mat);
    }
}

#[inline]
fn to_origin(v: u8) -> SurfaceOrigin {
    if v == 1 {
        SurfaceOrigin::BottomLeft
    } else {
        SurfaceOrigin::TopLeft
    }
}

#[inline]
fn to_rescale_mode(v: u8) -> RescaleMode {
    match v {
        0 => RescaleMode::Nearest,
        1 => RescaleMode::Linear,
        2 => RescaleMode::RepeatedLinear,
        _ => RescaleMode::RepeatedCubic,
    }
}

#[inline]
fn to_aa_type(v: u8) -> AaType {
    match v {
        1 => AaType::Coverage,
        2 => AaType::Msaa,
        _ => AaType::None,
    }
}

#[inline]
fn to_clip_op(v: u8) -> ClipOp {
    if v == 0 {
        ClipOp::Difference
    } else {
        ClipOp::Intersect
    }
}

#[inline]
fn to_clip_state(v: u8) -> ClipState {
    match v {
        0 => ClipState::Empty,
        1 => ClipState::WideOpen,
        2 => ClipState::DeviceRect,
        3 => ClipState::DeviceRRect,
        _ => ClipState::Complex,
    }
}

#[inline]
fn to_region_op(v: u8) -> RegionOp {
    match v {
        0 => RegionOp::Difference,
        1 => RegionOp::Intersect,
        2 => RegionOp::Union,
        3 => RegionOp::Xor,
        4 => RegionOp::ReverseDifference,
        _ => RegionOp::Replace,
    }
}

#[inline]
fn to_tile_mode(v: u8) -> TileMode {
    match v {
        0 => TileMode::Clamp,
        1 => TileMode::Repeat,
        2 => TileMode::Mirror,
        _ => TileMode::Decal,
    }
}

#[inline]
fn to_blur_style(v: u8) -> BlurStyle {
    match v {
        0 => BlurStyle::Normal,
        1 => BlurStyle::Solid,
        2 => BlurStyle::Outer,
        _ => BlurStyle::Inner,
    }
}

#[inline]
fn to_tex_gen_policy(v: u8) -> ImageTexGenPolicy {
    match v {
        0 => ImageTexGenPolicy::Draw,
        1 => ImageTexGenPolicy::NewUncachedBudgeted,
        _ => ImageTexGenPolicy::NewUncachedUnbudgeted,
    }
}

#[inline]
fn to_access(v: u8) -> BackendHandleAccess {
    match v {
        0 => BackendHandleAccess::FlushRead,
        1 => BackendHandleAccess::FlushWrite,
        _ => BackendHandleAccess::DiscardWrite,
    }
}

// ============================================================================
// SurfaceContext & SurfaceFillContext FFI
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_surface_alpha_types_compatible(
    src_alpha_type: i32,
    dst_alpha_type: i32,
) -> bool {
    surface_context::alpha_types_compatible(src_alpha_type, dst_alpha_type)
}

#[repr(C)]
pub struct FfiReadPixelsPlanInput {
    pub unpremul: bool,
    pub premul: bool,
    pub need_color_conversion: bool,
    pub src_is_rgba_or_bgra8888: bool,
    pub dst_is_rgba_or_bgra8888: bool,
    pub has_texture_proxy: bool,
    pub default_rgba_renderable_valid: bool,
    pub src_is_compressed: bool,
    pub src_ct_renderable_valid: bool,
    pub origin: u8,
    pub read_pixels_row_bytes_support: bool,
    pub dst_matches_supported_ct: bool,
    pub dst_row_bytes: usize,
    pub dst_min_row_bytes: usize,
    pub tmp_min_row_bytes: usize,
    pub dst_height: i32,
    pub src_height: i32,
    pub pt_y: i32,
}

#[repr(C)]
pub struct FfiReadPixelsPlan {
    pub eligible_canvas2d_fast_path: bool,
    pub use_rgba8888_for_temp: bool,
    pub flip: bool,
    pub make_tight: bool,
    pub convert: bool,
    pub tmp_size_ok: bool,
    pub tmp_alloc_size: usize,
    pub read_pt_y: i32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_surface_plan_read_pixels(
    inp: *const FfiReadPixelsPlanInput,
    out: *mut FfiReadPixelsPlan,
) {
    if inp.is_null() || out.is_null() {
        return;
    }
    let i = &*inp;
    let plan = surface_context::plan_read_pixels(&ReadPixelsPlanInput {
        unpremul: i.unpremul,
        premul: i.premul,
        need_color_conversion: i.need_color_conversion,
        src_is_rgba_or_bgra8888: i.src_is_rgba_or_bgra8888,
        dst_is_rgba_or_bgra8888: i.dst_is_rgba_or_bgra8888,
        has_texture_proxy: i.has_texture_proxy,
        default_rgba_renderable_valid: i.default_rgba_renderable_valid,
        src_is_compressed: i.src_is_compressed,
        src_ct_renderable_valid: i.src_ct_renderable_valid,
        origin: to_origin(i.origin),
        read_pixels_row_bytes_support: i.read_pixels_row_bytes_support,
        dst_row_bytes: i.dst_row_bytes,
        dst_min_row_bytes: i.dst_min_row_bytes,
        dst_matches_supported_ct: i.dst_matches_supported_ct,
        tmp_min_row_bytes: i.tmp_min_row_bytes,
        dst_height: i.dst_height,
        src_height: i.src_height,
        pt_y: i.pt_y,
    });
    *out = FfiReadPixelsPlan {
        eligible_canvas2d_fast_path: plan.eligible_canvas2d_fast_path,
        use_rgba8888_for_temp: plan.use_rgba8888_for_temp,
        flip: plan.flip,
        make_tight: plan.make_tight,
        convert: plan.convert,
        tmp_size_ok: plan.tmp_size_ok,
        tmp_alloc_size: plan.tmp_alloc_size,
        read_pt_y: plan.read_pt_y,
    };
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_surface_validate_write_mip_levels(
    base_w: i32,
    base_h: i32,
    num_levels: usize,
    widths: *const i32,
    heights: *const i32,
    bpps: *const usize,
    row_bytes: *const usize,
) -> bool {
    if num_levels == 0
        || widths.is_null()
        || heights.is_null()
        || bpps.is_null()
        || row_bytes.is_null()
    {
        return false;
    }
    let ws = slice::from_raw_parts(widths, num_levels);
    let hs = slice::from_raw_parts(heights, num_levels);
    let bs = slice::from_raw_parts(bpps, num_levels);
    let rbs = slice::from_raw_parts(row_bytes, num_levels);
    let dims: Vec<ISize> = (0..num_levels)
        .map(|i| ISize {
            width: ws[i],
            height: hs[i],
        })
        .collect();
    surface_context::validate_write_pixels_mip_levels(
        ISize {
            width: base_w,
            height: base_h,
        },
        &dims,
        bs,
        rbs,
    )
}

#[repr(C)]
pub struct FfiWritePixelsPlanInput {
    pub avoid_write_pixels_fast_path: bool,
    pub premul: bool,
    pub unpremul: bool,
    pub need_color_conversion: bool,
    pub src_is_rgba_or_bgra8888: bool,
    pub dst_is_rgba_or_bgra8888: bool,
    pub is_fill_context: bool,
    pub rgba_default_valid: bool,
    pub origin: u8,
    pub src_matches_allowed_ct: bool,
    pub write_pixels_row_bytes_support: bool,
    pub dst_height: i32,
    pub src0_height: i32,
    pub pt_y: i32,
}

#[repr(C)]
pub struct FfiWritePixelsPlan {
    pub eligible_canvas2d_fast_path: bool,
    pub temp_origin: u8,
    pub flip: bool,
    pub convert_all: bool,
    pub must_be_tight: bool,
    pub write_pt_y: i32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_surface_plan_write_pixels(
    inp: *const FfiWritePixelsPlanInput,
    out: *mut FfiWritePixelsPlan,
) {
    if inp.is_null() || out.is_null() {
        return;
    }
    let i = &*inp;
    let plan = surface_context::plan_write_pixels(&WritePixelsPlanInput {
        avoid_write_pixels_fast_path: i.avoid_write_pixels_fast_path,
        premul: i.premul,
        unpremul: i.unpremul,
        need_color_conversion: i.need_color_conversion,
        src_is_rgba_or_bgra8888: i.src_is_rgba_or_bgra8888,
        dst_is_rgba_or_bgra8888: i.dst_is_rgba_or_bgra8888,
        is_fill_context: i.is_fill_context,
        rgba_default_valid: i.rgba_default_valid,
        origin: to_origin(i.origin),
        src_matches_allowed_ct: i.src_matches_allowed_ct,
        write_pixels_row_bytes_support: i.write_pixels_row_bytes_support,
        dst_height: i.dst_height,
        src0_height: i.src0_height,
        pt_y: i.pt_y,
    });
    *out = FfiWritePixelsPlan {
        eligible_canvas2d_fast_path: plan.eligible_canvas2d_fast_path,
        temp_origin: plan.temp_origin as u8,
        flip: plan.flip,
        convert_all: plan.convert_all,
        must_be_tight: plan.must_be_tight,
        write_pt_y: plan.write_pt_y,
    };
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_surface_compute_write_tmp_size(
    convert_all: bool,
    must_be_tight: bool,
    num_levels: usize,
    row_bytes: *const usize,
    min_row_bytes: *const usize,
    allowed_min_row_bytes: *const usize,
    heights: *const i32,
    out_size: *mut usize,
) -> bool {
    if out_size.is_null() {
        return false;
    }
    if num_levels == 0 {
        *out_size = 0;
        return true;
    }
    if row_bytes.is_null()
        || min_row_bytes.is_null()
        || allowed_min_row_bytes.is_null()
        || heights.is_null()
    {
        return false;
    }
    let rb = slice::from_raw_parts(row_bytes, num_levels);
    let mrb = slice::from_raw_parts(min_row_bytes, num_levels);
    let amrb = slice::from_raw_parts(allowed_min_row_bytes, num_levels);
    let hs = slice::from_raw_parts(heights, num_levels);
    match surface_context::compute_write_pixels_tmp_size(convert_all, must_be_tight, rb, mrb, amrb, hs)
    {
        Some(sz) => {
            *out_size = sz;
            true
        }
        None => false,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_surface_read_channels_compatible(
    src_channels: u32,
    dst_channels: u32,
    legal_read_channels: u32,
) -> bool {
    surface_context::read_channels_compatible(src_channels, dst_channels, legal_read_channels)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_surface_async_read_needs_rescale(
    src_w: i32,
    src_h: i32,
    dst_w: i32,
    dst_h: i32,
    origin: u8,
    src_alpha_type: i32,
    dst_alpha_type: i32,
    color_spaces_equal: bool,
) -> bool {
    surface_context::async_read_needs_rescale(
        ISize {
            width: src_w,
            height: src_h,
        },
        ISize {
            width: dst_w,
            height: dst_h,
        },
        to_origin(origin),
        src_alpha_type,
        dst_alpha_type,
        color_spaces_equal,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_surface_extract_yuv420_matrices(
    base_m: *const f32,
    out_y: *mut f32,
    out_u: *mut f32,
    out_v: *mut f32,
) {
    if base_m.is_null() || out_y.is_null() || out_u.is_null() || out_v.is_null() {
        return;
    }
    let mut b = [0.0f32; 20];
    b.copy_from_slice(slice::from_raw_parts(base_m, 20));
    let (y, u, v) = surface_context::extract_yuv420_plane_matrices(&b);
    slice::from_raw_parts_mut(out_y, 20).copy_from_slice(&y);
    slice::from_raw_parts_mut(out_u, 20).copy_from_slice(&u);
    slice::from_raw_parts_mut(out_v, 20).copy_from_slice(&v);
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_surface_can_copy_scaled_linear_approx(
    src_rect: IRect,
    dst_rect: IRect,
    src_w: i32,
    src_h: i32,
    backing_w: i32,
    backing_h: i32,
    use_safe_inset: bool,
) -> bool {
    surface_context::can_copy_scaled_linear_approx(
        src_rect,
        dst_rect,
        ISize {
            width: src_w,
            height: src_h,
        },
        ISize {
            width: backing_w,
            height: backing_h,
        },
        use_safe_inset,
    )
}

#[repr(C)]
pub struct FfiRescaleStepPlan {
    pub next_w: i32,
    pub next_h: i32,
    pub is_final_step: bool,
    pub bicubic_dir: u8,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_surface_compute_rescale_step(
    src_w: i32,
    src_h: i32,
    final_w: i32,
    final_h: i32,
    rescale_mode: u8,
    out: *mut FfiRescaleStepPlan,
) {
    if out.is_null() {
        return;
    }
    let step = surface_context::compute_rescale_step(
        ISize {
            width: src_w,
            height: src_h,
        },
        ISize {
            width: final_w,
            height: final_h,
        },
        to_rescale_mode(rescale_mode),
    );
    *out = FfiRescaleStepPlan {
        next_w: step.next_dims.width,
        next_h: step.next_dims.height,
        is_final_step: step.is_final_step,
        bicubic_dir: step.bicubic_dir as u8,
    };
}

#[repr(C)]
pub struct FfiTransferPixelsPlan {
    pub valid: bool,
    pub needs_converter: bool,
    pub row_bytes: usize,
    pub buffer_size: usize,
    pub src_rect: IRect,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_surface_plan_transfer_pixels(
    rect: IRect,
    surface_height: i32,
    origin: u8,
    bytes_per_pixel: usize,
    max_trans_alignment: usize,
    supported_ct_matches_dst: bool,
    out: *mut FfiTransferPixelsPlan,
) {
    if out.is_null() {
        return;
    }
    let p = surface_context::plan_transfer_pixels(
        rect,
        surface_height,
        to_origin(origin),
        bytes_per_pixel,
        max_trans_alignment,
        supported_ct_matches_dst,
    );
    *out = FfiTransferPixelsPlan {
        valid: p.valid,
        needs_converter: p.needs_converter,
        row_bytes: p.row_bytes,
        buffer_size: p.buffer_size,
        src_rect: p.src_rect,
    };
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_surface_async_read_state_submitted(
    submitted_status: *mut u8,
    finished: bool,
    all_transfers_succeeded: bool,
) -> bool {
    if submitted_status.is_null() {
        return false;
    }
    let mut state = AsyncReadState {
        submitted: AsyncSubmitStatus::Unsubmitted,
        finished,
    };
    let ready = state.set_submitted(all_transfers_succeeded);
    *submitted_status = state.submitted as u8;
    ready
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_surface_async_read_state_finished(
    submitted_status: u8,
    finished: *mut bool,
) -> bool {
    if finished.is_null() {
        return false;
    }
    let mut state = AsyncReadState {
        submitted: match submitted_status {
            1 => AsyncSubmitStatus::Success,
            2 => AsyncSubmitStatus::Failure,
            _ => AsyncSubmitStatus::Unsubmitted,
        },
        finished: *finished,
    };
    let ready = state.set_finished();
    *finished = state.finished;
    ready
}

#[repr(C)]
pub struct FfiSurfaceClearInput {
    pub backing_w: i32,
    pub backing_h: i32,
    pub logical_w: i32,
    pub logical_h: i32,
    pub has_scissor: bool,
    pub upgrade_partial_to_full: bool,
    pub perform_color_clears_as_draws: bool,
    pub perform_partial_clears_as_draws: bool,
    pub prefer_fullscreen_clears: bool,
    pub should_initialize_textures: bool,
    pub scissor: IRect,
}

#[repr(C)]
pub struct FfiSurfaceClearPlan {
    pub scissor_enabled: bool,
    pub is_fullscreen: bool,
    pub strategy_if_reset_ok: u8,
    pub strategy_if_not_load_op: u8,
    pub scissor_rect: IRect,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_surface_plan_clear(
    inp: *const FfiSurfaceClearInput,
    out: *mut FfiSurfaceClearPlan,
) {
    if inp.is_null() || out.is_null() {
        return;
    }
    let i = &*inp;
    let p = surface_context::plan_surface_clear(&SurfaceClearInput {
        backing_dims: ISize {
            width: i.backing_w,
            height: i.backing_h,
        },
        logical_dims: ISize {
            width: i.logical_w,
            height: i.logical_h,
        },
        has_scissor: i.has_scissor,
        scissor: i.scissor,
        upgrade_partial_to_full: i.upgrade_partial_to_full,
        perform_color_clears_as_draws: i.perform_color_clears_as_draws,
        perform_partial_clears_as_draws: i.perform_partial_clears_as_draws,
        prefer_fullscreen_clears: i.prefer_fullscreen_clears,
        should_initialize_textures: i.should_initialize_textures,
    });
    *out = FfiSurfaceClearPlan {
        scissor_enabled: p.scissor_enabled,
        is_fullscreen: p.is_fullscreen,
        strategy_if_reset_ok: p.strategy_if_reset_ok as u8,
        strategy_if_not_load_op: p.strategy_if_not_load_op as u8,
        scissor_rect: p.scissor_rect,
    };
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_surface_clear_use_src_over(
    alpha: f32,
    is_float_encoding: bool,
) -> bool {
    surface_context::clear_to_paint_use_src_over(alpha, is_float_encoding)
}

// ============================================================================
// SurfaceDrawContext FFI
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_surface_compute_op_bounds(
    bounds: Rect,
    has_zero_area: bool,
    has_aa_bloat: bool,
) -> Rect {
    surface_draw_context::compute_op_bounds(bounds, has_zero_area, has_aa_bloat)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_surface_quad_needs_conservative_crop(draw_bounds: Rect) -> bool {
    surface_draw_context::quad_needs_conservative_crop(draw_bounds)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_surface_eval_quad_clear_opt(
    simple_color: bool,
    is_axis_aligned: bool,
    draw_bounds: Rect,
    rt_rect: Rect,
    out_scissor: *mut IRect,
) -> u8 {
    let (dec, scissor) = surface_draw_context::evaluate_quad_clear_optimization(
        simple_color,
        is_axis_aligned,
        draw_bounds,
        rt_rect,
    );
    if !out_scissor.is_null() {
        *out_scissor = scissor;
    }
    dec as u8
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_surface_clipped_quad_is_hairline(draw_bounds: Rect) -> bool {
    surface_draw_context::clipped_quad_is_subpixel_hairline(draw_bounds)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_surface_choose_filled_quad_aa_type(
    has_stencil_settings: bool,
    can_use_dmsaa: bool,
    any_edge_aa: bool,
    default_aa_type: u8,
) -> u8 {
    surface_draw_context::choose_filled_quad_aa_type(
        has_stencil_settings,
        can_use_dmsaa,
        any_edge_aa,
        to_aa_type(default_aa_type),
    ) as u8
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_surface_choose_stroke_rect_aa_type(
    can_use_dmsaa: bool,
    is_miter_join: bool,
    miter_limit: f32,
    default_aa_type: u8,
) -> u8 {
    surface_draw_context::choose_stroke_rect_aa_type(
        can_use_dmsaa,
        is_miter_join,
        miter_limit,
        to_aa_type(default_aa_type),
    ) as u8
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_surface_choose_dmsaa_or_default_aa_type(
    can_use_dmsaa: bool,
    default_aa_type: u8,
) -> u8 {
    surface_draw_context::choose_dmsaa_or_default_aa_type(
        can_use_dmsaa,
        to_aa_type(default_aa_type),
    ) as u8
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_surface_can_drop_region_aa(m9: *const f32) -> bool {
    let m = matrix_from_f9(m9);
    surface_draw_context::can_drop_region_aa(&m)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_surface_can_use_circular_rrect_op(
    aa_type: u8,
    can_use_dmsaa: bool,
    reduced_shader_mode: bool,
    is_simple: bool,
    rx: f32,
    ry: f32,
    m9: *const f32,
) -> bool {
    let m = matrix_from_f9(m9);
    surface_draw_context::can_use_circular_rrect_op(
        to_aa_type(aa_type),
        can_use_dmsaa,
        reduced_shader_mode,
        is_simple,
        rx,
        ry,
        &m,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_surface_can_use_circle_op(
    aa_type: u8,
    can_use_dmsaa: bool,
    reduced_shader_mode: bool,
    oval: Rect,
    m9: *const f32,
) -> bool {
    let m = matrix_from_f9(m9);
    surface_draw_context::can_use_circle_op(
        to_aa_type(aa_type),
        can_use_dmsaa,
        reduced_shader_mode,
        oval,
        &m,
    )
}

#[repr(C)]
pub struct FfiStrokedLineGeom {
    pub valid: bool,
    pub use_fill_rrect: bool,
    pub local_matrix: [f32; 9],
    pub corners: [Point; 4],
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_surface_compute_stroked_line_geom(
    p0: Point,
    p1: Point,
    stroke_width: f32,
    is_square_cap: bool,
    draw_instanced_support: bool,
    always_antialias: bool,
    reduced_shader_mode: bool,
    aa: bool,
    out: *mut FfiStrokedLineGeom,
) {
    if out.is_null() {
        return;
    }
    let g = surface_draw_context::compute_stroked_line_geometry(
        p0,
        p1,
        stroke_width,
        is_square_cap,
        draw_instanced_support,
        always_antialias,
        reduced_shader_mode,
        aa,
    );
    *out = FfiStrokedLineGeom {
        valid: g.valid,
        use_fill_rrect: g.use_fill_rrect,
        local_matrix: g.local_matrix,
        corners: g.corners,
    };
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_surface_fast_shadow_dev_to_src_scale(
    m9: *const f32,
) -> f32 {
    let m = matrix_from_f9(m9);
    surface_draw_context::compute_fast_shadow_dev_to_src_scale(&m)
}

#[repr(C)]
pub struct FfiFastShadowAmbient {
    pub outset_rect: Rect,
    pub outset_rad: f32,
    pub dev_space_ambient_blur: f32,
    pub dev_space_inset_width: f32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_surface_fast_shadow_ambient(
    rrect_rect: Rect,
    simple_radius: f32,
    dev_to_src_scale: f32,
    dev_space_inset_width_in: f32,
    umbra_recip_alpha: f32,
    transparent: bool,
    out: *mut FfiFastShadowAmbient,
) {
    if out.is_null() {
        return;
    }
    let p = surface_draw_context::compute_fast_shadow_ambient(
        rrect_rect,
        simple_radius,
        dev_to_src_scale,
        dev_space_inset_width_in,
        umbra_recip_alpha,
        transparent,
    );
    *out = FfiFastShadowAmbient {
        outset_rect: p.outset_rect,
        outset_rad: p.outset_rad,
        dev_space_ambient_blur: p.dev_space_ambient_blur,
        dev_space_inset_width: p.dev_space_inset_width,
    };
}

#[repr(C)]
pub struct FfiFastShadowSpot {
    pub inset_width: f32,
    pub outset_rect: Rect,
    pub outset_rad: f32,
    pub blur_radius_for_op: f32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_surface_fast_shadow_spot(
    orig_rect: Rect,
    orig_simple_radius: f32,
    is_rect: bool,
    spot_shadow_rect: Rect,
    spot_radius: f32,
    dev_space_spot_blur: f32,
    dev_to_src_scale: f32,
    transparent: bool,
    out: *mut FfiFastShadowSpot,
) {
    if out.is_null() {
        return;
    }
    let p = surface_draw_context::compute_fast_shadow_spot(
        orig_rect,
        orig_simple_radius,
        is_rect,
        spot_shadow_rect,
        spot_radius,
        dev_space_spot_blur,
        dev_to_src_scale,
        transparent,
    );
    *out = FfiFastShadowSpot {
        inset_width: p.inset_width,
        outset_rect: p.outset_rect,
        outset_rad: p.outset_rad,
        blur_radius_for_op: p.blur_radius_for_op,
    };
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_surface_must_render_clip(
    last_gen_id: u32,
    last_dev_clip_bounds: IRect,
    last_num_analytic: i32,
    clip_gen_id: u32,
    dev_clip_bounds: IRect,
    num_analytic: i32,
) -> bool {
    surface_draw_context::must_render_clip(
        last_gen_id,
        last_dev_clip_bounds,
        last_num_analytic,
        clip_gen_id,
        dev_clip_bounds,
        num_analytic,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_surface_can_discard_ops_on_full_clear(
    needs_stencil: bool,
    preserve_ops_testing_only: bool,
) -> bool {
    surface_draw_context::can_discard_previous_ops_on_full_clear(
        needs_stencil,
        preserve_ops_testing_only,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_surface_op_triggers_dmsaa_attachment(
    can_use_dmsaa: bool,
    msaa_resolves_automatically: bool,
    has_texture_proxy: bool,
    op_uses_msaa: bool,
    op_uses_stencil: bool,
    ops_task_uses_msaa: bool,
    out_draw_needs_msaa: *mut bool,
) -> bool {
    let (draw_needs, triggers) = surface_draw_context::op_triggers_dmsaa_attachment(
        can_use_dmsaa,
        msaa_resolves_automatically,
        has_texture_proxy,
        op_uses_msaa,
        op_uses_stencil,
        ops_task_uses_msaa,
    );
    if !out_draw_needs_msaa.is_null() {
        *out_draw_needs_msaa = draw_needs;
    }
    triggers
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_surface_decide_dst_proxy_strategy(
    wraps_vk_secondary_cb: bool,
    has_barrier_current: bool,
    can_use_dmsaa: bool,
    ops_task_uses_msaa: bool,
    op_requires_msaa: bool,
    has_barrier_without_msaa: bool,
    has_texture_proxy: bool,
    msaa_resolves_automatically: bool,
    dmsaa_resolve_usable_in_same_rp: bool,
) -> u8 {
    surface_draw_context::decide_dst_proxy_strategy(
        wraps_vk_secondary_cb,
        has_barrier_current,
        can_use_dmsaa,
        ops_task_uses_msaa,
        op_requires_msaa,
        has_barrier_without_msaa,
        has_texture_proxy,
        msaa_resolves_automatically,
        dmsaa_resolve_usable_in_same_rp,
    ) as u8
}

#[repr(C)]
pub struct FfiDstProxyCopyPlan {
    pub copy_rect: IRect,
    pub set_valid_bounds: bool,
    pub exact_fit: bool,
    pub dst_offset_x: i32,
    pub dst_offset_y: i32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_surface_plan_dst_proxy_copy(
    backing_w: i32,
    backing_h: i32,
    op_bounds: Rect,
    must_copy_whole_src: bool,
    rects_must_match: bool,
    out: *mut FfiDstProxyCopyPlan,
) {
    if out.is_null() {
        return;
    }
    let p = surface_draw_context::plan_dst_proxy_copy(
        ISize {
            width: backing_w,
            height: backing_h,
        },
        op_bounds,
        must_copy_whole_src,
        rects_must_match,
    );
    *out = FfiDstProxyCopyPlan {
        copy_rect: p.copy_rect,
        set_valid_bounds: p.set_valid_bounds,
        exact_fit: p.exact_fit,
        dst_offset_x: p.dst_offset.x,
        dst_offset_y: p.dst_offset.y,
    };
}

// ============================================================================
// ClipStack, GrFixedClip & StencilMaskHelper FFI
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_surface_next_clip_gen_id() -> u32 {
    clip_stack::next_clip_gen_id()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_surface_clip_edge_type(op: u8, aa: bool) -> u8 {
    clip_stack::get_clip_edge_type(to_clip_op(op), aa) as u8
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_surface_subtract_irect(a: IRect, b: IRect, exact: bool) -> IRect {
    clip_stack::subtract_irect(a, b, exact)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_surface_clip_geometry(
    a_op: u8,
    a_outer: IRect,
    b_op: u8,
    b_outer: IRect,
    a_contains_b: bool,
    b_contains_a: bool,
) -> u8 {
    clip_stack::get_clip_geometry(
        to_clip_op(a_op),
        a_outer,
        to_clip_op(b_op),
        b_outer,
        a_contains_b,
        b_contains_a,
    ) as u8
}

#[repr(C)]
pub struct FfiFixedClipPreApply {
    pub effect: u8,
    pub is_rrect: bool,
    pub rect: Rect,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_surface_fixed_clip_pre_apply(
    scissor_enabled: bool,
    scissor_rect: IRect,
    window_rects_enabled: bool,
    draw_bounds: Rect,
    aa: bool,
    out: *mut FfiFixedClipPreApply,
) {
    if out.is_null() {
        return;
    }
    let r = clip_stack::fixed_clip_pre_apply(
        scissor_enabled,
        scissor_rect,
        window_rects_enabled,
        draw_bounds,
        aa,
    );
    *out = FfiFixedClipPreApply {
        effect: r.effect as u8,
        is_rrect: r.is_rrect,
        rect: r.rect,
    };
}

#[repr(C)]
pub struct FfiFixedClipApply {
    pub effect: u8,
    pub set_scissor: bool,
    pub add_window_rects: bool,
    pub new_bounds: IRect,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_surface_fixed_clip_apply(
    scissor_enabled: bool,
    scissor_rect: IRect,
    window_rects_enabled: bool,
    bounds: IRect,
    out: *mut FfiFixedClipApply,
) {
    if out.is_null() {
        return;
    }
    let r = clip_stack::fixed_clip_apply(scissor_enabled, scissor_rect, window_rects_enabled, bounds);
    *out = FfiFixedClipApply {
        effect: r.effect as u8,
        set_scissor: r.set_scissor,
        add_window_rects: r.add_window_rects,
        new_bounds: r.new_bounds,
    };
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_surface_clip_draw_bounds(
    draw_bounds: Rect,
    aa: bool,
    out_orig: *mut Rect,
    out_pixel: *mut IRect,
) {
    let (orig, pix) = clip_stack::compute_clip_draw_bounds(draw_bounds, aa);
    if !out_orig.is_null() {
        *out_orig = orig;
    }
    if !out_pixel.is_null() {
        *out_pixel = pix;
    }
}

#[repr(C)]
pub struct FfiElementSimplifyBounds {
    pub is_empty: bool,
    pub final_aa: bool,
    pub outer_f: Rect,
    pub outer_bounds: IRect,
    pub inner_bounds: IRect,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_surface_simplify_element_bounds(
    mapped_outer: Rect,
    device_bounds: IRect,
    is_axis_aligned_rect: bool,
    has_rrect_inner: bool,
    rrect_inner: Rect,
    aa: bool,
    force_aa: bool,
    out: *mut FfiElementSimplifyBounds,
) {
    if out.is_null() {
        return;
    }
    let r = clip_stack::simplify_element_bounds(
        mapped_outer,
        device_bounds,
        is_axis_aligned_rect,
        has_rrect_inner,
        rrect_inner,
        aa,
        force_aa,
    );
    *out = FfiElementSimplifyBounds {
        is_empty: r.is_empty,
        final_aa: r.final_aa,
        outer_f: r.outer_f,
        outer_bounds: r.outer_bounds,
        inner_bounds: r.inner_bounds,
    };
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_surface_combine_rect_elements(
    a_rect: Rect,
    a_aa: bool,
    a_is_identity: bool,
    b_rect: Rect,
    b_aa: bool,
    b_is_identity: bool,
    same_matrix: bool,
    out_rect: *mut Rect,
    out_aa: *mut bool,
) -> u8 {
    let (res, rect, aa) = clip_stack::combine_rect_elements(
        a_rect,
        a_aa,
        a_is_identity,
        b_rect,
        b_aa,
        b_is_identity,
        same_matrix,
    );
    if !out_rect.is_null() {
        *out_rect = rect;
    }
    if !out_aa.is_null() {
        *out_aa = aa;
    }
    res as u8
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_surface_update_save_record_bounds(
    stack_op: u8,
    stack_outer: IRect,
    stack_inner: IRect,
    elem_op: u8,
    elem_outer: IRect,
    elem_inner: IRect,
    out_outer: *mut IRect,
    out_inner: *mut IRect,
) {
    let (o, i) = clip_stack::update_save_record_bounds(
        to_clip_op(stack_op),
        stack_outer,
        stack_inner,
        to_clip_op(elem_op),
        elem_outer,
        elem_inner,
    );
    if !out_outer.is_null() {
        *out_outer = o;
    }
    if !out_inner.is_null() {
        *out_inner = i;
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_surface_conservative_bounds(
    state: u8,
    stack_op: u8,
    device_bounds: IRect,
    outer_bounds: IRect,
    inner_bounds: IRect,
) -> IRect {
    clip_stack::save_record_conservative_bounds(
        to_clip_state(state),
        to_clip_op(stack_op),
        device_bounds,
        outer_bounds,
        inner_bounds,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_surface_mask_key_words(
    gen_id: u32,
    draw_bounds: IRect,
    out_words5: *mut u32,
) {
    if out_words5.is_null() {
        return;
    }
    let words = clip_stack::mask_key_words(gen_id, draw_bounds);
    slice::from_raw_parts_mut(out_words5, 5).copy_from_slice(&words);
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_surface_mask_applies_to_draw(
    mask_gen_id: u32,
    mask_bounds: IRect,
    current_gen_id: u32,
    draw_bounds: IRect,
) -> bool {
    clip_stack::mask_applies_to_draw(mask_gen_id, mask_bounds, current_gen_id, draw_bounds)
}

#[repr(C)]
pub struct FfiSwMaskElementPlan {
    pub clear_byte: u8,
    pub alpha_byte: u8,
    pub invert: bool,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_surface_plan_sw_mask_element(
    op: u8,
    clear_mask: bool,
    out: *mut FfiSwMaskElementPlan,
) {
    if out.is_null() {
        return;
    }
    let p = clip_stack::plan_sw_mask_element(to_clip_op(op), clear_mask);
    *out = FfiSwMaskElementPlan {
        clear_byte: p.clear_byte,
        alpha_byte: p.alpha_byte,
        invert: p.invert,
    };
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_surface_plan_stencil_mask_element(op: u8, index: i32) -> u8 {
    clip_stack::plan_stencil_mask_element(to_clip_op(op), index) as u8
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_surface_should_use_sw_mask(
    num_samples: i32,
    can_use_dmsaa: bool,
    mask_requires_aa: bool,
    stencil_unavailable: bool,
) -> bool {
    clip_stack::should_use_sw_mask(
        num_samples,
        can_use_dmsaa,
        mask_requires_aa,
        stencil_unavailable,
    )
}

#[repr(C)]
pub struct FfiSwMaskSampling {
    pub translate_x: f32,
    pub translate_y: f32,
    pub subset: Rect,
    pub domain: Rect,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_surface_compute_sw_mask_sampling(
    mask_bounds: IRect,
    clip_bounds: IRect,
    out: *mut FfiSwMaskSampling,
) {
    if out.is_null() {
        return;
    }
    let s = clip_stack::compute_sw_mask_sampling(mask_bounds, clip_bounds);
    *out = FfiSwMaskSampling {
        translate_x: s.translate_x,
        translate_y: s.translate_y,
        subset: s.subset,
        domain: s.domain,
    };
}

#[repr(C)]
pub struct FfiStencilPassPlan {
    pub draw_direct_to_clip: bool,
    pub pass_count: u8,
    pub pass0: u8,
    pub pass1: u8,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_surface_get_stencil_passes(
    region_op: u8,
    no_restriction_support: bool,
    fill_inverted: bool,
    out: *mut FfiStencilPassPlan,
) {
    if out.is_null() {
        return;
    }
    let p = clip_stack::get_stencil_passes(
        to_region_op(region_op),
        no_restriction_support,
        fill_inverted,
    );
    *out = FfiStencilPassPlan {
        draw_direct_to_clip: p.draw_direct_to_clip,
        pass_count: p.pass_count,
        pass0: p.passes[0] as u8,
        pass1: p.passes[1] as u8,
    };
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_surface_supported_stencil_aa(
    num_samples: i32,
    can_use_dmsaa: bool,
) -> bool {
    clip_stack::supported_stencil_aa(num_samples, can_use_dmsaa)
}

// ============================================================================
// GrBlurUtils FFI
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_surface_blur_quick_reject(
    clip_bounds: IRect,
    rect: IRect,
) -> bool {
    blur_utils::clip_bounds_quick_reject(clip_bounds, rect)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_surface_encode_draw_rect_data(
    draw_rect: IRect,
    orig_dev_bounds: IRect,
) -> DrawRectData {
    blur_utils::encode_draw_rect_data(draw_rect, orig_dev_bounds)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_surface_decode_draw_rect_data(
    data: DrawRectData,
    orig_dev_bounds: IRect,
) -> IRect {
    blur_utils::decode_draw_rect_data(data, orig_dev_bounds)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_surface_unclipped_shape_dev_bounds(
    inverse_filled: bool,
    styled_bounds: Rect,
    m9: *const f32,
    out_bounds: *mut IRect,
) -> bool {
    let m = matrix_from_f9(m9);
    match blur_utils::get_unclipped_shape_dev_bounds(inverse_filled, styled_bounds, &m) {
        Some(r) => {
            if !out_bounds.is_null() {
                *out_bounds = r;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_surface_can_filter_mask_blur(
    xformed_sigma: f32,
    dev_space_shape_bounds: IRect,
    clip_bounds: IRect,
    out_mask_rect: *mut IRect,
) -> bool {
    let (ok, r) =
        blur_utils::can_filter_mask_blur(xformed_sigma, dev_space_shape_bounds, clip_bounds);
    if !out_mask_rect.is_null() {
        *out_mask_rect = r;
    }
    ok
}

#[repr(C)]
pub struct FfiCircleProfilePlan {
    pub valid: bool,
    pub use_half_plane_approx: bool,
    pub key_fixed: i32,
    pub solid_radius: f32,
    pub texture_radius: f32,
    pub effective_sigma: f32,
    pub circle_r: f32,
    pub circle_data: [f32; 4],
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_surface_plan_circle_profile(
    circle: Rect,
    sigma: f32,
    out: *mut FfiCircleProfilePlan,
) {
    if out.is_null() {
        return;
    }
    let p = blur_utils::plan_circle_profile(circle, sigma);
    *out = FfiCircleProfilePlan {
        valid: p.valid,
        use_half_plane_approx: p.use_half_plane_approx,
        key_fixed: p.key_fixed,
        solid_radius: p.solid_radius,
        texture_radius: p.texture_radius,
        effective_sigma: p.effective_sigma,
        circle_r: p.circle_r,
        circle_data: p.circle_data,
    };
}

#[repr(C)]
pub struct FfiRectBlurPlan {
    pub valid: bool,
    pub is_fast: bool,
    pub six_sigma: f32,
    pub inset_rect: Rect,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_surface_plan_rect_blur(
    rect: Rect,
    float_is_32_bits: bool,
    transformed_sigma: f32,
    out: *mut FfiRectBlurPlan,
) {
    if out.is_null() {
        return;
    }
    let p = blur_utils::plan_rect_blur(rect, float_is_32_bits, transformed_sigma);
    *out = FfiRectBlurPlan {
        valid: p.valid,
        is_fast: p.is_fast,
        six_sigma: p.six_sigma,
        inset_rect: p.inset_rect,
    };
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_surface_blurred_rrect_key_words(
    xformed_sigma: f32,
    radii8: *const f32,
    out_words9: *mut u32,
) {
    if radii8.is_null() || out_words9.is_null() {
        return;
    }
    let mut r = [0.0f32; 8];
    r.copy_from_slice(slice::from_raw_parts(radii8, 8));
    let words = blur_utils::make_blurred_rrect_key_words(xformed_sigma, r);
    slice::from_raw_parts_mut(out_words9, 9).copy_from_slice(&words);
}

#[repr(C)]
pub struct FfiBlurredRRectParams {
    pub width: i32,
    pub height: i32,
    pub rrect_rect: Rect,
    pub rrect_radii: [f32; 8],
    pub rect_xs: [f32; BLUR_RRECT_MAX_DIVISIONS],
    pub rect_ys: [f32; BLUR_RRECT_MAX_DIVISIONS],
    pub tex_xs: [f32; BLUR_RRECT_MAX_DIVISIONS],
    pub tex_ys: [f32; BLUR_RRECT_MAX_DIVISIONS],
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_surface_compute_blurred_rrect_params(
    src_bounds: Rect,
    src_radii8: *const f32,
    dev_bounds: Rect,
    dev_radii8: *const f32,
    sigma: f32,
    xformed_sigma: f32,
    out: *mut FfiBlurredRRectParams,
) -> bool {
    if src_radii8.is_null() || dev_radii8.is_null() || out.is_null() {
        return false;
    }
    let mut sr = [0.0f32; 8];
    sr.copy_from_slice(slice::from_raw_parts(src_radii8, 8));
    let mut dr = [0.0f32; 8];
    dr.copy_from_slice(slice::from_raw_parts(dev_radii8, 8));
    match blur_utils::compute_blurred_rrect_params(
        src_bounds,
        sr,
        dev_bounds,
        dr,
        sigma,
        xformed_sigma,
    ) {
        Some(p) => {
            *out = FfiBlurredRRectParams {
                width: p.width_height.width,
                height: p.width_height.height,
                rrect_rect: p.rrect_rect,
                rrect_radii: p.rrect_radii,
                rect_xs: p.rect_xs,
                rect_ys: p.rect_ys,
                tex_xs: p.tex_xs,
                tex_ys: p.tex_ys,
            };
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_surface_rrect_blur_uniforms(
    dev_rrect_bounds: Rect,
    xformed_sigma: f32,
    out_blur_radius: *mut f32,
    out_proxy_rect: *mut Rect,
) {
    let (br, pr) = blur_utils::compute_rrect_blur_uniforms(dev_rrect_bounds, xformed_sigma);
    if !out_blur_radius.is_null() {
        *out_blur_radius = br;
    }
    if !out_proxy_rect.is_null() {
        *out_proxy_rect = pr;
    }
}

#[repr(C)]
pub struct FfiMaskCacheKeyPlan {
    pub clipped_out: bool,
    pub use_cache: bool,
    pub bounds_for_clip: IRect,
    pub key_prefix: [u32; 7],
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_surface_plan_mask_cache_and_key(
    can_attempt_cache: bool,
    xformed_sigma: f32,
    blur_style: u32,
    blur_sigma: f32,
    is_simple_hairline: bool,
    stroke_cap: u32,
    m9: *const f32,
    unclipped_dev_shape_bounds: IRect,
    dev_clip_bounds: IRect,
    max_texture_size: i32,
    out: *mut FfiMaskCacheKeyPlan,
) {
    if out.is_null() {
        return;
    }
    let m = matrix_from_f9(m9);
    let p = blur_utils::plan_mask_cache_and_key(
        can_attempt_cache,
        xformed_sigma,
        blur_style,
        blur_sigma,
        is_simple_hairline,
        stroke_cap,
        &m,
        unclipped_dev_shape_bounds,
        dev_clip_bounds,
        max_texture_size,
    );
    *out = FfiMaskCacheKeyPlan {
        clipped_out: p.clipped_out,
        use_cache: p.use_cache,
        bounds_for_clip: p.bounds_for_clip,
        key_prefix: p.key_prefix,
    };
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_surface_blur_style_to_region_op(blur_style: u8) -> u8 {
    blur_utils::blur_style_to_region_op(to_blur_style(blur_style)) as u8
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_surface_blur_texture_domain(
    src_relative_dst_rect: IRect,
    radius_x: i32,
    radius_y: i32,
) -> Rect {
    blur_utils::compute_blur_texture_domain(src_relative_dst_rect, radius_x, radius_y)
}

#[repr(C)]
pub struct FfiGaussian1DSplitPlan {
    pub single_draw: bool,
    pub top: IRect,
    pub bottom: IRect,
    pub left: IRect,
    pub mid: IRect,
    pub right: IRect,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_surface_plan_gaussian_1d_split(
    dir_x: bool,
    src_bounds: IRect,
    src_backing_bounds: IRect,
    dst_bounds: IRect,
    radius: i32,
    tile_mode: u8,
    reduced_shader_mode: bool,
    clamp_to_border_support: bool,
    out: *mut FfiGaussian1DSplitPlan,
) {
    if out.is_null() {
        return;
    }
    let p = blur_utils::plan_gaussian_1d_split(
        dir_x,
        src_bounds,
        src_backing_bounds,
        dst_bounds,
        radius,
        to_tile_mode(tile_mode),
        reduced_shader_mode,
        clamp_to_border_support,
    );
    *out = FfiGaussian1DSplitPlan {
        single_draw: p.single_draw,
        top: p.top,
        bottom: p.bottom,
        left: p.left,
        mid: p.mid,
        right: p.right,
    };
}

#[repr(C)]
pub struct FfiTwoPassXBoundsPlan {
    pub valid: bool,
    pub x_pass_dst_bounds: IRect,
    pub y_pass_dst_bounds: IRect,
    pub y_pass_src_bounds: IRect,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_surface_plan_two_pass_x_bounds(
    src_bounds: IRect,
    dst_bounds: IRect,
    radius_x: i32,
    radius_y: i32,
    tile_mode: u8,
    out: *mut FfiTwoPassXBoundsPlan,
) {
    if out.is_null() {
        return;
    }
    let p = blur_utils::plan_two_pass_x_bounds(
        src_bounds,
        dst_bounds,
        radius_x,
        radius_y,
        to_tile_mode(tile_mode),
    );
    *out = FfiTwoPassXBoundsPlan {
        valid: p.valid,
        x_pass_dst_bounds: p.x_pass_dst_bounds,
        y_pass_dst_bounds: p.y_pass_dst_bounds,
        y_pass_src_bounds: p.y_pass_src_bounds,
    };
}

#[repr(C)]
pub struct FfiGaussianBlurPlan {
    pub strategy: u8,
    pub src_bounds: IRect,
    pub sigma_x: f32,
    pub sigma_y: f32,
    pub radius_x: i32,
    pub radius_y: i32,
    pub rescaled_w: i32,
    pub rescaled_h: i32,
    pub pad_x: i32,
    pub pad_y: i32,
    pub scaled_dst_bounds_f: Rect,
    pub scaled_dst_bounds_i: IRect,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_surface_plan_gaussian_blur(
    dst_bounds: IRect,
    src_bounds: IRect,
    sigma_x: f32,
    sigma_y: f32,
    tile_mode: u8,
    max_render_target_size: i32,
    reduced_shader_mode: bool,
    use_padded_blur_upscale: bool,
    out: *mut FfiGaussianBlurPlan,
) {
    if out.is_null() {
        return;
    }
    let p = blur_utils::plan_gaussian_blur(
        dst_bounds,
        src_bounds,
        sigma_x,
        sigma_y,
        to_tile_mode(tile_mode),
        max_render_target_size,
        reduced_shader_mode,
        use_padded_blur_upscale,
    );
    *out = FfiGaussianBlurPlan {
        strategy: p.strategy as u8,
        src_bounds: p.src_bounds,
        sigma_x: p.sigma_x,
        sigma_y: p.sigma_y,
        radius_x: p.radius_x,
        radius_y: p.radius_y,
        rescaled_w: p.rescaled_size.width,
        rescaled_h: p.rescaled_size.height,
        pad_x: p.pad_x,
        pad_y: p.pad_y,
        scaled_dst_bounds_f: p.scaled_dst_bounds_f,
        scaled_dst_bounds_i: p.scaled_dst_bounds_i,
    };
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_surface_clamp_border_copies(
    src_bounds: IRect,
    rescaled_w: i32,
    rescaled_h: i32,
    out_dst8: *mut IRect,
    out_src8: *mut IRect,
) {
    if out_dst8.is_null() || out_src8.is_null() {
        return;
    }
    let pairs = blur_utils::compute_clamp_border_copies(
        src_bounds,
        ISize {
            width: rescaled_w,
            height: rescaled_h,
        },
    );
    let dst_s = slice::from_raw_parts_mut(out_dst8, 8);
    let src_s = slice::from_raw_parts_mut(out_src8, 8);
    for i in 0..8 {
        dst_s[i] = pairs[i].0;
        src_s[i] = pairs[i].1;
    }
}

// ============================================================================
// Device & Device_drawTexture FFI
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_surface_check_device_alpha_type(
    alpha_type: i32,
    init_clear: bool,
    out_flags: *mut u32,
) -> bool {
    match device::check_alpha_type_and_get_flags(alpha_type, init_clear) {
        Some(f) => {
            if !out_flags.is_null() {
                *out_flags = f;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_surface_force_aa_clip(
    num_samples: i32,
    always_antialias: bool,
) -> bool {
    device::force_aa_clip(num_samples, always_antialias)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_surface_is_hairline_points_draw(
    stroke_width: f32,
    has_scales: bool,
    scale_min: f32,
    scale_max: f32,
    is_lines_or_polygon: bool,
    avoid_line_draws: bool,
) -> bool {
    device::is_hairline_points_draw(
        stroke_width,
        has_scales,
        scale_min,
        scale_max,
        is_lines_or_polygon,
        avoid_line_draws,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_surface_strip_lattice_rgb(
    is_alpha_only: bool,
    paint_color: u32,
) -> bool {
    device::should_strip_lattice_paint_rgb(is_alpha_only, paint_color)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_surface_can_ignore_linear_subset(
    src_subset: Rect,
    m9: *const f32,
    num_samples: i32,
) -> bool {
    let m = matrix_from_f9(m9);
    device::can_ignore_linear_filtering_subset(src_subset, &m, num_samples)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_surface_can_use_draw_texture(
    has_cf: bool,
    has_shader: bool,
    has_mf: bool,
    has_if: bool,
    has_blender: bool,
    is_aniso: bool,
    use_cubic: bool,
    has_mipmap: bool,
) -> bool {
    device::can_use_draw_texture(
        has_cf,
        has_shader,
        has_mf,
        has_if,
        has_blender,
        is_aniso,
        use_cubic,
        has_mipmap,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_surface_texture_color_non_alpha(
    paint_alpha: f32,
    entry_alpha: f32,
    out_rgba4: *mut f32,
) {
    if out_rgba4.is_null() {
        return;
    }
    let c = device::texture_color_non_alpha(paint_alpha, entry_alpha);
    slice::from_raw_parts_mut(out_rgba4, 4).copy_from_slice(&c);
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_surface_promote_strict_constraint(
    already_strict: bool,
    proxy_is_functionally_exact: bool,
    proxy_bounds: Rect,
    src_rect: Rect,
) -> bool {
    device::promote_to_strict_constraint(
        already_strict,
        proxy_is_functionally_exact,
        proxy_bounds,
        src_rect,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_surface_coverage_mask_matrices(
    local_to_device9: *const f32,
    mask_to_device9: *const f32,
    subset_left: i32,
    subset_top: i32,
    out_texture_mask_space9: *mut f32,
    out_mask_to_local9: *mut f32,
) -> bool {
    let ltd = matrix_from_f9(local_to_device9);
    let mtd = matrix_from_f9(mask_to_device9);
    match device::compute_coverage_mask_matrices(&ltd, &mtd, subset_left, subset_top) {
        Some((tms, mtl)) => {
            write_matrix_f9(&tms, out_texture_mask_space9);
            write_matrix_f9(&mtl, out_mask_to_local9);
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_surface_direct_blur_src_outset(
    xformed_sigma: f32,
    scale_x: f32,
    scale_y: f32,
    out_x: *mut f32,
    out_y: *mut f32,
) {
    let (ox, oy) = device::compute_direct_blur_src_outset(xformed_sigma, scale_x, scale_y);
    if !out_x.is_null() {
        *out_x = ox;
    }
    if !out_y.is_null() {
        *out_y = oy;
    }
}

// ============================================================================
// Ganesh Images & Generators FFI
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_surface_check_tex_borrow(
    borrowing_id_valid: bool,
    borrowing_id_matches: bool,
) -> u8 {
    images::check_backend_texture_borrow(borrowing_id_valid, borrowing_id_matches) as u8
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_surface_tex_gen_can_return_direct(
    policy: u8,
    want_mipmapped: bool,
    proxy_mipmapped: bool,
) -> bool {
    images::backend_tex_gen_can_return_direct(
        to_tex_gen_policy(policy),
        want_mipmapped,
        proxy_mipmapped,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_surface_copy_view_budgeted(policy: u8) -> bool {
    images::copy_view_is_budgeted(to_tex_gen_policy(policy))
}

#[repr(C)]
pub struct FfiRasterAsViewPlan {
    pub use_cached: bool,
    pub mipmapped: bool,
    pub budgeted: bool,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_surface_plan_raster_as_view(
    policy: u8,
    want_mipmapped: bool,
    raster_has_mipmaps: bool,
    out: *mut FfiRasterAsViewPlan,
) {
    if out.is_null() {
        return;
    }
    let p = images::plan_raster_as_view(
        to_tex_gen_policy(policy),
        want_mipmapped,
        raster_has_mipmaps,
    );
    *out = FfiRasterAsViewPlan {
        use_cached: p.use_cached,
        mipmapped: p.mipmapped,
        budgeted: p.budgeted,
    };
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_surface_effective_mipmapped(
    want_mipmapped: bool,
    caps_mipmap_support: bool,
    w: i32,
    h: i32,
) -> bool {
    images::effective_mipmapped(
        want_mipmapped,
        caps_mipmap_support,
        ISize {
            width: w,
            height: h,
        },
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_surface_yuva_plane_approx_fit(
    plane_w: i32,
    plane_h: i32,
    img_w: i32,
    img_h: i32,
) -> bool {
    images::yuva_plane_use_approx_fit(
        ISize {
            width: plane_w,
            height: plane_h,
        },
        ISize {
            width: img_w,
            height: img_h,
        },
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_surface_should_try_gpu_yuv_planes(
    want_mipmapped: bool,
    disable_gpu_yuv_conversion: bool,
) -> bool {
    images::should_try_gpu_yuv_planes(want_mipmapped, disable_gpu_yuv_conversion)
}

#[repr(C)]
pub struct FfiImageFpSamplingPlan {
    pub use_aniso_sampler: bool,
    pub filter: u8,
    pub mipmap_mode: u8,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_surface_resolve_image_fp_sampling(
    is_aniso: bool,
    caps_aniso_support: bool,
    view_mipmapped: bool,
    filter: u8,
    mipmap_mode: u8,
    out: *mut FfiImageFpSamplingPlan,
) {
    if out.is_null() {
        return;
    }
    let p = images::resolve_image_fp_sampling(
        is_aniso,
        caps_aniso_support,
        view_mipmapped,
        filter,
        mipmap_mode,
    );
    *out = FfiImageFpSamplingPlan {
        use_aniso_sampler: p.use_aniso_sampler,
        filter: p.filter,
        mipmap_mode: p.mipmap_mode,
    };
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_surface_choose_image_proxy(
    has_volatile: bool,
    is_direct_context: bool,
    volatile_target_count: i32,
    current_task_target_count: i32,
    has_target_proxy: bool,
    target_unique_id: u32,
    volatile_unique_id: u32,
) -> u8 {
    images::choose_ganesh_image_proxy(
        has_volatile,
        is_direct_context,
        volatile_target_count,
        current_task_target_count,
        has_target_proxy,
        target_unique_id,
        volatile_unique_id,
    ) as u8
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_surface_validate_compressed_backend_tex(
    tex_valid: bool,
    width: i32,
    height: i32,
    max_texture_size: i32,
    alpha_type: i32,
    format_valid: bool,
    format_is_compressed: bool,
) -> bool {
    images::validate_compressed_backend_texture(
        tex_valid,
        width,
        height,
        max_texture_size,
        alpha_type,
        format_valid,
        format_is_compressed,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_surface_can_short_circuit_cs_convert(
    cur_color_type: i32,
    target_color_type: i32,
    color_spaces_equal: bool,
    is_alpha_only: bool,
) -> bool {
    images::can_short_circuit_color_conversion(
        cur_color_type,
        target_color_type,
        color_spaces_equal,
        is_alpha_only,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_surface_validate_promise_lazy_proxy(
    has_fulfill_proc: bool,
    mipmapped: bool,
    texture_has_restricted_sampling: bool,
) -> bool {
    images::validate_promise_lazy_proxy_params(
        has_fulfill_proc,
        mipmapped,
        texture_has_restricted_sampling,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_surface_clamped_texture_dims(
    w: i32,
    h: i32,
    max_texture_size: i32,
    out_w: *mut i32,
    out_h: *mut i32,
) -> bool {
    match images::compute_clamped_texture_dimensions(
        ISize {
            width: w,
            height: h,
        },
        max_texture_size,
    ) {
        Some(sz) => {
            if !out_w.is_null() {
                *out_w = sz.width;
            }
            if !out_h.is_null() {
                *out_h = sz.height;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_surface_yuva_plane_needs_mip_copy(
    plane_mipmapped: bool,
    w: i32,
    h: i32,
) -> bool {
    images::yuva_plane_needs_mip_copy(plane_mipmapped, w, h)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_surface_yuva_flatten_use_linear(has_subset: bool) -> bool {
    images::yuva_flatten_use_linear_filter(has_subset)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_surface_special_image_flatten_yuva(
    is_ganesh_yuva: bool,
    subset: IRect,
    image_bounds: IRect,
) -> bool {
    images::special_image_should_flatten_yuva(is_ganesh_yuva, subset, image_bounds)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_surface_validate_pinnable_bitmap(
    info_valid: bool,
    row_bytes: usize,
    min_row_bytes: usize,
) -> bool {
    images::validate_pinnable_bitmap(info_valid, row_bytes, min_row_bytes)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_surface_image_needs_copy_to_steal(
    image_unique: bool,
    texture_unique: bool,
    refs_wrapped_objects: bool,
) -> bool {
    images::image_needs_copy_to_steal_backend_texture(
        image_unique,
        texture_unique,
        refs_wrapped_objects,
    )
}

// ============================================================================
// SkSurface_Ganesh FFI
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_surface_ext_access_notifies_change(access: u8) -> bool {
    surface::external_access_notifies_content_change(to_access(access))
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_surface_plan_snapshot(
    has_subset: bool,
    has_texture_proxy: bool,
    refs_wrapped_objects: bool,
) -> u8 {
    surface::plan_surface_snapshot(has_subset, has_texture_proxy, refs_wrapped_objects) as u8
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_surface_plan_copy_on_write(
    surface_must_cow: bool,
    is_discard_mode: bool,
) -> u8 {
    surface::plan_surface_copy_on_write(surface_must_cow, is_discard_mode) as u8
}

#[repr(C)]
pub struct FfiCharCompatInput {
    pub has_direct_context: bool,
    pub characterization_valid: bool,
    pub vk_secondary_cb_compatible: bool,
    pub surface_color_type_unknown: bool,
    pub char_is_textureable: bool,
    pub target_is_textureable: bool,
    pub char_is_mipmapped: bool,
    pub target_is_mipmapped: bool,
    pub char_uses_gl_fbo0: bool,
    pub target_uses_gl_fbo0: bool,
    pub context_matches: bool,
    pub origin_matches: bool,
    pub format_matches: bool,
    pub width_matches: bool,
    pub height_matches: bool,
    pub color_type_matches: bool,
    pub color_space_matches: bool,
    pub is_protected_matches: bool,
    pub surface_props_matches: bool,
    pub char_sample_count: i32,
    pub target_sample_count: i32,
    pub char_cache_max_bytes: usize,
    pub target_cache_max_bytes: usize,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_surface_is_char_compatible(
    inp: *const FfiCharCompatInput,
) -> bool {
    if inp.is_null() {
        return false;
    }
    let i = &*inp;
    surface::is_characterization_compatible(&CharacterizationCompatInput {
        has_direct_context: i.has_direct_context,
        characterization_valid: i.characterization_valid,
        vk_secondary_cb_compatible: i.vk_secondary_cb_compatible,
        surface_color_type_unknown: i.surface_color_type_unknown,
        char_is_textureable: i.char_is_textureable,
        target_is_textureable: i.target_is_textureable,
        char_is_mipmapped: i.char_is_mipmapped,
        target_is_mipmapped: i.target_is_mipmapped,
        char_uses_gl_fbo0: i.char_uses_gl_fbo0,
        target_uses_gl_fbo0: i.target_uses_gl_fbo0,
        char_sample_count: i.char_sample_count,
        target_sample_count: i.target_sample_count,
        context_matches: i.context_matches,
        char_cache_max_bytes: i.char_cache_max_bytes,
        target_cache_max_bytes: i.target_cache_max_bytes,
        origin_matches: i.origin_matches,
        format_matches: i.format_matches,
        width_matches: i.width_matches,
        height_matches: i.height_matches,
        color_type_matches: i.color_type_matches,
        color_space_matches: i.color_space_matches,
        is_protected_matches: i.is_protected_matches,
        surface_props_matches: i.surface_props_matches,
    })
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_surface_validate_backend_tex_for_surf(
    tex_valid: bool,
    format_valid: bool,
    ct_and_format_compatible: bool,
    format_renderable: bool,
    require_texturable: bool,
    format_texturable: bool,
) -> u8 {
    surface::validate_backend_texture_for_surface(
        tex_valid,
        format_valid,
        ct_and_format_compatible,
        format_renderable,
        require_texturable,
        format_texturable,
    ) as u8
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_surface_validate_backend_rt_for_surf(
    ct_and_format_compatible: bool,
    format_renderable: bool,
    stencil_bits: i32,
) -> bool {
    surface::validate_backend_render_target_for_surface(
        ct_and_format_compatible,
        format_renderable,
        stencil_bits,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_surface_can_create_from_char(
    has_context: bool,
    char_valid: bool,
    uses_gl_fbo0: bool,
    vk_secondary_cb_compatible: bool,
) -> bool {
    surface::can_create_surface_from_characterization(
        has_context,
        char_valid,
        uses_gl_fbo0,
        vk_secondary_cb_compatible,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_surface_normalize_rt_params(
    sample_count: i32,
    should_create_with_mips: bool,
    caps_mipmap_support: bool,
    out_sample_count: *mut i32,
    out_mipmapped: *mut bool,
) {
    let (sc, mm) = surface::normalize_render_target_params(
        sample_count,
        should_create_with_mips,
        caps_mipmap_support,
    );
    if !out_sample_count.is_null() {
        *out_sample_count = sc;
    }
    if !out_mipmapped.is_null() {
        *out_mipmapped = mm;
    }
}
