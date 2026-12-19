//! Safe Rust port of:
//! - `src/gpu/ganesh/ops/FillRectOp.cpp`
//! - `src/gpu/ganesh/ops/FillRRectOp.cpp`
//! - `src/gpu/ganesh/ops/StrokeRectOp.cpp`
//! - `src/gpu/ganesh/ops/RegionOp.cpp`
//! - `src/gpu/ganesh/ops/LatticeOp.cpp`

use crate::quad_aa::{calc_index_buffer_option, min_color_type, quad_limit, ColorType};
use crate::{
    matrix_map_point, matrix_map_rect, matrix_map_vector, matrix_scale_x, matrix_scale_y,
    matrix_skew_x, matrix_skew_y, matrix_trans_x, matrix_trans_y, rect_inset, rect_outset,
    scalar_nearly_equal, tri_fan_corners, tri_strip_corners, PMColor4f, VertexSink,
    SCALAR_NEARLY_ZERO, SCALAR_ROOT2_OVER_2, SCALAR_SQRT2,
};
use skia_rs_ganesh_geom::quad::AAType;
use skia_rs_geometry::{IRect, Matrix, Point, RRect, Rect};

// ============================================================================
// FillRectOp
// ============================================================================

/// Matches `FillRectOpImpl::finalize` color type calculation.
pub fn fill_rect_finalize_color_type(
    constant_override: Option<PMColor4f>,
    quad_colors: &[PMColor4f],
    has_color_fp: bool,
) -> ColorType {
    let mut color_type = if let Some(c) = constant_override {
        min_color_type(c)
    } else {
        let mut ct = ColorType::None;
        for &c in quad_colors {
            let m = min_color_type(c);
            if m > ct {
                ct = m;
            }
        }
        ct
    };
    if color_type == ColorType::None && !has_color_fp {
        color_type = ColorType::Byte;
    }
    color_type
}

/// Matches `FillRectOpImpl::canAddQuads`.
/// Returns `(can_add, new_aa_type)`.
pub fn fill_rect_can_add_quads(
    current_quad_count: i32,
    current_aa: AAType,
    num_quads: i32,
    quad_aa: AAType,
) -> (bool, AAType) {
    let quad_count = current_quad_count.saturating_add(num_quads);
    if quad_aa != current_aa && quad_aa != AAType::None {
        let opt = calc_index_buffer_option(quad_aa, quad_count);
        if quad_count > quad_limit(opt) {
            return (false, current_aa);
        }
        (true, quad_aa)
    } else {
        let opt = calc_index_buffer_option(current_aa, quad_count);
        if quad_count > quad_limit(opt) {
            return (false, current_aa);
        }
        (true, current_aa)
    }
}

// ============================================================================
// FillRRectOp
// ============================================================================

/// Matches `FillRRectOpImpl::ProcessorFlags`.
pub const FILL_RRECT_FLAG_NONE: u32 = 0;
pub const FILL_RRECT_FLAG_USE_HW_DERIVATIVES: u32 = 1 << 0;
pub const FILL_RRECT_FLAG_HAS_LOCAL_COORDS: u32 = 1 << 1;
pub const FILL_RRECT_FLAG_WIDE_COLOR: u32 = 1 << 2;
pub const FILL_RRECT_FLAG_MSAA_ENABLED: u32 = 1 << 3;
pub const FILL_RRECT_FLAG_FAKE_NON_AA: u32 = 1 << 4;
pub const FILL_RRECT_NUM_PROCESSOR_FLAGS: i32 = 5;

/// Matches `skews_are_relevant(const SkMatrix& m)` in `FillRRectOp.cpp`.
pub fn fill_rrect_skews_are_relevant(m: &Matrix) -> bool {
    let skew_x = matrix_skew_x(m);
    let skew_y = matrix_skew_y(m);
    if skew_x == 0.0 && skew_y == 0.0 {
        return false;
    }
    let abs_scale_x = matrix_scale_x(m).abs();
    let abs_skew_x = skew_x.abs();
    let abs_scale_y = matrix_scale_y(m).abs();
    let abs_skew_y = skew_y.abs();
    let norm = (abs_scale_x + abs_skew_y).max(abs_skew_x + abs_scale_y);
    abs_skew_x > SCALAR_NEARLY_ZERO * norm || abs_skew_y > SCALAR_NEARLY_ZERO * norm
}

#[inline]
fn corner_can_use_hw_derivatives(dev_scale: [f32; 2], corner_radii: [f32; 2]) -> bool {
    let mut r0 = dev_scale[0] * corner_radii[0];
    let mut r1 = dev_scale[1] * corner_radii[1];
    if r1 < r0 {
        core::mem::swap(&mut r0, &mut r1);
    }
    let min_dev_radius = r0.max(1.0);
    min_dev_radius * min_dev_radius * 5.0 > r1
}

/// Matches `can_use_hw_derivatives_with_coverage(shaderCaps, viewMatrix, rrect)`.
pub fn fill_rrect_can_use_hw_derivatives(
    shader_derivative_support: bool,
    view_matrix: &Matrix,
    rrect: &RRect,
) -> bool {
    if !shader_derivative_support {
        return false;
    }
    let sx = matrix_scale_x(view_matrix);
    let kx = matrix_skew_x(view_matrix);
    let ky = matrix_skew_y(view_matrix);
    let sy = matrix_scale_y(view_matrix);
    let dev_scale = [(sx * sx + ky * ky).sqrt(), (kx * kx + sy * sy).sqrt()];
    match rrect.rtype {
        skia_rs_geometry::rrect::TYPE_EMPTY | skia_rs_geometry::rrect::TYPE_RECT => true,
        skia_rs_geometry::rrect::TYPE_OVAL | skia_rs_geometry::rrect::TYPE_SIMPLE => {
            let r = rrect.radii[0];
            corner_can_use_hw_derivatives(dev_scale, [r.x, r.y])
        }
        skia_rs_geometry::rrect::TYPE_NINE_PATCH => {
            let r0 = rrect.radii[0];
            let r1 = rrect.radii[2];
            let min_rx = r0.x.min(r1.x);
            let min_ry = r0.y.min(r1.y);
            let max_rx = r0.x.max(r1.x);
            let max_ry = r0.y.max(r1.y);
            corner_can_use_hw_derivatives(dev_scale, [min_rx, max_ry])
                && corner_can_use_hw_derivatives(dev_scale, [max_rx, min_ry])
        }
        _ => {
            for i in 0..4 {
                let r = rrect.radii[i];
                if !corner_can_use_hw_derivatives(dev_scale, [r.x, r.y]) {
                    return false;
                }
            }
            true
        }
    }
}

