//! C++/Rust FFI exports for Phase 4B Module P4.18 (`skia-rs-graphite-geom`).
//!
//! Thin `extern "C"` wrappers delegating all algorithmic logic to
//! `#![forbid(unsafe_code)]` crate `skia-rs-graphite-geom`.

use core::ptr;
use core::slice;

use skia_rs_geometry::{ISize, M44, Matrix, Point, RRect, Rect as SkRect, V2, V4};
use skia_rs_graphite_geom::analytic_blur_mask::{self, BlurPlan, BlurShapeType};
use skia_rs_graphite_geom::analytic_rrect_blur_mask;
use skia_rs_graphite_geom::buffer::{
    self, BufferCapsInfo, BufferGrowthPlan, BufferStateConfig, BufferType, DrawBufferOptions,
    PrepStrideResult, Shareable, StaticCopyStep, StaticPrepPlan, StaticVertexWriterParams,
    SubAllocResetPlan, UploadAllocPlan,
};
use skia_rs_graphite_geom::intersection_tree::IntersectionTree;
use skia_rs_graphite_geom::rect::GraphiteRect;
use skia_rs_graphite_geom::shape::{self, ArcData, ShapeType};
use skia_rs_graphite_geom::storage_context::{
    self, AppendVerticesPlan, FallbackTextureLayout, GradientAllocPlan,
};
use skia_rs_graphite_geom::transform::{self, Transform, TransformType};
use skia_rs_graphite_geom::uniform_layout::{
    self, Layout, UniformOffsetCalculator, UniformWritePlan,
};
use skia_rs_path::{Cap, FillType, Join};
use skia_rs_sksl_core::type_shared::SkSLType;

#[inline]
unsafe fn matrix_from_ptr(m9: *const f32) -> Matrix {
    let mut m = Matrix::identity();
    if !m9.is_null() {
        let vals = slice::from_raw_parts(m9, 9);
        m.set9(&[
            vals[0], vals[1], vals[2], vals[3], vals[4], vals[5], vals[6], vals[7], vals[8],
        ]);
    }
    m
}

#[inline]
unsafe fn m44_from_ptr(m16: *const f32) -> M44 {
    if m16.is_null() {
        return M44::identity();
    }
    let vals = slice::from_raw_parts(m16, 16);
    let mut arr = [0.0_f32; 16];
    arr.copy_from_slice(vals);
    M44 { mat: arr }
}

#[inline]
fn join_from_u32(v: u32) -> Join {
    match v {
        1 => Join::Round,
        2 => Join::Bevel,
        _ => Join::Miter,
    }
}

#[inline]
fn cap_from_u32(v: u32) -> Cap {
    match v {
        1 => Cap::Round,
        2 => Cap::Square,
        _ => Cap::Butt,
    }
}

// ============================================================================
// 1. Transform (`src/gpu/graphite/geom/Transform.cpp`)
// ============================================================================

