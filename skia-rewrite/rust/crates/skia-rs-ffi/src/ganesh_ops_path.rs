//! FFI exports for `skia-rs-ganesh-ops-path` (Phase 4A.10: 22 files in `src/gpu/ganesh/` & `ops/`).

use skia_rs_ganesh_geom::path_utils::PathFirstDirection;
use skia_rs_ganesh_ops_path::{
    aa_convex::{self, ConvexDraw, ConvexPathGeometry, ConvexVertex},
    aa_hairline::{
        self, BezierVertex, GatheredHairlineGeometry, LineVertex, LINE_SEG_NUM_VERTICES,
        QUAD_NUM_VERTICES,
    },
    aa_linearizing,
    atlas_path::{
        self, AtlasClosePlan, AtlasPathKeyData, AtlasPlacement, AtlasSizeConfig,
    },
    dash_line,
    default_path::{
        self, DefaultPassPlan, DefaultPathChunk, DefaultPathGeoBuilder, DefaultPrimType,
    },
    path_renderer::{self, ChainSelectionState},
    small_path::{self, DfMipParams},
    software_path,
    tessellation_ops::{
        self, ChopPathCheckResult, InnerTriangulatePlan, TessCombineResult,
    },
    triangulating::{self, TessInfo},
    types::{
        AaType, CanDrawPath, DrawType, FillRule, IterPathRecord, PaintCap, PaintJoin,
        PathFillType, StencilSupport, StrokeStyle,
    },
};
use skia_rs_geometry::{IPoint, IRect, ISize, Matrix, Point, Point3, Rect};
use std::ffi::CStr;
use std::os::raw::c_char;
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
unsafe fn cstr_or_empty<'a>(p: *const c_char) -> &'a str {
    if p.is_null() {
        ""
    } else {
        CStr::from_ptr(p).to_str().unwrap_or("")
    }
}

#[inline]
fn first_dir_from_u32(v: u32) -> PathFirstDirection {
    match v {
        0 => PathFirstDirection::CW,
        1 => PathFirstDirection::CCW,
        _ => PathFirstDirection::Unknown,
    }
}

// ============================================================================
// Owned String helper for SkSL codegen
// ============================================================================

pub struct OwnedString {
    bytes: Vec<u8>,
}