/// Interpolates local rect after intersecting `orig_rect` to `isect_rect`, matching
/// `FillRRectOpImpl::clipToShape`.
pub fn fill_rrect_update_local_rect(orig_rect: Rect, local_rect: Rect, isect_rect: Rect) -> Rect {
    let rect = [orig_rect.left, orig_rect.top, orig_rect.right, orig_rect.bottom];
    let local = [local_rect.left, local_rect.top, local_rect.right, local_rect.bottom];
    let isect = [isect_rect.left, isect_rect.top, isect_rect.right, isect_rect.bottom];
    let rect_shuf = [rect[2], rect[3], rect[0], rect[1]];
    let local_shuf = [local[2], local[3], local[0], local[1]];
    let mut out = [0.0_f32; 4];
    for i in 0..4 {
        let ratio = (local[i] - local_shuf[i]) / (rect[i] - rect_shuf[i]);
        out[i] = (isect[i] - rect[i]) * ratio + local[i];
    }
    Rect::from_ltrb(out[0], out[1], out[2], out[3])
}

/// Static vertex layout for `FillRRectOp::Processor` (`CoverageVertex`, 12 floats = 48 bytes).
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct FillRRectCoverageVertex {
    pub radii_selector: [f32; 4],
    pub corner: [f32; 2],
    pub radius_outset: [f32; 2],
    pub aa_bloat_direction: [f32; 2],
    pub coverage: f32,
    pub is_linear_coverage: f32,
}

const OCTO_OFFSET: f32 = 1.0 / (1.0 + SCALAR_ROOT2_OVER_2);

/// Exact 40-vertex static vertex buffer from `FillRRectOp.cpp`.
pub const FILL_RRECT_VERTEX_DATA: [FillRRectCoverageVertex; 40] = {
    const fn v(
        rs: [f32; 4],
        c: [f32; 2],
        ro: [f32; 2],
        bd: [f32; 2],
        cov: f32,
        lin: f32,
    ) -> FillRRectCoverageVertex {
        FillRRectCoverageVertex {
            radii_selector: rs,
            corner: c,
            radius_outset: ro,
            aa_bloat_direction: bd,
            coverage: cov,
            is_linear_coverage: lin,
        }
    }
    let o = OCTO_OFFSET;
    [
        // Left inset edge
        v([0., 0., 0., 1.], [-1., 1.], [0., -1.], [1., 0.], 1., 1.),
        v([1., 0., 0., 0.], [-1., -1.], [0., 1.], [1., 0.], 1., 1.),
        // Top inset edge
        v([1., 0., 0., 0.], [-1., -1.], [1., 0.], [0., 1.], 1., 1.),
        v([0., 1., 0., 0.], [1., -1.], [-1., 0.], [0., 1.], 1., 1.),
        // Right inset edge
        v([0., 1., 0., 0.], [1., -1.], [0., 1.], [-1., 0.], 1., 1.),
        v([0., 0., 1., 0.], [1., 1.], [0., -1.], [-1., 0.], 1., 1.),
        // Bottom inset edge
        v([0., 0., 1., 0.], [1., 1.], [-1., 0.], [0., -1.], 1., 1.),
        v([0., 0., 0., 1.], [-1., 1.], [1., 0.], [0., -1.], 1., 1.),
        // Left outset edge
        v([0., 0., 0., 1.], [-1., 1.], [0., -1.], [-1., 0.], 0., 1.),
        v([1., 0., 0., 0.], [-1., -1.], [0., 1.], [-1., 0.], 0., 1.),
        // Top outset edge
        v([1., 0., 0., 0.], [-1., -1.], [1., 0.], [0., -1.], 0., 1.),
        v([0., 1., 0., 0.], [1., -1.], [-1., 0.], [0., -1.], 0., 1.),
        // Right outset edge
        v([0., 1., 0., 0.], [1., -1.], [0., 1.], [1., 0.], 0., 1.),
        v([0., 0., 1., 0.], [1., 1.], [0., -1.], [1., 0.], 0., 1.),
        // Bottom outset edge
        v([0., 0., 1., 0.], [1., 1.], [-1., 0.], [0., 1.], 0., 1.),
        v([0., 0., 0., 1.], [-1., 1.], [1., 0.], [0., 1.], 0., 1.),
        // Top-left corner
        v([1., 0., 0., 0.], [-1., -1.], [0., 1.], [-1., 0.], 0., 0.),
        v([1., 0., 0., 0.], [-1., -1.], [0., 1.], [1., 0.], 1., 0.),
        v([1., 0., 0., 0.], [-1., -1.], [1., 0.], [0., 1.], 1., 0.),
        v([1., 0., 0., 0.], [-1., -1.], [1., 0.], [0., -1.], 0., 0.),
        v([1., 0., 0., 0.], [-1., -1.], [o, 0.], [-1., -1.], 0., 0.),
        v([1., 0., 0., 0.], [-1., -1.], [0., o], [-1., -1.], 0., 0.),
        // Top-right corner
        v([0., 1., 0., 0.], [1., -1.], [-1., 0.], [0., -1.], 0., 0.),
        v([0., 1., 0., 0.], [1., -1.], [-1., 0.], [0., 1.], 1., 0.),
        v([0., 1., 0., 0.], [1., -1.], [0., 1.], [-1., 0.], 1., 0.),
        v([0., 1., 0., 0.], [1., -1.], [0., 1.], [1., 0.], 0., 0.),
        v([0., 1., 0., 0.], [1., -1.], [0., o], [1., -1.], 0., 0.),
        v([0., 1., 0., 0.], [1., -1.], [-o, 0.], [1., -1.], 0., 0.),
        // Bottom-right corner
        v([0., 0., 1., 0.], [1., 1.], [0., -1.], [1., 0.], 0., 0.),
        v([0., 0., 1., 0.], [1., 1.], [0., -1.], [-1., 0.], 1., 0.),
        v([0., 0., 1., 0.], [1., 1.], [-1., 0.], [0., -1.], 1., 0.),
        v([0., 0., 1., 0.], [1., 1.], [-1., 0.], [0., 1.], 0., 0.),
        v([0., 0., 1., 0.], [1., 1.], [-o, 0.], [1., 1.], 0., 0.),
        v([0., 0., 1., 0.], [1., 1.], [0., -o], [1., 1.], 0., 0.),
        // Bottom-left corner
        v([0., 0., 0., 1.], [-1., 1.], [1., 0.], [0., 1.], 0., 0.),
        v([0., 0., 0., 1.], [-1., 1.], [1., 0.], [0., -1.], 1., 0.),
        v([0., 0., 0., 1.], [-1., 1.], [0., -1.], [1., 0.], 1., 0.),
        v([0., 0., 0., 1.], [-1., 1.], [0., -1.], [-1., 0.], 0., 0.),
        v([0., 0., 0., 1.], [-1., 1.], [0., -o], [-1., 1.], 0., 0.),
        v([0., 0., 0., 1.], [-1., 1.], [o, 0.], [-1., 1.], 0., 0.),
    ]
};

