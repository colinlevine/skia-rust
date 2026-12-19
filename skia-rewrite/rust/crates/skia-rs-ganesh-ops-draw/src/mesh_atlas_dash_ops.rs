//! Safe Rust port of:
//! - `src/gpu/ganesh/ops/DrawAtlasOp.cpp`
//! - `src/gpu/ganesh/ops/DrawMeshOp.cpp`
//! - `src/gpu/ganesh/ops/DashOp.cpp`

use crate::oval_ops::{CAP_BUTT, CAP_ROUND, CAP_SQUARE};
use crate::{
    matrix_map_point, matrix_map_vector, point_distance, point_length, rect_largest_inverted,
    rect_outset, scalar_nearly_zero, tri_strip_corners, PMColor4f, SliceVertexWriter,
    VertexBufWriter, VertexSink,
};
use skia_rs_ganesh_geom::quad::Quad;
use skia_rs_geometry::{Matrix, Point, RSXform, Rect};

// ============================================================================
// DrawAtlasOp
// ============================================================================

#[inline]
fn mul_div_255_round(a: u32, b: u32) -> u32 {
    let prod = a * b + 128;
    (prod + (prod >> 8)) >> 8
}

/// Matches `SkColorToPremulGrColor(SkColor)` in `SkGr.h`.
#[inline]
pub fn sk_color_to_premul_gr_color(c: u32) -> u32 {
    let a = (c >> 24) & 0xFF;
    let mut r = (c >> 16) & 0xFF;
    let mut g = (c >> 8) & 0xFF;
    let mut b = c & 0xFF;
    if a != 255 {
        r = mul_div_255_round(r, a);
        g = mul_div_255_round(g, a);
        b = mul_div_255_round(b, a);
    }
    (a << 24) | (b << 16) | (g << 8) | r
}

/// Packs all sprites for `DrawAtlasOpImpl` directly into `out` from flat `f32x4` slices
/// (zero intermediate `Vec<RSXform>`, `Vec<Rect>`, or `Vec<u8>` allocations).
/// Returns `Some(bounds)` or `None` if `sprite_count` would overflow `i32` allocation size.
pub fn draw_atlas_write_vertices_raw<W: VertexSink>(
    out: &mut W,
    paint_color: PMColor4f,
    sprite_count: usize,
    xforms_f32x4: &[f32],
    rects_f32x4: &[f32],
    colors: Option<&[u32]>,
) -> Option<Rect> {
    let has_colors = colors.is_some();
    let vertex_stride: usize = if has_colors { 20 } else { 16 };

    if sprite_count > (i32::MAX as usize) / (4 * vertex_stride) {
        return None;
    }

    let mut bounds = rect_largest_inverted();
    let paint_alpha = (paint_color.to_bytes_rgba() >> 24) & 0xFF;

    for i in 0..sprite_count {
        let base = 4 * i;
        let curr_rect = Rect::from_ltrb(
            rects_f32x4[base],
            rects_f32x4[base + 1],
            rects_f32x4[base + 2],
            rects_f32x4[base + 3],
        );
        let xf = RSXform::new(
            xforms_f32x4[base],
            xforms_f32x4[base + 1],
            xforms_f32x4[base + 2],
            xforms_f32x4[base + 3],
        );
        let strip = xf.to_tri_strip(curr_rect.width(), curr_rect.height());

        let gr_color = if let Some(col_slice) = colors {
            let mut sc = col_slice[i];
            if paint_alpha != 255 {
                let new_a = mul_div_255_round((sc >> 24) & 0xFF, paint_alpha);
                sc = (sc & 0x00FF_FFFF) | (new_a << 24);
            }
            sk_color_to_premul_gr_color(sc)
        } else {
            0
        };

        let uvs = [
            Point::new(curr_rect.left, curr_rect.top),
            Point::new(curr_rect.left, curr_rect.bottom),
            Point::new(curr_rect.right, curr_rect.top),
            Point::new(curr_rect.right, curr_rect.bottom),
        ];

        for k in 0..4 {
            out.write_point(strip[k]);
            if has_colors {
                out.write_u32(gr_color);
            }
            out.write_point(uvs[k]);
            bounds.left = bounds.left.min(strip[k].x);
            bounds.top = bounds.top.min(strip[k].y);
            bounds.right = bounds.right.max(strip[k].x);
            bounds.bottom = bounds.bottom.max(strip[k].y);
        }
    }

    Some(bounds)
}

