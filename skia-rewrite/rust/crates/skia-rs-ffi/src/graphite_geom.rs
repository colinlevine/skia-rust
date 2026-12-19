//! C++/Rust FFI exports for `skia-rs-graphite-geom`.
//!
//! Thin `extern "C"` wrappers delegating all algorithmic logic to
//! `#![forbid(unsafe_code)]` crate `skia-rs-graphite-geom`.

use core::ffi::c_void;
use core::slice;

use skia_rs_geometry::{ISize, M44, Matrix, Point, RRect, Rect as SkRect, V2, V4};
use skia_rs_graphite_geom::analytic_blur_mask::{self, BlurPlan, BlurShapeType};
use skia_rs_graphite_geom::analytic_rrect_blur_mask;
use skia_rs_graphite_geom::buffer::{
    self, BufferCapsInfo, BufferGrowthPlan, BufferType, DrawBufferOptions, PrepStrideResult,
    Shareable, StaticCopyStep, StaticPrepPlan, StaticVertexWriterParams, SubAllocResetPlan,
    UploadAllocPlan,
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
        let v = slice::from_raw_parts(m9, 9);
        m.set9(&[v[0], v[1], v[2], v[3], v[4], v[5], v[6], v[7], v[8]]);
    }
    m
}

#[inline]
unsafe fn m44_from_ptr(m16: *const f32) -> M44 {
    if m16.is_null() {
        return M44::identity();
    }
    let mut mat = [0.0_f32; 16];
    mat.copy_from_slice(slice::from_raw_parts(m16, 16));
    M44 { mat }
}

#[inline]
unsafe fn slice_or_empty<'a, T>(ptr: *const T, len: usize) -> &'a [T] {
    if ptr.is_null() || len == 0 { &[] } else { slice::from_raw_parts(ptr, len) }
}

#[inline]
unsafe fn rect_from_ptr(vals: *const f32) -> GraphiteRect {
    if vals.is_null() {
        GraphiteRect::default()
    } else {
        let v = slice::from_raw_parts(vals, 4);
        GraphiteRect::from_vals([v[0], v[1], v[2], v[3]])
    }
}

#[inline]
unsafe fn rrect_from_raw(p: *const u8) -> RRect {
    if p.is_null() { RRect::make_empty() } else { *(p as *const RRect) }
}