/// Exact 90-index static index buffer from `FillRRectOp.cpp`.
pub const FILL_RRECT_INDEX_DATA: [u16; 90] = [
    // Inset octagon (solid coverage)
    0, 1, 7, 1, 2, 7, 7, 2, 6, 2, 3, 6, 6, 3, 5, 3, 4, 5,
    // AA borders (linear coverage)
    0, 1, 8, 1, 9, 8, 2, 3, 10, 3, 11, 10, 4, 5, 12, 5, 13, 12, 6, 7, 14, 7, 15, 14,
    // Top-left arc
    16, 17, 21, 17, 21, 18, 21, 18, 20, 18, 20, 19,
    // Top-right arc
    22, 23, 27, 23, 27, 24, 27, 24, 26, 24, 26, 25,
    // Bottom-right arc
    28, 29, 33, 29, 33, 30, 33, 30, 32, 30, 32, 31,
    // Bottom-left arc
    34, 35, 39, 35, 39, 36, 39, 36, 38, 36, 38, 37,
];

/// Writes a single instance of `FillRRectOpImpl` into `out`.
pub fn fill_rrect_write_instance<W: VertexSink>(
    out: &mut W,
    view_matrix: &Matrix,
    rrect: &RRect,
    local_is_matrix: bool,
    local_rect: Rect,
    local_matrix: &Matrix,
    color: PMColor4f,
    processor_flags: u32,
) {
    let l = rrect.rect.left;
    let t = rrect.rect.top;
    let r = rrect.rect.right;
    let b = rrect.rect.bottom;

    let mut m = Matrix::scale_translate((r - l) / 2.0, (b - t) / 2.0, (l + r) / 2.0, (t + b) / 2.0);
    m.post_concat(view_matrix);

    let inv_w = 2.0 / (r - l);
    let inv_h = 2.0 / (b - t);
    let radii_x = [
        rrect.radii[0].x * inv_w,
        rrect.radii[1].x * inv_w,
        rrect.radii[2].x * inv_w,
        rrect.radii[3].x * inv_w,
    ];
    let radii_y = [
        rrect.radii[0].y * inv_h,
        rrect.radii[1].y * inv_h,
        rrect.radii[2].y * inv_h,
        rrect.radii[3].y * inv_h,
    ];

    out.write_f32x4(radii_x);
    out.write_f32x4(radii_y);
    out.write_f32(matrix_scale_x(&m));
    out.write_f32(matrix_skew_x(&m));
    out.write_f32(matrix_skew_y(&m));
    out.write_f32(matrix_scale_y(&m));
    out.write_f32(matrix_trans_x(&m));
    out.write_f32(matrix_trans_y(&m));

    if (processor_flags & FILL_RRECT_FLAG_HAS_LOCAL_COORDS) != 0 {
        if !local_is_matrix {
            out.write_f32(0.0);
            out.write_f32(0.0);
            out.write_rect(local_rect);
        } else {
            let u = matrix_map_vector(local_matrix, Point::new(r - l, 0.0));
            let v = matrix_map_vector(local_matrix, Point::new(0.0, b - t));
            let l0 = matrix_map_point(local_matrix, Point::new(l, t));
            out.write_f32(v.x);
            out.write_f32(u.y);
            out.write_point(l0);
            out.write_f32(l0.x + u.x);
            out.write_f32(l0.y + v.y);
        }
    }

    out.write_color(color, (processor_flags & FILL_RRECT_FLAG_WIDE_COLOR) != 0);
}