/// Packs all sprites for `DrawAtlasOpImpl` into vertex bytes and returns `(verts, bounds)`.
/// Returns `None` if `sprite_count` would overflow `i32` allocation size.
pub fn draw_atlas_build_vertices(
    paint_color: PMColor4f,
    xforms: &[RSXform],
    rects: &[Rect],
    colors: Option<&[u32]>,
) -> Option<(Vec<u8>, Rect)> {
    let sprite_count = xforms.len();
    let has_colors = colors.is_some();
    let vertex_stride: usize = if has_colors { 20 } else { 16 };

    if sprite_count > (i32::MAX as usize) / (4 * vertex_stride) {
        return None;
    }

    let mut writer = VertexBufWriter::with_capacity(4 * vertex_stride * sprite_count);
    let mut bounds = rect_largest_inverted();
    let paint_alpha = (paint_color.to_bytes_rgba() >> 24) & 0xFF;

    for i in 0..sprite_count {
        let curr_rect = rects[i];
        let strip = xforms[i].to_tri_strip(curr_rect.width(), curr_rect.height());

        let gr_color = if let Some(col_slice) = colors {
            let mut sc = col_slice[i];
            if paint_alpha != 255 {
                let new_a = mul_div_255_round((sc >> 24) & 0xFF, paint_alpha);
                sc = (sc & 0x00FF_FFFF) | (new_a << 24);
            }
            sk_color_to_premul_gr_color(sc)
        } else {
            0
        };

        let uvs = [
            Point::new(curr_rect.left, curr_rect.top),
            Point::new(curr_rect.left, curr_rect.bottom),
            Point::new(curr_rect.right, curr_rect.top),
            Point::new(curr_rect.right, curr_rect.bottom),
        ];

        for k in 0..4 {
            writer.write_point(strip[k]);
            if has_colors {
                writer.write_u32(gr_color);
            }
            writer.write_point(uvs[k]);
            bounds.left = bounds.left.min(strip[k].x);
            bounds.top = bounds.top.min(strip[k].y);
            bounds.right = bounds.right.max(strip[k].x);
            bounds.bottom = bounds.bottom.max(strip[k].y);
        }
    }

    Some((writer.into_vec(), bounds))
}

// ============================================================================
// DrawMeshOp
// ============================================================================

/// Matches `primitive_type(SkMesh::Mode)` in `DrawMeshOp.cpp`.
/// `mode`: 0 = kTriangles -> GrPrimitiveType::kTriangles (0),
///         1 = kTriangleStrip -> GrPrimitiveType::kTriangleStrip (1).
#[inline]
pub fn mesh_mode_to_primitive_type(mode: i32) -> i32 {
    match mode {
        0 => 0, // GrPrimitiveType::kTriangles
        _ => 1, // GrPrimitiveType::kTriangleStrip
    }
}

/// Matches `attrib_type(SkMeshSpecification::Attribute::Type)` in `DrawMeshOp.cpp`.
#[inline]
pub fn mesh_attrib_type_to_gr_vertex_attrib_type(attr_type: i32) -> i32 {
    match attr_type {
        0 => 0,  // kFloat -> kFloat_GrVertexAttribType
        1 => 1,  // kFloat2 -> kFloat2_GrVertexAttribType
        2 => 2,  // kFloat3 -> kFloat3_GrVertexAttribType
        3 => 3,  // kFloat4 -> kFloat4_GrVertexAttribType
        _ => 17, // kUByte4_unorm -> kUByte4_norm_GrVertexAttribType
    }
}

/// Generates the exact synthetic VS and FS SkSL sources + vertex stride for `make_vertices_spec`.
pub fn mesh_make_vertices_sksl(has_colors: bool, has_tex: bool) -> (String, String, usize) {
    let mut size = 8usize;
    let mut vs = String::from("Varyings main(const Attributes a) {\nVaryings v;");
    let mut fs = String::from("float2 ");

    if has_colors {
        vs.push_str("v.color = a.color;\n");
        fs.push_str(
            "main(const Varyings v, out float4 color) {\ncolor = float4(v.color.bgr*v.color.a, v.color.a);\n",
        );
        size += 4;
    } else {
        fs.push_str("main(const Varyings v) {\n");
    }

    if has_tex {
        vs.push_str("v.tex = a.tex;\n");
        fs.push_str("return v.tex;\n");
        size += 8;
    } else {
        fs.push_str("return v.position;\n");
    }

    vs.push_str("v.position = a.pos;\nreturn v;\n}");
    fs.push('}');
    (vs, fs, size)
}

/// Packs `SkVertices` data into a vertex sink matching `MeshOp::Mesh::writeVertices`.
pub fn mesh_write_sk_vertices<W: VertexSink>(
    out: &mut W,
    positions: &[Point],
    colors: Option<&[u32]>,
    tex_coords: Option<&[Point]>,
    spec_has_colors: bool,
    transform: bool,
    view_matrix: &Matrix,
) {
    for (i, &p) in positions.iter().enumerate() {
        let pos = if transform { matrix_map_point(view_matrix, p) } else { p };
        out.write_point(pos);
        if spec_has_colors {
            if let Some(cols) = colors {
                out.write_u32(cols[i]);
            }
        }
        if let Some(texs) = tex_coords {
            out.write_point(texs[i]);
        }
    }
}

