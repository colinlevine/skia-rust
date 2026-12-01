//! C++/Rust FFI exports for Phase 4A Module P4.9 (`skia-rs-ganesh-ops-draw`).
//!
//! Thin `extern "C"` wrappers prefixed `skia_rs_ganesh_ops_draw_*` delegating all
//! draw-op geometry, vertex/index packing, batching/combining, shader codegen,
//! and OpsTask scheduling/stencil-pass logic to `#![forbid(unsafe_code)]` crate
//! `skia-rs-ganesh-ops-draw`.

use core::ffi::{c_char, c_void};
use core::slice;
use std::ffi::CStr;

use skia_rs_ganesh_geom::quad::{AAType, DrawQuad, Quad, QuadType};
use skia_rs_ganesh_ops_draw::mesh_atlas_dash_ops::{
    self, DashAAMode, DashLineData,
};
use skia_rs_ganesh_ops_draw::ops_base::{self, ClearOpState, ClearScissor};
use skia_rs_ganesh_ops_draw::ops_task::{
    self, LoadOp, OpNode, StencilContent, StencilPassInput,
};
use skia_rs_ganesh_ops_draw::oval_ops::{
    self, CircleArcParams, DIEllipseStyle, OvalRRectType,
};
use skia_rs_ganesh_ops_draw::quad_aa::{
    self, ColorType, CoverageMode, DrawCommand, IndexBufferOption, QuadTessellator, VertexSpec,
};
use skia_rs_ganesh_ops_draw::rect_ops::{self, NestedStrokeResult};
use skia_rs_ganesh_ops_draw::shadow_rrect_op::{self, ShadowGeometry, ShadowRRectType};
use skia_rs_ganesh_ops_draw::texture_op::{
    self, NormalizationParams, TextureOpCombineParams,
};
use skia_rs_ganesh_ops_draw::{PMColor4f, VertexBufWriter};
use skia_rs_geometry::{IRect, Matrix, Point, RRect, RSXform, Rect};

/// Callback invoked by Rust to deliver a UTF-8 string slice to C++.
pub type FfiStrCallback = extern "C" fn(ctx: *mut c_void, data: *const c_char, len: usize);

/// Callback invoked by Rust to deliver a raw byte slice to C++.
pub type FfiBytesCallback = extern "C" fn(ctx: *mut c_void, data: *const u8, len: usize);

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
fn emit_bytes(cb: Option<FfiBytesCallback>, ctx: *mut c_void, b: &[u8]) {
    if let Some(f) = cb {
        f(ctx, b.as_ptr(), b.len());
    }
}

#[inline]
fn matrix_from_9(m: &[f32; 9]) -> Matrix {
    let mut mat = Matrix::identity();
    mat.set9(m);
    mat
}

#[inline]
fn rect_from_4(r: &[f32; 4]) -> Rect {
    Rect::from_ltrb(r[0], r[1], r[2], r[3])
}

#[inline]
fn rect_to_4(r: Rect) -> [f32; 4] {
    [r.left, r.top, r.right, r.bottom]
}

#[inline]
fn irect_from_4(r: &[i32; 4]) -> IRect {
    IRect::from_ltrb(r[0], r[1], r[2], r[3])
}