impl OwnedString {
    fn from_string(mut s: String) -> *mut Self {
        s.push('\0');
        Box::into_raw(Box::new(Self {
            bytes: s.into_bytes(),
        }))
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_string_data(
    s: *const OwnedString,
) -> *const c_char {
    if s.is_null() {
        return std::ptr::null();
    }
    (*s).bytes.as_ptr() as *const c_char
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_string_len(s: *const OwnedString) -> usize {
    if s.is_null() {
        return 0;
    }
    (*s).bytes.len().saturating_sub(1)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_string_free(s: *mut OwnedString) {
    if !s.is_null() {
        drop(Box::from_raw(s));
    }
}

// ============================================================================
// PathRenderer / PathRendererChain / GrDrawOpTest
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_get_path_dev_bounds(
    path_bounds: *const Rect,
    is_inverse_fill: bool,
    dev_size: ISize,
    m9: *const f32,
    out_bounds: *mut Rect,
) {
    if path_bounds.is_null() || out_bounds.is_null() {
        return;
    }
    let m = matrix_from_f9(m9);
    *out_bounds = path_renderer::get_path_dev_bounds(*path_bounds, is_inverse_fill, dev_size, &m);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_build_chain_order(
    gpu_path_renderers_mask: u32,
    atlas_supported: bool,
    tessellation_supported: bool,
    optimize_size: bool,
    out_kinds: *mut u32,
    out_capacity: usize,
) -> usize {
    let order = path_renderer::build_chain_order(
        gpu_path_renderers_mask,
        atlas_supported,
        tessellation_supported,
        optimize_size,
    );
    if !out_kinds.is_null() {
        let n = order.len().min(out_capacity);
        let dst = slice::from_raw_parts_mut(out_kinds, n);
        for i in 0..n {
            dst[i] = order[i] as u32;
        }
    }
    order.len()
}

#[repr(C)]
pub struct FfiChainSelectionState {
    pub min_stencil: u32,
    pub best_index: i32,
    pub best_stencil_support: u32,
    pub rejected_early: bool,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_chain_select_init(
    draw_type: u32,
    is_simple_fill: bool,
    out_state: *mut FfiChainSelectionState,
) {
    if out_state.is_null() {
        return;
    }
    let st = ChainSelectionState::new(DrawType::from_u32(draw_type), is_simple_fill);
    *out_state = FfiChainSelectionState {
        min_stencil: st.min_stencil as u32,
        best_index: -1,
        best_stencil_support: st.best_stencil_support as u32,
        rejected_early: st.rejected_early,
    };
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_chain_select_consider(
    state: *mut FfiChainSelectionState,
    index: i32,
    can_draw: u32,
    support: u32,
) -> bool {
    if state.is_null() {
        return false;
    }
    let st = &mut *state;
    let mut rs = ChainSelectionState {
        min_stencil: StencilSupport::from_u32(st.min_stencil),
        best_index: if st.best_index >= 0 {
            Some(st.best_index as usize)
        } else {
            None
        },
        best_stencil_support: StencilSupport::from_u32(st.best_stencil_support),
        rejected_early: st.rejected_early,
    };
    let done = rs.consider_candidate(
        index.max(0) as usize,
        CanDrawPath::from_u32(can_draw),
        StencilSupport::from_u32(support),
    );
    st.best_index = rs.best_index.map(|i| i as i32).unwrap_or(-1);
    st.best_stencil_support = rs.best_stencil_support as u32;
    done
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_ops_path_select_random_stencil(
    avoid_stencil_buffers: bool,
    random_u: u32,
) -> u32 {
    path_renderer::select_random_stencil(avoid_stencil_buffers, random_u) as u32
}

// ============================================================================
// AAConvexPathRenderer
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_ops_path_aa_convex_can_draw(
    shader_derivative_support: bool,
    aa_type: u32,
    is_simple_fill: bool,
    inverse_filled: bool,
    known_to_be_convex: bool,
    known_direction: bool,
) -> u32 {
    aa_convex::can_draw_path(
        shader_derivative_support,
        AaType::from_u32(aa_type),
        is_simple_fill,
        inverse_filled,
        known_to_be_convex,
        known_direction,
    ) as u32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_aa_convex_can_combine(
    helper_compatible: bool,
    uses_local_coords: bool,
    mat_a9: *const f32,
    mat_b9: *const f32,
) -> bool {
    let ma = matrix_from_f9(mat_a9);
    let mb = matrix_from_f9(mat_b9);
    aa_convex::can_combine(helper_compatible, uses_local_coords, &ma, &mb)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_aa_convex_build(
    records: *const IterPathRecord,
    record_count: usize,
    m9: *const f32,
    raw_first_dir: u32,
) -> *mut ConvexPathGeometry {
    if records.is_null() && record_count > 0 {
        return std::ptr::null_mut();
    }
    let recs = if record_count == 0 {
        &[]
    } else {
        slice::from_raw_parts(records, record_count)
    };
    let m = matrix_from_f9(m9);
    match aa_convex::build_convex_path_geometry(recs, &m, first_dir_from_u32(raw_first_dir)) {
        Some(geom) => Box::into_raw(Box::new(geom)),
        None => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_aa_convex_geom_counts(
    geom: *const ConvexPathGeometry,
    out_alloc_verts: *mut i32,
    out_alloc_indices: *mut i32,
    out_vert_len: *mut usize,
    out_idx_len: *mut usize,
    out_draw_len: *mut usize,
) {
    if geom.is_null() {
        return;
    }
    let g = &*geom;
    if !out_alloc_verts.is_null() {
        *out_alloc_verts = g.allocated_vertex_count;
    }
    if !out_alloc_indices.is_null() {
        *out_alloc_indices = g.allocated_index_count;
    }
    if !out_vert_len.is_null() {
        *out_vert_len = g.vertices.len();
    }
    if !out_idx_len.is_null() {
        *out_idx_len = g.indices.len();
    }
    if !out_draw_len.is_null() {
        *out_draw_len = g.draws.len();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_aa_convex_geom_verts(
    geom: *const ConvexPathGeometry,
) -> *const ConvexVertex {
    if geom.is_null() {
        return std::ptr::null();
    }
    (*geom).vertices.as_ptr()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_aa_convex_geom_indices(
    geom: *const ConvexPathGeometry,
) -> *const u16 {
    if geom.is_null() {
        return std::ptr::null();
    }
    (*geom).indices.as_ptr()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_aa_convex_geom_draws(
    geom: *const ConvexPathGeometry,
) -> *const ConvexDraw {
    if geom.is_null() {
        return std::ptr::null();
    }
    (*geom).draws.as_ptr()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_aa_convex_geom_free(
    geom: *mut ConvexPathGeometry,
) {
    if !geom.is_null() {
        drop(Box::from_raw(geom));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_quad_edge_frag_sksl(
    fs_in: *const c_char,
    output_coverage: *const c_char,
) -> *mut OwnedString {
    let s = aa_convex::quad_edge_fragment_sksl(cstr_or_empty(fs_in), cstr_or_empty(output_coverage));
    OwnedString::from_string(s)
}

// ============================================================================
// AALinearizingConvexPathRenderer
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_aa_linearizing_can_draw(
    aa_type: u32,
    known_to_be_convex: bool,
    has_path_effect: bool,
    inverse_filled: bool,
    shape_bounds: *const Rect,
    stroke_style: u32,
    stroke_width_raw: f32,
    join: u32,
    is_rect: bool,
    known_to_be_closed: bool,
    m9: *const f32,
) -> u32 {
    if shape_bounds.is_null() {
        return CanDrawPath::No as u32;
    }
    let m = matrix_from_f9(m9);
    aa_linearizing::can_draw_path(
        AaType::from_u32(aa_type),
        known_to_be_convex,
        has_path_effect,
        inverse_filled,
        *shape_bounds,
        StrokeStyle::from_u32(stroke_style),
        stroke_width_raw,
        PaintJoin::from_u32(join),
        is_rect,
        known_to_be_closed,
        &m,
    ) as u32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_aa_linearizing_dev_bounds(
    path_bounds: *const Rect,
    m9: *const f32,
    stroke_width: f32,
    join: u32,
    miter_limit: f32,
    out_bounds: *mut Rect,
) {
    if path_bounds.is_null() || out_bounds.is_null() {
        return;
    }
    let m = matrix_from_f9(m9);
    *out_bounds = aa_linearizing::compute_dev_bounds(
        *path_bounds,
        &m,
        stroke_width,
        PaintJoin::from_u32(join),
        miter_limit,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_aa_linearizing_extract(
    points: *const Point,
    num_pts: usize,
    src_indices: *const i32,
    num_indices: usize,
    local_matrix9: *const f32,
    first_index: u16,
    out_local_coords: *mut Point,
    out_indices: *mut u16,
) {
    let pts = if num_pts == 0 || points.is_null() {
        &[]
    } else {
        slice::from_raw_parts(points, num_pts)
    };
    let sidx = if num_indices == 0 || src_indices.is_null() {
        &[]
    } else {
        slice::from_raw_parts(src_indices, num_indices)
    };
    let lcm = if local_matrix9.is_null() {
        None
    } else {
        Some(matrix_from_f9(local_matrix9))
    };
    let out_lc = if out_local_coords.is_null() || num_pts == 0 {
        &mut []
    } else {
        slice::from_raw_parts_mut(out_local_coords, num_pts)
    };
    let out_i = if out_indices.is_null() || num_indices == 0 {
        &mut []
    } else {
        slice::from_raw_parts_mut(out_indices, num_indices)
    };
    aa_linearizing::extract_local_coords_and_indices(
        pts,
        sidx,
        lcm.as_ref(),
        first_index,
        out_lc,
        out_i,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_aa_linearizing_grow_cap(
    current_count: i64,
    additional: i64,
    current_max: i64,
    elem_size: usize,
    out_new_max: *mut i64,
) -> bool {
    match aa_linearizing::grow_buffer_capacity(current_count, additional, current_max, elem_size) {
        Some(v) => {
            if !out_new_max.is_null() {
                *out_new_max = v;
            }
            true
        }
        None => false,
    }
}

// ============================================================================
// AAHairLinePathRenderer
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_ops_path_aa_hairline_can_draw(
    aa_type: u32,
    is_hairline_or_equiv: bool,
    has_path_effect: bool,
    segment_mask: u32,
    shader_derivative_support: bool,
) -> u32 {
    aa_hairline::can_draw_path(
        AaType::from_u32(aa_type),
        is_hairline_or_equiv,
        has_path_effect,
        segment_mask,
        shader_derivative_support,
    ) as u32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_aa_hairline_cov_and_cap(
    is_hairline_or_equiv: bool,
    hairline_coverage: f32,
    cap: u32,
    out_coverage: *mut u8,
    out_cap_length: *mut f32,
) {
    let (cov, cap_len) = aa_hairline::compute_coverage_and_cap_length(
        is_hairline_or_equiv,
        hairline_coverage,
        PaintCap::from_u32(cap),
    );
    if !out_coverage.is_null() {
        *out_coverage = cov;
    }
    if !out_cap_length.is_null() {
        *out_cap_length = cap_len;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_aa_hairline_predict_programs(
    segment_masks: *const u32,
    count: usize,
    float_is_32_bits: bool,
) -> u8 {
    let masks = if count == 0 || segment_masks.is_null() {
        &[]
    } else {
        slice::from_raw_parts(segment_masks, count)
    };
    aa_hairline::predict_programs(masks, float_is_32_bits)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_aa_hairline_can_combine(
    helper_compatible: bool,
    mat_a9: *const f32,
    mat_b9: *const f32,
    cov_a: u8,
    cov_b: u8,
    color_a: *const f32,
    color_b: *const f32,
    uses_local_coords: bool,
) -> bool {
    if color_a.is_null() || color_b.is_null() {
        return false;
    }
    let ma = matrix_from_f9(mat_a9);
    let mb = matrix_from_f9(mat_b9);
    let ca = slice::from_raw_parts(color_a, 4);
    let cb = slice::from_raw_parts(color_b, 4);
    aa_hairline::can_combine(
        helper_compatible,
        &ma,
        &mb,
        cov_a,
        cov_b,
        [ca[0], ca[1], ca[2], ca[3]],
        [cb[0], cb[1], cb[2], cb[3]],
        uses_local_coords,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_ops_path_aa_hairline_gather_new() -> *mut GatheredHairlineGeometry {
    Box::into_raw(Box::new(GatheredHairlineGeometry::default()))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_aa_hairline_gather_add(
    geom: *mut GatheredHairlineGeometry,
    records: *const IterPathRecord,
    record_count: usize,
    path_bounds: *const Rect,
    m9: *const f32,
    dev_clip_bounds: *const IRect,
    cap_length: f32,
    convert_conics_to_quads: bool,
) -> i32 {
    if geom.is_null() || path_bounds.is_null() || dev_clip_bounds.is_null() {
        return 0;
    }
    let recs = if record_count == 0 || records.is_null() {
        &[]
    } else {
        slice::from_raw_parts(records, record_count)
    };
    let m = matrix_from_f9(m9);
    aa_hairline::gather_lines_and_quads(
        recs,
        *path_bounds,
        &m,
        *dev_clip_bounds,
        cap_length,
        convert_conics_to_quads,
        &mut *geom,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_aa_hairline_gather_counts(
    geom: *const GatheredHairlineGeometry,
    out_line_count: *mut i32,
    out_unsubdiv_quad_count: *mut i32,
    out_total_quad_count: *mut i32,
    out_conic_count: *mut i32,
) {
    if geom.is_null() {
        return;
    }
    let g = &*geom;
    if !out_line_count.is_null() {
        *out_line_count = (g.lines.len() / 2) as i32;
    }
    if !out_unsubdiv_quad_count.is_null() {
        *out_unsubdiv_quad_count = (g.quads.len() / 3) as i32;
    }
    if !out_total_quad_count.is_null() {
        *out_total_quad_count = g.total_quad_count;
    }
    if !out_conic_count.is_null() {
        *out_conic_count = (g.conics.len() / 3) as i32;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_aa_hairline_emit_lines(
    geom: *const GatheredHairlineGeometry,
    to_src_m9: *const f32,
    coverage: u8,
    out_verts: *mut LineVertex,
    out_vert_capacity: usize,
) -> usize {
    if geom.is_null() || out_verts.is_null() {
        return 0;
    }
    let g = &*geom;
    let line_count = g.lines.len() / 2;
    let needed = line_count * LINE_SEG_NUM_VERTICES;
    if out_vert_capacity < needed {
        return 0;
    }
    let to_src = if to_src_m9.is_null() {
        None
    } else {
        Some(matrix_from_f9(to_src_m9))
    };
    let dst = slice::from_raw_parts_mut(out_verts, needed);
    for i in 0..line_count {
        let seg = [g.lines[2 * i], g.lines[2 * i + 1]];
        let mut lv = [LineVertex::default(); LINE_SEG_NUM_VERTICES];
        aa_hairline::add_line_verts(&seg, to_src.as_ref(), coverage, &mut lv);
        let base = i * LINE_SEG_NUM_VERTICES;
        dst[base..base + LINE_SEG_NUM_VERTICES].copy_from_slice(&lv);
    }
    needed
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_aa_hairline_emit_beziers(
    geom: *const GatheredHairlineGeometry,
    to_device_m9: *const f32,
    to_src_m9: *const f32,
    out_verts: *mut BezierVertex,
    out_vert_capacity: usize,
) -> bool {
    if geom.is_null() || out_verts.is_null() {
        return false;
    }
    let g = &*geom;
    let unsubdiv_quad_cnt = g.quads.len() / 3;
    let conic_cnt = g.conics.len() / 3;
    let total_needed = ((g.total_quad_count.max(0) as usize) + conic_cnt) * QUAD_NUM_VERTICES;
    if out_vert_capacity < total_needed {
        return false;
    }
    let to_dev = if to_device_m9.is_null() {
        None
    } else {
        Some(matrix_from_f9(to_device_m9))
    };
    let to_src = if to_src_m9.is_null() {
        None
    } else {
        Some(matrix_from_f9(to_src_m9))
    };
    let dst = slice::from_raw_parts_mut(out_verts, total_needed);
    let mut cursor = 0usize;
    for i in 0..unsubdiv_quad_cnt {
        let q = [g.quads[3 * i], g.quads[3 * i + 1], g.quads[3 * i + 2]];
        if !q[0].is_finite() || !q[1].is_finite() || !q[2].is_finite() {
            // Matches C++ early `return true` on non-finite quad control points
            return false;
        }
        let subdiv = g.quad_subdiv_cnts[i];
        let count_verts = (1usize << subdiv.max(0)) * QUAD_NUM_VERTICES;
        aa_hairline::add_quad_verts(
            &q,
            subdiv,
            to_dev.as_ref(),
            to_src.as_ref(),
            &mut dst[cursor..cursor + count_verts],
        );
        cursor += count_verts;
    }
    for i in 0..conic_cnt {
        let c = [g.conics[3 * i], g.conics[3 * i + 1], g.conics[3 * i + 2]];
        let mut bv = [BezierVertex::default(); QUAD_NUM_VERTICES];
        aa_hairline::add_conic_verts(&c, g.conic_weights[i], to_dev.as_ref(), to_src.as_ref(), &mut bv);
        dst[cursor..cursor + QUAD_NUM_VERTICES].copy_from_slice(&bv);
        cursor += QUAD_NUM_VERTICES;
    }
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_aa_hairline_gather_free(
    geom: *mut GatheredHairlineGeometry,
) {
    if !geom.is_null() {
        drop(Box::from_raw(geom));
    }
}

// ============================================================================
// DashLinePathRenderer
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_ops_path_dash_line_can_draw(
    is_dashed: bool,
    is_line: bool,
    can_draw_dash_line: bool,
) -> u32 {
    dash_line::can_draw_path(is_dashed, is_line, can_draw_dash_line) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_ops_path_dash_line_aa_mode(aa_type: u32) -> u32 {
    dash_line::aa_type_to_dash_aa_mode(AaType::from_u32(aa_type)) as u32
}

// ============================================================================
// DefaultPathRenderer
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_ops_path_default_single_pass(
    inverse_filled: bool,
    is_simple_fill: bool,
    known_to_be_convex: bool,
) -> bool {
    default_path::single_pass_shape(inverse_filled, is_simple_fill, known_to_be_convex)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_ops_path_default_stencil_support(single_pass: bool) -> u32 {
    default_path::get_stencil_support(single_pass) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_ops_path_default_can_draw(
    single_pass: bool,
    is_hairline: bool,
    can_use_stencil: bool,
    aa_type: u32,
    is_simple_fill: bool,
    avoid_line_draws: bool,
    verb_count: i32,
) -> u32 {
    default_path::can_draw_path(
        single_pass,
        is_hairline,
        can_use_stencil,
        AaType::from_u32(aa_type),
        is_simple_fill,
        avoid_line_draws,
        verb_count,
    ) as u32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_default_plan_draw(
    is_hairline: bool,
    hairline_coverage: f32,
    single_pass: bool,
    fill_type: u32,
    stencil_only: bool,
    out_plan: *mut DefaultPassPlan,
) {
    if out_plan.is_null() {
        return;
    }
    *out_plan = default_path::plan_internal_draw_path(
        is_hairline,
        hairline_coverage,
        single_pass,
        PathFillType::from_u32(fill_type),
        stencil_only,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_default_cover_geom(
    path_bounds: *const Rect,
    dev_bounds: *const Rect,
    view_m9: *const f32,
    reverse: bool,
    out_bounds: *mut Rect,
    out_view_m9: *mut f32,
    out_local_m9: *mut f32,
) -> bool {
    if path_bounds.is_null() || dev_bounds.is_null() || out_bounds.is_null() {
        return false;
    }
    let vm = matrix_from_f9(view_m9);
    match default_path::compute_cover_pass_geometry(*path_bounds, *dev_bounds, &vm, reverse) {
        Some(g) => {
            *out_bounds = g.bounds;
            write_matrix_f9(&g.view_matrix, out_view_m9);
            write_matrix_f9(&g.local_matrix, out_local_m9);
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_default_has_multiple_subpaths(
    records: *const IterPathRecord,
    count: usize,
) -> bool {
    let recs = if count == 0 || records.is_null() {
        &[]
    } else {
        slice::from_raw_parts(records, count)
    };
    default_path::path_has_multiple_subpaths(recs)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_ops_path_default_choose_prim_type(
    is_hairline: bool,
    instance_count: usize,
    first_has_multiple_subpaths: bool,
) -> u32 {
    default_path::choose_prim_type(is_hairline, instance_count, first_has_multiple_subpaths) as u32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_default_can_combine(
    helper_compatible: bool,
    color_a: *const f32,
    color_b: *const f32,
    cov_a: u8,
    cov_b: u8,
    mat_a9: *const f32,
    mat_b9: *const f32,
    is_hairline_a: bool,
    is_hairline_b: bool,
) -> bool {
    if color_a.is_null() || color_b.is_null() {
        return false;
    }
    let ca = slice::from_raw_parts(color_a, 4);
    let cb = slice::from_raw_parts(color_b, 4);
    let ma = matrix_from_f9(mat_a9);
    let mb = matrix_from_f9(mat_b9);
    default_path::can_combine(
        helper_compatible,
        [ca[0], ca[1], ca[2], ca[3]],
        [cb[0], cb[1], cb[2], cb[3]],
        cov_a,
        cov_b,
        &ma,
        &mb,
        is_hairline_a,
        is_hairline_b,
    )
}

pub struct DefaultGeoChunks {
    chunks: Vec<DefaultPathChunk>,
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_ops_path_default_builder_new(
    prim_type: u32,
) -> *mut DefaultPathGeoBuilder {
    let pt = match prim_type {
        1 => DefaultPrimType::Lines,
        2 => DefaultPrimType::LineStrip,
        _ => DefaultPrimType::Triangles,
    };
    Box::into_raw(Box::new(DefaultPathGeoBuilder::new(pt)))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_default_builder_add_path(
    builder: *mut DefaultPathGeoBuilder,
    records: *const IterPathRecord,
    count: usize,
    src_space_tol: f32,
) {
    if builder.is_null() {
        return;
    }
    let recs = if count == 0 || records.is_null() {
        &[]
    } else {
        slice::from_raw_parts(records, count)
    };
    (*builder).add_path(recs, src_space_tol);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_default_builder_finish(
    builder: *mut DefaultPathGeoBuilder,
) -> *mut DefaultGeoChunks {
    if builder.is_null() {
        return std::ptr::null_mut();
    }
    let b = Box::from_raw(builder);
    Box::into_raw(Box::new(DefaultGeoChunks { chunks: b.finish() }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_default_chunks_count(
    chunks: *const DefaultGeoChunks,
) -> usize {
    if chunks.is_null() {
        return 0;
    }
    (*chunks).chunks.len()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_default_chunks_get(
    chunks: *const DefaultGeoChunks,
    idx: usize,
    out_verts: *mut *const Point,
    out_vert_count: *mut usize,
    out_indices: *mut *const u16,
    out_index_count: *mut usize,
) -> bool {
    if chunks.is_null() {
        return false;
    }
    let chunks_ref = &*chunks;
    let Some(c) = chunks_ref.chunks.get(idx) else {
        return false;
    };
    if !out_verts.is_null() {
        *out_verts = c.vertices.as_ptr();
    }
    if !out_vert_count.is_null() {
        *out_vert_count = c.vertices.len();
    }
    if !out_indices.is_null() {
        *out_indices = c.indices.as_ptr();
    }
    if !out_index_count.is_null() {
        *out_index_count = c.indices.len();
    }
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_default_chunks_free(
    chunks: *mut DefaultGeoChunks,
) {
    if !chunks.is_null() {
        drop(Box::from_raw(chunks));
    }
}

// ============================================================================
// SoftwarePathRenderer
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_ops_path_software_can_draw(
    style_applies: bool,
    has_proxy_provider: bool,
    aa_type: u32,
) -> u32 {
    software_path::can_draw_path(style_applies, has_proxy_provider, AaType::from_u32(aa_type))
        as u32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_software_shape_and_clip_bounds(
    shape_bounds: *const Rect,
    m9: *const f32,
    dev_clip_bounds: *const IRect,
    out_unclipped: *mut IRect,
    out_clipped: *mut IRect,
) -> bool {
    if shape_bounds.is_null() || dev_clip_bounds.is_null() {
        return false;
    }
    let m = matrix_from_f9(m9);
    let (ok, unclipped, clipped) =
        software_path::get_shape_and_clip_bounds(*shape_bounds, &m, *dev_clip_bounds);
    if !out_unclipped.is_null() {
        *out_unclipped = unclipped;
    }
    if !out_clipped.is_null() {
        *out_clipped = clipped;
    }
    ok
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_software_inv_outer_rects(
    dev_clip_bounds: *const IRect,
    dev_path_bounds: *const IRect,
    out_rects: *mut Rect,
) -> usize {
    if dev_clip_bounds.is_null() || dev_path_bounds.is_null() || out_rects.is_null() {
        return 0;
    }
    let (cnt, rects) =
        software_path::compute_inverse_fill_outer_rects(*dev_clip_bounds, *dev_path_bounds);
    let dst = slice::from_raw_parts_mut(out_rects, 4);
    dst.copy_from_slice(&rects);
    cnt
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_software_mask_draw_plan(
    view_m9: *const f32,
    dev_rect: *const IRect,
    out_invert_m9: *mut f32,
    out_dst_rect: *mut Rect,
    out_mask_m9: *mut f32,
    out_mask_subset: *mut Rect,
) -> bool {
    if dev_rect.is_null() {
        return false;
    }
    let vm = matrix_from_f9(view_m9);
    match software_path::compute_shape_mask_draw_plan(&vm, *dev_rect) {
        Some(plan) => {
            write_matrix_f9(&plan.invert_matrix, out_invert_m9);
            if !out_dst_rect.is_null() {
                *out_dst_rect = plan.dst_rect;
            }
            write_matrix_f9(&plan.mask_matrix, out_mask_m9);
            if !out_mask_subset.is_null() {
                *out_mask_subset = plan.mask_subset;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_software_decide_cache(
    allow_caching: bool,
    inverse_filled: bool,
    preserves_axis_alignment: bool,
    has_unstyled_key: bool,
    aa_type: u32,
    unclipped: *const IRect,
    clipped: *const IRect,
    max_texture_size: i32,
    out_bounds_for_mask: *mut IRect,
) -> bool {
    if unclipped.is_null() || clipped.is_null() {
        return false;
    }
    let (use_cache, bfm) = software_path::decide_mask_cache(
        allow_caching,
        inverse_filled,
        preserves_axis_alignment,
        has_unstyled_key,
        AaType::from_u32(aa_type),
        *unclipped,
        *clipped,
        max_texture_size,
    );
    if !out_bounds_for_mask.is_null() {
        *out_bounds_for_mask = bfm;
    }
    use_cache
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_software_mask_key_header(
    bounds_for_mask: *const IRect,
    view_m9: *const f32,
    is_simple_hairline: bool,
    stroke_cap: u32,
    android_framework: bool,
    out_words7: *mut u32,
) {
    if bounds_for_mask.is_null() || out_words7.is_null() {
        return;
    }
    let vm = matrix_from_f9(view_m9);
    let hdr = software_path::build_sw_mask_key_header(
        *bounds_for_mask,
        &vm,
        is_simple_hairline,
        PaintCap::from_u32(stroke_cap),
        android_framework,
    );
    slice::from_raw_parts_mut(out_words7, 7).copy_from_slice(&hdr);
}

// ============================================================================
// TriangulatingPathRenderer
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_ops_path_triangulating_can_draw(
    is_dynamic_msaa: bool,
    is_simple_fill: bool,
    known_to_be_convex: bool,
    verb_count: i32,
    max_verb_count: i32,
    aa_type: u32,
    has_unstyled_key: bool,
) -> u32 {
    triangulating::can_draw_path(
        is_dynamic_msaa,
        is_simple_fill,
        known_to_be_convex,
        verb_count,
        max_verb_count,
        AaType::from_u32(aa_type),
        has_unstyled_key,
    ) as u32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_triangulating_cache_match(
    info: *const TessInfo,
    tol: f32,
) -> bool {
    if info.is_null() {
        return false;
    }
    triangulating::cache_match(&*info, tol)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_triangulating_is_newer_better(
    incumbent: *const TessInfo,
    challenger: *const TessInfo,
) -> bool {
    if incumbent.is_null() || challenger.is_null() {
        return false;
    }
    triangulating::is_newer_better(&*incumbent, &*challenger)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_triangulating_op_bounds(
    shape_bounds: *const Rect,
    view_m9: *const f32,
    inverse_filled: bool,
    dev_clip_bounds: *const IRect,
    out_bounds: *mut Rect,
) {
    if shape_bounds.is_null() || dev_clip_bounds.is_null() || out_bounds.is_null() {
        return;
    }
    let vm = matrix_from_f9(view_m9);
    *out_bounds =
        triangulating::compute_op_bounds(*shape_bounds, &vm, inverse_filled, *dev_clip_bounds);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_triangulating_local_clip(
    view_m9: *const f32,
    dev_clip_bounds: *const IRect,
    out_local_clip: *mut Rect,
) -> bool {
    if dev_clip_bounds.is_null() || out_local_clip.is_null() {
        return false;
    }
    let vm = matrix_from_f9(view_m9);
    match triangulating::compute_local_clip_bounds(&vm, *dev_clip_bounds) {
        Some(r) => {
            *out_local_clip = r;
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_triangulating_key_clip_words(
    inverse_fill: bool,
    dev_clip_bounds: *const IRect,
    out_words4: *mut u32,
) {
    if dev_clip_bounds.is_null() || out_words4.is_null() {
        return;
    }
    let w = triangulating::key_clip_bounds_words(inverse_fill, *dev_clip_bounds);
    slice::from_raw_parts_mut(out_words4, 4).copy_from_slice(&w);
}

// ============================================================================
// Atlas Path Rendering (AtlasInstancedHelper, AtlasPathRenderer, AtlasRenderTask, DrawAtlasPathOp)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_atlas_pack_instance(
    shader_flags: u32,
    loc_x: i16,
    loc_y: i16,
    dev_ibounds: *const IRect,
    transposed: bool,
    out_floats6: *mut f32,
) -> usize {
    if dev_ibounds.is_null() || out_floats6.is_null() {
        return 0;
    }
    let (data, cnt) =
        atlas_path::pack_atlas_instance_data(shader_flags, loc_x, loc_y, *dev_ibounds, transposed);
    slice::from_raw_parts_mut(out_floats6, 6).copy_from_slice(&data);
    cnt
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_atlas_adjust_uniform(
    width: i32,
    height: i32,
    out_xy: *mut f32,
) {
    if out_xy.is_null() {
        return;
    }
    let u = atlas_path::compute_atlas_adjust_uniform(width, height);
    slice::from_raw_parts_mut(out_xy, 2).copy_from_slice(&u);
}

#[repr(C)]
pub struct FfiAtlasInjectedSksl {
    pub vert_main: *mut OwnedString,
    pub vert_bounds: *mut OwnedString,
    pub frag_prefix: *mut OwnedString,
    pub frag_lookup_coord: *mut OwnedString,
    pub frag_suffix: *mut OwnedString,
    pub frag_output: *mut OwnedString,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_atlas_injected_sksl(
    shader_flags: u32,
    dev_coord_var: *const c_char,
    atlas_coord_vs_out: *const c_char,
    atlas_coord_fs_in: *const c_char,
    atlas_bounds_vs_out: *const c_char,
    atlas_bounds_fs_in: *const c_char,
    atlas_adjust_name: *const c_char,
    output_coverage: *const c_char,
    out: *mut FfiAtlasInjectedSksl,
) {
    if out.is_null() {
        return;
    }
    let s = atlas_path::build_atlas_injected_sksl(
        shader_flags,
        cstr_or_empty(dev_coord_var),
        cstr_or_empty(atlas_coord_vs_out),
        cstr_or_empty(atlas_coord_fs_in),
        cstr_or_empty(atlas_bounds_vs_out),
        cstr_or_empty(atlas_bounds_fs_in),
        cstr_or_empty(atlas_adjust_name),
        cstr_or_empty(output_coverage),
    );
    *out = FfiAtlasInjectedSksl {
        vert_main: OwnedString::from_string(s.vert_main),
        vert_bounds: OwnedString::from_string(s.vert_bounds),
        frag_prefix: OwnedString::from_string(s.frag_prefix),
        frag_lookup_coord: OwnedString::from_string(s.frag_lookup_coord),
        frag_suffix: OwnedString::from_string(s.frag_suffix),
        frag_output: OwnedString::from_string(s.frag_output),
    };
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_ops_path_draw_atlas_vertex_sksl(
    vertex_id_support: bool,
    uses_local_coords: bool,
) -> *mut OwnedString {
    OwnedString::from_string(atlas_path::build_draw_atlas_path_vertex_sksl(
        vertex_id_support,
        uses_local_coords,
    ))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_atlas_size_config(
    max_texture_atlas_size: f32,
    max_preferred_rt_size: i32,
    out_cfg: *mut AtlasSizeConfig,
) {
    if out_cfg.is_null() {
        return;
    }
    *out_cfg = atlas_path::compute_atlas_size_config(max_texture_atlas_size, max_preferred_rt_size);
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_ops_path_atlas_is_supported(
    is_direct_context: bool,
    internal_msaa_count: i32,
    tessellation_supported: bool,
) -> bool {
    atlas_path::is_atlas_supported(is_direct_context, internal_msaa_count, tessellation_supported)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_atlas_fits(
    path_dev_bounds: *const Rect,
    fallback_aa_type: u32,
    atlas_max_path_width: f32,
) -> bool {
    if path_dev_bounds.is_null() {
        return false;
    }
    atlas_path::path_fits_in_atlas(
        *path_dev_bounds,
        AaType::from_u32(fallback_aa_type),
        atlas_max_path_width,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_atlas_is_visible(
    path_dev_bounds: *const Rect,
    clip_bounds: *const IRect,
) -> bool {
    if path_dev_bounds.is_null() || clip_bounds.is_null() {
        return false;
    }
    atlas_path::is_visible(*path_dev_bounds, *clip_bounds)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_atlas_build_key(
    m9: *const f32,
    path_gen_id: u32,
    fill_rule: u32,
    out_key: *mut AtlasPathKeyData,
) {
    if out_key.is_null() {
        return;
    }
    let m = matrix_from_f9(m9);
    let fr = if fill_rule == 1 {
        FillRule::EvenOdd
    } else {
        FillRule::Nonzero
    };
    *out_key = atlas_path::build_atlas_path_key(&m, path_gen_id, fr);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_atlas_placement(
    path_dev_bounds: *const Rect,
    out_placement: *mut AtlasPlacement,
) {
    if path_dev_bounds.is_null() || out_placement.is_null() {
        return;
    }
    *out_placement = atlas_path::compute_atlas_placement(*path_dev_bounds);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_atlas_can_draw(
    is_simple_fill: bool,
    aa_type: u32,
    proxy_num_samples: i32,
    known_to_be_convex: bool,
    has_path_effect: bool,
    has_perspective: bool,
    path_dev_bounds: *const Rect,
    atlas_max_path_width: f32,
) -> u32 {
    if path_dev_bounds.is_null() {
        return CanDrawPath::No as u32;
    }
    atlas_path::atlas_can_draw_path(
        is_simple_fill,
        AaType::from_u32(aa_type),
        proxy_num_samples,
        known_to_be_convex,
        has_path_effect,
        has_perspective,
        *path_dev_bounds,
        atlas_max_path_width,
    ) as u32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_atlas_clip_params(
    loc_x: i16,
    loc_y: i16,
    dev_ibounds: *const IRect,
    draw_bounds: *const IRect,
    transposed: bool,
    is_inverse_fill: bool,
    out_atlas_m9: *mut f32,
    out_flags: *mut u32,
) {
    if dev_ibounds.is_null() || draw_bounds.is_null() {
        return;
    }
    let p = atlas_path::compute_atlas_clip_params(
        loc_x,
        loc_y,
        *dev_ibounds,
        *draw_bounds,
        transposed,
        is_inverse_fill,
    );
    write_matrix_f9(&p.atlas_matrix, out_atlas_m9);
    if !out_flags.is_null() {
        *out_flags = p.flags;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_atlas_path_to_atlas_matrix(
    view_m9: *const f32,
    path_dev_top_left: IPoint,
    loc_x: i16,
    loc_y: i16,
    transposed: bool,
    out_m9: *mut f32,
) {
    let vm = matrix_from_f9(view_m9);
    let m = atlas_path::compute_path_to_atlas_matrix(
        &vm,
        path_dev_top_left,
        loc_x,
        loc_y,
        transposed,
    );
    write_matrix_f9(&m, out_m9);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_atlas_close_plan(
    draw_rect: *const Rect,
    perform_color_clears_as_draws: bool,
    perform_stencil_clears_as_draws: bool,
    discard_stencil_values: bool,
    out_plan: *mut AtlasClosePlan,
) {
    if draw_rect.is_null() || out_plan.is_null() {
        return;
    }
    *out_plan = atlas_path::plan_atlas_close(
        *draw_rect,
        perform_color_clears_as_draws,
        perform_stencil_clears_as_draws,
        discard_stencil_values,
    );
}

// ============================================================================
// Tessellation Path Rendering & Ops
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_ops_path_tess_is_supported(
    avoid_stencil_buffers: bool,
    draw_instanced_support: bool,
    disable_tess_pr: bool,
) -> bool {
    tessellation_ops::tessellation_is_supported(
        avoid_stencil_buffers,
        draw_instanced_support,
        disable_tess_pr,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_ops_path_tess_stencil_support(
    is_simple_fill: bool,
    inverse_filled: bool,
    known_to_be_convex: bool,
) -> u32 {
    tessellation_ops::tessellation_stencil_support(
        is_simple_fill,
        inverse_filled,
        known_to_be_convex,
    ) as u32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_tess_check_chop(
    view_m9: *const f32,
    shape_bounds: *const Rect,
    is_simple_fill: bool,
    segment_mask: u32,
    clip_bounds: *const IRect,
    stroke_is_hairline: bool,
    stroke_join: u32,
    stroke_miter: f32,
    stroke_cap: u32,
    stroke_inflation_radius: f32,
    out_res: *mut ChopPathCheckResult,
) {
    if shape_bounds.is_null() || clip_bounds.is_null() || out_res.is_null() {
        return;
    }
    let vm = matrix_from_f9(view_m9);
    *out_res = tessellation_ops::check_chop_path_if_necessary(
        &vm,
        *shape_bounds,
        is_simple_fill,
        segment_mask,
        *clip_bounds,
        stroke_is_hairline,
        PaintJoin::from_u32(stroke_join),
        stroke_miter,
        PaintCap::from_u32(stroke_cap),
        stroke_inflation_radius,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_tess_can_draw(
    aa_type: u32,
    has_path_effect: bool,
    view_m9: *const f32,
    stroke_style: u32,
    stroke_width: f32,
    stroke_is_hairline: bool,
    stroke_join: u32,
    stroke_miter: f32,
    stroke_cap: u32,
    stroke_inflation_radius: f32,
    can_use_stencil: bool,
    is_simple_fill: bool,
    inverse_filled: bool,
    known_to_be_convex: bool,
    has_user_stencil_settings: bool,
    shape_bounds: *const Rect,
    segment_mask: u32,
    clip_bounds: *const IRect,
) -> u32 {
    if shape_bounds.is_null() || clip_bounds.is_null() {
        return CanDrawPath::No as u32;
    }
    let vm = matrix_from_f9(view_m9);
    tessellation_ops::tessellation_can_draw_path(
        AaType::from_u32(aa_type),
        has_path_effect,
        &vm,
        StrokeStyle::from_u32(stroke_style),
        stroke_width,
        stroke_is_hairline,
        PaintJoin::from_u32(stroke_join),
        stroke_miter,
        PaintCap::from_u32(stroke_cap),
        stroke_inflation_radius,
        can_use_stencil,
        is_simple_fill,
        inverse_filled,
        known_to_be_convex,
        has_user_stencil_settings,
        *shape_bounds,
        segment_mask,
        *clip_bounds,
    ) as u32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_tess_use_inner_triangulate(
    num_verbs: i32,
    is_inverse_fill: bool,
    draw_bounds: *const Rect,
    clip_bounds: *const IRect,
) -> bool {
    if draw_bounds.is_null() || clip_bounds.is_null() {
        return false;
    }
    tessellation_ops::should_use_inner_triangulate(
        num_verbs,
        is_inverse_fill,
        *draw_bounds,
        *clip_bounds,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_tess_stencil_needs_prechop(
    path_dev_bounds: *const Rect,
) -> bool {
    if path_dev_bounds.is_null() {
        return false;
    }
    tessellation_ops::stencil_path_needs_prechop(*path_dev_bounds)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_inner_triangulate_plan(
    path_flags: u32,
    is_linear: bool,
    has_fan_polys: bool,
    has_stencil_clip: bool,
    fill_type: u32,
    out_plan: *mut InnerTriangulatePlan,
) {
    if out_plan.is_null() {
        return;
    }
    *out_plan = tessellation_ops::plan_inner_triangulate(
        path_flags,
        is_linear,
        has_fan_polys,
        has_stencil_clip,
        PathFillType::from_u32(fill_type),
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_hull_shader_sksl(
    infinity_support: bool,
    vertex_id_support: bool,
    out_helper_fns: *mut *mut OwnedString,
    out_vertex_body: *mut *mut OwnedString,
) {
    let s = tessellation_ops::build_hull_shader_sksl(infinity_support, vertex_id_support);
    if !out_helper_fns.is_null() {
        *out_helper_fns = OwnedString::from_string(s.helper_functions);
    }
    if !out_vertex_body.is_null() {
        *out_vertex_body = OwnedString::from_string(s.vertex_body);
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_ops_path_bbox_shader_vertex_sksl(
    vertex_id_support: bool,
) -> *mut OwnedString {
    OwnedString::from_string(tessellation_ops::build_bbox_shader_vertex_sksl(
        vertex_id_support,
    ))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_stencil_cover_use_fan(
    total_combined_verb_cnt: i32,
    bounds: *const Rect,
) -> bool {
    if bounds.is_null() {
        return false;
    }
    tessellation_ops::stencil_cover_uses_dedicated_fan(total_combined_verb_cnt, *bounds)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_stencil_cover_max_fan_tris(
    total_combined_verb_cnt: i32,
    out_max_tris: *mut i32,
) -> bool {
    match tessellation_ops::stencil_cover_max_fan_triangles(total_combined_verb_cnt) {
        Some(n) => {
            if !out_max_tris.is_null() {
                *out_max_tris = n;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_stencil_cover_pack_bbox(
    path_m9: *const f32,
    path_bounds: *const Rect,
    is_inverse_fill: bool,
    rt_bounds: *const Rect,
    out_floats10: *mut f32,
) {
    if path_bounds.is_null() || rt_bounds.is_null() || out_floats10.is_null() {
        return;
    }
    let pm = matrix_from_f9(path_m9);
    let data = tessellation_ops::pack_bbox_instance(&pm, *path_bounds, is_inverse_fill, *rt_bounds);
    slice::from_raw_parts_mut(out_floats10, 10).copy_from_slice(&data);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_tess_op_combine(
    aa_a: u32,
    aa_b: u32,
    stencil_eq: bool,
    processors_eq: bool,
    shader_mat_a9: *const f32,
    shader_mat_b9: *const f32,
    verb_cnt_a: i32,
    verb_cnt_b: i32,
    patch_attribs_a: u32,
    patch_attribs_b: u32,
    color_a: *const f32,
    color_b: *const f32,
    out_res: *mut TessCombineResult,
) {
    if color_a.is_null() || color_b.is_null() || out_res.is_null() {
        return;
    }
    let ma = matrix_from_f9(shader_mat_a9);
    let mb = matrix_from_f9(shader_mat_b9);
    let ca = slice::from_raw_parts(color_a, 4);
    let cb = slice::from_raw_parts(color_b, 4);
    *out_res = tessellation_ops::evaluate_path_tessellate_combine(
        AaType::from_u32(aa_a),
        AaType::from_u32(aa_b),
        stencil_eq,
        processors_eq,
        &ma,
        &mb,
        verb_cnt_a,
        verb_cnt_b,
        patch_attribs_a,
        patch_attribs_b,
        [ca[0], ca[1], ca[2], ca[3]],
        [cb[0], cb[1], cb[2], cb[3]],
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_stroke_op_bounds(
    path_bounds: *const Rect,
    view_m9: *const f32,
    is_hairline: bool,
    join: u32,
    miter: f32,
    cap: u32,
    inflation_radius: f32,
    out_bounds: *mut Rect,
) {
    if path_bounds.is_null() || out_bounds.is_null() {
        return;
    }
    let vm = matrix_from_f9(view_m9);
    *out_bounds = tessellation_ops::compute_stroke_op_bounds(
        *path_bounds,
        &vm,
        is_hairline,
        PaintJoin::from_u32(join),
        miter,
        PaintCap::from_u32(cap),
        inflation_radius,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_stroke_op_combine(
    needs_stencil_a: bool,
    needs_stencil_b: bool,
    view_mat_a9: *const f32,
    view_mat_b9: *const f32,
    aa_a: u32,
    aa_b: u32,
    processors_eq: bool,
    is_hairline_a: bool,
    is_hairline_b: bool,
    strokes_equal: bool,
    verb_cnt_a: i32,
    verb_cnt_b: i32,
    patch_attribs_a: u32,
    patch_attribs_b: u32,
    color_a: *const f32,
    color_b: *const f32,
    out_res: *mut TessCombineResult,
) {
    if color_a.is_null() || color_b.is_null() || out_res.is_null() {
        return;
    }
    let ma = matrix_from_f9(view_mat_a9);
    let mb = matrix_from_f9(view_mat_b9);
    let ca = slice::from_raw_parts(color_a, 4);
    let cb = slice::from_raw_parts(color_b, 4);
    *out_res = tessellation_ops::evaluate_stroke_tessellate_combine(
        needs_stencil_a,
        needs_stencil_b,
        &ma,
        &mb,
        AaType::from_u32(aa_a),
        AaType::from_u32(aa_b),
        processors_eq,
        is_hairline_a,
        is_hairline_b,
        strokes_equal,
        verb_cnt_a,
        verb_cnt_b,
        patch_attribs_a,
        patch_attribs_b,
        [ca[0], ca[1], ca[2], ca[3]],
        [cb[0], cb[1], cb[2], cb[3]],
    );
}

// ============================================================================
// SmallPathShapeData / SmallPathAtlasMgr / SmallPathRenderer
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_small_sdf_key_header(
    dim: u32,
    out_words2: *mut u32,
) {
    if out_words2.is_null() {
        return;
    }
    let h = small_path::build_sdf_key_header(dim);
    slice::from_raw_parts_mut(out_words2, 2).copy_from_slice(&h);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_small_bm_key_header(
    ctm9: *const f32,
    out_words6: *mut u32,
) {
    if out_words6.is_null() {
        return;
    }
    let ctm = matrix_from_f9(ctm9);
    let h = small_path::build_bitmap_key_header(&ctm);
    slice::from_raw_parts_mut(out_words6, 6).copy_from_slice(&h);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_small_can_draw(
    shader_derivative_support: bool,
    has_unstyled_key: bool,
    is_simple_fill: bool,
    aa_type: u32,
    inverse_filled: bool,
    styled_bounds: *const Rect,
    view_m9: *const f32,
) -> u32 {
    if styled_bounds.is_null() {
        return CanDrawPath::No as u32;
    }
    let vm = matrix_from_f9(view_m9);
    small_path::can_draw_path(
        shader_derivative_support,
        has_unstyled_key,
        is_simple_fill,
        AaType::from_u32(aa_type),
        inverse_filled,
        *styled_bounds,
        &vm,
    ) as u32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_small_use_df(
    op_bounds: *const Rect,
    has_perspective: bool,
    force_always_df: bool,
) -> bool {
    if op_bounds.is_null() {
        return false;
    }
    small_path::should_use_distance_field(*op_bounds, has_perspective, force_always_df)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_small_df_flags(
    ctm9: *const f32,
    gamma_correct: bool,
    wide_color: bool,
) -> u32 {
    let ctm = matrix_from_f9(ctm9);
    small_path::compute_df_effect_flags(&ctm, gamma_correct, wide_color)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_small_df_mip(
    shape_bounds: *const Rect,
    view_m9: *const f32,
    out_mip: *mut DfMipParams,
) {
    if shape_bounds.is_null() || out_mip.is_null() {
        return;
    }
    let vm = matrix_from_f9(view_m9);
    *out_mip = small_path::compute_df_mip_params(*shape_bounds, &vm);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_small_df_layout(
    shape_bounds: *const Rect,
    scale: f32,
    out_dev_path_bounds: *mut IRect,
    out_df_bounds: *mut IRect,
    out_draw_m9: *mut f32,
    out_draw_bounds: *mut Rect,
) {
    if shape_bounds.is_null() {
        return;
    }
    let l = small_path::compute_df_atlas_layout(*shape_bounds, scale);
    if !out_dev_path_bounds.is_null() {
        *out_dev_path_bounds = l.dev_path_bounds;
    }
    if !out_df_bounds.is_null() {
        *out_df_bounds = l.df_bounds;
    }
    write_matrix_f9(&l.draw_matrix, out_draw_m9);
    if !out_draw_bounds.is_null() {
        *out_draw_bounds = l.draw_bounds;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_small_bm_layout(
    shape_bounds: *const Rect,
    ctm9: *const f32,
    out_dev_path_bounds: *mut IRect,
    out_draw_m9: *mut f32,
    out_draw_bounds: *mut Rect,
) -> bool {
    if shape_bounds.is_null() {
        return false;
    }
    let ctm = matrix_from_f9(ctm9);
    match small_path::compute_bm_atlas_layout(*shape_bounds, &ctm) {
        Some(l) => {
            if !out_dev_path_bounds.is_null() {
                *out_dev_path_bounds = l.dev_path_bounds;
            }
            write_matrix_f9(&l.draw_matrix, out_draw_m9);
            if !out_draw_bounds.is_null() {
                *out_draw_bounds = l.draw_bounds;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_small_df_quad_positions(
    shape_bounds: *const Rect,
    ctm9: *const f32,
    out_pts4: *mut Point3,
) {
    if shape_bounds.is_null() || out_pts4.is_null() {
        return;
    }
    let ctm = matrix_from_f9(ctm9);
    let pts = small_path::compute_df_quad_positions(*shape_bounds, &ctm);
    slice::from_raw_parts_mut(out_pts4, 4).copy_from_slice(&pts);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_small_bm_translated_bounds(
    shape_bounds: *const Rect,
    ctm9: *const f32,
    out_rect: *mut Rect,
) {
    if shape_bounds.is_null() || out_rect.is_null() {
        return;
    }
    let ctm = matrix_from_f9(ctm9);
    *out_rect = small_path::compute_bm_translated_bounds(*shape_bounds, &ctm);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_ops_path_small_can_combine(
    helper_compatible: bool,
    this_uses_df: bool,
    that_uses_df: bool,
    uses_local_coords: bool,
    this_ctm9: *const f32,
    that_ctm9: *const f32,
) -> bool {
    let m1 = matrix_from_f9(this_ctm9);
    let m2 = matrix_from_f9(that_ctm9);
    small_path::can_combine(
        helper_compatible,
        this_uses_df,
        that_uses_df,
        uses_local_coords,
        &m1,
        &m2,
    )
}