/// Zero-allocation variant of [`mesh_write_sk_vertices`] reading directly from flat `f32x2`
/// position/tex-coord slices into `out`.
pub fn mesh_write_sk_vertices_raw<W: VertexSink>(
    out: &mut W,
    vertex_count: usize,
    positions_f32x2: &[f32],
    colors: Option<&[u32]>,
    tex_coords_f32x2: Option<&[f32]>,
    spec_has_colors: bool,
    transform: bool,
    view_matrix: &Matrix,
) {
    let write_colors = if spec_has_colors { colors } else { None };
    for i in 0..vertex_count {
        let p = Point::new(positions_f32x2[2 * i], positions_f32x2[2 * i + 1]);
        let pos = if transform { matrix_map_point(view_matrix, p) } else { p };
        out.write_point(pos);
        if let Some(cols) = write_colors {
            out.write_u32(cols[i]);
        }
        if let Some(texs) = tex_coords_f32x2 {
            out.write_f32x2([texs[2 * i], texs[2 * i + 1]]);
        }
    }
}

/// Adjusts batched index arrays by vertex offsets, matching `MeshOp::onPrepareDraws`.
pub fn mesh_append_adjusted_indices(
    out: &mut Vec<u16>,
    src_indices: &[u16],
    vertex_offset: u16,
) {
    for &idx in src_indices {
        out.push(idx.wrapping_add(vertex_offset));
    }
}

/// Checks if two `MeshOp`s can be combined (matching `MeshOp::onCombineIfPossible`).
/// Returns `Some(must_cpu_transform)` if combinable, `None` otherwise.
#[allow(clippy::too_many_arguments)]
pub fn mesh_op_can_combine(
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
    color_a: PMColor4f,
    color_b: PMColor4f,
    helper_compatible: bool,
    matrices_equal: bool,
    uses_local_coords: bool,
    has_tex_coords: bool,
    view_a_finite_persp: bool,
    view_b_finite_persp: bool,
) -> Option<bool> {
    if !is_from_vertices_a || !is_from_vertices_b {
        return None;
    }
    // GrPrimitiveType: kTriangles=0, kLines=3, kPoints=2
    if !(prim_type_a == 0 || prim_type_a == 3 || prim_type_a == 2) {
        return None;
    }
    if prim_type_a != prim_type_b {
        return None;
    }
    if vcount_a > i32::MAX - vcount_b {
        return None;
    }
    if (icount_a != 0) != (icount_b != 0) {
        return None;
    }
    if icount_a != 0
        && (icount_a > i32::MAX - icount_b || vcount_a > (u16::MAX as i32) - vcount_b)
    {
        return None;
    }
    if spec_hash_a != spec_hash_b {
        return None;
    }
    if !spec_has_colors && color_a != color_b {
        return None;
    }
    if !helper_compatible {
        return None;
    }

    let mut must_cpu_transform = false;
    if !matrices_equal {
        if uses_local_coords && !has_tex_coords {
            return None;
        }
        if view_a_finite_persp || view_b_finite_persp {
            return None;
        }
        must_cpu_transform = true;
    }
    Some(must_cpu_transform)
}

// ============================================================================
// DashOp
// ============================================================================

/// Matches `DashOp::AAMode`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum DashAAMode {
    None = 0,
    Coverage = 1,
    CoverageWithMsaa = 2,
}

impl DashAAMode {
    pub fn from_i32(v: i32) -> Self {
        match v {
            0 => Self::None,
            1 => Self::Coverage,
            _ => Self::CoverageWithMsaa,
        }
    }
}

/// Matches `DashOp::CanDrawDashLine(pts, style, viewMatrix)`.
pub fn can_draw_dash_line(
    pts: [Point; 2],
    is_dashed: bool,
    dash_interval_cnt: i32,
    intervals: [f32; 2],
    cap: i32,
    stroke_width: f32,
    view_matrix: &Matrix,
) -> bool {
    if pts[0].x != pts[1].x && pts[0].y != pts[1].y {
        return false;
    }
    if !view_matrix.preserves_right_angles(crate::SCALAR_NEARLY_ZERO) {
        return false;
    }
    if !is_dashed || dash_interval_cnt != 2 {
        return false;
    }
    if intervals[0] == 0.0 && intervals[1] == 0.0 {
        return false;
    }
    if cap == CAP_ROUND {
        if intervals[0] != 0.0 {
            return false;
        }
        if stroke_width > intervals[1] {
            return false;
        }
    }
    true
}

/// Matches `calc_dash_scaling` in `DashOp.cpp`. Returns `(parallel_scale, perp_scale)`.
pub fn calc_dash_scaling(view_matrix: &Matrix, pts: [Point; 2]) -> (f32, f32) {
    let mut vec_src = if pts[1] == pts[0] {
        Point::new(1.0, 0.0)
    } else {
        Point::new(pts[1].x - pts[0].x, pts[1].y - pts[0].y)
    };
    let mag_src = point_length(vec_src);
    let inv_src = if mag_src != 0.0 { 1.0 / mag_src } else { 0.0 };
    vec_src = Point::new(vec_src.x * inv_src, vec_src.y * inv_src);
    // RotateCW: (-y, x)
    let vec_src_perp = Point::new(-vec_src.y, vec_src.x);
    let dev_src = matrix_map_vector(view_matrix, vec_src);
    let dev_perp = matrix_map_vector(view_matrix, vec_src_perp);
    (point_length(dev_src), point_length(dev_perp))
}