#[repr(C)]
pub struct FfiTransformInitOut {
    pub inv_m: [f32; 16],
    pub typ: u32,
    pub min_scale_factor: f32,
    pub max_scale_factor: f32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_transform_init(
    m16: *const f32,
    out: *mut FfiTransformInitOut,
) {
    if out.is_null() {
        return;
    }
    let t = Transform::from_m44(m44_from_ptr(m16));
    *out = FfiTransformInitOut {
        inv_m: t.inv_m.mat,
        typ: t.typ as u32,
        min_scale_factor: t.min_scale_factor,
        max_scale_factor: t.max_scale_factor,
    };
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_transform_scale_factors(
    m16: *const f32,
    typ: u32,
    min_scale: f32,
    max_scale: f32,
    px: f32,
    py: f32,
    out_min: *mut f32,
    out_max: *mut f32,
) {
    let t = Transform {
        m: m44_from_ptr(m16),
        inv_m: M44::identity(),
        typ: TransformType::from_u32(typ),
        min_scale_factor: min_scale,
        max_scale_factor: max_scale,
    };
    let (mn, mx) = t.scale_factors(V2 { x: px, y: py });
    if !out_min.is_null() {
        *out_min = mn;
    }
    if !out_max.is_null() {
        *out_max = mx;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_transform_local_aa_radius(
    m16: *const f32,
    typ: u32,
    min_scale: f32,
    max_scale: f32,
    bounds_vals: *const f32,
) -> f32 {
    if bounds_vals.is_null() {
        return f32::INFINITY;
    }
    let bv = slice::from_raw_parts(bounds_vals, 4);
    let t = Transform {
        m: m44_from_ptr(m16),
        inv_m: M44::identity(),
        typ: TransformType::from_u32(typ),
        min_scale_factor: min_scale,
        max_scale_factor: max_scale,
    };
    t.local_aa_radius(GraphiteRect::from_vals([bv[0], bv[1], bv[2], bv[3]]))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_transform_map_rect(
    typ: u32,
    m16: *const f32,
    rect_vals: *const f32,
    out_vals: *mut f32,
) {
    if rect_vals.is_null() || out_vals.is_null() {
        return;
    }
    let rv = slice::from_raw_parts(rect_vals, 4);
    let m = m44_from_ptr(m16);
    let res = transform::map_rect_with_type(
        TransformType::from_u32(typ),
        &m,
        GraphiteRect::from_vals([rv[0], rv[1], rv[2], rv[3]]),
    );
    ptr::copy_nonoverlapping(res.vals.as_ptr(), out_vals, 4);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_transform_map_points_v2(
    m16: *const f32,
    local_in: *const V2,
    device_out: *mut V4,
    count: i32,
) {
    if count <= 0 || local_in.is_null() || device_out.is_null() {
        return;
    }
    let n = count as usize;
    let m = m44_from_ptr(m16);
    let inp = slice::from_raw_parts(local_in, n);
    let out = slice::from_raw_parts_mut(device_out, n);
    transform::map_points_v2(&m, inp, out);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_transform_map_points_v4(
    m16: *const f32,
    input: *const V4,
    output: *mut V4,
    count: i32,
) {
    if count <= 0 || input.is_null() || output.is_null() {
        return;
    }
    let n = count as usize;
    let m = m44_from_ptr(m16);
    let inp = slice::from_raw_parts(input, n);
    let out = slice::from_raw_parts_mut(output, n);
    transform::map_points_v4(&m, inp, out);
}

// ============================================================================
// 2. IntersectionTree (`src/gpu/graphite/geom/IntersectionTree.cpp`)
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_graphite_geom_intersection_tree_new() -> *mut IntersectionTree {
    Box::into_raw(Box::new(IntersectionTree::new()))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_intersection_tree_free(
    tree: *mut IntersectionTree,
) {
    if !tree.is_null() {
        drop(Box::from_raw(tree));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_intersection_tree_intersects(
    tree: *const IntersectionTree,
    rect_vals: *const f32,
) -> bool {
    if tree.is_null() || rect_vals.is_null() {
        return false;
    }
    let rv = slice::from_raw_parts(rect_vals, 4);
    (*tree).intersects(GraphiteRect::from_vals([rv[0], rv[1], rv[2], rv[3]]))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_intersection_tree_add_non_intersecting(
    tree: *mut IntersectionTree,
    rect_vals: *const f32,
) {
    if tree.is_null() || rect_vals.is_null() {
        return;
    }
    let rv = slice::from_raw_parts(rect_vals, 4);
    (*tree).add_non_intersecting(GraphiteRect::from_vals([rv[0], rv[1], rv[2], rv[3]]));
}

// ============================================================================
// 3. Shape (`src/gpu/graphite/geom/Shape.cpp`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_shape_non_path_bounds(
    shape_type: u8,
    rect_vals: *const f32,
    rrect: *const RRect,
    arc: *const ArcData,
    out_vals: *mut f32,
) {
    if out_vals.is_null() {
        return;
    }
    let g_rect = if rect_vals.is_null() {
        GraphiteRect::default()
    } else {
        let rv = slice::from_raw_parts(rect_vals, 4);
        GraphiteRect::from_vals([rv[0], rv[1], rv[2], rv[3]])
    };
    let rr = if rrect.is_null() {
        RRect::make_empty()
    } else {
        *rrect
    };
    let a = if arc.is_null() {
        ArcData {
            oval: SkRect::make_empty(),
            start_angle: 0.0,
            sweep_angle: 0.0,
            is_wedge: false,
        }
    } else {
        *arc
    };
    let res = shape::non_path_bounds(ShapeType::from_u8(shape_type), g_rect, &rr, &a);
    ptr::copy_nonoverlapping(res.vals.as_ptr(), out_vals, 4);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_shape_conservative_contains_rect(
    shape_type: u8,
    shape_rect_vals: *const f32,
    rrect: *const RRect,
    query_vals: *const f32,
) -> bool {
    if query_vals.is_null() {
        return false;
    }
    let qv = slice::from_raw_parts(query_vals, 4);
    let sr = if shape_rect_vals.is_null() {
        GraphiteRect::default()
    } else {
        let sv = slice::from_raw_parts(shape_rect_vals, 4);
        GraphiteRect::from_vals([sv[0], sv[1], sv[2], sv[3]])
    };
    let rr = if rrect.is_null() {
        RRect::make_empty()
    } else {
        *rrect
    };
    shape::non_path_conservative_contains_rect(
        ShapeType::from_u8(shape_type),
        sr,
        &rr,
        GraphiteRect::from_vals([qv[0], qv[1], qv[2], qv[3]]),
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_shape_conservative_contains_point(
    shape_type: u8,
    shape_rect_vals: *const f32,
    rrect: *const RRect,
    px: f32,
    py: f32,
) -> bool {
    let sr = if shape_rect_vals.is_null() {
        GraphiteRect::default()
    } else {
        let sv = slice::from_raw_parts(shape_rect_vals, 4);
        GraphiteRect::from_vals([sv[0], sv[1], sv[2], sv[3]])
    };
    let rr = if rrect.is_null() {
        RRect::make_empty()
    } else {
        *rrect
    };
    shape::non_path_conservative_contains_point(ShapeType::from_u8(shape_type), sr, &rr, px, py)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_geom_shape_convex(
    shape_type: u8,
    simple_fill: bool,
    arc_sweep_angle: f32,
    arc_is_wedge: bool,
    path_is_convex: bool,
    path_last_contour_closed: bool,
) -> bool {
    shape::is_convex(
        ShapeType::from_u8(shape_type),
        simple_fill,
        arc_sweep_angle,
        arc_is_wedge,
        path_is_convex,
        path_last_contour_closed,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_geom_shape_get_inflation_radius(
    shape_type: u8,
    arc_is_wedge: bool,
    join: u32,
    miter_limit: f32,
    cap: u32,
    stroke_width: f32,
) -> f32 {
    shape::get_inflation_radius(
        ShapeType::from_u8(shape_type),
        arc_is_wedge,
        join_from_u32(join),
        miter_limit,
        cap_from_u32(cap),
        stroke_width,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_geom_shape_state_key(
    shape_type: u8,
    inverted: bool,
    path_fill_type: u8,
    include_inverted: bool,
) -> u32 {
    let ft = FillType::from_u8(path_fill_type).unwrap_or(FillType::Winding);
    shape::state_key(ShapeType::from_u8(shape_type), inverted, ft, include_inverted)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_geom_shape_key_size(
    shape_type: u8,
    path_is_empty: bool,
    path_verb_cnt: usize,
    path_point_cnt: usize,
    path_conic_cnt: usize,
) -> u16 {
    shape::key_size(
        ShapeType::from_u8(shape_type),
        path_is_empty,
        path_verb_cnt,
        path_point_cnt,
        path_conic_cnt,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_shape_write_key(
    shape_type: u8,
    inverted: bool,
    include_inverted: bool,
    rect_vals: *const f32,
    rrect: *const RRect,
    arc: *const ArcData,
    path_fill_type: u8,
    path_is_empty: bool,
    path_verbs: *const u8,
    path_verb_cnt: usize,
    path_points: *const Point,
    path_point_cnt: usize,
    path_conics: *const f32,
    path_conic_cnt: usize,
    path_gen_id: u64,
    out_key: *mut u32,
    out_cap: usize,
) -> usize {
    if out_key.is_null() || out_cap == 0 {
        return 0;
    }
    let g_rect = if rect_vals.is_null() {
        GraphiteRect::default()
    } else {
        let rv = slice::from_raw_parts(rect_vals, 4);
        GraphiteRect::from_vals([rv[0], rv[1], rv[2], rv[3]])
    };
    let rr = if rrect.is_null() {
        RRect::make_empty()
    } else {
        *rrect
    };
    let a = if arc.is_null() {
        ArcData {
            oval: SkRect::make_empty(),
            start_angle: 0.0,
            sweep_angle: 0.0,
            is_wedge: false,
        }
    } else {
        *arc
    };
    let verbs = if path_verbs.is_null() || path_verb_cnt == 0 {
        &[]
    } else {
        slice::from_raw_parts(path_verbs, path_verb_cnt)
    };
    let pts = if path_points.is_null() || path_point_cnt == 0 {
        &[]
    } else {
        slice::from_raw_parts(path_points, path_point_cnt)
    };
    let conics = if path_conics.is_null() || path_conic_cnt == 0 {
        &[]
    } else {
        slice::from_raw_parts(path_conics, path_conic_cnt)
    };
    let ft = FillType::from_u8(path_fill_type).unwrap_or(FillType::Winding);
    let out = slice::from_raw_parts_mut(out_key, out_cap);
    shape::write_key(
        ShapeType::from_u8(shape_type),
        inverted,
        include_inverted,
        g_rect,
        &rr,
        &a,
        ft,
        path_is_empty,
        verbs,
        pts,
        conics,
        path_gen_id,
        out,
    )
}

// ============================================================================
// 4. AnalyticBlurMask (`src/gpu/graphite/geom/AnalyticBlurMask.cpp`)
// ============================================================================

#[repr(C)]
pub struct FfiAnalyticBlurPlan {
    pub valid: bool,
    pub shape_type: i32,
    pub draw_bounds: [f32; 4],
    pub dev_to_scaled_shape: [f32; 16],
    pub shape_data: [f32; 4],
    pub blur_data: V2,
    // Rect-specific
    pub table_width: i32,
    // Circle-specific
    pub quantized_radius: f32,
    pub quantized_dev_sigma: f32,
    pub solid_radius: f32,
    pub texture_radius: f32,
    pub use_half_plane_approx: bool,
    pub circle_key_words: [u32; 2],
    // RRect-specific
    pub rrect_to_draw: RRect,
    pub rrect_dimensions: ISize,
    pub rrect_dev_sigma: f32,
}

impl Default for FfiAnalyticBlurPlan {
    fn default() -> Self {
        Self {
            valid: false,
            shape_type: 0,
            draw_bounds: [0.0; 4],
            dev_to_scaled_shape: M44::identity().mat,
            shape_data: [0.0; 4],
            blur_data: V2::default(),
            table_width: 0,
            quantized_radius: 0.0,
            quantized_dev_sigma: 0.0,
            solid_radius: 0.0,
            texture_radius: 0.0,
            use_half_plane_approx: false,
            circle_key_words: [0; 2],
            rrect_to_draw: RRect::make_empty(),
            rrect_dimensions: ISize {
                width: 0,
                height: 0,
            },
            rrect_dev_sigma: 0.0,
        }
    }
}

fn fill_blur_plan(plan: BlurPlan) -> FfiAnalyticBlurPlan {
    let mut out = FfiAnalyticBlurPlan::default();
    out.valid = true;
    match plan {
        BlurPlan::Rect(rp) => {
            out.shape_type = BlurShapeType::Rect as i32;
            out.draw_bounds = rp.draw_bounds.vals;
            out.dev_to_scaled_shape = rp.dev_to_scaled_shape.mat;
            out.shape_data = rp.shape_data.vals;
            out.blur_data = rp.blur_data;
            out.table_width = rp.table_width;
        }
        BlurPlan::Circle(cp) => {
            out.shape_type = BlurShapeType::Circle as i32;
            out.draw_bounds = cp.draw_bounds.vals;
            out.dev_to_scaled_shape = cp.dev_to_scaled_shape.mat;
            out.shape_data = cp.shape_data.vals;
            out.blur_data = cp.blur_data;
            out.quantized_radius = cp.quantized_radius;
            out.quantized_dev_sigma = cp.quantized_dev_sigma;
            out.solid_radius = cp.solid_radius;
            out.texture_radius = cp.texture_radius;
            out.use_half_plane_approx = cp.use_half_plane_approx;
            out.circle_key_words = cp.key_words;
        }
        BlurPlan::RRect(rrp) => {
            out.shape_type = BlurShapeType::RRect as i32;
            out.draw_bounds = rrp.draw_bounds.vals;
            out.dev_to_scaled_shape = rrp.dev_to_scaled_shape.mat;
            out.shape_data = rrp.shape_data.vals;
            out.blur_data = rrp.blur_data;
            out.rrect_to_draw = rrp.rrect_to_draw;
            out.rrect_dimensions = rrp.dimensions;
            out.rrect_dev_sigma = rrp.dev_sigma;
        }
    }
    out
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_analytic_blur_plan(
    m16: *const f32,
    dev_sigma: f32,
    src_rrect: *const RRect,
    dev_rrect: *const RRect,
    float_is_32_bits: bool,
    out: *mut FfiAnalyticBlurPlan,
) -> bool {
    if src_rrect.is_null() || out.is_null() {
        return false;
    }
    let m = m44_from_ptr(m16);
    let dev_rr = if dev_rrect.is_null() {
        None
    } else {
        Some(&*dev_rrect)
    };
    if let Some(plan) =
        analytic_blur_mask::plan_analytic_blur(&m, dev_sigma, &*src_rrect, dev_rr, float_is_32_bits)
    {
        *out = fill_blur_plan(plan);
        true
    } else {
        *out = FfiAnalyticBlurPlan::default();
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_analytic_blur_plan_rect(
    m9: *const f32,
    dev_sigma: f32,
    src_rect: *const SkRect,
    float_is_32_bits: bool,
    out: *mut FfiAnalyticBlurPlan,
) -> bool {
    if src_rect.is_null() || out.is_null() {
        return false;
    }
    let m = matrix_from_ptr(m9);
    if let Some(rp) =
        analytic_blur_mask::plan_rect_blur(&m, dev_sigma, *src_rect, float_is_32_bits)
    {
        *out = fill_blur_plan(BlurPlan::Rect(rp));
        true
    } else {
        *out = FfiAnalyticBlurPlan::default();
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_analytic_blur_plan_circle(
    m9: *const f32,
    dev_sigma: f32,
    src_rect: *const SkRect,
    dev_rect: *const SkRect,
    out: *mut FfiAnalyticBlurPlan,
) -> bool {
    if src_rect.is_null() || dev_rect.is_null() || out.is_null() {
        return false;
    }
    let m = matrix_from_ptr(m9);
    if let Some(cp) = analytic_blur_mask::plan_circle_blur(&m, dev_sigma, *src_rect, *dev_rect) {
        *out = fill_blur_plan(BlurPlan::Circle(cp));
        true
    } else {
        *out = FfiAnalyticBlurPlan::default();
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_analytic_blur_plan_rrect(
    m9: *const f32,
    dev_sigma: f32,
    src_rrect: *const RRect,
    dev_rrect: *const RRect,
    out: *mut FfiAnalyticBlurPlan,
) -> bool {
    if src_rrect.is_null() || dev_rrect.is_null() || out.is_null() {
        return false;
    }
    let m = matrix_from_ptr(m9);
    if let Some(rrp) =
        analytic_blur_mask::plan_rrect_blur(&m, dev_sigma, &*src_rrect, &*dev_rrect)
    {
        *out = fill_blur_plan(BlurPlan::RRect(rrp));
        true
    } else {
        *out = FfiAnalyticBlurPlan::default();
        false
    }
}

// ============================================================================
// 5. AnalyticRRectBlurMask (`src/gpu/graphite/geom/AnalyticRRectBlurMask.cpp`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_rrect_blur_fill_cdf_lut(
    dst: *mut u8,
    row_bytes: usize,
) {
    if dst.is_null() || row_bytes < analytic_rrect_blur_mask::CDF_LUT_WIDTH {
        return;
    }
    let total = row_bytes * (analytic_rrect_blur_mask::CDF_LUT_HEIGHT - 1)
        + analytic_rrect_blur_mask::CDF_LUT_WIDTH;
    let slice = slice::from_raw_parts_mut(dst, total);
    analytic_rrect_blur_mask::fill_cdf_lut(slice, row_bytes);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_rrect_blur_is_circle(
    rrect: *const RRect,
    sigma_x: f32,
    sigma_y: f32,
) -> bool {
    if rrect.is_null() {
        return false;
    }
    analytic_rrect_blur_mask::is_circle_blur(
        &*rrect,
        V2 {
            x: sigma_x,
            y: sigma_y,
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_rrect_blur_circle_params(
    rrect: *const RRect,
    sigma_x: f32,
    sigma_y: f32,
    out_x: *mut f32,
    out_y: *mut f32,
) {
    if rrect.is_null() {
        return;
    }
    let v = analytic_rrect_blur_mask::circle_params(
        &*rrect,
        V2 {
            x: sigma_x,
            y: sigma_y,
        },
    );
    if !out_x.is_null() {
        *out_x = v.x;
    }
    if !out_y.is_null() {
        *out_y = v.y;
    }
}

// ============================================================================
// 6. UniformOffsetCalculator & UniformManager (`src/gpu/graphite/layout/UniformManager.cpp`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_uniform_advance_offset(
    layout: u8,
    offset: *mut i32,
    req_alignment: *mut i32,
    sksl_type: i8,
    count: i32,
) -> i32 {
    if offset.is_null() || req_alignment.is_null() {
        return 0;
    }
    let ty = SkSLType::from_i8(sksl_type).unwrap_or(SkSLType::Float);
    let mut calc = UniformOffsetCalculator {
        layout: Layout::from_u8(layout),
        offset: *offset,
        req_alignment: *req_alignment,
    };
    let start = calc.advance_offset(ty, count);
    *offset = calc.offset;
    *req_alignment = calc.req_alignment;
    start
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_uniform_advance_struct(
    layout: u8,
    offset: *mut i32,
    req_alignment: *mut i32,
    sub_layout: u8,
    sub_offset: i32,
    sub_req_alignment: i32,
    count: i32,
) -> i32 {
    if offset.is_null() || req_alignment.is_null() {
        return 0;
    }
    let mut calc = UniformOffsetCalculator {
        layout: Layout::from_u8(layout),
        offset: *offset,
        req_alignment: *req_alignment,
    };
    let sub = UniformOffsetCalculator {
        layout: Layout::from_u8(sub_layout),
        offset: sub_offset,
        req_alignment: sub_req_alignment,
    };
    let start = calc.advance_struct(&sub, count);
    *offset = calc.offset;
    *req_alignment = calc.req_alignment;
    start
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_uniform_adjust_matrix_type(
    sksl_type: i8,
    count: i32,
    out_type: *mut i8,
    out_count: *mut i32,
) {
    let ty = SkSLType::from_i8(sksl_type).unwrap_or(SkSLType::Void);
    let (adj_ty, adj_cnt) = uniform_layout::adjust_for_matrix_type(ty, count);
    if !out_type.is_null() {
        *out_type = adj_ty as i8;
    }
    if !out_count.is_null() {
        *out_count = adj_cnt;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_uniform_plan_write(
    layout: u8,
    cur_storage_size: i32,
    sksl_type: i8,
    count: i32,
    out_plan: *mut UniformWritePlan,
) {
    if out_plan.is_null() {
        return;
    }
    let ty = SkSLType::from_i8(sksl_type).unwrap_or(SkSLType::Float);
    *out_plan = uniform_layout::plan_uniform_write(Layout::from_u8(layout), cur_storage_size, ty, count);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_uniform_encode_write(
    plan: *const UniformWritePlan,
    src: *const u8,
    dst: *mut u8,
) {
    if plan.is_null() || src.is_null() || dst.is_null() {
        return;
    }
    let p = &*plan;
    let src_bytes = (p.src_stride as usize) * (p.elem_count as usize);
    let dst_bytes = p.total_append_bytes as usize;
    let src_slice = slice::from_raw_parts(src, src_bytes);
    let dst_slice = slice::from_raw_parts_mut(dst, dst_bytes);
    uniform_layout::encode_uniform_write(p, src_slice, dst_slice);
}

// ============================================================================
// 7. StorageContext (`src/gpu/graphite/layout/StorageContext.cpp`)
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_graphite_geom_storage_max_bytes(
    max_fallback_tex_size: i32,
    storage_buffer_support: bool,
    max_storage_buffer_bytes: i32,
) -> i32 {
    storage_context::compute_max_storage_bytes(
        max_fallback_tex_size,
        storage_buffer_support,
        max_storage_buffer_bytes,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_storage_plan_gradient_alloc(
    num_stops: i32,
    current_float_len: i32,
    storage_buffer_support: bool,
    max_storage_bytes: i32,
    out_plan: *mut GradientAllocPlan,
) -> bool {
    if out_plan.is_null() {
        return false;
    }
    if let Some(plan) = storage_context::plan_gradient_allocation(
        num_stops,
        current_float_len,
        storage_buffer_support,
        max_storage_bytes,
    ) {
        *out_plan = plan;
        true
    } else {
        false
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_geom_storage_record_alignment(
    running_lcm: u32,
    stride: usize,
    align: usize,
    storage_buffer_support: bool,
) -> u32 {
    storage_context::record_alignment(running_lcm, stride, align, storage_buffer_support)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_storage_plan_append_vertices(
    cur_vertex_bytes: usize,
    grad_data_size: usize,
    max_storage_bytes: usize,
    storage_buffer_support: bool,
    running_lcm: u32,
    count: usize,
    stride: usize,
    align: usize,
    out_plan: *mut AppendVerticesPlan,
) {
    if out_plan.is_null() {
        return;
    }
    *out_plan = storage_context::plan_append_vertices(
        cur_vertex_bytes,
        grad_data_size,
        max_storage_bytes,
        storage_buffer_support,
        running_lcm,
        count,
        stride,
        align,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_storage_copy_padded_vertices(
    src: *const u8,
    dst: *mut u8,
    count: usize,
    stride: usize,
    padded_stride: usize,
) {
    if src.is_null() || dst.is_null() || count == 0 {
        return;
    }
    let src_slice = slice::from_raw_parts(src, count * stride);
    let dst_slice = slice::from_raw_parts_mut(dst, count * padded_stride);
    storage_context::copy_padded_vertices(src_slice, dst_slice, count, stride, padded_stride);
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_geom_storage_finalize_precached_size(
    grad_bytes_len: usize,
    running_lcm: u32,
) -> usize {
    storage_context::finalize_precached_size(grad_bytes_len, running_lcm)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_storage_fallback_texture_layout(
    grad_size: usize,
    vert_size: usize,
    max_storage_bytes: usize,
    max_fallback_tex_size: i32,
    out_layout: *mut FallbackTextureLayout,
) {
    if out_layout.is_null() {
        return;
    }
    *out_layout = storage_context::compute_fallback_texture_layout(
        grad_size,
        vert_size,
        max_storage_bytes,
        max_fallback_tex_size,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_storage_pack_fallback_texture(
    grad_raw_bytes: *const u8,
    grad_raw_len: usize,
    grad_padded_size: usize,
    vert_bytes: *const u8,
    vert_len: usize,
    dst_padded: *mut u8,
    dst_len: usize,
) {
    if dst_padded.is_null() || dst_len == 0 {
        return;
    }
    let grad = if grad_raw_bytes.is_null() || grad_raw_len == 0 {
        &[]
    } else {
        slice::from_raw_parts(grad_raw_bytes, grad_raw_len)
    };
    let vert = if vert_bytes.is_null() || vert_len == 0 {
        &[]
    } else {
        slice::from_raw_parts(vert_bytes, vert_len)
    };
    let dst = slice::from_raw_parts_mut(dst_padded, dst_len);
    storage_context::pack_fallback_texture(grad, grad_padded_size, vert, dst);
}

// ============================================================================
// 8. Buffer / BufferManager / UploadBufferManager / ClientMappedBufferManager
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_graphite_geom_buffer_should_call_on_map(is_mapped: bool) -> bool {
    buffer::buffer_should_call_on_map(is_mapped)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_geom_buffer_default_is_unmappable(is_mapped: bool) -> bool {
    buffer::buffer_default_is_unmappable(is_mapped)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_geom_client_mapped_should_post(
    intended_recipient: u32,
    potential_recipient: u32,
) -> bool {
    buffer::client_mapped_should_post_message(intended_recipient, potential_recipient)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_upload_plan_bind_info(
    required_bytes: usize,
    required_alignment: usize,
    min_alignment: u32,
    has_reused_buffer: bool,
    reused_buffer_size: usize,
    reused_buffer_offset: u32,
    out_plan: *mut UploadAllocPlan,
) {
    if out_plan.is_null() {
        return;
    }
    *out_plan = buffer::plan_upload_bind_info(
        required_bytes,
        required_alignment,
        min_alignment,
        has_reused_buffer,
        reused_buffer_size,
        reused_buffer_offset,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_buffer_state_config(
    buffer_type: i32,
    is_gpu_only: bool,
    opts: *const DrawBufferOptions,
    caps: *const BufferCapsInfo,
    out_cfg: *mut BufferStateConfig,
) {
    if opts.is_null() || caps.is_null() || out_cfg.is_null() {
        return;
    }
    *out_cfg = buffer::compute_buffer_state_config(
        BufferType::from_i32(buffer_type),
        is_gpu_only,
        &*opts,
        &*caps,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_buffer_minimum_alignment(
    buffer_type: i32,
    use_transfer_buffers: bool,
    caps: *const BufferCapsInfo,
) -> u32 {
    if caps.is_null() {
        return 4;
    }
    buffer::minimum_alignment(BufferType::from_i32(buffer_type), use_transfer_buffers, &*caps)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_geom_suballoc_initial_remaining(
    has_buffer: bool,
    buffer_size: usize,
    stride: u32,
) -> u32 {
    buffer::suballoc_initial_remaining(has_buffer, buffer_size, stride)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_suballoc_prep_for_stride(
    has_buffer: bool,
    buffer_size: usize,
    min_alignment: u32,
    cur_offset: u32,
    cur_stride: u32,
    cur_remaining: u32,
    stride: usize,
    align: usize,
    min_count: usize,
    headroom: usize,
    out_res: *mut PrepStrideResult,
) {
    if out_res.is_null() {
        return;
    }
    *out_res = buffer::suballoc_prep_for_stride(
        has_buffer,
        buffer_size,
        min_alignment,
        cur_offset,
        cur_stride,
        cur_remaining,
        stride,
        align,
        min_count,
        headroom,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_suballoc_plan_reset(
    mapping_failed: bool,
    shareable: u8,
    same_as_available: bool,
    self_remaining_bytes: u32,
    available_remaining_bytes: u32,
    min_alignment: u32,
    cur_offset: u32,
    out_plan: *mut SubAllocResetPlan,
) {
    if out_plan.is_null() {
        return;
    }
    *out_plan = buffer::plan_suballoc_reset(
        mapping_failed,
        Shareable::from_u8(shareable),
        same_as_available,
        self_remaining_bytes,
        available_remaining_bytes,
        min_alignment,
        cur_offset,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_buffer_next_size(
    required_bytes32: u32,
    min_block_size: u32,
    max_block_size: u32,
    last_buffer_size: u32,
    out_plan: *mut BufferGrowthPlan,
) {
    if out_plan.is_null() {
        return;
    }
    *out_plan = buffer::compute_next_buffer_size(
        required_bytes32,
        min_block_size,
        max_block_size,
        last_buffer_size,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_static_vertex_writer_params(
    count: usize,
    stride: usize,
    out_params: *mut StaticVertexWriterParams,
) {
    if out_params.is_null() {
        return;
    }
    *out_params = buffer::static_vertex_writer_params(count, stride);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_static_plan_prepare(
    min_alignment: u32,
    total_required_bytes: u32,
    required_bytes: usize,
    required_alignment: usize,
    mapping_failed: bool,
    out_plan: *mut StaticPrepPlan,
) {
    if out_plan.is_null() {
        return;
    }
    *out_plan = buffer::plan_prepare_static_data(
        min_alignment,
        total_required_bytes,
        required_bytes,
        required_alignment,
        mapping_failed,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_static_copy_range_step(
    cur_offset: u32,
    min_alignment: u32,
    required_alignment: u32,
    src_size: u32,
    out_step: *mut StaticCopyStep,
) {
    if out_step.is_null() {
        return;
    }
    *out_step = buffer::static_copy_range_step(
        cur_offset,
        min_alignment,
        required_alignment,
        src_size,
    );
}