/// Emits the complete vertex shader body for `FillRRectOpImpl::Processor::Impl::onEmitCode`.
pub fn fill_rrect_emit_vs(flags: u32, arc_coord_vs_out: &str) -> String {
    let use_hw_derivatives = (flags & FILL_RRECT_FLAG_USE_HW_DERIVATIVES) != 0;
    let has_local_coords = (flags & FILL_RRECT_FLAG_HAS_LOCAL_COORDS) != 0;
    let msaa_enabled = (flags & FILL_RRECT_FLAG_MSAA_ENABLED) != 0;
    let fake_non_aa = (flags & FILL_RRECT_FLAG_FAKE_NON_AA) != 0;

    let bloat_mult = if msaa_enabled {
        2
    } else if !fake_non_aa {
        1
    } else {
        0
    };

    let mut v = String::with_capacity(2048);
    v.push_str(&format!("float aa_bloat_multiplier = {bloat_mult};"));
    v.push_str(
        "float2 corner = corner_and_radius_outsets.xy;\
         float2 radius_outset = corner_and_radius_outsets.zw;\
         float2 aa_bloat_direction = aa_bloat_and_coverage.xy;\
         float is_linear_coverage = aa_bloat_and_coverage.w;\
         float2 pixellength = inversesqrt(float2(dot(skew.xz, skew.xz), dot(skew.yw, skew.yw)));\
         float4 normalized_axis_dirs = skew * pixellength.xyxy;\
         float2 axiswidths = (abs(normalized_axis_dirs.xy) + abs(normalized_axis_dirs.zw));\
         float2 aa_bloatradius = axiswidths * pixellength * .5;\
         float4 radii_and_neighbors = radii_selector* float4x4(radii_x, radii_y, radii_x.yxwz, radii_y.wzyx);\
         float2 radii = radii_and_neighbors.xy;\
         float2 neighbor_radii = radii_and_neighbors.zw;\
         float coverage_multiplier = 1;\
         if (any(greaterThan(aa_bloatradius, float2(1)))) {\
         corner = max(abs(corner), aa_bloatradius) * sign(corner);\
         coverage_multiplier = 1 / (max(aa_bloatradius.x, 1) * max(aa_bloatradius.y, 1));\
         radii = float2(0);\
         }\
         float coverage = aa_bloat_and_coverage.z;",
    );
    if msaa_enabled {
        v.push_str("coverage = (coverage - .5) * aa_bloat_multiplier + .5;");
    }
    v.push_str(
        "if (any(lessThan(radii, aa_bloatradius * 1.5))) {\
         radii = float2(0);\
         aa_bloat_direction = sign(corner);\
         if (coverage > .5) {\
         aa_bloat_direction = -aa_bloat_direction;\
         }\
         is_linear_coverage = 1;\
         } else {\
         radii = clamp(radii, pixellength * 1.5, 2 - pixellength * 1.5);\
         neighbor_radii = clamp(neighbor_radii, pixellength * 1.5, 2 - pixellength * 1.5);\
         float2 spacing = 2 - radii - neighbor_radii;\
         float2 extra_pad = max(pixellength * .0625 - spacing, float2(0));\
         radii -= extra_pad * .5;\
         }\
         float2 aa_outset = aa_bloat_direction * aa_bloatradius * aa_bloat_multiplier;\
         float2 vertexpos = corner + radius_outset * radii + aa_outset;\
         if (coverage > .5) {\
         if (aa_bloat_direction.x != 0 && vertexpos.x * corner.x < 0) {\
         float backset = abs(vertexpos.x);\
         vertexpos.x = 0;\
         vertexpos.y += backset * sign(corner.y) * pixellength.y/pixellength.x;\
         coverage = (coverage - .5) * abs(corner.x) / (abs(corner.x) + backset) + .5;\
         }\
         if (aa_bloat_direction.y != 0 && vertexpos.y * corner.y < 0) {\
         float backset = abs(vertexpos.y);\
         vertexpos.y = 0;\
         vertexpos.x += backset * sign(corner.x) * pixellength.x/pixellength.y;\
         coverage = (coverage - .5) * abs(corner.y) / (abs(corner.y) + backset) + .5;\
         }\
         }\
         float2x2 skewmatrix = float2x2(skew.xy, skew.zw);\
         float2 devcoord = vertexpos * skewmatrix + translate_and_localrotate.xy;",
    );
    if has_local_coords {
        v.push_str(
            "float2 T = vertexpos * .5 + .5;\
             float2 localcoord = localrect.xy * (1 - T) + localrect.zw * T + translate_and_localrotate.zw * T.yx;",
        );
    }
    v.push_str(&format!(
        "if (0 != is_linear_coverage) {{\
         {arc_coord_vs_out}.xy = float2(0, coverage * coverage_multiplier);\
         }} else {{\
         float2 arccoord = 1 - abs(radius_outset) + aa_outset/radii * corner;\
         {arc_coord_vs_out}.xy = float2(arccoord.x+1, arccoord.y);"
    ));
    if !use_hw_derivatives {
        v.push_str(&format!(
            "float2x2 derivatives = inverse(skewmatrix);\
             {arc_coord_vs_out}.zw = derivatives * (arccoord/radii * 2);"
        ));
    }
    v.push_str("}");
    v
}

/// Emits the complete fragment shader body for `FillRRectOpImpl::Processor::Impl::onEmitCode`.
pub fn fill_rrect_emit_fs(flags: u32, arc_coord_fs_in: &str, output_coverage: &str) -> String {
    let use_hw_derivatives = (flags & FILL_RRECT_FLAG_USE_HW_DERIVATIVES) != 0;
    let msaa_enabled = (flags & FILL_RRECT_FLAG_MSAA_ENABLED) != 0;
    let fake_non_aa = (flags & FILL_RRECT_FLAG_FAKE_NON_AA) != 0;

    let mut f = String::with_capacity(512);
    f.push_str(&format!(
        "float x_plus_1={arc_coord_fs_in}.x, y={arc_coord_fs_in}.y;\
         half coverage;\
         if (0 == x_plus_1) {{\
         coverage = half(y);\
         }} else {{\
         float fn = x_plus_1 * (x_plus_1 - 2);\
         fn = fma(y,y, fn);"
    ));
    if use_hw_derivatives {
        f.push_str("float fnwidth = fwidth(fn);");
    } else {
        f.push_str(&format!(
            "float gx={arc_coord_fs_in}.z, gy={arc_coord_fs_in}.w;\
             float fnwidth = abs(gx) + abs(gy);"
        ));
    }
    f.push_str("coverage = .5 - half(fn/fnwidth);");
    if msaa_enabled {
        f.push_str("}");
    }
    f.push_str("coverage = clamp(coverage, 0, 1);");
    if !msaa_enabled {
        f.push_str("}");
    }
    if fake_non_aa {
        f.push_str("coverage = (coverage >= .5) ? 1 : 0;");
    }
    f.push_str(&format!("half4 {output_coverage} = half4(coverage);"));
    f
}