/// Matches `align_to_x_axis` in `DashOp.cpp`. Returns `(rot_matrix, pts_rot)`.
pub fn align_to_x_axis(pts: [Point; 2]) -> (Matrix, [Point; 2]) {
    let mut vec = if pts[1] == pts[0] {
        Point::new(1.0, 0.0)
    } else {
        Point::new(pts[1].x - pts[0].x, pts[1].y - pts[0].y)
    };
    let mag = point_length(vec);
    let inv = if mag != 0.0 { 1.0 / mag } else { 0.0 };
    vec = Point::new(vec.x * inv, vec.y * inv);

    let mut rot_matrix = Matrix::identity();
    rot_matrix.set_sin_cos_pivot(-vec.y, vec.x, pts[0].x, pts[0].y);
    let mut pts_rot = [Point::ZERO; 2];
    rot_matrix.map_points(&mut pts_rot, &pts);
    pts_rot[1].y = pts[0].y;
    (rot_matrix, pts_rot)
}

/// Matches `calc_start_adjustment` in `DashOp.cpp`.
#[inline]
pub fn calc_start_adjustment(intervals: [f32; 2], phase: f32) -> f32 {
    if phase >= intervals[0] && phase != 0.0 {
        (intervals[0] + intervals[1]) - phase
    } else {
        0.0
    }
}

/// Matches `calc_end_adjustment` in `DashOp.cpp`. Returns `(end_adj, ending_int)`.
pub fn calc_end_adjustment(intervals: [f32; 2], pts: [Point; 2], phase: f32) -> (f32, f32) {
    if pts[1].x <= pts[0].x {
        return (0.0, 0.0);
    }
    let src_interval_len = intervals[0] + intervals[1];
    let total_len = pts[1].x - pts[0].x;
    let num_full = (total_len / src_interval_len).floor();
    let mut ending_int = total_len - num_full * src_interval_len + phase;
    ending_int -= (ending_int / src_interval_len).floor() * src_interval_len;
    if ending_int == 0.0 {
        ending_int = src_interval_len;
    }
    if ending_int > intervals[0] {
        (ending_int - intervals[0], ending_int)
    } else {
        (0.0, ending_int)
    }
}

/// Line data matching `DashOpImpl::LineData`.
#[derive(Clone, Copy, Debug)]
pub struct DashLineData {
    pub view_matrix: Matrix,
    pub src_rot_inv: Matrix,
    pub pts_rot: [Point; 2],
    pub src_stroke_width: f32,
    pub phase: f32,
    pub intervals: [f32; 2],
    pub parallel_scale: f32,
    pub perpendicular_scale: f32,
}

/// Builds `DashLineData` and `full_dash` flag matching `DashOp::MakeDashLineOp`.
pub fn dash_make_line_data(
    view_matrix: &Matrix,
    pts: [Point; 2],
    aa_mode: DashAAMode,
    intervals: [f32; 2],
    phase: f32,
    cap: i32,
    src_stroke_width: f32,
) -> Option<(DashLineData, bool)> {
    let (src_rot_inv, pts_rot) = if pts[0].y != pts[1].y || pts[0].x > pts[1].x {
        let (rot_matrix, pr) = align_to_x_axis(pts);
        let inv = rot_matrix.invert()?;
        (inv, pr)
    } else {
        (Matrix::identity(), pts)
    };

    let (parallel_scale, perpendicular_scale) = calc_dash_scaling(view_matrix, pts);
    if scalar_nearly_zero(parallel_scale) || scalar_nearly_zero(perpendicular_scale) {
        return None;
    }

    let mut off_interval = intervals[1] * parallel_scale;
    let stroke_width = src_stroke_width * perpendicular_scale;
    if cap == CAP_SQUARE && src_stroke_width != 0.0 {
        off_interval -= stroke_width;
    }
    let full_dash = off_interval > 0.0 || aa_mode != DashAAMode::None;

    Some((
        DashLineData {
            view_matrix: *view_matrix,
            src_rot_inv,
            pts_rot,
            src_stroke_width,
            phase,
            intervals,
            parallel_scale,
            perpendicular_scale,
        },
        full_dash,
    ))
}

#[derive(Clone, Copy, Debug)]
struct DashDrawInternal {
    intervals: [f32; 2],
    start_offset: f32,
    stroke_width: f32,
    line_length: f32,
    dev_bloat_x: f32,
    perpendicular_scale: f32,
    line_done: bool,
    has_start_rect: bool,
    has_end_rect: bool,
    bounds_rect: Rect,
    start_rect: Rect,
    end_rect: Rect,
}