// ============================================================================
// Shared FFI POD types
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct FfiRectVals {
    pub v: [f32; 4],
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct FfiFloat2 {
    pub x: f32,
    pub y: f32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiArcData {
    pub oval: [f32; 4],
    pub start_angle: f32,
    pub sweep_angle: f32,
    pub is_wedge: bool,
}

impl FfiArcData {
    #[inline]
    fn to_arc_data(self) -> ArcData {
        ArcData {
            oval: SkRect {
                left: self.oval[0],
                top: self.oval[1],
                right: self.oval[2],
                bottom: self.oval[3],
            },
            start_angle: self.start_angle,
            sweep_angle: self.sweep_angle,
            is_wedge: self.is_wedge,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiRRect {
    pub rect: [f32; 4],
    pub radii: [[f32; 2]; 4],
    pub rtype: i32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiTransformInitOut {
    pub inv_m: [f32; 16],
    pub typ: u32,
    pub min_scale_factor: f32,
    pub max_scale_factor: f32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiAnalyticBlurPlan {
    pub valid: bool,
    pub shape_type: i32,
    pub draw_bounds: [f32; 4],
    pub dev_to_scaled_shape: [f32; 16],
    pub shape_data: [f32; 4],
    pub blur_data: [f32; 2],
    pub table_width: i32,
    pub quantized_radius: f32,
    pub quantized_dev_sigma: f32,
    pub solid_radius: f32,
    pub texture_radius: f32,
    pub use_half_plane_approx: bool,
    pub circle_key_words: [u32; 2],
    pub rrect_to_draw: FfiRRect,
    pub rrect_dimensions: [i32; 2],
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
            blur_data: [0.0; 2],
            table_width: 0,
            quantized_radius: 0.0,
            quantized_dev_sigma: 0.0,
            solid_radius: 0.0,
            texture_radius: 0.0,
            use_half_plane_approx: false,
            circle_key_words: [0; 2],
            rrect_to_draw: FfiRRect {
                rect: [0.0; 4],
                radii: [[0.0; 2]; 4],
                rtype: 0,
            },
            rrect_dimensions: [0; 2],
            rrect_dev_sigma: 0.0,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiAdjustedUniformType {
    pub sksl_type: i8,
    pub count: i32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiGradientAllocResult {
    pub valid: bool,
    pub plan: GradientAllocPlan,
}

// ============================================================================
// 1. Transform
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_transform_init(
    m16: *const f32,
) -> FfiTransformInitOut {
    let t = Transform::from_m44(m44_from_ptr(m16));
    FfiTransformInitOut {
        inv_m: t.inv_m.mat,
        typ: t.typ as u32,
        min_scale_factor: t.min_scale_factor,
        max_scale_factor: t.max_scale_factor,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_transform_scale_factors(
    m16: *const f32,
    typ: u32,
    min_scale: f32,
    max_scale: f32,
    px: f32,
    py: f32,
) -> FfiFloat2 {
    let t = Transform {
        m: m44_from_ptr(m16),
        inv_m: M44::identity(),
        typ: TransformType::from_u32(typ),
        min_scale_factor: min_scale,
        max_scale_factor: max_scale,
    };
    let (x, y) = t.scale_factors(V2 { x: px, y: py });
    FfiFloat2 { x, y }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_transform_local_aa_radius(
    m16: *const f32,
    typ: u32,
    min_scale: f32,
    max_scale: f32,
    bounds: FfiRectVals,
) -> f32 {
    let t = Transform {
        m: m44_from_ptr(m16),
        inv_m: M44::identity(),
        typ: TransformType::from_u32(typ),
        min_scale_factor: min_scale,
        max_scale_factor: max_scale,
    };
    t.local_aa_radius(GraphiteRect::from_vals(bounds.v))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_transform_map_rect(
    typ: u32,
    m16: *const f32,
    rect: FfiRectVals,
) -> FfiRectVals {
    let m = m44_from_ptr(m16);
    FfiRectVals {
        v: transform::map_rect_with_type(
            TransformType::from_u32(typ),
            &m,
            GraphiteRect::from_vals(rect.v),
        )
        .vals,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_transform_map_points_v2(
    m16: *const f32,
    local_in: *const f32,
    device_out: *mut f32,
    count: i32,
) {
    if count <= 0 || local_in.is_null() || device_out.is_null() {
        return;
    }
    let n = count as usize;
    let m = m44_from_ptr(m16);
    transform::map_points_v2(
        &m,
        slice::from_raw_parts(local_in as *const V2, n),
        slice::from_raw_parts_mut(device_out as *mut V4, n),
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_transform_map_points_v4(
    m16: *const f32,
    input: *const f32,
    output: *mut f32,
    count: i32,
) {
    if count <= 0 || input.is_null() || output.is_null() {
        return;
    }
    let n = count as usize;
    let m = m44_from_ptr(m16);
    transform::map_points_v4(
        &m,
        slice::from_raw_parts(input as *const V4, n),
        slice::from_raw_parts_mut(output as *mut V4, n),
    );
}

// ============================================================================
// 2. IntersectionTree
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
    rect: FfiRectVals,
) -> bool {
    !tree.is_null() && (*tree).intersects(GraphiteRect::from_vals(rect.v))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_intersection_tree_add_non_intersecting(
    tree: *mut IntersectionTree,
    rect: FfiRectVals,
) {
    if !tree.is_null() {
        (*tree).add_non_intersecting(GraphiteRect::from_vals(rect.v));
    }
}

// ============================================================================
// 3. Shape
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_shape_non_path_bounds(
    shape_type: u8,
    rect_vals: *const f32,
    rrect_raw: *const u8,
    arc: *const FfiArcData,
) -> FfiRectVals {
    let g_rect = rect_from_ptr(rect_vals);
    let rr = rrect_from_raw(rrect_raw);
    let a = if arc.is_null() {
        ArcData {
            oval: SkRect::make_empty(),
            start_angle: 0.0,
            sweep_angle: 0.0,
            is_wedge: false,
        }
    } else {
        (*arc).to_arc_data()
    };
    FfiRectVals {
        v: shape::non_path_bounds(ShapeType::from_u8(shape_type), g_rect, &rr, &a).vals,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_shape_conservative_contains_rect(
    shape_type: u8,
    shape_rect_vals: *const f32,
    rrect_raw: *const u8,
    query: FfiRectVals,
) -> bool {
    let sr = rect_from_ptr(shape_rect_vals);
    let rr = rrect_from_raw(rrect_raw);
    shape::non_path_conservative_contains_rect(
        ShapeType::from_u8(shape_type),
        sr,
        &rr,
        GraphiteRect::from_vals(query.v),
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_shape_conservative_contains_point(
    shape_type: u8,
    shape_rect_vals: *const f32,
    rrect_raw: *const u8,
    px: f32,
    py: f32,
) -> bool {
    let sr = rect_from_ptr(shape_rect_vals);
    let rr = rrect_from_raw(rrect_raw);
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
    let j = match join { 1 => Join::Round, 2 => Join::Bevel, _ => Join::Miter };
    let c = match cap { 1 => Cap::Round, 2 => Cap::Square, _ => Cap::Butt };
    shape::get_inflation_radius(
        ShapeType::from_u8(shape_type),
        arc_is_wedge,
        j,
        miter_limit,
        c,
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
    rrect_raw: *const u8,
    arc: *const FfiArcData,
    path_fill_type: u8,
    path_is_empty: bool,
    path_verbs: *const u8,
    path_verb_cnt: usize,
    path_points_f32: *const f32,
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
    let g_rect = rect_from_ptr(rect_vals);
    let rr = rrect_from_raw(rrect_raw);
    let a = if arc.is_null() {
        ArcData {
            oval: SkRect::make_empty(),
            start_angle: 0.0,
            sweep_angle: 0.0,
            is_wedge: false,
        }
    } else {
        (*arc).to_arc_data()
    };
    let ft = FillType::from_u8(path_fill_type).unwrap_or(FillType::Winding);
    shape::write_key(
        ShapeType::from_u8(shape_type),
        inverted,
        include_inverted,
        g_rect,
        &rr,
        &a,
        ft,
        path_is_empty,
        slice_or_empty(path_verbs, path_verb_cnt),
        slice_or_empty(path_points_f32 as *const Point, path_point_cnt),
        slice_or_empty(path_conics, path_conic_cnt),
        path_gen_id,
        slice::from_raw_parts_mut(out_key, out_cap),
    )
}

// ============================================================================
// 4. AnalyticBlurMask & AnalyticRRectBlurMask
// ============================================================================

fn rrect_to_ffi(rr: RRect) -> FfiRRect {
    FfiRRect {
        rect: [rr.rect.left, rr.rect.top, rr.rect.right, rr.rect.bottom],
        radii: [
            [rr.radii[0].x, rr.radii[0].y],
            [rr.radii[1].x, rr.radii[1].y],
            [rr.radii[2].x, rr.radii[2].y],
            [rr.radii[3].x, rr.radii[3].y],
        ],
        rtype: rr.rtype,
    }
}

fn fill_blur_plan(plan: BlurPlan) -> FfiAnalyticBlurPlan {
    let mut out = FfiAnalyticBlurPlan { valid: true, ..Default::default() };
    match plan {
        BlurPlan::Rect(rp) => {
            out.shape_type = BlurShapeType::Rect as i32;
            out.draw_bounds = rp.draw_bounds.vals;
            out.dev_to_scaled_shape = rp.dev_to_scaled_shape.mat;
            out.shape_data = rp.shape_data.vals;
            out.blur_data = [rp.blur_data.x, rp.blur_data.y];
            out.table_width = rp.table_width;
        }
        BlurPlan::Circle(cp) => {
            out.shape_type = BlurShapeType::Circle as i32;
            out.draw_bounds = cp.draw_bounds.vals;
            out.dev_to_scaled_shape = cp.dev_to_scaled_shape.mat;
            out.shape_data = cp.shape_data.vals;
            out.blur_data = [cp.blur_data.x, cp.blur_data.y];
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
            out.blur_data = [rrp.blur_data.x, rrp.blur_data.y];
            out.rrect_to_draw = rrect_to_ffi(rrp.rrect_to_draw);
            let ISize { width, height } = rrp.dimensions;
            out.rrect_dimensions = [width, height];
            out.rrect_dev_sigma = rrp.dev_sigma;
        }
    }
    out
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_analytic_blur_plan(
    m16: *const f32,
    dev_sigma: f32,
    src_rrect_raw: *const u8,
    dev_rrect_raw: *const u8,
    float_is_32_bits: bool,
) -> FfiAnalyticBlurPlan {
    if src_rrect_raw.is_null() {
        return FfiAnalyticBlurPlan::default();
    }
    let m = m44_from_ptr(m16);
    let src = &*(src_rrect_raw as *const RRect);
    let dev = if dev_rrect_raw.is_null() { None } else { Some(&*(dev_rrect_raw as *const RRect)) };
    analytic_blur_mask::plan_analytic_blur(&m, dev_sigma, src, dev, float_is_32_bits)
        .map(fill_blur_plan)
        .unwrap_or_default()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_analytic_blur_plan_rect(
    m9: *const f32,
    dev_sigma: f32,
    src_rect: *const f32,
    float_is_32_bits: bool,
) -> FfiAnalyticBlurPlan {
    if src_rect.is_null() {
        return FfiAnalyticBlurPlan::default();
    }
    let m = matrix_from_ptr(m9);
    analytic_blur_mask::plan_rect_blur(&m, dev_sigma, *(src_rect as *const SkRect), float_is_32_bits)
        .map(|rp| fill_blur_plan(BlurPlan::Rect(rp)))
        .unwrap_or_default()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_analytic_blur_plan_circle(
    m9: *const f32,
    dev_sigma: f32,
    src_rect: *const f32,
    dev_rect: *const f32,
) -> FfiAnalyticBlurPlan {
    if src_rect.is_null() || dev_rect.is_null() {
        return FfiAnalyticBlurPlan::default();
    }
    let m = matrix_from_ptr(m9);
    analytic_blur_mask::plan_circle_blur(
        &m,
        dev_sigma,
        *(src_rect as *const SkRect),
        *(dev_rect as *const SkRect),
    )
    .map(|cp| fill_blur_plan(BlurPlan::Circle(cp)))
    .unwrap_or_default()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_analytic_blur_plan_rrect(
    m9: *const f32,
    dev_sigma: f32,
    src_rrect_raw: *const u8,
    dev_rrect_raw: *const u8,
) -> FfiAnalyticBlurPlan {
    if src_rrect_raw.is_null() || dev_rrect_raw.is_null() {
        return FfiAnalyticBlurPlan::default();
    }
    let m = matrix_from_ptr(m9);
    analytic_blur_mask::plan_rrect_blur(
        &m,
        dev_sigma,
        &*(src_rrect_raw as *const RRect),
        &*(dev_rrect_raw as *const RRect),
    )
    .map(|rrp| fill_blur_plan(BlurPlan::RRect(rrp)))
    .unwrap_or_default()
}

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
    analytic_rrect_blur_mask::fill_cdf_lut(slice::from_raw_parts_mut(dst, total), row_bytes);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_rrect_blur_is_circle(
    rrect_raw: *const u8,
    sigma_x: f32,
    sigma_y: f32,
) -> bool {
    !rrect_raw.is_null()
        && analytic_rrect_blur_mask::is_circle_blur(
            &*(rrect_raw as *const RRect),
            V2 { x: sigma_x, y: sigma_y },
        )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_rrect_blur_circle_params(
    rrect_raw: *const u8,
    sigma_x: f32,
    sigma_y: f32,
) -> FfiFloat2 {
    if rrect_raw.is_null() {
        return FfiFloat2::default();
    }
    let v = analytic_rrect_blur_mask::circle_params(
        &*(rrect_raw as *const RRect),
        V2 { x: sigma_x, y: sigma_y },
    );
    FfiFloat2 { x: v.x, y: v.y }
}

// ============================================================================
// 5. UniformOffsetCalculator & UniformManager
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
    let mut calc = UniformOffsetCalculator {
        layout: Layout::from_u8(layout),
        offset: *offset,
        req_alignment: *req_alignment,
    };
    let start = calc.advance_offset(SkSLType::from_i8(sksl_type).unwrap_or(SkSLType::Float), count);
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
pub extern "C" fn skia_rs_graphite_geom_uniform_adjust_matrix_type(
    sksl_type: i8,
    count: i32,
) -> FfiAdjustedUniformType {
    let (ty, cnt) = uniform_layout::adjust_for_matrix_type(
        SkSLType::from_i8(sksl_type).unwrap_or(SkSLType::Void),
        count,
    );
    FfiAdjustedUniformType { sksl_type: ty as i8, count: cnt }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_geom_uniform_plan_write(
    layout: u8,
    cur_storage_size: i32,
    sksl_type: i8,
    count: i32,
) -> UniformWritePlan {
    uniform_layout::plan_uniform_write(
        Layout::from_u8(layout),
        cur_storage_size,
        SkSLType::from_i8(sksl_type).unwrap_or(SkSLType::Float),
        count,
    )
}

pub type FfiUniformAllocFn = extern "C" fn(*mut c_void, i32) -> *mut u8;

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
    uniform_layout::encode_uniform_write(
        p,
        slice::from_raw_parts(src, (p.src_stride as usize) * (p.elem_count as usize)),
        slice::from_raw_parts_mut(dst, p.total_append_bytes as usize),
    );
}

/// Combined single-call plan + alignment update + storage alloc + encode for `UniformManager::write`.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_geom_uniform_write_alloc(
    layout: u8,
    cur_storage_size: i32,
    sksl_type: i8,
    count: i32,
    req_alignment: *mut i32,
    src: *const u8,
    alloc_cb: FfiUniformAllocFn,
    alloc_ctx: *mut c_void,
    out_plan: *mut UniformWritePlan,
) {
    let plan = uniform_layout::plan_uniform_write(
        Layout::from_u8(layout),
        cur_storage_size,
        SkSLType::from_i8(sksl_type).unwrap_or(SkSLType::Float),
        count,
    );
    if !req_alignment.is_null() {
        let cur = *req_alignment;
        if plan.alignment > cur {
            *req_alignment = plan.alignment;
        }
    }
    if !out_plan.is_null() {
        *out_plan = plan;
    }
    let dst = alloc_cb(alloc_ctx, plan.total_append_bytes);
    if src.is_null() || dst.is_null() {
        return;
    }
    uniform_layout::encode_uniform_write(
        &plan,
        slice::from_raw_parts(src, (plan.src_stride as usize) * (plan.elem_count as usize)),
        slice::from_raw_parts_mut(dst, plan.total_append_bytes as usize),
    );
}

// ============================================================================
// 6. StorageContext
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
pub extern "C" fn skia_rs_graphite_geom_storage_plan_gradient_alloc(
    num_stops: i32,
    current_float_len: i32,
    storage_buffer_support: bool,
    max_storage_bytes: i32,
) -> FfiGradientAllocResult {
    match storage_context::plan_gradient_allocation(
        num_stops,
        current_float_len,
        storage_buffer_support,
        max_storage_bytes,
    ) {
        Some(plan) => FfiGradientAllocResult { valid: true, plan },
        None => FfiGradientAllocResult {
            valid: false,
            plan: GradientAllocPlan { float_offset: 0, float_count: 0 },
        },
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
pub extern "C" fn skia_rs_graphite_geom_storage_plan_append_vertices(
    cur_vertex_bytes: usize,
    grad_data_size: usize,
    max_storage_bytes: usize,
    storage_buffer_support: bool,
    running_lcm: u32,
    count: usize,
    stride: usize,
    align: usize,
) -> AppendVerticesPlan {
    storage_context::plan_append_vertices(
        cur_vertex_bytes,
        grad_data_size,
        max_storage_bytes,
        storage_buffer_support,
        running_lcm,
        count,
        stride,
        align,
    )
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
    storage_context::copy_padded_vertices(
        slice::from_raw_parts(src, count * stride),
        slice::from_raw_parts_mut(dst, count * padded_stride),
        count,
        stride,
        padded_stride,
    );
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_geom_storage_finalize_precached_size(
    grad_bytes_len: usize,
    running_lcm: u32,
) -> usize {
    storage_context::finalize_precached_size(grad_bytes_len, running_lcm)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_geom_storage_fallback_texture_layout(
    grad_size: usize,
    vert_size: usize,
    max_storage_bytes: usize,
    max_fallback_tex_size: i32,
) -> FallbackTextureLayout {
    storage_context::compute_fallback_texture_layout(
        grad_size,
        vert_size,
        max_storage_bytes,
        max_fallback_tex_size,
    )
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
    storage_context::pack_fallback_texture(
        slice_or_empty(grad_raw_bytes, grad_raw_len),
        grad_padded_size,
        slice_or_empty(vert_bytes, vert_len),
        slice::from_raw_parts_mut(dst_padded, dst_len),
    );
}

// ============================================================================
// 7. Buffer / BufferManager / UploadBufferManager / ClientMappedBufferManager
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
pub extern "C" fn skia_rs_graphite_geom_upload_plan_bind_info(
    required_bytes: usize,
    required_alignment: usize,
    min_alignment: u32,
    has_reused_buffer: bool,
    reused_buffer_size: usize,
    reused_buffer_offset: u32,
) -> UploadAllocPlan {
    buffer::plan_upload_bind_info(
        required_bytes,
        required_alignment,
        min_alignment,
        has_reused_buffer,
        reused_buffer_size,
        reused_buffer_offset,
    )
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiBufferStateConfig {
    pub access_pattern: u8,
    pub use_transfer_buffer: bool,
    pub min_alignment: u32,
    pub min_block_size: u32,
    pub max_block_size: u32,
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_geom_buffer_state_config(
    buffer_type: i32,
    is_gpu_only: bool,
    opts: DrawBufferOptions,
    caps: BufferCapsInfo,
) -> FfiBufferStateConfig {
    let cfg = buffer::compute_buffer_state_config(
        BufferType::from_i32(buffer_type),
        is_gpu_only,
        &opts,
        &caps,
    );
    FfiBufferStateConfig {
        access_pattern: cfg.access_pattern as u8,
        use_transfer_buffer: cfg.use_transfer_buffer,
        min_alignment: cfg.min_alignment,
        min_block_size: cfg.min_block_size,
        max_block_size: cfg.max_block_size,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_geom_buffer_minimum_alignment(
    buffer_type: i32,
    use_transfer_buffers: bool,
    caps: BufferCapsInfo,
) -> u32 {
    buffer::minimum_alignment(BufferType::from_i32(buffer_type), use_transfer_buffers, &caps)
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
pub extern "C" fn skia_rs_graphite_geom_suballoc_prep_for_stride(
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
) -> PrepStrideResult {
    buffer::suballoc_prep_for_stride(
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
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_geom_suballoc_plan_reset(
    mapping_failed: bool,
    shareable: u8,
    same_as_available: bool,
    self_remaining_bytes: u32,
    available_remaining_bytes: u32,
    min_alignment: u32,
    cur_offset: u32,
) -> SubAllocResetPlan {
    buffer::plan_suballoc_reset(
        mapping_failed,
        Shareable::from_u8(shareable),
        same_as_available,
        self_remaining_bytes,
        available_remaining_bytes,
        min_alignment,
        cur_offset,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_geom_buffer_next_size(
    required_bytes32: u32,
    min_block_size: u32,
    max_block_size: u32,
    last_buffer_size: u32,
) -> BufferGrowthPlan {
    buffer::compute_next_buffer_size(required_bytes32, min_block_size, max_block_size, last_buffer_size)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_geom_static_vertex_writer_params(
    count: usize,
    stride: usize,
) -> StaticVertexWriterParams {
    buffer::static_vertex_writer_params(count, stride)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_geom_static_plan_prepare(
    min_alignment: u32,
    total_required_bytes: u32,
    required_bytes: usize,
    required_alignment: usize,
    mapping_failed: bool,
) -> StaticPrepPlan {
    buffer::plan_prepare_static_data(
        min_alignment,
        total_required_bytes,
        required_bytes,
        required_alignment,
        mapping_failed,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_geom_static_copy_range_step(
    cur_offset: u32,
    min_alignment: u32,
    required_alignment: u32,
    src_size: u32,
) -> StaticCopyStep {
    buffer::static_copy_range_step(cur_offset, min_alignment, required_alignment, src_size)
}