// ============================================================================
// StrokeRectOp
// ============================================================================

/// Matches `SkPaint::Join` values.
pub const JOIN_MITER: i32 = 0;
pub const JOIN_ROUND: i32 = 1;
pub const JOIN_BEVEL: i32 = 2;

/// Matches `allowed_stroke` in `StrokeRectOp.cpp`.
/// Returns `Some(is_miter)` if allowed, `None` otherwise.
pub fn stroke_rect_allowed_stroke(
    avoid_line_draws: bool,
    is_hairline: bool,
    stroke_width: f32,
    join: i32,
    miter: f32,
    aa: bool,
) -> Option<bool> {
    if avoid_line_draws && is_hairline {
        return None;
    }
    if stroke_width == 0.0 {
        return Some(true);
    }
    if join == JOIN_BEVEL {
        return if aa { Some(false) } else { None };
    }
    if join == JOIN_MITER {
        let is_miter = miter >= SCALAR_SQRT2;
        return if aa || is_miter { Some(is_miter) } else { None };
    }
    None
}

/// Matches `init_nonaa_stroke_rect_strip` in `StrokeRectOp.cpp`.
pub fn init_nonaa_stroke_rect_strip(rect: Rect, width: f32) -> [Point; 10] {
    let rad = width / 2.0;
    let mut verts = [
        Point::new(rect.left + rad, rect.top + rad),
        Point::new(rect.left - rad, rect.top - rad),
        Point::new(rect.right - rad, rect.top + rad),
        Point::new(rect.right + rad, rect.top - rad),
        Point::new(rect.right - rad, rect.bottom - rad),
        Point::new(rect.right + rad, rect.bottom + rad),
        Point::new(rect.left + rad, rect.bottom - rad),
        Point::new(rect.left - rad, rect.bottom + rad),
        Point::ZERO,
        Point::ZERO,
    ];
    verts[8] = verts[0];
    verts[9] = verts[1];

    if 2.0 * rad >= rect.width() {
        let cx = rect.center_x();
        verts[0].x = cx;
        verts[2].x = cx;
        verts[4].x = cx;
        verts[6].x = cx;
        verts[8].x = cx;
    }
    if 2.0 * rad >= rect.height() {
        let cy = rect.center_y();
        verts[0].y = cy;
        verts[2].y = cy;
        verts[4].y = cy;
        verts[6].y = cy;
        verts[8].y = cy;
    }
    verts
}

/// Matches hairline 5-vertex strip in `NonAAStrokeRectOp::onPrepareDraws`.
pub fn init_nonaa_hairline_rect_strip(rect: Rect) -> [Point; 5] {
    [
        Point::new(rect.left, rect.top),
        Point::new(rect.right, rect.top),
        Point::new(rect.right, rect.bottom),
        Point::new(rect.left, rect.bottom),
        Point::new(rect.left, rect.top),
    ]
}

/// Matches `stroke_dev_half_size_supported` in `StrokeRectOp.cpp`.
#[inline]
pub fn stroke_dev_half_size_supported(dev_half_stroke_size: Point) -> bool {
    scalar_nearly_equal(dev_half_stroke_size.x, dev_half_stroke_size.y)
        || dev_half_stroke_size.x.min(dev_half_stroke_size.y) >= 0.5
}

/// Output of `compute_aa_rects` in `StrokeRectOp.cpp`.
#[derive(Clone, Copy, Debug)]
pub struct AAStrokeRects {
    pub dev_outside: Rect,
    pub dev_outside_assist: Rect,
    pub dev_inside: Rect,
    pub dev_half_stroke_size: Point,
    pub is_degenerate: bool,
}

/// Matches `compute_aa_rects` in `StrokeRectOp.cpp`.
pub fn compute_aa_stroke_rects(
    max_render_target_size: i32,
    view_matrix: &Matrix,
    rect: Rect,
    stroke_width: f32,
    miter_stroke: bool,
) -> Option<AAStrokeRects> {
    let dev_stroke_size = if stroke_width > 0.0 {
        let v = matrix_map_vector(view_matrix, Point::new(stroke_width, stroke_width));
        Point::new(v.x.abs(), v.y.abs())
    } else {
        Point::new(1.0, 1.0)
    };

    let dx = dev_stroke_size.x;
    let dy = dev_stroke_size.y;
    let rx = dx / 2.0;
    let ry = dy / 2.0;
    let dev_half_stroke_size = Point::new(rx, ry);

    let mut dev_rect = matrix_map_rect(view_matrix, rect);
    let m = max_render_target_size as f32;
    let visibility_bounds = rect_outset(Rect::from_ltrb(0.0, 0.0, m, m), dx + 1.0, dy + 1.0);
    if !dev_rect.intersect(visibility_bounds) {
        return None;
    }

    let mut dev_outside = rect_outset(dev_rect, rx, ry);
    let mut dev_outside_assist = dev_rect;
    let mut dev_inside = rect_inset(dev_rect, rx, ry);

    let w = dev_rect.width() - dx;
    let h = dev_rect.height() - dy;
    let spare = w.min(h);
    let is_degenerate = spare <= 0.0;
    if is_degenerate {
        dev_inside.left = dev_rect.center_x();
        dev_inside.right = dev_rect.center_x();
        dev_inside.top = dev_rect.center_y();
        dev_inside.bottom = dev_rect.center_y();
    }

    if !miter_stroke {
        dev_outside = rect_inset(dev_outside, 0.0, ry);
        dev_outside_assist = rect_outset(dev_outside_assist, 0.0, ry);
    }

    Some(AAStrokeRects {
        dev_outside,
        dev_outside_assist,
        dev_inside,
        dev_half_stroke_size,
        is_degenerate,
    })
}