fn bounds_of_2_pts(p0: Point, p1: Point) -> Rect {
    Rect::from_ltrb(
        p0.x.min(p1.x),
        p0.y.min(p1.y),
        p0.x.max(p1.x),
        p0.y.max(p1.y),
    )
}

fn write_gr_quad_pos_only<W: VertexSink>(out: &mut W, q: &Quad) {
    for i in 0..4 {
        out.write_f32(q.x[i]);
        out.write_f32(q.y[i]);
    }
}

fn setup_dashed_rect<W: VertexSink>(
    rect: Rect,
    out: &mut W,
    matrix: &Matrix,
    offset: f32,
    bloat_x: f32,
    len: f32,
    start_interval: f32,
    end_interval: f32,
    stroke_width: f32,
    perp_scale: f32,
    is_round_cap: bool,
) {
    let interval_length = start_interval + end_interval;
    let half_dev_rect_height = rect.height() * perp_scale / 2.0;
    let dash_rect = Rect::from_ltrb(
        offset - bloat_x,
        -half_dev_rect_height,
        offset + len + bloat_x,
        half_dev_rect_height,
    );
    let pos_quad = Quad::make_from_rect(&rect, matrix);
    let dash_corners = tri_strip_corners(dash_rect);

    if is_round_cap {
        let radius = (stroke_width / 2.0) - 0.5;
        let center_x = end_interval / 2.0;
        for i in 0..4 {
            out.write_f32(pos_quad.x[i]);
            out.write_f32(pos_quad.y[i]);
            out.write_point(dash_corners[i]);
            out.write_f32(interval_length);
            out.write_f32(radius);
            out.write_f32(center_x);
        }
    } else {
        let half_off_len = end_interval / 2.0;
        let half_stroke = stroke_width / 2.0;
        let rect_param = Rect::from_ltrb(
            half_off_len + 0.5,
            -half_stroke + 0.5,
            half_off_len + start_interval - 0.5,
            half_stroke - 0.5,
        );
        for i in 0..4 {
            out.write_f32(pos_quad.x[i]);
            out.write_f32(pos_quad.y[i]);
            out.write_point(dash_corners[i]);
            out.write_f32(interval_length);
            out.write_rect(rect_param);
        }
    }
}

impl Default for DashDrawInternal {
    fn default() -> Self {
        Self {
            intervals: [0.0; 2],
            start_offset: 0.0,
            stroke_width: 0.0,
            line_length: 0.0,
            dev_bloat_x: 0.0,
            perpendicular_scale: 0.0,
            line_done: true,
            has_start_rect: false,
            has_end_rect: false,
            bounds_rect: Rect::EMPTY,
            start_rect: Rect::EMPTY,
            end_rect: Rect::EMPTY,
        }
    }
}