#[inline]
fn irect_to_4(r: IRect) -> [i32; 4] {
    [r.left, r.top, r.right, r.bottom]
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FfiQuad {
    pub x: [f32; 4],
    pub y: [f32; 4],
    pub w: [f32; 4],
    pub quad_type: i32,
}

impl FfiQuad {
    fn to_quad(self) -> Quad {
        Quad {
            x: self.x,
            y: self.y,
            w: self.w,
            quad_type: QuadType::from_i32(self.quad_type),
        }
    }

    fn from_quad(q: &Quad) -> Self {
        Self {
            x: q.x,
            y: q.y,
            w: q.w,
            quad_type: q.quad_type as i32,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FfiVertexSpec {
    pub device_quad_type: u32,
    pub local_quad_type: u32,
    pub index_buffer_option: u32,
    pub has_local_coords: bool,
    pub color_type: u32,
    pub has_subset: bool,
    pub uses_coverage_aa: bool,
    pub compatible_with_coverage_as_alpha: bool,
    pub requires_geometry_subset: bool,
}

impl FfiVertexSpec {
    fn to_spec(self) -> VertexSpec {
        VertexSpec {
            device_quad_type: QuadType::from_i32(self.device_quad_type as i32),
            local_quad_type: QuadType::from_i32(self.local_quad_type as i32),
            index_buffer_option: IndexBufferOption::from_u32(self.index_buffer_option),
            has_local_coords: self.has_local_coords,
            color_type: ColorType::from_u32(self.color_type),
            has_subset: self.has_subset,
            uses_coverage_aa: self.uses_coverage_aa,
            compatible_with_coverage_as_alpha: self.compatible_with_coverage_as_alpha,
            requires_geometry_subset: self.requires_geometry_subset,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FfiDrawCommand {
    pub kind: i32, // 0 = Draw, 1 = DrawIndexPattern, 2 = DrawIndexed
    pub arg0: i32,
    pub arg1: i32,
    pub arg2: i32,
    pub arg3: i32,
    pub arg4: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FfiClearOpState {
    pub scissor_rect: [i32; 4],
    pub scissor_enabled: bool,
    pub color: [f32; 4],
    pub stencil_inside_mask: bool,
    pub buffer: u32,
}

// ============================================================================
// 1. ops_base (GrOp / GrMeshDrawOp / GrSimpleMeshDrawOpHelper / ClearOp)
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_ops_draw_combined_quad_count_will_overflow(
    aa_type: u32,
    will_be_upgraded_to_aa: bool,
    combined_quad_count: i32,
) -> bool {
    ops_base::combined_quad_count_will_overflow(
        AAType::from_u32(aa_type),
        will_be_upgraded_to_aa,
        combined_quad_count,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_ops_draw_pattern_helper_vertex_count(
    vertices_per_repetition: i32,
    repeat_count: i32,
) -> i32 {
    ops_base::pattern_helper_validate_vertex_count(vertices_per_repetition, repeat_count)
        .unwrap_or(-1)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_ops_draw_simple_helper_fixed_function_flags(
    aa_type: u32,
) -> u32 {
    ops_base::simple_helper_fixed_function_flags(AAType::from_u32(aa_type))
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_ops_draw_simple_helper_with_stencil_fixed_function_flags(
    aa_type: u32,
    has_stencil: bool,
) -> u32 {
    ops_base::simple_helper_with_stencil_fixed_function_flags(
        AAType::from_u32(aa_type),
        has_stencil,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_ops_draw_simple_helper_is_compatible(
    has_procs_a: bool,
    has_procs_b: bool,
    procs_equal: bool,
    pipeline_flags_a: u32,
    pipeline_flags_b: u32,
    aa_type_a: u32,
    aa_type_b: u32,
    ignore_aa_type: bool,
) -> bool {
    ops_base::simple_helper_is_compatible(
        has_procs_a,
        has_procs_b,
        procs_equal,
        pipeline_flags_a,
        pipeline_flags_b,
        AAType::from_u32(aa_type_a),
        AAType::from_u32(aa_type_b),
        ignore_aa_type,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_ops_draw_color_needs_wide(r: f32, g: f32, b: f32, a: f32) -> bool {
    ops_base::color_needs_wide(PMColor4f::new(r, g, b, a))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_dump_simple_helper_info(
    processor_dump: *const c_char,
    aa_type: u32,
    pipeline_flags: u32,
    out_cb: Option<FfiStrCallback>,
    out_ctx: *mut c_void,
) {
    let s = ops_base::dump_simple_helper_info(
        cstr_to_str(processor_dump),
        AAType::from_u32(aa_type),
        pipeline_flags,
    );
    emit_str(out_cb, out_ctx, &s);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_dump_simple_helper_with_stencil_info(
    base_dump: *const c_char,
    has_stencil_ptr: bool,
    out_cb: Option<FfiStrCallback>,
    out_ctx: *mut c_void,
) {
    let s = ops_base::dump_simple_helper_with_stencil_info(
        cstr_to_str(base_dump),
        has_stencil_ptr,
    );
    emit_str(out_cb, out_ctx, &s);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_clear_op_combine(
    a: *mut FfiClearOpState,
    b: *const FfiClearOpState,
) -> i32 {
    let sa = &mut *a;
    let sb = &*b;
    let mut state_a = ClearOpState {
        scissor: ClearScissor {
            rect: irect_from_4(&sa.scissor_rect),
            enabled: sa.scissor_enabled,
        },
        color: sa.color,
        stencil_inside_mask: sa.stencil_inside_mask,
        buffer: sa.buffer,
    };
    let state_b = ClearOpState {
        scissor: ClearScissor {
            rect: irect_from_4(&sb.scissor_rect),
            enabled: sb.scissor_enabled,
        },
        color: sb.color,
        stencil_inside_mask: sb.stencil_inside_mask,
        buffer: sb.buffer,
    };
    let res = state_a.combine_if_possible(&state_b);
    sa.scissor_rect = irect_to_4(state_a.scissor.rect);
    sa.scissor_enabled = state_a.scissor.enabled;
    sa.color = state_a.color;
    sa.stencil_inside_mask = state_a.stencil_inside_mask;
    sa.buffer = state_a.buffer;
    res as i32
}

// ============================================================================
// 2. quad_aa (QuadPerEdgeAA)
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_ops_draw_calc_index_buffer_option(
    aa_type: u32,
    num_quads: i32,
) -> u32 {
    quad_aa::calc_index_buffer_option(AAType::from_u32(aa_type), num_quads) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_ops_draw_min_color_type(r: f32, g: f32, b: f32, a: f32) -> u32 {
    quad_aa::min_color_type(PMColor4f::new(r, g, b, a)) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_ops_draw_quad_limit(option: u32) -> i32 {
    quad_aa::quad_limit(IndexBufferOption::from_u32(option))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_vertex_spec_device_dim(
    spec: *const FfiVertexSpec,
) -> i32 {
    (*spec).to_spec().device_dimensionality()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_vertex_spec_local_dim(
    spec: *const FfiVertexSpec,
) -> i32 {
    (*spec).to_spec().local_dimensionality()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_vertex_spec_coverage_mode(
    spec: *const FfiVertexSpec,
) -> u32 {
    (*spec).to_spec().coverage_mode() as u32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_vertex_spec_vertex_size(
    spec: *const FfiVertexSpec,
) -> usize {
    (*spec).to_spec().vertex_size()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_plan_issue_draw(
    avoid_large_index_buffer_draws: bool,
    option: u32,
    running_quad_count: i32,
    quads_in_draw: i32,
    abs_vert_buffer_offset: i32,
    out: *mut FfiDrawCommand,
) {
    let cmd = quad_aa::plan_issue_draw(
        avoid_large_index_buffer_draws,
        IndexBufferOption::from_u32(option),
        running_quad_count,
        quads_in_draw,
        abs_vert_buffer_offset,
    );
    *out = match cmd {
        DrawCommand::Draw { vertex_count, base_vertex } => FfiDrawCommand {
            kind: 0,
            arg0: vertex_count,
            arg1: base_vertex,
            arg2: 0,
            arg3: 0,
            arg4: 0,
        },
        DrawCommand::DrawIndexPattern {
            index_count,
            repeat_count,
            max_repetitions,
            pattern_vertex_count,
            base_vertex,
        } => FfiDrawCommand {
            kind: 1,
            arg0: index_count,
            arg1: repeat_count,
            arg2: max_repetitions,
            arg3: pattern_vertex_count,
            arg4: base_vertex,
        },
        DrawCommand::DrawIndexed {
            index_count,
            base_index,
            min_index_value,
            max_index_value,
            base_vertex,
        } => FfiDrawCommand {
            kind: 2,
            arg0: index_count,
            arg1: base_index,
            arg2: min_index_value,
            arg3: max_index_value,
            arg4: base_vertex,
        },
    };
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_quad_tessellator_append(
    spec: *const FfiVertexSpec,
    device_quad: *mut FfiQuad,
    local_quad: *mut FfiQuad,
    color_rgba: *const f32,
    uv_subset: *const f32,
    aa_flags: u32,
    dst_bytes: *mut u8,
) -> usize {
    let vs = (*spec).to_spec();
    let mut dq = (*device_quad).to_quad();
    let mut lq_opt = if local_quad.is_null() {
        None
    } else {
        Some((*local_quad).to_quad())
    };
    let col = slice::from_raw_parts(color_rgba, 4);
    let sub = slice::from_raw_parts(uv_subset, 4);
    let mut tess = QuadTessellator::new(vs);
    let mut buf = VertexBufWriter::with_capacity((vs.vertices_per_quad() as usize) * vs.vertex_size());
    tess.append(
        &mut buf,
        &mut dq,
        lq_opt.as_mut(),
        PMColor4f::new(col[0], col[1], col[2], col[3]),
        Rect::from_ltrb(sub[0], sub[1], sub[2], sub[3]),
        aa_flags,
    );
    *device_quad = FfiQuad::from_quad(&dq);
    if let (Some(lq), false) = (lq_opt, local_quad.is_null()) {
        *local_quad = FfiQuad::from_quad(&lq);
    }
    let bytes = buf.as_slice();
    core::ptr::copy_nonoverlapping(bytes.as_ptr(), dst_bytes, bytes.len());
    bytes.len()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_ops_draw_quad_gp_coverage_key(
    coverage_mode: u32,
    has_geom_subset: bool,
) -> u32 {
    quad_aa::quad_gp_coverage_key(CoverageMode::from_u32(coverage_mode), has_geom_subset)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_quad_gp_emit_pos_vs(
    needs_perspective: bool,
    pos_attr_name: *const c_char,
    out_cb: Option<FfiStrCallback>,
    out_ctx: *mut c_void,
) {
    let s = quad_aa::quad_gp_emit_pos_vs(needs_perspective, cstr_to_str(pos_attr_name));
    emit_str(out_cb, out_ctx, &s);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_quad_gp_emit_coverage_vs(
    needs_perspective: bool,
    vs_out: *const c_char,
    pos_attr_name: *const c_char,
    cov_attr_name: *const c_char,
    out_cb: Option<FfiStrCallback>,
    out_ctx: *mut c_void,
) {
    let s = quad_aa::quad_gp_emit_coverage_vs(
        needs_perspective,
        cstr_to_str(vs_out),
        cstr_to_str(pos_attr_name),
        cstr_to_str(cov_attr_name),
    );
    emit_str(out_cb, out_ctx, &s);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_quad_gp_emit_coverage_fs(
    needs_perspective: bool,
    cov_fs_in: *const c_char,
    has_geom_subset: bool,
    output_coverage: *const c_char,
    pre_cb: Option<FfiStrCallback>,
    pre_ctx: *mut c_void,
    post_cb: Option<FfiStrCallback>,
    post_ctx: *mut c_void,
) {
    let (pre, post) = quad_aa::quad_gp_emit_coverage_fs(
        needs_perspective,
        cstr_to_str(cov_fs_in),
        has_geom_subset,
        cstr_to_str(output_coverage),
    );
    emit_str(pre_cb, pre_ctx, &pre);
    emit_str(post_cb, post_ctx, &post);
}

// ============================================================================
// 3. rect_ops (FillRectOp, FillRRectOp, StrokeRectOp, RegionOp, LatticeOp)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_fill_rect_can_add_quads(
    current_quad_count: i32,
    current_aa: u32,
    num_quads: i32,
    quad_aa: u32,
    out_new_aa: *mut u32,
) -> bool {
    let (ok, new_aa) = rect_ops::fill_rect_can_add_quads(
        current_quad_count,
        AAType::from_u32(current_aa),
        num_quads,
        AAType::from_u32(quad_aa),
    );
    if !out_new_aa.is_null() {
        *out_new_aa = new_aa as u32;
    }
    ok
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_fill_rrect_skews_are_relevant(
    m9: *const f32,
) -> bool {
    let m = matrix_from_9(&*(m9 as *const [f32; 9]));
    rect_ops::fill_rrect_skews_are_relevant(&m)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_fill_rrect_can_use_hw_derivatives(
    shader_derivative_support: bool,
    view_m9: *const f32,
    rect4: *const f32,
    radii8: *const f32,
    rrect_type: i32,
) -> bool {
    let m = matrix_from_9(&*(view_m9 as *const [f32; 9]));
    let r = rect_from_4(&*(rect4 as *const [f32; 4]));
    let rad = slice::from_raw_parts(radii8, 8);
    let rr = RRect {
        rect: r,
        radii: [
            Point::new(rad[0], rad[1]),
            Point::new(rad[2], rad[3]),
            Point::new(rad[4], rad[5]),
            Point::new(rad[6], rad[7]),
        ],
        rtype: rrect_type,
    };
    rect_ops::fill_rrect_can_use_hw_derivatives(shader_derivative_support, &m, &rr)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_fill_rrect_update_local_rect(
    orig4: *const f32,
    local4: *const f32,
    isect4: *const f32,
    out4: *mut f32,
) {
    let res = rect_ops::fill_rrect_update_local_rect(
        rect_from_4(&*(orig4 as *const [f32; 4])),
        rect_from_4(&*(local4 as *const [f32; 4])),
        rect_from_4(&*(isect4 as *const [f32; 4])),
    );
    *(out4 as *mut [f32; 4]) = rect_to_4(res);
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_ops_draw_fill_rrect_vertex_data(
    out_len: *mut usize,
) -> *const rect_ops::FillRRectCoverageVertex {
    if !out_len.is_null() {
        unsafe {
            *out_len = rect_ops::FILL_RRECT_VERTEX_DATA.len();
        }
    }
    rect_ops::FILL_RRECT_VERTEX_DATA.as_ptr()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_ops_draw_fill_rrect_index_data(
    out_len: *mut usize,
) -> *const u16 {
    if !out_len.is_null() {
        unsafe {
            *out_len = rect_ops::FILL_RRECT_INDEX_DATA.len();
        }
    }
    rect_ops::FILL_RRECT_INDEX_DATA.as_ptr()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_fill_rrect_write_instance(
    view_m9: *const f32,
    rrect_rect4: *const f32,
    rrect_radii8: *const f32,
    local_is_matrix: bool,
    local_rect4: *const f32,
    local_m9: *const f32,
    color4: *const f32,
    processor_flags: u32,
    dst: *mut u8,
) -> usize {
    let vm = matrix_from_9(&*(view_m9 as *const [f32; 9]));
    let r = rect_from_4(&*(rrect_rect4 as *const [f32; 4]));
    let rad = slice::from_raw_parts(rrect_radii8, 8);
    let rr = RRect {
        rect: r,
        radii: [
            Point::new(rad[0], rad[1]),
            Point::new(rad[2], rad[3]),
            Point::new(rad[4], rad[5]),
            Point::new(rad[6], rad[7]),
        ],
        rtype: skia_rs_geometry::rrect::TYPE_COMPLEX,
    };
    let lr = if local_rect4.is_null() {
        Rect::EMPTY
    } else {
        rect_from_4(&*(local_rect4 as *const [f32; 4]))
    };
    let lm = if local_m9.is_null() {
        Matrix::identity()
    } else {
        matrix_from_9(&*(local_m9 as *const [f32; 9]))
    };
    let c = slice::from_raw_parts(color4, 4);
    let mut w = VertexBufWriter::with_capacity(128);
    rect_ops::fill_rrect_write_instance(
        &mut w,
        &vm,
        &rr,
        local_is_matrix,
        lr,
        &lm,
        PMColor4f::new(c[0], c[1], c[2], c[3]),
        processor_flags,
    );
    let bytes = w.as_slice();
    core::ptr::copy_nonoverlapping(bytes.as_ptr(), dst, bytes.len());
    bytes.len()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_fill_rrect_emit_vs(
    flags: u32,
    arc_coord_vs_out: *const c_char,
    out_cb: Option<FfiStrCallback>,
    out_ctx: *mut c_void,
) {
    let s = rect_ops::fill_rrect_emit_vs(flags, cstr_to_str(arc_coord_vs_out));
    emit_str(out_cb, out_ctx, &s);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_fill_rrect_emit_fs(
    flags: u32,
    arc_coord_fs_in: *const c_char,
    output_coverage: *const c_char,
    out_cb: Option<FfiStrCallback>,
    out_ctx: *mut c_void,
) {
    let s = rect_ops::fill_rrect_emit_fs(
        flags,
        cstr_to_str(arc_coord_fs_in),
        cstr_to_str(output_coverage),
    );
    emit_str(out_cb, out_ctx, &s);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_stroke_rect_allowed(
    avoid_line_draws: bool,
    is_hairline: bool,
    stroke_width: f32,
    join: i32,
    miter: f32,
    aa: bool,
    out_is_miter: *mut bool,
) -> bool {
    if let Some(is_miter) =
        rect_ops::stroke_rect_allowed_stroke(avoid_line_draws, is_hairline, stroke_width, join, miter, aa)
    {
        if !out_is_miter.is_null() {
            *out_is_miter = is_miter;
        }
        true
    } else {
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_init_nonaa_stroke_rect_strip(
    rect4: *const f32,
    width: f32,
    out_pts_20: *mut f32,
) {
    let pts = rect_ops::init_nonaa_stroke_rect_strip(rect_from_4(&*(rect4 as *const [f32; 4])), width);
    let out = slice::from_raw_parts_mut(out_pts_20, 20);
    for (i, p) in pts.iter().enumerate() {
        out[2 * i] = p.x;
        out[2 * i + 1] = p.y;
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_ops_draw_stroke_dev_half_size_supported(
    hx: f32,
    hy: f32,
) -> bool {
    rect_ops::stroke_dev_half_size_supported(Point::new(hx, hy))
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FfiAAStrokeRects {
    pub dev_outside: [f32; 4],
    pub dev_outside_assist: [f32; 4],
    pub dev_inside: [f32; 4],
    pub dev_half_stroke_x: f32,
    pub dev_half_stroke_y: f32,
    pub is_degenerate: bool,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_compute_aa_stroke_rects(
    max_render_target_size: i32,
    view_m9: *const f32,
    rect4: *const f32,
    stroke_width: f32,
    miter_stroke: bool,
    out: *mut FfiAAStrokeRects,
) -> bool {
    let vm = matrix_from_9(&*(view_m9 as *const [f32; 9]));
    let r = rect_from_4(&*(rect4 as *const [f32; 4]));
    if let Some(res) =
        rect_ops::compute_aa_stroke_rects(max_render_target_size, &vm, r, stroke_width, miter_stroke)
    {
        *out = FfiAAStrokeRects {
            dev_outside: rect_to_4(res.dev_outside),
            dev_outside_assist: rect_to_4(res.dev_outside_assist),
            dev_inside: rect_to_4(res.dev_inside),
            dev_half_stroke_x: res.dev_half_stroke_size.x,
            dev_half_stroke_y: res.dev_half_stroke_size.y,
            is_degenerate: res.is_degenerate,
        };
        true
    } else {
        false
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_ops_draw_stroke_rect_indices(
    miter_stroke: bool,
    out_len: *mut usize,
) -> *const u16 {
    if miter_stroke {
        if !out_len.is_null() {
            unsafe { *out_len = rect_ops::MITER_INDICES.len(); }
        }
        rect_ops::MITER_INDICES.as_ptr()
    } else {
        if !out_len.is_null() {
            unsafe { *out_len = rect_ops::BEVEL_INDICES.len(); }
        }
        rect_ops::BEVEL_INDICES.as_ptr()
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_generate_aa_stroke_rect_geometry(
    color4: *const f32,
    wide_color: bool,
    dev_outside4: *const f32,
    dev_outside_assist4: *const f32,
    dev_inside4: *const f32,
    miter_stroke: bool,
    degenerate: bool,
    dev_half_x: f32,
    dev_half_y: f32,
    uses_msaa_surface: bool,
    tweak_alpha_for_coverage: bool,
    dst: *mut u8,
) -> usize {
    let c = slice::from_raw_parts(color4, 4);
    let mut w = VertexBufWriter::with_capacity(24 * 28);
    rect_ops::generate_aa_stroke_rect_geometry(
        &mut w,
        PMColor4f::new(c[0], c[1], c[2], c[3]),
        wide_color,
        rect_from_4(&*(dev_outside4 as *const [f32; 4])),
        rect_from_4(&*(dev_outside_assist4 as *const [f32; 4])),
        rect_from_4(&*(dev_inside4 as *const [f32; 4])),
        miter_stroke,
        degenerate,
        Point::new(dev_half_x, dev_half_y),
        uses_msaa_surface,
        tweak_alpha_for_coverage,
    );
    let bytes = w.as_slice();
    core::ptr::copy_nonoverlapping(bytes.as_ptr(), dst, bytes.len());
    bytes.len()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_stroke_rect_classify_nested(
    max_render_target_size: i32,
    view_m9: *const f32,
    outer4: *const f32,
    inner4: *const f32,
    out_dev_outside4: *mut f32,
    out_dev_inside4: *mut f32,
    out_half_stroke2: *mut f32,
) -> i32 {
    let vm = matrix_from_9(&*(view_m9 as *const [f32; 9]));
    match rect_ops::stroke_rect_classify_nested(
        max_render_target_size,
        &vm,
        rect_from_4(&*(outer4 as *const [f32; 4])),
        rect_from_4(&*(inner4 as *const [f32; 4])),
    ) {
        NestedStrokeResult::Empty => 0,
        NestedStrokeResult::FillOuter => 1,
        NestedStrokeResult::StrokeNested { dev_outside, dev_inside, dev_half_stroke_size } => {
            *(out_dev_outside4 as *mut [f32; 4]) = rect_to_4(dev_outside);
            *(out_dev_inside4 as *mut [f32; 4]) = rect_to_4(dev_inside);
            *(out_half_stroke2 as *mut [f32; 2]) = [dev_half_stroke_size.x, dev_half_stroke_size.y];
            2
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_region_write_rect(
    irect4: *const i32,
    color4: *const f32,
    wide_color: bool,
    dst: *mut u8,
) -> usize {
    let c = slice::from_raw_parts(color4, 4);
    let mut w = VertexBufWriter::with_capacity(4 * 24);
    rect_ops::region_op_write_rect(
        &mut w,
        irect_from_4(&*(irect4 as *const [i32; 4])),
        PMColor4f::new(c[0], c[1], c[2], c[3]),
        wide_color,
    );
    let bytes = w.as_slice();
    core::ptr::copy_nonoverlapping(bytes.as_ptr(), dst, bytes.len());
    bytes.len()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_lattice_write_cell(
    src_irect4: *const i32,
    dst_rect4: *const f32,
    proxy_width: i32,
    proxy_height: i32,
    bottom_left_origin: bool,
    is_scale_translate: bool,
    view_m9: *const f32,
    color4: *const f32,
    wide_color: bool,
    dst: *mut u8,
) -> usize {
    let vm = matrix_from_9(&*(view_m9 as *const [f32; 9]));
    let c = slice::from_raw_parts(color4, 4);
    let mut w = VertexBufWriter::with_capacity(4 * 48);
    rect_ops::lattice_write_cell(
        &mut w,
        irect_from_4(&*(src_irect4 as *const [i32; 4])),
        rect_from_4(&*(dst_rect4 as *const [f32; 4])),
        proxy_width,
        proxy_height,
        bottom_left_origin,
        is_scale_translate,
        &vm,
        PMColor4f::new(c[0], c[1], c[2], c[3]),
        wide_color,
    );
    let bytes = w.as_slice();
    core::ptr::copy_nonoverlapping(bytes.as_ptr(), dst, bytes.len());
    bytes.len()
}

// ============================================================================
// 4. shadow_rrect_op (ShadowRRectOp)
// ============================================================================

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FfiShadowGeometry {
    pub color: u32,
    pub outer_radius: f32,
    pub umbra_inset: f32,
    pub inner_radius: f32,
    pub blur_radius: f32,
    pub dev_bounds: [f32; 4],
    pub rrect_type: i32,
    pub is_circle: bool,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_shadow_falloff_lut(out128: *mut u8) {
    let lut = shadow_rrect_op::shadow_generate_falloff_lut();
    core::ptr::copy_nonoverlapping(lut.as_ptr(), out128, 128);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_shadow_scale_params(
    view_m9: *const f32,
    rrect_bounds4: *const f32,
    simple_radius_x: f32,
    inset_width: f32,
    out_bounds4: *mut f32,
    out_scaled_radius: *mut f32,
    out_scaled_inset: *mut f32,
) -> bool {
    let vm = matrix_from_9(&*(view_m9 as *const [f32; 9]));
    if let Some((b, sr, si)) = shadow_rrect_op::shadow_scale_params(
        &vm,
        rect_from_4(&*(rrect_bounds4 as *const [f32; 4])),
        simple_radius_x,
        inset_width,
    ) {
        *(out_bounds4 as *mut [f32; 4]) = rect_to_4(b);
        *out_scaled_radius = sr;
        *out_scaled_inset = si;
        true
    } else {
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_shadow_classify(
    color: u32,
    dev_rect4: *const f32,
    dev_radius: f32,
    is_circle: bool,
    blur_radius: f32,
    inset_width: f32,
    out_geo: *mut FfiShadowGeometry,
    out_vert_count: *mut i32,
    out_index_count: *mut i32,
) {
    let (geo, vc, ic) = shadow_rrect_op::shadow_classify_geometry(
        color,
        rect_from_4(&*(dev_rect4 as *const [f32; 4])),
        dev_radius,
        is_circle,
        blur_radius,
        inset_width,
    );
    *out_geo = FfiShadowGeometry {
        color: geo.color,
        outer_radius: geo.outer_radius,
        umbra_inset: geo.umbra_inset,
        inner_radius: geo.inner_radius,
        blur_radius: geo.blur_radius,
        dev_bounds: rect_to_4(geo.dev_bounds),
        rrect_type: geo.rrect_type as i32,
        is_circle: geo.is_circle,
    };
    *out_vert_count = vc;
    *out_index_count = ic;
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_shadow_emit(
    geo_ptr: *const FfiShadowGeometry,
    start_vertex: u16,
    dst_verts: *mut u8,
    dst_indices: *mut u16,
    out_vert_bytes: *mut usize,
    out_index_count: *mut usize,
) -> i32 {
    let g = &*geo_ptr;
    let geo = ShadowGeometry {
        color: g.color,
        outer_radius: g.outer_radius,
        umbra_inset: g.umbra_inset,
        inner_radius: g.inner_radius,
        blur_radius: g.blur_radius,
        dev_bounds: rect_from_4(&g.dev_bounds),
        rrect_type: ShadowRRectType::from_i32(g.rrect_type),
        is_circle: g.is_circle,
    };
    let mut vw = VertexBufWriter::with_capacity(28 * 24);
    let mut idxs = Vec::with_capacity(96);
    let vcount = if geo.is_circle {
        shadow_rrect_op::shadow_emit_circle(&geo, start_vertex, &mut vw, &mut idxs)
    } else {
        shadow_rrect_op::shadow_emit_rrect(&geo, start_vertex, &mut vw, &mut idxs)
    };
    let vb = vw.as_slice();
    core::ptr::copy_nonoverlapping(vb.as_ptr(), dst_verts, vb.len());
    core::ptr::copy_nonoverlapping(idxs.as_ptr(), dst_indices, idxs.len());
    *out_vert_bytes = vb.len();
    *out_index_count = idxs.len();
    vcount
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_ops_draw_shadow_can_combine(
    va: i32,
    ia: i32,
    vb: i32,
    ib: i32,
) -> bool {
    shadow_rrect_op::shadow_can_combine(va, ia, vb, ib)
}

// ============================================================================
// 5. oval_ops (GrOvalOpFactory)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_circle_gp_emit_fs(
    stroke: bool,
    has_clip_plane: bool,
    has_isect_plane: bool,
    has_union_plane: bool,
    has_round_caps: bool,
    cap_radius_fs_in: *const c_char,
    output_coverage: *const c_char,
    out_cb: Option<FfiStrCallback>,
    out_ctx: *mut c_void,
) {
    let s = oval_ops::circle_gp_emit_fs(
        stroke,
        has_clip_plane,
        has_isect_plane,
        has_union_plane,
        has_round_caps,
        cstr_to_str(cap_radius_fs_in),
        cstr_to_str(output_coverage),
    );
    emit_str(out_cb, out_ctx, &s);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_dashed_circle_gp_emit_vs(
    in_dash_params_name: *const c_char,
    wrap_dashes_vs_out: *const c_char,
    last_interval_vs_out: *const c_char,
    out_cb: Option<FfiStrCallback>,
    out_ctx: *mut c_void,
) {
    let s = oval_ops::dashed_circle_gp_emit_vs(
        cstr_to_str(in_dash_params_name),
        cstr_to_str(wrap_dashes_vs_out),
        cstr_to_str(last_interval_vs_out),
    );
    emit_str(out_cb, out_ctx, &s);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_dashed_circle_gp_emit_fs(
    wrap_dashes_fs_in: *const c_char,
    last_interval_fs_in: *const c_char,
    fn_name: *const c_char,
    output_coverage: *const c_char,
    out_cb: Option<FfiStrCallback>,
    out_ctx: *mut c_void,
) {
    let s = oval_ops::dashed_circle_gp_emit_fs(
        cstr_to_str(wrap_dashes_fs_in),
        cstr_to_str(last_interval_fs_in),
        cstr_to_str(fn_name),
        cstr_to_str(output_coverage),
    );
    emit_str(out_cb, out_ctx, &s);
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_ops_draw_dashed_circle_helper_fn_body(
    out_cb: Option<FfiStrCallback>,
    out_ctx: *mut c_void,
) {
    emit_str(out_cb, out_ctx, oval_ops::DASHED_CIRCLE_HELPER_FN_BODY);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_ellipse_gp_emit_fs(
    stroke: bool,
    use_scale: bool,
    float_is_32_bits: bool,
    offsets_fs_in: *const c_char,
    radii_fs_in: *const c_char,
    output_coverage: *const c_char,
    out_cb: Option<FfiStrCallback>,
    out_ctx: *mut c_void,
) {
    let s = oval_ops::ellipse_gp_emit_fs(
        stroke,
        use_scale,
        float_is_32_bits,
        cstr_to_str(offsets_fs_in),
        cstr_to_str(radii_fs_in),
        cstr_to_str(output_coverage),
    );
    emit_str(out_cb, out_ctx, &s);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_di_ellipse_gp_emit_fs(
    style: u32,
    use_scale: bool,
    float_is_32_bits: bool,
    offsets0_fs_in: *const c_char,
    offsets1_fs_in: *const c_char,
    output_coverage: *const c_char,
    out_cb: Option<FfiStrCallback>,
    out_ctx: *mut c_void,
) {
    let s = oval_ops::di_ellipse_gp_emit_fs(
        DIEllipseStyle::from_u32(style),
        use_scale,
        float_is_32_bits,
        cstr_to_str(offsets0_fs_in),
        cstr_to_str(offsets1_fs_in),
        cstr_to_str(output_coverage),
    );
    emit_str(out_cb, out_ctx, &s);
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FfiCircleSetup {
    pub inner_radius: f32,
    pub outer_radius: f32,
    pub clip_plane: [f32; 3],
    pub isect_plane: [f32; 3],
    pub union_plane: [f32; 3],
    pub round_cap_centers: [f32; 4],
    pub dev_bounds: [f32; 4],
    pub op_bounds: [f32; 4],
    pub stroked: bool,
    pub has_clip_plane: bool,
    pub has_isect_plane: bool,
    pub has_union_plane: bool,
    pub has_round_caps: bool,
    pub vert_count: i32,
    pub index_count: i32,
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_ops_draw_circle_op_can_make(
    has_path_effect: bool,
    rec_style: i32,
    cap: i32,
    has_arc: bool,
    start_angle_rad: f32,
    sweep_angle_rad: f32,
    use_center: bool,
) -> bool {
    let arc = if has_arc {
        Some(CircleArcParams {
            start_angle_radians: start_angle_rad,
            sweep_angle_radians: sweep_angle_rad,
            use_center,
        })
    } else {
        None
    };
    oval_ops::circle_op_can_make(has_path_effect, rec_style, cap, arc)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_circle_op_setup(
    view_m9: *const f32,
    cx: f32,
    cy: f32,
    radius: f32,
    rec_style: i32,
    stroke_width: f32,
    stroke_cap: i32,
    has_arc: bool,
    start_angle_rad: f32,
    sweep_angle_rad: f32,
    use_center: bool,
    out: *mut FfiCircleSetup,
) {
    let vm = matrix_from_9(&*(view_m9 as *const [f32; 9]));
    let arc = if has_arc {
        Some(CircleArcParams {
            start_angle_radians: start_angle_rad,
            sweep_angle_radians: sweep_angle_rad,
            use_center,
        })
    } else {
        None
    };
    let s = oval_ops::circle_op_setup(
        &vm,
        Point::new(cx, cy),
        radius,
        rec_style,
        stroke_width,
        stroke_cap,
        arc,
    );
    *out = FfiCircleSetup {
        inner_radius: s.inner_radius,
        outer_radius: s.outer_radius,
        clip_plane: s.clip_plane,
        isect_plane: s.isect_plane,
        union_plane: s.union_plane,
        round_cap_centers: [
            s.round_cap_centers[0].x,
            s.round_cap_centers[0].y,
            s.round_cap_centers[1].x,
            s.round_cap_centers[1].y,
        ],
        dev_bounds: rect_to_4(s.dev_bounds),
        op_bounds: rect_to_4(s.op_bounds),
        stroked: s.stroked,
        has_clip_plane: s.has_clip_plane,
        has_isect_plane: s.has_isect_plane,
        has_union_plane: s.has_union_plane,
        has_round_caps: s.has_round_caps,
        vert_count: s.vert_count,
        index_count: s.index_count,
    };
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_circle_op_emit(
    color4: *const f32,
    wide_color: bool,
    inner_radius: f32,
    outer_radius: f32,
    clip_plane3: *const f32,
    isect_plane3: *const f32,
    union_plane3: *const f32,
    round_caps4: *const f32,
    dev_bounds4: *const f32,
    stroked: bool,
    op_clip: bool,
    op_isect: bool,
    op_union: bool,
    op_round_caps: bool,
    start_vertex: u16,
    dst_verts: *mut u8,
    dst_indices: *mut u16,
    out_vert_bytes: *mut usize,
    out_index_count: *mut usize,
) -> i32 {
    let c = slice::from_raw_parts(color4, 4);
    let cp = *(clip_plane3 as *const [f32; 3]);
    let ip = *(isect_plane3 as *const [f32; 3]);
    let up = *(union_plane3 as *const [f32; 3]);
    let rc = *(round_caps4 as *const [f32; 4]);
    let mut vw = VertexBufWriter::with_capacity(16 * 96);
    let mut idxs = Vec::with_capacity(48);
    let n = oval_ops::circle_op_emit_circle(
        PMColor4f::new(c[0], c[1], c[2], c[3]),
        wide_color,
        inner_radius,
        outer_radius,
        cp,
        ip,
        up,
        [Point::new(rc[0], rc[1]), Point::new(rc[2], rc[3])],
        rect_from_4(&*(dev_bounds4 as *const [f32; 4])),
        stroked,
        op_clip,
        op_isect,
        op_union,
        op_round_caps,
        start_vertex,
        &mut vw,
        &mut idxs,
    );
    let vb = vw.as_slice();
    core::ptr::copy_nonoverlapping(vb.as_ptr(), dst_verts, vb.len());
    core::ptr::copy_nonoverlapping(idxs.as_ptr(), dst_indices, idxs.len());
    *out_vert_bytes = vb.len();
    *out_index_count = idxs.len();
    n
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FfiDashedCircleSetup {
    pub outer_radius: f32,
    pub inner_radius: f32,
    pub on_angle: f32,
    pub total_angle: f32,
    pub start_angle: f32,
    pub phase_angle: f32,
    pub dev_bounds: [f32; 4],
    pub op_bounds: [f32; 4],
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_dashed_circle_setup(
    view_m9: *const f32,
    cx: f32,
    cy: f32,
    radius: f32,
    stroke_width: f32,
    start_angle: f32,
    on_angle: f32,
    off_angle: f32,
    phase_angle: f32,
    out: *mut FfiDashedCircleSetup,
) {
    let vm = matrix_from_9(&*(view_m9 as *const [f32; 9]));
    let s = oval_ops::dashed_circle_op_setup(
        &vm,
        Point::new(cx, cy),
        radius,
        stroke_width,
        start_angle,
        on_angle,
        off_angle,
        phase_angle,
    );
    *out = FfiDashedCircleSetup {
        outer_radius: s.outer_radius,
        inner_radius: s.inner_radius,
        on_angle: s.on_angle,
        total_angle: s.total_angle,
        start_angle: s.start_angle,
        phase_angle: s.phase_angle,
        dev_bounds: rect_to_4(s.dev_bounds),
        op_bounds: rect_to_4(s.op_bounds),
    };
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_dashed_circle_emit(
    color4: *const f32,
    wide_color: bool,
    outer_radius: f32,
    inner_radius: f32,
    on_angle: f32,
    total_angle: f32,
    start_angle: f32,
    phase_angle: f32,
    dev_bounds4: *const f32,
    start_vertex: u16,
    dst_verts: *mut u8,
    dst_indices: *mut u16,
    out_vert_bytes: *mut usize,
    out_index_count: *mut usize,
) -> i32 {
    let c = slice::from_raw_parts(color4, 4);
    let mut vw = VertexBufWriter::with_capacity(16 * 64);
    let mut idxs = Vec::with_capacity(48);
    let n = oval_ops::dashed_circle_op_emit(
        PMColor4f::new(c[0], c[1], c[2], c[3]),
        wide_color,
        outer_radius,
        inner_radius,
        on_angle,
        total_angle,
        start_angle,
        phase_angle,
        rect_from_4(&*(dev_bounds4 as *const [f32; 4])),
        start_vertex,
        &mut vw,
        &mut idxs,
    );
    let vb = vw.as_slice();
    core::ptr::copy_nonoverlapping(vb.as_ptr(), dst_verts, vb.len());
    core::ptr::copy_nonoverlapping(idxs.as_ptr(), dst_indices, idxs.len());
    *out_vert_bytes = vb.len();
    *out_index_count = idxs.len();
    n
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FfiEllipseSetup {
    pub x_radius: f32,
    pub y_radius: f32,
    pub inner_x_radius: f32,
    pub inner_y_radius: f32,
    pub dev_bounds: [f32; 4],
    pub stroked: bool,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_ellipse_op_setup(
    view_m9: *const f32,
    ellipse4: *const f32,
    rec_style: i32,
    stroke_width: f32,
    float_is_32_bits: bool,
    out: *mut FfiEllipseSetup,
) -> bool {
    let vm = matrix_from_9(&*(view_m9 as *const [f32; 9]));
    if let Some(s) = oval_ops::ellipse_op_setup(
        &vm,
        rect_from_4(&*(ellipse4 as *const [f32; 4])),
        rec_style,
        stroke_width,
        float_is_32_bits,
    ) {
        *out = FfiEllipseSetup {
            x_radius: s.x_radius,
            y_radius: s.y_radius,
            inner_x_radius: s.inner_x_radius,
            inner_y_radius: s.inner_y_radius,
            dev_bounds: rect_to_4(s.dev_bounds),
            stroked: s.stroked,
        };
        true
    } else {
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_ellipse_op_emit(
    color4: *const f32,
    wide_color: bool,
    x_radius: f32,
    y_radius: f32,
    inner_x_radius: f32,
    inner_y_radius: f32,
    dev_bounds4: *const f32,
    stroked: bool,
    use_scale: bool,
    uses_msaa_surface: bool,
    dst_verts: *mut u8,
) -> usize {
    let c = slice::from_raw_parts(color4, 4);
    let mut vw = VertexBufWriter::with_capacity(4 * 56);
    oval_ops::ellipse_op_emit_quad(
        PMColor4f::new(c[0], c[1], c[2], c[3]),
        wide_color,
        x_radius,
        y_radius,
        inner_x_radius,
        inner_y_radius,
        rect_from_4(&*(dev_bounds4 as *const [f32; 4])),
        stroked,
        use_scale,
        uses_msaa_surface,
        &mut vw,
    );
    let vb = vw.as_slice();
    core::ptr::copy_nonoverlapping(vb.as_ptr(), dst_verts, vb.len());
    vb.len()
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FfiDIEllipseSetup {
    pub x_radius: f32,
    pub y_radius: f32,
    pub inner_x_radius: f32,
    pub inner_y_radius: f32,
    pub geo_dx: f32,
    pub geo_dy: f32,
    pub style: u32,
    pub bounds: [f32; 4],
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_di_ellipse_op_setup(
    view_m9: *const f32,
    ellipse4: *const f32,
    rec_style: i32,
    stroke_width: f32,
    float_is_32_bits: bool,
    out: *mut FfiDIEllipseSetup,
) -> bool {
    let vm = matrix_from_9(&*(view_m9 as *const [f32; 9]));
    if let Some(s) = oval_ops::di_ellipse_op_setup(
        &vm,
        rect_from_4(&*(ellipse4 as *const [f32; 4])),
        rec_style,
        stroke_width,
        float_is_32_bits,
    ) {
        *out = FfiDIEllipseSetup {
            x_radius: s.x_radius,
            y_radius: s.y_radius,
            inner_x_radius: s.inner_x_radius,
            inner_y_radius: s.inner_y_radius,
            geo_dx: s.geo_dx,
            geo_dy: s.geo_dy,
            style: s.style as u32,
            bounds: rect_to_4(s.bounds),
        };
        true
    } else {
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_di_ellipse_op_emit(
    color4: *const f32,
    wide_color: bool,
    x_radius: f32,
    y_radius: f32,
    inner_x_radius: f32,
    inner_y_radius: f32,
    geo_dx: f32,
    geo_dy: f32,
    bounds4: *const f32,
    style: u32,
    use_scale: bool,
    uses_msaa_surface: bool,
    dst_verts: *mut u8,
) -> usize {
    let c = slice::from_raw_parts(color4, 4);
    let mut vw = VertexBufWriter::with_capacity(4 * 56);
    oval_ops::di_ellipse_op_emit_quad(
        PMColor4f::new(c[0], c[1], c[2], c[3]),
        wide_color,
        x_radius,
        y_radius,
        inner_x_radius,
        inner_y_radius,
        geo_dx,
        geo_dy,
        rect_from_4(&*(bounds4 as *const [f32; 4])),
        DIEllipseStyle::from_u32(style),
        use_scale,
        uses_msaa_surface,
        &mut vw,
    );
    let vb = vw.as_slice();
    core::ptr::copy_nonoverlapping(vb.as_ptr(), dst_verts, vb.len());
    vb.len()
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FfiCircularRRectSetup {
    pub inner_radius: f32,
    pub outer_radius: f32,
    pub op_bounds: [f32; 4],
    pub dev_bounds: [f32; 4],
    pub rrect_type: i32,
    pub vert_count: i32,
    pub index_count: i32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_circular_rrect_setup(
    dev_rect4: *const f32,
    dev_radius: f32,
    dev_stroke_width: f32,
    stroke_only: bool,
    out: *mut FfiCircularRRectSetup,
) {
    let s = oval_ops::circular_rrect_op_setup(
        rect_from_4(&*(dev_rect4 as *const [f32; 4])),
        dev_radius,
        dev_stroke_width,
        stroke_only,
    );
    *out = FfiCircularRRectSetup {
        inner_radius: s.inner_radius,
        outer_radius: s.outer_radius,
        op_bounds: rect_to_4(s.op_bounds),
        dev_bounds: rect_to_4(s.dev_bounds),
        rrect_type: s.rrect_type as i32,
        vert_count: s.vert_count,
        index_count: s.index_count,
    };
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_circular_rrect_emit(
    color4: *const f32,
    wide_color: bool,
    inner_radius: f32,
    outer_radius: f32,
    dev_bounds4: *const f32,
    rrect_type: i32,
    start_vertex: u16,
    dst_verts: *mut u8,
    dst_indices: *mut u16,
    out_vert_bytes: *mut usize,
    out_index_count: *mut usize,
) -> i32 {
    let c = slice::from_raw_parts(color4, 4);
    let mut vw = VertexBufWriter::with_capacity(24 * 40);
    let mut idxs = Vec::with_capacity(72);
    let n = oval_ops::circular_rrect_op_emit(
        PMColor4f::new(c[0], c[1], c[2], c[3]),
        wide_color,
        inner_radius,
        outer_radius,
        rect_from_4(&*(dev_bounds4 as *const [f32; 4])),
        OvalRRectType::from_i32(rrect_type),
        start_vertex,
        &mut vw,
        &mut idxs,
    );
    let vb = vw.as_slice();
    core::ptr::copy_nonoverlapping(vb.as_ptr(), dst_verts, vb.len());
    core::ptr::copy_nonoverlapping(idxs.as_ptr(), dst_indices, idxs.len());
    *out_vert_bytes = vb.len();
    *out_index_count = idxs.len();
    n
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_ops_draw_oval_standard_rrect_indices(
    is_stroke: bool,
    out_len: *mut usize,
) -> *const u16 {
    let slice = oval_ops::oval_rrect_indices(if is_stroke {
        OvalRRectType::Stroke
    } else {
        OvalRRectType::Fill
    });
    if !out_len.is_null() {
        unsafe { *out_len = slice.len(); }
    }
    slice.as_ptr()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_elliptical_rrect_setup(
    dev_rect4: *const f32,
    dev_x_radius: f32,
    dev_y_radius: f32,
    dev_stroke_x: f32,
    dev_stroke_y: f32,
    stroke_only: bool,
    out: *mut FfiEllipseSetup,
) -> bool {
    if let Some(s) = oval_ops::elliptical_rrect_op_setup(
        rect_from_4(&*(dev_rect4 as *const [f32; 4])),
        dev_x_radius,
        dev_y_radius,
        Point::new(dev_stroke_x, dev_stroke_y),
        stroke_only,
    ) {
        *out = FfiEllipseSetup {
            x_radius: s.x_radius,
            y_radius: s.y_radius,
            inner_x_radius: s.inner_x_radius,
            inner_y_radius: s.inner_y_radius,
            dev_bounds: rect_to_4(s.dev_bounds),
            stroked: s.stroked,
        };
        true
    } else {
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_elliptical_rrect_emit(
    color4: *const f32,
    wide_color: bool,
    x_radius: f32,
    y_radius: f32,
    inner_x_radius: f32,
    inner_y_radius: f32,
    dev_bounds4: *const f32,
    stroked: bool,
    use_scale: bool,
    uses_msaa_surface: bool,
    dst_verts: *mut u8,
) -> usize {
    let c = slice::from_raw_parts(color4, 4);
    let mut vw = VertexBufWriter::with_capacity(16 * 56);
    oval_ops::elliptical_rrect_op_emit(
        PMColor4f::new(c[0], c[1], c[2], c[3]),
        wide_color,
        x_radius,
        y_radius,
        inner_x_radius,
        inner_y_radius,
        rect_from_4(&*(dev_bounds4 as *const [f32; 4])),
        stroked,
        use_scale,
        uses_msaa_surface,
        &mut vw,
    );
    let vb = vw.as_slice();
    core::ptr::copy_nonoverlapping(vb.as_ptr(), dst_verts, vb.len());
    vb.len()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_factory_circular_rrect_params(
    view_m9: *const f32,
    rrect_bounds4: *const f32,
    simple_radius: f32,
    rec_style: i32,
    stroke_width: f32,
    out_bounds4: *mut f32,
    out_scaled_radius: *mut f32,
    out_scaled_stroke: *mut f32,
    out_is_stroke_only: *mut bool,
) -> bool {
    let vm = matrix_from_9(&*(view_m9 as *const [f32; 9]));
    if let Some((b, sr, ss, so)) = oval_ops::factory_circular_rrect_params(
        &vm,
        rect_from_4(&*(rrect_bounds4 as *const [f32; 4])),
        simple_radius,
        rec_style,
        stroke_width,
    ) {
        *(out_bounds4 as *mut [f32; 4]) = rect_to_4(b);
        *out_scaled_radius = sr;
        *out_scaled_stroke = ss;
        *out_is_stroke_only = so;
        true
    } else {
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_factory_elliptical_rrect_params(
    view_m9: *const f32,
    rrect_bounds4: *const f32,
    rx: f32,
    ry: f32,
    rec_style: i32,
    stroke_width: f32,
    out_bounds4: *mut f32,
    out_x_radius: *mut f32,
    out_y_radius: *mut f32,
    out_scaled_stroke2: *mut f32,
    out_is_stroke_only: *mut bool,
) -> bool {
    let vm = matrix_from_9(&*(view_m9 as *const [f32; 9]));
    if let Some((b, xr, yr, ss, so)) = oval_ops::factory_elliptical_rrect_params(
        &vm,
        rect_from_4(&*(rrect_bounds4 as *const [f32; 4])),
        Point::new(rx, ry),
        rec_style,
        stroke_width,
    ) {
        *(out_bounds4 as *mut [f32; 4]) = rect_to_4(b);
        *out_x_radius = xr;
        *out_y_radius = yr;
        *(out_scaled_stroke2 as *mut [f32; 2]) = [ss.x, ss.y];
        *out_is_stroke_only = so;
        true
    } else {
        false
    }
}

// ============================================================================
// 6. texture_op (TextureOp)
// ============================================================================

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FfiNormalizationParams {
    pub iw: f32,
    pub inv_h: f32,
    pub y_offset: f32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_proxy_normalization_params(
    width: i32,
    height: i32,
    is_rectangle_texture: bool,
    bottom_left_origin: bool,
    out: *mut FfiNormalizationParams,
) {
    let p = texture_op::proxy_normalization_params(
        width,
        height,
        is_rectangle_texture,
        bottom_left_origin,
    );
    *out = FfiNormalizationParams { iw: p.iw, inv_h: p.inv_h, y_offset: p.y_offset };
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_normalize_and_inset_subset(
    filter: u32,
    params: *const FfiNormalizationParams,
    subset4: *const f32,
    out4: *mut f32,
) {
    let p = NormalizationParams {
        iw: (*params).iw,
        inv_h: (*params).inv_h,
        y_offset: (*params).y_offset,
    };
    let sub = if subset4.is_null() {
        None
    } else {
        Some(rect_from_4(&*(subset4 as *const [f32; 4])))
    };
    let res = texture_op::normalize_and_inset_subset(filter, p, sub);
    *(out4 as *mut [f32; 4]) = rect_to_4(res);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_normalize_src_quad(
    params: *const FfiNormalizationParams,
    src_quad: *mut FfiQuad,
) {
    let p = NormalizationParams {
        iw: (*params).iw,
        inv_h: (*params).inv_h,
        y_offset: (*params).y_offset,
    };
    let mut q = (*src_quad).to_quad();
    texture_op::normalize_src_quad(p, &mut q);
    *src_quad = FfiQuad::from_quad(&q);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_safe_to_ignore_subset_rect(
    aa_type: u32,
    filter: u32,
    device_quad: *const FfiQuad,
    local_quad: *const FfiQuad,
    edge_flags: u32,
    subset4: *const f32,
) -> bool {
    let dq = DrawQuad {
        device: (*device_quad).to_quad(),
        local: (*local_quad).to_quad(),
        edge_flags,
    };
    texture_op::safe_to_ignore_subset_rect(
        AAType::from_u32(aa_type),
        filter,
        &dq,
        rect_from_4(&*(subset4 as *const [f32; 4])),
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_filter_and_mipmap_have_no_effect(
    src_quad: *const FfiQuad,
    dst_quad: *const FfiQuad,
    out_must_filter: *mut bool,
    out_must_mipmap: *mut bool,
) {
    let sq = (*src_quad).to_quad();
    let dq = (*dst_quad).to_quad();
    let (f, m) = texture_op::filter_and_mipmap_have_no_effect(&sq, &dq);
    *out_must_filter = f;
    *out_must_mipmap = m;
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FfiTextureOpCombineParams {
    pub has_desc_a: bool,
    pub has_desc_b: bool,
    pub subset_a: bool,
    pub subset_b: bool,
    pub xform_equal: bool,
    pub aa_a: u32,
    pub aa_b: u32,
    pub chained_quads_a: i32,
    pub chained_quads_b: i32,
    pub saturate_a: bool,
    pub saturate_b: bool,
    pub filter_a: u32,
    pub filter_b: u32,
    pub mipmap_a: u32,
    pub mipmap_b: u32,
    pub swizzle_a: u16,
    pub swizzle_b: u16,
    pub proxy_count_a: u16,
    pub proxy_count_b: u16,
    pub same_first_proxy: bool,
    pub proxies_compatible_dynamic: bool,
    pub dynamic_state_array_support: bool,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_texture_op_decide_combine(
    p: *const FfiTextureOpCombineParams,
    out_upgrade_aa: *mut bool,
) -> i32 {
    let fp = &*p;
    let dec = texture_op::texture_op_decide_combine(&TextureOpCombineParams {
        has_desc_a: fp.has_desc_a,
        has_desc_b: fp.has_desc_b,
        subset_a: fp.subset_a,
        subset_b: fp.subset_b,
        xform_equal: fp.xform_equal,
        aa_a: AAType::from_u32(fp.aa_a),
        aa_b: AAType::from_u32(fp.aa_b),
        chained_quads_a: fp.chained_quads_a,
        chained_quads_b: fp.chained_quads_b,
        saturate_a: fp.saturate_a,
        saturate_b: fp.saturate_b,
        filter_a: fp.filter_a,
        filter_b: fp.filter_b,
        mipmap_a: fp.mipmap_a,
        mipmap_b: fp.mipmap_b,
        swizzle_a: fp.swizzle_a,
        swizzle_b: fp.swizzle_b,
        proxy_count_a: fp.proxy_count_a,
        proxy_count_b: fp.proxy_count_b,
        same_first_proxy: fp.same_first_proxy,
        proxies_compatible_dynamic: fp.proxies_compatible_dynamic,
        dynamic_state_array_support: fp.dynamic_state_array_support,
    });
    if !out_upgrade_aa.is_null() {
        *out_upgrade_aa = dec.upgrade_to_coverage_aa;
    }
    dec.result as i32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_texture_set_next_clump(
    aa_type: u32,
    view_has_persp: bool,
    count: usize,
    pre_view_has_persp: *const bool,
    entry_aa_flags: *const u32,
    out_clump_aa: *mut u32,
) -> usize {
    let pv = if count == 0 {
        &[]
    } else {
        slice::from_raw_parts(pre_view_has_persp, count)
    };
    let af = if count == 0 {
        &[]
    } else {
        slice::from_raw_parts(entry_aa_flags, count)
    };
    let (clump_size, clump_aa) =
        texture_op::texture_set_next_clump(AAType::from_u32(aa_type), view_has_persp, pv, af);
    if !out_clump_aa.is_null() {
        *out_clump_aa = clump_aa as u32;
    }
    clump_size
}

// ============================================================================
// 7. mesh_atlas_dash_ops (DrawAtlasOp, DrawMeshOp, DashOp)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_atlas_build_vertices(
    color4: *const f32,
    sprite_count: usize,
    xforms_f32x4: *const f32,
    rects_f32x4: *const f32,
    colors_u32: *const u32,
    out_bounds4: *mut f32,
    out_cb: Option<FfiBytesCallback>,
    out_ctx: *mut c_void,
) -> bool {
    let c = slice::from_raw_parts(color4, 4);
    let xf_raw = if sprite_count == 0 {
        &[]
    } else {
        slice::from_raw_parts(xforms_f32x4, sprite_count * 4)
    };
    let rc_raw = if sprite_count == 0 {
        &[]
    } else {
        slice::from_raw_parts(rects_f32x4, sprite_count * 4)
    };
    let mut xforms = Vec::with_capacity(sprite_count);
    let mut rects = Vec::with_capacity(sprite_count);
    for i in 0..sprite_count {
        xforms.push(RSXform::new(
            xf_raw[4 * i],
            xf_raw[4 * i + 1],
            xf_raw[4 * i + 2],
            xf_raw[4 * i + 3],
        ));
        rects.push(Rect::from_ltrb(
            rc_raw[4 * i],
            rc_raw[4 * i + 1],
            rc_raw[4 * i + 2],
            rc_raw[4 * i + 3],
        ));
    }
    let cols = if colors_u32.is_null() {
        None
    } else if sprite_count == 0 {
        Some(&[][..])
    } else {
        Some(slice::from_raw_parts(colors_u32, sprite_count))
    };

    if let Some((verts, bounds)) = mesh_atlas_dash_ops::draw_atlas_build_vertices(
        PMColor4f::new(c[0], c[1], c[2], c[3]),
        &xforms,
        &rects,
        cols,
    ) {
        *(out_bounds4 as *mut [f32; 4]) = rect_to_4(bounds);
        emit_bytes(out_cb, out_ctx, &verts);
        true
    } else {
        false
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_ops_draw_mesh_mode_to_prim_type(mode: i32) -> i32 {
    mesh_atlas_dash_ops::mesh_mode_to_primitive_type(mode)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_ops_draw_mesh_attrib_type(attr_type: i32) -> i32 {
    mesh_atlas_dash_ops::mesh_attrib_type_to_gr_vertex_attrib_type(attr_type)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_mesh_make_vertices_sksl(
    has_colors: bool,
    has_tex: bool,
    vs_cb: Option<FfiStrCallback>,
    vs_ctx: *mut c_void,
    fs_cb: Option<FfiStrCallback>,
    fs_ctx: *mut c_void,
    out_stride: *mut usize,
) {
    let (vs, fs, stride) = mesh_atlas_dash_ops::mesh_make_vertices_sksl(has_colors, has_tex);
    emit_str(vs_cb, vs_ctx, &vs);
    emit_str(fs_cb, fs_ctx, &fs);
    if !out_stride.is_null() {
        *out_stride = stride;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_mesh_write_sk_vertices(
    vertex_count: usize,
    positions_f32x2: *const f32,
    colors_u32: *const u32,
    tex_coords_f32x2: *const f32,
    spec_has_colors: bool,
    transform: bool,
    view_m9: *const f32,
    dst: *mut u8,
) -> usize {
    let pos_raw = if vertex_count == 0 {
        &[]
    } else {
        slice::from_raw_parts(positions_f32x2, vertex_count * 2)
    };
    let mut positions = Vec::with_capacity(vertex_count);
    for i in 0..vertex_count {
        positions.push(Point::new(pos_raw[2 * i], pos_raw[2 * i + 1]));
    }
    let colors = if colors_u32.is_null() {
        None
    } else {
        Some(slice::from_raw_parts(colors_u32, vertex_count))
    };
    let tex_vec: Option<Vec<Point>> = if tex_coords_f32x2.is_null() {
        None
    } else {
        let raw = slice::from_raw_parts(tex_coords_f32x2, vertex_count * 2);
        let mut v = Vec::with_capacity(vertex_count);
        for i in 0..vertex_count {
            v.push(Point::new(raw[2 * i], raw[2 * i + 1]));
        }
        Some(v)
    };
    let vm = matrix_from_9(&*(view_m9 as *const [f32; 9]));
    let mut w = VertexBufWriter::with_capacity(vertex_count * 20);
    mesh_atlas_dash_ops::mesh_write_sk_vertices(
        &mut w,
        &positions,
        colors,
        tex_vec.as_deref(),
        spec_has_colors,
        transform,
        &vm,
    );
    let bytes = w.as_slice();
    core::ptr::copy_nonoverlapping(bytes.as_ptr(), dst, bytes.len());
    bytes.len()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_mesh_can_combine(
    is_from_vertices_a: bool,
    is_from_vertices_b: bool,
    prim_type_a: i32,
    prim_type_b: i32,
    vcount_a: i32,
    vcount_b: i32,
    icount_a: i32,
    icount_b: i32,
    spec_hash_a: u32,
    spec_hash_b: u32,
    spec_has_colors: bool,
    color_a4: *const f32,
    color_b4: *const f32,
    helper_compatible: bool,
    matrices_equal: bool,
    uses_local_coords: bool,
    has_tex_coords: bool,
    view_a_finite_persp: bool,
    view_b_finite_persp: bool,
    out_must_cpu_transform: *mut bool,
) -> bool {
    let ca = slice::from_raw_parts(color_a4, 4);
    let cb = slice::from_raw_parts(color_b4, 4);
    if let Some(cpu_tx) = mesh_atlas_dash_ops::mesh_op_can_combine(
        is_from_vertices_a,
        is_from_vertices_b,
        prim_type_a,
        prim_type_b,
        vcount_a,
        vcount_b,
        icount_a,
        icount_b,
        spec_hash_a,
        spec_hash_b,
        spec_has_colors,
        PMColor4f::new(ca[0], ca[1], ca[2], ca[3]),
        PMColor4f::new(cb[0], cb[1], cb[2], cb[3]),
        helper_compatible,
        matrices_equal,
        uses_local_coords,
        has_tex_coords,
        view_a_finite_persp,
        view_b_finite_persp,
    ) {
        if !out_must_cpu_transform.is_null() {
            *out_must_cpu_transform = cpu_tx;
        }
        true
    } else {
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_dash_can_draw(
    pts4: *const f32,
    is_dashed: bool,
    dash_interval_cnt: i32,
    intervals2: *const f32,
    cap: i32,
    stroke_width: f32,
    view_m9: *const f32,
) -> bool {
    let p = slice::from_raw_parts(pts4, 4);
    let iv = if intervals2.is_null() {
        [0.0, 0.0]
    } else {
        let s = slice::from_raw_parts(intervals2, 2);
        [s[0], s[1]]
    };
    let vm = matrix_from_9(&*(view_m9 as *const [f32; 9]));
    mesh_atlas_dash_ops::can_draw_dash_line(
        [Point::new(p[0], p[1]), Point::new(p[2], p[3])],
        is_dashed,
        dash_interval_cnt,
        iv,
        cap,
        stroke_width,
        &vm,
    )
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FfiDashLineData {
    pub view_matrix: [f32; 9],
    pub src_rot_inv: [f32; 9],
    pub pts_rot: [f32; 4],
    pub src_stroke_width: f32,
    pub phase: f32,
    pub intervals: [f32; 2],
    pub parallel_scale: f32,
    pub perpendicular_scale: f32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_dash_make_line_data(
    view_m9: *const f32,
    pts4: *const f32,
    aa_mode: i32,
    intervals2: *const f32,
    phase: f32,
    cap: i32,
    src_stroke_width: f32,
    out_line: *mut FfiDashLineData,
    out_full_dash: *mut bool,
) -> bool {
    let vm = matrix_from_9(&*(view_m9 as *const [f32; 9]));
    let p = slice::from_raw_parts(pts4, 4);
    let iv = slice::from_raw_parts(intervals2, 2);
    if let Some((ld, fd)) = mesh_atlas_dash_ops::dash_make_line_data(
        &vm,
        [Point::new(p[0], p[1]), Point::new(p[2], p[3])],
        DashAAMode::from_i32(aa_mode),
        [iv[0], iv[1]],
        phase,
        cap,
        src_stroke_width,
    ) {
        *out_line = FfiDashLineData {
            view_matrix: ld.view_matrix.mat,
            src_rot_inv: ld.src_rot_inv.mat,
            pts_rot: [ld.pts_rot[0].x, ld.pts_rot[0].y, ld.pts_rot[1].x, ld.pts_rot[1].y],
            src_stroke_width: ld.src_stroke_width,
            phase: ld.phase,
            intervals: ld.intervals,
            parallel_scale: ld.parallel_scale,
            perpendicular_scale: ld.perpendicular_scale,
        };
        *out_full_dash = fd;
        true
    } else {
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_dash_prepare_vertices(
    lines_ptr: *const FfiDashLineData,
    line_count: usize,
    cap: i32,
    aa_mode: i32,
    full_dash: bool,
    out_rect_count: *mut i32,
    out_cb: Option<FfiBytesCallback>,
    out_ctx: *mut c_void,
) -> bool {
    let raw = if line_count == 0 {
        &[]
    } else {
        slice::from_raw_parts(lines_ptr, line_count)
    };
    let mut lines = Vec::with_capacity(line_count);
    for l in raw {
        lines.push(DashLineData {
            view_matrix: matrix_from_9(&l.view_matrix),
            src_rot_inv: matrix_from_9(&l.src_rot_inv),
            pts_rot: [Point::new(l.pts_rot[0], l.pts_rot[1]), Point::new(l.pts_rot[2], l.pts_rot[3])],
            src_stroke_width: l.src_stroke_width,
            phase: l.phase,
            intervals: l.intervals,
            parallel_scale: l.parallel_scale,
            perpendicular_scale: l.perpendicular_scale,
        });
    }
    if let Some((rc, bytes)) = mesh_atlas_dash_ops::dash_prepare_vertices(
        &lines,
        cap,
        DashAAMode::from_i32(aa_mode),
        full_dash,
    ) {
        *out_rect_count = rc;
        emit_bytes(out_cb, out_ctx, &bytes);
        true
    } else {
        false
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_ops_draw_dash_effect_key(
    uses_local_coords: bool,
    aa_mode: i32,
    matrix_key: u32,
) -> u32 {
    mesh_atlas_dash_ops::dash_effect_key(
        uses_local_coords,
        DashAAMode::from_i32(aa_mode),
        matrix_key,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_dashing_circle_emit_fs(
    aa_mode: i32,
    dash_params_fs_in: *const c_char,
    circle_params_fs_in: *const c_char,
    output_coverage: *const c_char,
    out_cb: Option<FfiStrCallback>,
    out_ctx: *mut c_void,
) {
    let s = mesh_atlas_dash_ops::dashing_circle_emit_fs(
        DashAAMode::from_i32(aa_mode),
        cstr_to_str(dash_params_fs_in),
        cstr_to_str(circle_params_fs_in),
        cstr_to_str(output_coverage),
    );
    emit_str(out_cb, out_ctx, &s);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_dashing_line_emit_fs(
    aa_mode: i32,
    dash_params_fs_in: *const c_char,
    rect_params_fs_in: *const c_char,
    output_coverage: *const c_char,
    out_cb: Option<FfiStrCallback>,
    out_ctx: *mut c_void,
) {
    let s = mesh_atlas_dash_ops::dashing_line_emit_fs(
        DashAAMode::from_i32(aa_mode),
        cstr_to_str(dash_params_fs_in),
        cstr_to_str(rect_params_fs_in),
        cstr_to_str(output_coverage),
    );
    emit_str(out_cb, out_ctx, &s);
}

// ============================================================================
// 8. ops_task (OpsTask)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_ops_task_can_reorder(
    a4: *const f32,
    b4: *const f32,
) -> bool {
    ops_task::can_reorder(
        rect_from_4(&*(a4 as *const [f32; 4])),
        rect_from_4(&*(b4 as *const [f32; 4])),
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_ops_task_pre_concat_compatible(
    class_id_a: u32,
    class_id_b: u32,
    has_clip_a: bool,
    has_clip_b: bool,
    clips_equal: bool,
    req_non_overlapping_a: bool,
    req_non_overlapping_b: bool,
    bounds_a4: *const f32,
    bounds_b4: *const f32,
    req_dst_tex_a: bool,
    req_dst_tex_b: bool,
    dst_proxy_equal: bool,
) -> bool {
    ops_task::op_chain_pre_concat_compatible(
        class_id_a,
        class_id_b,
        has_clip_a,
        has_clip_b,
        clips_equal,
        req_non_overlapping_a,
        req_non_overlapping_b,
        rect_from_4(&*(bounds_a4 as *const [f32; 4])),
        rect_from_4(&*(bounds_b4 as *const [f32; 4])),
        req_dst_tex_a,
        req_dst_tex_b,
        dst_proxy_equal,
    )
}

/// Callback invoked by `op_chain_do_concat` to attempt merging op `b_id` into `a_id`.
/// Returns `true` if merged (and writes `a`'s updated bounds to `out_new_a_bounds4`), `false` if kMayChain.
pub type FfiDoConcatCombineCb =
    extern "C" fn(ctx: *mut c_void, a_id: usize, b_id: usize, out_new_a_bounds4: *mut f32) -> bool;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FfiOpNode {
    pub id: usize,
    pub bounds: [f32; 4],
}

/// Action callback invoked by `op_chain_do_concat_live` for every live chain mutation.
/// `action`: 0 = PopBHead, 1 = MoveAToBHead (`a_id`), 2 = PushBHeadToATail.
pub type FfiDoConcatActionCb = extern "C" fn(ctx: *mut c_void, action: i32, a_id: usize);

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_ops_task_do_concat_live(
    chain_a: *const FfiOpNode,
    len_a: usize,
    chain_b: *const FfiOpNode,
    len_b: usize,
    combine_cb: FfiDoConcatCombineCb,
    action_cb: FfiDoConcatActionCb,
    ctx: *mut c_void,
) -> bool {
    let a_vec: Vec<OpNode> = if len_a == 0 {
        Vec::new()
    } else {
        slice::from_raw_parts(chain_a, len_a)
            .iter()
            .map(|n| OpNode { id: n.id, bounds: rect_from_4(&n.bounds) })
            .collect()
    };
    let b_vec: Vec<OpNode> = if len_b == 0 {
        Vec::new()
    } else {
        slice::from_raw_parts(chain_b, len_b)
            .iter()
            .map(|n| OpNode { id: n.id, bounds: rect_from_4(&n.bounds) })
            .collect()
    };

    let (_result, returned_b) = ops_task::op_chain_do_concat_live(
        a_vec,
        b_vec,
        |aid, bid| {
            let mut nb = [0.0_f32; 4];
            if combine_cb(ctx, aid, bid, nb.as_mut_ptr()) {
                Some(rect_from_4(&nb))
            } else {
                None
            }
        },
        |action, aid| {
            action_cb(ctx, action as i32, aid);
        },
    );
    returned_b
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_ops_task_do_concat(
    chain_a: *const FfiOpNode,
    len_a: usize,
    chain_b: *const FfiOpNode,
    len_b: usize,
    combine_cb: FfiDoConcatCombineCb,
    combine_ctx: *mut c_void,
    out_ids: *mut usize,
) -> usize {
    let a_vec: Vec<OpNode> = if len_a == 0 {
        Vec::new()
    } else {
        slice::from_raw_parts(chain_a, len_a)
            .iter()
            .map(|n| OpNode { id: n.id, bounds: rect_from_4(&n.bounds) })
            .collect()
    };
    let b_vec: Vec<OpNode> = if len_b == 0 {
        Vec::new()
    } else {
        slice::from_raw_parts(chain_b, len_b)
            .iter()
            .map(|n| OpNode { id: n.id, bounds: rect_from_4(&n.bounds) })
            .collect()
    };

    let result = ops_task::op_chain_do_concat(a_vec, b_vec, |aid, bid| {
        let mut nb = [0.0_f32; 4];
        if combine_cb(combine_ctx, aid, bid, nb.as_mut_ptr()) {
            Some(rect_from_4(&nb))
        } else {
            None
        }
    });

    for (i, node) in result.iter().enumerate() {
        *out_ids.add(i) = node.id;
    }
    result.len()
}

pub type FfiTryAppendCb = extern "C" fn(ctx: *mut c_void, chain_idx: usize) -> bool;
pub type FfiTryPrependCb = extern "C" fn(ctx: *mut c_void, i: usize, j: usize) -> bool;

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_ops_task_record_op_search(
    chain_bounds4: *const [f32; 4],
    count: usize,
    op_bounds4: *const f32,
    try_append_cb: FfiTryAppendCb,
    ctx: *mut c_void,
) -> isize {
    let bounds: Vec<Rect> = if count == 0 {
        Vec::new()
    } else {
        slice::from_raw_parts(chain_bounds4, count)
            .iter()
            .map(rect_from_4)
            .collect()
    };
    let op_b = rect_from_4(&*(op_bounds4 as *const [f32; 4]));
    match ops_task::ops_task_record_op_search(&bounds, op_b, |idx| try_append_cb(ctx, idx)) {
        Some(idx) => idx as isize,
        None => -1,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_ops_task_forward_combine(
    chain_bounds4: *mut [f32; 4],
    count: usize,
    try_prepend_cb: FfiTryPrependCb,
    ctx: *mut c_void,
) {
    if count < 2 {
        return;
    }
    let mut bounds: Vec<Rect> = slice::from_raw_parts(chain_bounds4, count)
        .iter()
        .map(rect_from_4)
        .collect();
    ops_task::ops_task_forward_combine(&mut bounds, |i, j| try_prepend_cb(ctx, i, j));
    let out = slice::from_raw_parts_mut(chain_bounds4, count);
    for (dst, &r) in out.iter_mut().zip(bounds.iter()) {
        *dst = rect_to_4(r);
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FfiStencilPassInput {
    pub initial_stencil_content: i32,
    pub has_stencil: bool,
    pub perform_stencil_clears_as_draws: bool,
    pub clears_are_faster_than_loads: bool,
    pub discard_stencil_values_after_render_pass: bool,
    pub must_preserve_stencil: bool,
    pub bottom_left_origin: bool,
    pub rt_width: i32,
    pub rt_height: i32,
    pub clipped_content_bounds: [i32; 4],
    pub stencil_cleared_area: [i32; 4],
    pub stencil_has_area_cleared: bool,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FfiStencilPassDecision {
    pub stencil_load_op: i32,
    pub stencil_store_op: i32,
    pub bounds_required_by_stencil: [i32; 4],
    pub native_bounds_required_by_stencil: [i32; 4],
    pub update_cleared_stencil_area: bool,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_ops_task_plan_stencil_pass(
    inp: *const FfiStencilPassInput,
    out: *mut FfiStencilPassDecision,
) {
    let i = &*inp;
    let dec = ops_task::ops_task_plan_stencil_pass(&StencilPassInput {
        initial_stencil_content: StencilContent::from_i32(i.initial_stencil_content),
        has_stencil: i.has_stencil,
        perform_stencil_clears_as_draws: i.perform_stencil_clears_as_draws,
        clears_are_faster_than_loads: i.clears_are_faster_than_loads,
        discard_stencil_values_after_render_pass: i.discard_stencil_values_after_render_pass,
        must_preserve_stencil: i.must_preserve_stencil,
        bottom_left_origin: i.bottom_left_origin,
        rt_width: i.rt_width,
        rt_height: i.rt_height,
        clipped_content_bounds: irect_from_4(&i.clipped_content_bounds),
        stencil_cleared_area: irect_from_4(&i.stencil_cleared_area),
        stencil_has_area_cleared: i.stencil_has_area_cleared,
    });
    *out = FfiStencilPassDecision {
        stencil_load_op: dec.stencil_load_op as i32,
        stencil_store_op: dec.stencil_store_op as i32,
        bounds_required_by_stencil: irect_to_4(dec.bounds_required_by_stencil),
        native_bounds_required_by_stencil: irect_to_4(dec.native_bounds_required_by_stencil),
        update_cleared_stencil_area: dec.update_cleared_stencil_area,
    };
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_draw_ops_task_compute_closed_bounds(
    is_color_noop: bool,
    backing_store_bounds4: *const f32,
    total_bounds4: *const f32,
    bottom_left_origin: bool,
    backing_store_height: i32,
    out_clipped_irect4: *mut i32,
    out_target_update_irect4: *mut i32,
) -> bool {
    if let Some((c, u)) = ops_task::ops_task_compute_closed_bounds(
        is_color_noop,
        rect_from_4(&*(backing_store_bounds4 as *const [f32; 4])),
        rect_from_4(&*(total_bounds4 as *const [f32; 4])),
        bottom_left_origin,
        backing_store_height,
    ) {
        *(out_clipped_irect4 as *mut [i32; 4]) = irect_to_4(c);
        *(out_target_update_irect4 as *mut [i32; 4]) = irect_to_4(u);
        true
    } else {
        false
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_ops_draw_ops_task_merge_stencil_content(
    current: i32,
    incoming: i32,
) -> i32 {
    ops_task::ops_task_merge_stencil_content(
        StencilContent::from_i32(current),
        StencilContent::from_i32(incoming),
    ) as i32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_ops_draw_ops_task_can_continue_concat(
    combine_result: i32,
) -> bool {
    let r = match combine_result {
        0 => ops_base::CombineResult::Merged,
        1 => ops_base::CombineResult::MayChain,
        _ => ops_base::CombineResult::CannotCombine,
    };
    ops_task::ops_task_can_continue_concat(r)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_ops_draw_load_op_is_clear(load_op: i32) -> bool {
    LoadOp::from_i32(load_op) == LoadOp::Clear
}