pub const MITER_INDEX_CNT: usize = 3 * 24;
pub const MITER_VERTEX_CNT: i32 = 16;
pub const NUM_MITER_RECTS_IN_INDEX_BUFFER: i32 = 256;

pub const BEVEL_INDEX_CNT: usize = 48 + 36 + 24;
pub const BEVEL_VERTEX_CNT: i32 = 24;
pub const NUM_BEVEL_RECTS_IN_INDEX_BUFFER: i32 = 256;

/// Matches `gMiterIndices` in `StrokeRectOp.cpp`.
pub const MITER_INDICES: [u16; MITER_INDEX_CNT] = [
    0, 1, 5, 5, 4, 0, 1, 2, 6, 6, 5, 1, 2, 3, 7, 7, 6, 2, 3, 0, 4, 4, 7, 3,
    4, 5, 9, 9, 8, 4, 5, 6, 10, 10, 9, 5, 6, 7, 11, 11, 10, 6, 7, 4, 8, 8, 11, 7,
    8, 9, 13, 13, 12, 8, 9, 10, 14, 14, 13, 9, 10, 11, 15, 15, 14, 10, 11, 8, 12, 12, 15, 11,
];

/// Matches `gBevelIndices` in `StrokeRectOp.cpp`.
pub const BEVEL_INDICES: [u16; BEVEL_INDEX_CNT] = [
    // Outer AA (shift 0)
    0, 1, 9, 9, 8, 0, 1, 5, 13, 13, 9, 1, 5, 6, 14, 14, 13, 5, 6, 2, 10, 10, 14, 6,
    2, 3, 11, 11, 10, 2, 3, 7, 15, 15, 11, 3, 7, 4, 12, 12, 15, 7, 4, 0, 8, 8, 12, 4,
    // Stroke (shift 8)
    8, 9, 17, 17, 16, 8, 9, 13, 17, 13, 14, 18, 18, 17, 13, 14, 10, 18,
    10, 11, 19, 19, 18, 10, 11, 15, 19, 15, 12, 16, 16, 19, 15, 12, 8, 16,
    // Inner AA (shift 16)
    16, 17, 21, 21, 20, 16, 17, 18, 22, 22, 21, 17, 18, 19, 23, 23, 22, 18, 19, 16, 20, 20, 23, 19,
];

/// Matches `AAStrokeRectOp::generateAAStrokeRectGeometry`.
pub fn generate_aa_stroke_rect_geometry<W: VertexSink>(
    out: &mut W,
    color: PMColor4f,
    wide_color: bool,
    dev_outside: Rect,
    dev_outside_assist: Rect,
    dev_inside: Rect,
    miter_stroke: bool,
    degenerate: bool,
    dev_half_stroke_size: Point,
    uses_msaa_surface: bool,
    tweak_alpha_for_coverage: bool,
) {
    let write_fan = |w: &mut W, r: Rect, c: PMColor4f, cov: f32| {
        for p in tri_fan_corners(r) {
            w.write_point(p);
            w.write_color(c, wide_color);
            if !tweak_alpha_for_coverage {
                w.write_f32(cov);
            }
        }
    };

    let mut inset = 0.5_f32.min(dev_half_stroke_size.x.min(dev_half_stroke_size.y));
    let mut inner_coverage = 1.0_f32;
    if inset < 0.5 {
        inner_coverage = 2.0 * inset / (inset + 0.5);
    }

    let mut outset = 1.0 - inset;
    let mut outer_coverage = 0.0_f32;

    let mut interior_outset = outset;
    let mut interior_coverage = outer_coverage;

    if uses_msaa_surface {
        let msaa_extra_bloat = SCALAR_SQRT2 - 0.5;
        outset += msaa_extra_bloat;
        outer_coverage -= msaa_extra_bloat;

        let inset_extra_bloat =
            (inset + msaa_extra_bloat).min(dev_half_stroke_size.x.min(dev_half_stroke_size.y))
                - inset;
        inset += inset_extra_bloat;
        inner_coverage += inset_extra_bloat;

        let interior_extra_bloat = (interior_outset + msaa_extra_bloat)
            .min(dev_inside.width().min(dev_inside.height()) / 2.0)
            - interior_outset;
        interior_outset += interior_extra_bloat;
        interior_coverage -= interior_extra_bloat;
    }

    let inner_color =
        if tweak_alpha_for_coverage { color.scale(inner_coverage) } else { color };
    let outer_color =
        if tweak_alpha_for_coverage { PMColor4f::TRANSPARENT } else { color };

    // Exterior outset
    write_fan(out, rect_inset(dev_outside, -outset, -outset), outer_color, outer_coverage);
    if !miter_stroke {
        write_fan(
            out,
            rect_inset(dev_outside_assist, -outset, -outset),
            outer_color,
            outer_coverage,
        );
    }

    // Exterior inset
    write_fan(out, rect_inset(dev_outside, inset, inset), inner_color, inner_coverage);
    if !miter_stroke {
        write_fan(
            out,
            rect_inset(dev_outside_assist, inset, inset),
            inner_color,
            inner_coverage,
        );
    }

    if !degenerate {
        // Interior inset
        write_fan(out, rect_inset(dev_inside, -inset, -inset), inner_color, inner_coverage);

        // Interior outset
        let mut interior_aa_boundary = rect_inset(dev_inside, interior_outset, interior_outset);
        let mut coverage_backset = 0.0_f32;
        if interior_aa_boundary.left > interior_aa_boundary.right {
            coverage_backset =
                (interior_aa_boundary.left - interior_aa_boundary.right) / (interior_outset * 2.0);
            let cx = interior_aa_boundary.center_x();
            interior_aa_boundary.left = cx;
            interior_aa_boundary.right = cx;
        }
        if interior_aa_boundary.top > interior_aa_boundary.bottom {
            coverage_backset = ((interior_aa_boundary.top - interior_aa_boundary.bottom)
                / (interior_outset * 2.0))
                .max(coverage_backset);
            let cy = interior_aa_boundary.center_y();
            interior_aa_boundary.top = cy;
            interior_aa_boundary.bottom = cy;
        }
        if coverage_backset > 0.0 {
            // Exact formula from StrokeRectOp.cpp line 968.
            interior_coverage +=
                interior_coverage * (1.0 - coverage_backset) + inner_coverage * coverage_backset;
        }
        let interior_color =
            if tweak_alpha_for_coverage { color.scale(interior_coverage) } else { color };
        write_fan(out, interior_aa_boundary, interior_color, interior_coverage);
    } else {
        write_fan(out, dev_inside, inner_color, inner_coverage);
        write_fan(out, dev_inside, inner_color, inner_coverage);
    }
}