/// Two-pass direct-slice dash geometry generator matching `DashOpImpl::onPrepareDraws`.
///
/// Uses stack storage for up to 8 dashed lines (zero heap allocation in the common case),
/// invokes `alloc_dst(total_rect_count, total_bytes)` once after Pass 1 to obtain the mapped
/// GPU destination slice, and emits vertices directly into it in Pass 2.
pub fn dash_prepare_vertices_direct<'a, G, F>(
    line_count: usize,
    mut get_line: G,
    cap: i32,
    aa_mode: DashAAMode,
    full_dash: bool,
    alloc_dst: F,
) -> Option<i32>
where
    G: FnMut(usize) -> DashLineData,
    F: FnOnce(i32, usize) -> Option<&'a mut [u8]>,
{
    let use_aa = aa_mode != DashAAMode::None;
    let is_round_cap = cap == CAP_ROUND;
    let has_cap = cap != CAP_BUTT;

    const INLINE_LINES: usize = 8;
    let mut stack_draws = [DashDrawInternal::default(); INLINE_LINES];
    let mut heap_draws = Vec::new();
    let draws: &mut [DashDrawInternal] = if line_count <= INLINE_LINES {
        &mut stack_draws[..line_count]
    } else {
        heap_draws.resize(line_count, DashDrawInternal::default());
        &mut heap_draws[..]
    };

    let mut total_rect_count: i32 = 0;

    for (idx, draw_slot) in draws.iter_mut().enumerate() {
        let args = get_line(idx);
        let mut pts_rot = args.pts_rot;
        let mut intervals = args.intervals;
        let mut phase = args.phase;

        let mut half_src_stroke = args.src_stroke_width * 0.5;
        if half_src_stroke == 0.0 || aa_mode != DashAAMode::CoverageWithMsaa {
            half_src_stroke = half_src_stroke.max(0.5 / args.perpendicular_scale);
        }
        let stroke_adj = if has_cap { half_src_stroke } else { 0.0 };
        let mut start_adj = 0.0_f32;
        let mut line_done = false;

        let mut bounds_rect = Rect::EMPTY;
        let mut start_rect = Rect::EMPTY;
        let mut end_rect = Rect::EMPTY;

        let mut has_start_rect = false;
        if use_aa && phase > 0.0 && phase < intervals[0] {
            let p0 = pts_rot[0];
            let p1 = Point::new((p0.x + intervals[0] - phase).min(pts_rot[1].x), p0.y);
            start_rect = rect_outset(bounds_of_2_pts(p0, p1), stroke_adj, half_src_stroke);
            has_start_rect = true;
            start_adj = intervals[0] + intervals[1] - phase;
        }

        start_adj += calc_start_adjustment(intervals, phase);
        if start_adj != 0.0 {
            pts_rot[0].x += start_adj;
            phase = 0.0;
        }

        let (mut end_adj, ending_interval) = calc_end_adjustment(intervals, pts_rot, phase);
        pts_rot[1].x -= end_adj;
        if pts_rot[0].x >= pts_rot[1].x {
            line_done = true;
        }

        let mut has_end_rect = false;
        if use_aa && !line_done && end_adj == 0.0 && ending_interval != intervals[0] {
            let p1 = pts_rot[1];
            let p0 = Point::new(p1.x - ending_interval, p1.y);
            end_rect = rect_outset(bounds_of_2_pts(p0, p1), stroke_adj, half_src_stroke);
            has_end_rect = true;
            end_adj = ending_interval + intervals[1];
            pts_rot[1].x -= end_adj;
            if pts_rot[0].x >= pts_rot[1].x {
                line_done = true;
            }
        }

        if pts_rot[0].x == pts_rot[1].x && (end_adj != 0.0 || start_adj == 0.0) && has_cap {
            line_done = false;
        }
        if start_adj != 0.0 {
            phase = 0.0;
        }

        intervals[0] *= args.parallel_scale;
        intervals[1] *= args.parallel_scale;
        let dev_phase = phase * args.parallel_scale;
        let mut stroke_width = args.src_stroke_width * args.perpendicular_scale;
        if (stroke_width < 1.0 && !use_aa) || stroke_width == 0.0 {
            stroke_width = 1.0;
        }
        let half_dev_stroke = stroke_width * 0.5;

        if cap == CAP_SQUARE {
            intervals[0] += stroke_width;
            intervals[1] -= stroke_width;
        }
        let mut start_offset = intervals[1] * 0.5 + dev_phase;

        let (dev_bloat_x, dev_bloat_y) = match aa_mode {
            DashAAMode::None => (0.0, 0.0),
            DashAAMode::Coverage => (0.5, 0.5),
            DashAAMode::CoverageWithMsaa => (0.0, if is_round_cap { 0.5 } else { 0.0 }),
        };
        let bloat_x = dev_bloat_x / args.parallel_scale;
        let bloat_y = dev_bloat_y / args.perpendicular_scale;

        if intervals[1] <= 0.0 && use_aa {
            pts_rot[0].x -= if has_start_rect { start_adj } else { 0.0 };
            pts_rot[1].x += if has_end_rect { end_adj } else { 0.0 };
            start_rect =
                rect_outset(bounds_of_2_pts(pts_rot[0], pts_rot[1]), stroke_adj, half_src_stroke);
            has_start_rect = true;
            has_end_rect = false;
            line_done = true;

            let mut dev_pts = [Point::ZERO; 2];
            args.src_rot_inv.map_points(&mut dev_pts, &pts_rot);
            let mut line_length = point_distance(dev_pts[0], dev_pts[1]);
            if has_cap {
                line_length += 2.0 * half_dev_stroke;
            }
            intervals[0] = line_length;
        }

        total_rect_count = total_rect_count.checked_add(if !line_done { 1 } else { 0 })?;
        total_rect_count = total_rect_count.checked_add(if has_start_rect { 1 } else { 0 })?;
        total_rect_count = total_rect_count.checked_add(if has_end_rect { 1 } else { 0 })?;

        if is_round_cap && args.src_stroke_width != 0.0 {
            start_offset -= half_dev_stroke;
        }

        let mut line_length = 0.0_f32;
        if !line_done {
            let mut dev_pts = [Point::ZERO; 2];
            args.src_rot_inv.map_points(&mut dev_pts, &pts_rot);
            line_length = point_distance(dev_pts[0], dev_pts[1]);
            if has_cap {
                line_length += 2.0 * half_dev_stroke;
            }
            bounds_rect = rect_outset(
                Rect::from_ltrb(pts_rot[0].x, pts_rot[0].y, pts_rot[1].x, pts_rot[1].y),
                bloat_x + stroke_adj,
                bloat_y + half_src_stroke,
            );
        }

        if has_start_rect {
            start_rect = rect_outset(start_rect, bloat_x, bloat_y);
        }
        if has_end_rect {
            end_rect = rect_outset(end_rect, bloat_x, bloat_y);
        }

        *draw_slot = DashDrawInternal {
            intervals,
            start_offset,
            stroke_width,
            line_length,
            dev_bloat_x,
            perpendicular_scale: args.perpendicular_scale,
            line_done,
            has_start_rect,
            has_end_rect,
            bounds_rect,
            start_rect,
            end_rect,
        };
    }

    if total_rect_count == 0 {
        return Some(0);
    }

    let stride = if !full_dash {
        8
    } else if is_round_cap {
        28
    } else {
        36
    };
    let total_bytes = (total_rect_count as usize).checked_mul(4 * stride)?;
    let dst = alloc_dst(total_rect_count, total_bytes)?;
    let mut out = SliceVertexWriter::new(dst);

    for (idx, draw) in draws.iter().enumerate() {
        let geom = get_line(idx);
        if !draw.line_done {
            if full_dash {
                setup_dashed_rect(
                    draw.bounds_rect,
                    &mut out,
                    &geom.src_rot_inv,
                    draw.start_offset,
                    draw.dev_bloat_x,
                    draw.line_length,
                    draw.intervals[0],
                    draw.intervals[1],
                    draw.stroke_width,
                    draw.perpendicular_scale,
                    is_round_cap,
                );
            } else {
                write_gr_quad_pos_only(
                    &mut out,
                    &Quad::make_from_rect(&draw.bounds_rect, &geom.src_rot_inv),
                );
            }
        }
        if draw.has_start_rect {
            if full_dash {
                setup_dashed_rect(
                    draw.start_rect,
                    &mut out,
                    &geom.src_rot_inv,
                    draw.start_offset,
                    draw.dev_bloat_x,
                    draw.intervals[0],
                    draw.intervals[0],
                    draw.intervals[1],
                    draw.stroke_width,
                    draw.perpendicular_scale,
                    is_round_cap,
                );
            } else {
                write_gr_quad_pos_only(
                    &mut out,
                    &Quad::make_from_rect(&draw.start_rect, &geom.src_rot_inv),
                );
            }
        }
        if draw.has_end_rect {
            if full_dash {
                setup_dashed_rect(
                    draw.end_rect,
                    &mut out,
                    &geom.src_rot_inv,
                    draw.start_offset,
                    draw.dev_bloat_x,
                    draw.intervals[0],
                    draw.intervals[0],
                    draw.intervals[1],
                    draw.stroke_width,
                    draw.perpendicular_scale,
                    is_round_cap,
                );
            } else {
                write_gr_quad_pos_only(
                    &mut out,
                    &Quad::make_from_rect(&draw.end_rect, &geom.src_rot_inv),
                );
            }
        }
    }

    Some(total_rect_count)
}