/// Classification result for `StrokeRectOp::MakeNested`.
#[derive(Clone, Copy, Debug)]
pub enum NestedStrokeResult {
    Empty,
    FillOuter,
    StrokeNested {
        dev_outside: Rect,
        dev_inside: Rect,
        dev_half_stroke_size: Point,
    },
}

/// Matches `StrokeRectOp::MakeNested` geometry clipping & classification.
pub fn stroke_rect_classify_nested(
    max_render_target_size: i32,
    view_matrix: &Matrix,
    outer: Rect,
    inner: Rect,
) -> NestedStrokeResult {
    let mut dev_outside = matrix_map_rect(view_matrix, outer);
    let mut dev_inside = matrix_map_rect(view_matrix, inner);
    let dx = dev_outside.right - dev_inside.right;
    let dy = dev_outside.bottom - dev_inside.bottom;

    let m = max_render_target_size as f32;
    let visibility_bounds = rect_outset(Rect::from_ltrb(0.0, 0.0, m, m), 1.0, 1.0);

    if !dev_outside.intersect(rect_outset(visibility_bounds, dx, dy)) {
        return NestedStrokeResult::Empty;
    }

    if dev_inside.is_empty() || !dev_inside.intersect(visibility_bounds) {
        if dev_outside.is_empty() {
            return NestedStrokeResult::Empty;
        }
        return NestedStrokeResult::FillOuter;
    }

    NestedStrokeResult::StrokeNested {
        dev_outside,
        dev_inside,
        dev_half_stroke_size: Point::new(dx * 0.5, dy * 0.5),
    }
}

// ============================================================================
// RegionOp
// ============================================================================

/// Writes one `RegionOp` rectangle (4 vertices in TriStrip order: pos + color).
pub fn region_op_write_rect<W: VertexSink>(
    out: &mut W,
    rect: IRect,
    color: PMColor4f,
    wide_color: bool,
) {
    let r = Rect::from_ltrb(
        rect.left as f32,
        rect.top as f32,
        rect.right as f32,
        rect.bottom as f32,
    );
    for p in tri_strip_corners(r) {
        out.write_point(p);
        out.write_color(color, wide_color);
    }
}

// ============================================================================
// LatticeOp
// ============================================================================

/// Computes normalized texture coords and clamped texture domain for one lattice cell.
/// Matches `NonAALatticeOp::onPrepareDraws` in `LatticeOp.cpp`.
pub fn lattice_compute_tex_coords_and_domain(
    src_r: IRect,
    proxy_width: i32,
    proxy_height: i32,
    bottom_left_origin: bool,
) -> (Rect, Rect) {
    let iw = 1.0_f32 / (proxy_width as f32);
    let ih = 1.0_f32 / (proxy_height as f32);
    let mut coords = [
        src_r.left as f32,
        src_r.top as f32,
        src_r.right as f32,
        src_r.bottom as f32,
    ];
    let mut domain = [
        coords[0] + 0.5,
        coords[1] + 0.5,
        coords[2] - 0.5,
        coords[3] - 0.5,
    ];
    coords[0] *= iw;
    coords[1] *= ih;
    coords[2] *= iw;
    coords[3] *= ih;
    domain[0] *= iw;
    domain[1] *= ih;
    domain[2] *= iw;
    domain[3] *= ih;

    if bottom_left_origin {
        coords = [coords[0], 1.0 - coords[1], coords[2], 1.0 - coords[3]];
        let d_flipped = [domain[0], 1.0 - domain[1], domain[2], 1.0 - domain[3]];
        domain = [d_flipped[0], d_flipped[3], d_flipped[2], d_flipped[1]];
    }

    (
        Rect::from_ltrb(coords[0], coords[1], coords[2], coords[3]),
        Rect::from_ltrb(domain[0], domain[1], domain[2], domain[3]),
    )
}