/// Complete two-pass dash geometry generator matching `DashOpImpl::onPrepareDraws`.
/// Note: `lines[i].src_rot_inv` MUST already have `view_matrix` post-concatenated (as done in `DashOpImpl` ctor).
/// Returns `Some((total_rect_count, vertex_bytes))` or `None` on overflow.
pub fn dash_prepare_vertices(
    lines: &[DashLineData],
    cap: i32,
    aa_mode: DashAAMode,
    full_dash: bool,
) -> Option<(i32, Vec<u8>)> {
    let mut buf = Vec::new();
    let rc = dash_prepare_vertices_direct(
        lines.len(),
        |i| lines[i],
        cap,
        aa_mode,
        full_dash,
        |_rc, byte_size| {
            buf.resize(byte_size, 0);
            Some(buf.as_mut_slice())
        },
    )?;
    Some((rc, buf))
}

/// Computes the 32-bit GP key for `DashingCircleEffect` and `DashingLineEffect`.
#[inline]
pub fn dash_effect_key(uses_local_coords: bool, aa_mode: DashAAMode, matrix_key: u32) -> u32 {
    let mut key = 0u32;
    if uses_local_coords {
        key |= 0x1;
    }
    key |= (aa_mode as u32) << 1;
    key |= matrix_key << 3;
    key
}

/// Emits `DashingCircleEffect::Impl::onEmitCode` fragment shader body.
pub fn dashing_circle_emit_fs(
    aa_mode: DashAAMode,
    dash_params_fs_in: &str,
    circle_params_fs_in: &str,
    output_coverage: &str,
) -> String {
    let mut f = format!(
        "half xShifted = half({dp}.x - floor({dp}.x / {dp}.z) * {dp}.z);\
         half2 fragPosShifted = half2(xShifted, half({dp}.y));\
         half2 center = half2({cp}.y, 0.0);\
         half dist = length(center - fragPosShifted);",
        dp = dash_params_fs_in,
        cp = circle_params_fs_in
    );
    if aa_mode != DashAAMode::None {
        f.push_str(&format!(
            "half diff = dist - {circle_params_fs_in}.x;\
             diff = 1.0 - diff;\
             half alpha = saturate(diff);"
        ));
    } else {
        f.push_str(&format!(
            "half alpha = 1.0;\
             alpha *=  dist < {circle_params_fs_in}.x + 0.5 ? 1.0 : 0.0;"
        ));
    }
    f.push_str(&format!("half4 {output_coverage} = half4(alpha);"));
    f
}

/// Emits `DashingLineEffect::Impl::onEmitCode` fragment shader body.
pub fn dashing_line_emit_fs(
    aa_mode: DashAAMode,
    dash_params_fs_in: &str,
    rect_params_fs_in: &str,
    output_coverage: &str,
) -> String {
    let mut f = format!(
        "half xShifted = half({dp}.x - floor({dp}.x / {dp}.z) * {dp}.z);\
         half2 fragPosShifted = half2(xShifted, half({dp}.y));",
        dp = dash_params_fs_in
    );
    match aa_mode {
        DashAAMode::Coverage => {
            f.push_str(&format!(
                "half xSub, ySub;\
                 xSub = half(min(fragPosShifted.x - {rp}.x, 0.0));\
                 xSub += half(min({rp}.z - fragPosShifted.x, 0.0));\
                 ySub = half(min(fragPosShifted.y - {rp}.y, 0.0));\
                 ySub += half(min({rp}.w - fragPosShifted.y, 0.0));\
                 half alpha = (1.0 + max(xSub, -1.0)) * (1.0 + max(ySub, -1.0));",
                rp = rect_params_fs_in
            ));
        }
        DashAAMode::CoverageWithMsaa => {
            f.push_str(&format!(
                "half xSub;\
                 xSub = half(min(fragPosShifted.x - {rp}.x, 0.0));\
                 xSub += half(min({rp}.z - fragPosShifted.x, 0.0));\
                 half alpha = (1.0 + max(xSub, -1.0));",
                rp = rect_params_fs_in
            ));
        }
        DashAAMode::None => {
            f.push_str(&format!(
                "half alpha = 1.0;\
                 alpha *= (fragPosShifted.x - {rp}.x) > -0.5 ? 1.0 : 0.0;\
                 alpha *= ({rp}.z - fragPosShifted.x) >= -0.5 ? 1.0 : 0.0;",
                rp = rect_params_fs_in
            ));
        }
    }
    f.push_str(&format!("half4 {output_coverage} = half4(alpha);"));
    f
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_draw_atlas_packing() {
        let xforms = [RSXform::new(1.0, 0.0, 10.0, 20.0)];
        let rects = [Rect::from_ltrb(0.0, 0.0, 32.0, 16.0)];
        let colors = [0x80FF0000u32]; // 50% red in ARGB
        let (verts, bounds) =
            draw_atlas_build_vertices(PMColor4f::WHITE, &xforms, &rects, Some(&colors)).unwrap();
        assert_eq!(verts.len(), 4 * 20);
        assert_eq!(bounds, Rect::from_ltrb(10.0, 20.0, 42.0, 36.0));

        // Direct-slice raw packing matches byte-for-byte
        let mut raw_buf = [0u8; 4 * 20];
        let mut sw = SliceVertexWriter::new(&mut raw_buf);
        let bounds2 = draw_atlas_write_vertices_raw(
            &mut sw,
            PMColor4f::WHITE,
            1,
            &[1.0, 0.0, 10.0, 20.0],
            &[0.0, 0.0, 32.0, 16.0],
            Some(&colors),
        )
        .unwrap();
        assert_eq!(bounds2, bounds);
        assert_eq!(sw.as_slice(), verts.as_slice());
    }

    #[test]
    fn test_mesh_vertices_spec_sksl() {
        let (vs, fs, stride) = mesh_make_vertices_sksl(true, true);
        assert_eq!(stride, 20);
        assert!(vs.contains("v.color = a.color;"));
        assert!(vs.contains("v.tex = a.tex;"));
        assert!(fs.contains("v.color.bgr*v.color.a"));
        assert!(fs.contains("return v.tex;"));
    }

    #[test]
    fn test_dash_line_full_pipeline() {
        let pts = [Point::new(0.0, 5.0), Point::new(50.0, 5.0)];
        assert!(can_draw_dash_line(pts, true, 2, [6.0, 4.0], CAP_BUTT, 2.0, &Matrix::identity()));
        let (mut ld, full_dash) = dash_make_line_data(
            &Matrix::identity(),
            pts,
            DashAAMode::Coverage,
            [6.0, 4.0],
            2.0,
            CAP_BUTT,
            2.0,
        )
        .unwrap();
        assert!(full_dash);
        ld.src_rot_inv.post_concat(&ld.view_matrix);
        let (rect_cnt, bytes) =
            dash_prepare_vertices(&[ld], CAP_BUTT, DashAAMode::Coverage, full_dash).unwrap();
        // Phase=2 < 6 -> start partial dash + main line + possibly end partial dash
        assert!(rect_cnt >= 2);
        assert_eq!(bytes.len(), (rect_cnt as usize) * 4 * 36);
    }

    #[test]
    fn test_dash_shader_codegen() {
        let c = dashing_circle_emit_fs(DashAAMode::Coverage, "vDash", "vCirc", "outCov");
        assert!(c.contains("half alpha = saturate(diff);"));
        let l = dashing_line_emit_fs(DashAAMode::CoverageWithMsaa, "vDash", "vRect", "outCov");
        assert!(l.contains("half alpha = (1.0 + max(xSub, -1.0));"));
    }
}