/// Writes 4 vertices for a single lattice cell into `out`.
pub fn lattice_write_cell<W: VertexSink>(
    out: &mut W,
    src_r: IRect,
    dst_r: Rect,
    proxy_width: i32,
    proxy_height: i32,
    bottom_left_origin: bool,
    is_scale_translate: bool,
    view_matrix: &Matrix,
    color: PMColor4f,
    wide_color: bool,
) {
    let (tex_coords, tex_domain) =
        lattice_compute_tex_coords_and_domain(src_r, proxy_width, proxy_height, bottom_left_origin);
    let uv_corners = tri_strip_corners(tex_coords);

    if is_scale_translate {
        let pos_corners = tri_strip_corners(dst_r);
        for i in 0..4 {
            out.write_point(pos_corners[i]);
            out.write_point(uv_corners[i]);
            out.write_rect(tex_domain);
            out.write_color(color, wide_color);
        }
    } else {
        // mapRectToQuad order: LT, RT, RB, LB -> reorder to TriStrip: LT, LB, RT, RB
        let src_pts = [
            Point::new(dst_r.left, dst_r.top),
            Point::new(dst_r.right, dst_r.top),
            Point::new(dst_r.right, dst_r.bottom),
            Point::new(dst_r.left, dst_r.bottom),
        ];
        let mut mapped = [Point::ZERO; 4];
        view_matrix.map_points(&mut mapped, &src_pts);
        let order = [0usize, 3, 1, 2];
        for (i, &idx) in order.iter().enumerate() {
            out.write_point(mapped[idx]);
            out.write_point(uv_corners[i]);
            out.write_rect(tex_domain);
            out.write_color(color, wide_color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::VertexBufWriter;

    #[test]
    fn test_fill_rect_color_type_finalize() {
        // White with no color FP upgrades to Byte (crbug.com/942565)
        assert_eq!(
            fill_rect_finalize_color_type(Some(PMColor4f::WHITE), &[], false),
            ColorType::Byte
        );
        // White WITH color FP stays None
        assert_eq!(
            fill_rect_finalize_color_type(Some(PMColor4f::WHITE), &[], true),
            ColorType::None
        );
        // Wide color
        assert_eq!(
            fill_rect_finalize_color_type(
                None,
                &[PMColor4f::new(0.5, 0.5, 0.5, 1.0), PMColor4f::new(2.0, 0.0, 0.0, 1.0)],
                false
            ),
            ColorType::Float
        );
    }

    #[test]
    fn test_fill_rrect_skews_and_hw_derivatives() {
        let mut m = Matrix::identity();
        assert!(!fill_rrect_skews_are_relevant(&m));
        m.set_skew(0.5, 0.0);
        assert!(fill_rrect_skews_are_relevant(&m));

        let mut rr = RRect::make_empty();
        rr.set_rect_xy(Rect::from_ltrb(0.0, 0.0, 100.0, 100.0), 10.0, 10.0);
        assert!(fill_rrect_can_use_hw_derivatives(true, &Matrix::identity(), &rr));
        assert!(!fill_rrect_can_use_hw_derivatives(false, &Matrix::identity(), &rr));

        // Highly elliptical corner (rx=1, ry=50 -> 1*1*5 = 5 < 50) -> no HW derivatives
        let mut rr_ellip = RRect::make_empty();
        rr_ellip.set_rect_xy(Rect::from_ltrb(0.0, 0.0, 200.0, 200.0), 1.0, 50.0);
        assert!(!fill_rrect_can_use_hw_derivatives(true, &Matrix::identity(), &rr_ellip));
    }

    #[test]
    fn test_fill_rrect_shader_codegen() {
        let vs = fill_rrect_emit_vs(
            FILL_RRECT_FLAG_HAS_LOCAL_COORDS | FILL_RRECT_FLAG_USE_HW_DERIVATIVES,
            "vArc",
        );
        assert!(vs.contains("float aa_bloat_multiplier = 1;"));
        assert!(vs.contains("float2 localcoord ="));
        assert!(!vs.contains("inverse(skewmatrix)"));

        let fs = fill_rrect_emit_fs(
            FILL_RRECT_FLAG_USE_HW_DERIVATIVES | FILL_RRECT_FLAG_FAKE_NON_AA,
            "vArc",
            "outCov",
        );
        assert!(fs.contains("fwidth(fn)"));
        assert!(fs.contains("(coverage >= .5) ? 1 : 0;"));
    }

    #[test]
    fn test_stroke_rect_geometry_counts() {
        let mut out_miter = VertexBufWriter::new();
        let rects = compute_aa_stroke_rects(
            4096,
            &Matrix::identity(),
            Rect::from_ltrb(10.0, 10.0, 50.0, 50.0),
            4.0,
            true,
        )
        .unwrap();
        generate_aa_stroke_rect_geometry(
            &mut out_miter,
            PMColor4f::WHITE,
            false,
            rects.dev_outside,
            rects.dev_outside_assist,
            rects.dev_inside,
            true,
            rects.is_degenerate,
            rects.dev_half_stroke_size,
            false,
            false,
        );
        // 16 vertices * (8 pos + 4 color + 4 cov) = 256 bytes
        assert_eq!(out_miter.len(), 16 * 16);

        let mut out_bevel = VertexBufWriter::new();
        let rects_b = compute_aa_stroke_rects(
            4096,
            &Matrix::identity(),
            Rect::from_ltrb(10.0, 10.0, 50.0, 50.0),
            4.0,
            false,
        )
        .unwrap();
        generate_aa_stroke_rect_geometry(
            &mut out_bevel,
            PMColor4f::WHITE,
            false,
            rects_b.dev_outside,
            rects_b.dev_outside_assist,
            rects_b.dev_inside,
            false,
            rects_b.is_degenerate,
            rects_b.dev_half_stroke_size,
            true,
            false,
        );
        // 24 vertices * 16 bytes = 384 bytes
        assert_eq!(out_bevel.len(), 24 * 16);
    }

    #[test]
    fn test_lattice_coords_and_flip() {
        let (tc, dom) =
            lattice_compute_tex_coords_and_domain(IRect::from_ltrb(0, 0, 10, 20), 100, 100, false);
        assert!((tc.left - 0.0).abs() < 1e-6);
        assert!((tc.top - 0.0).abs() < 1e-6);
        assert!((tc.right - 0.1).abs() < 1e-6);
        assert!((tc.bottom - 0.2).abs() < 1e-6);
        assert!((dom.left - 0.005).abs() < 1e-6);
        assert!((dom.right - 0.095).abs() < 1e-6);

        let (tc_bl, dom_bl) =
            lattice_compute_tex_coords_and_domain(IRect::from_ltrb(0, 0, 10, 20), 100, 100, true);
        assert!((tc_bl.top - 1.0).abs() < 1e-6);
        assert!((tc_bl.bottom - 0.8).abs() < 1e-6);
        assert!(dom_bl.top < dom_bl.bottom);
    }
}
