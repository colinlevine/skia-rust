//! Pure safe Rust ports of Graphite's analytic/quad/arc/cover/mask RenderSteps:
//! - `AnalyticBlurRenderStep.cpp`
//! - `AnalyticRRectBlurRenderStep.cpp`
//! - `AnalyticRRectRenderStep.cpp`
//! - `PerEdgeAAQuadRenderStep.cpp`
//! - `CircularArcRenderStep.cpp`
//! - `CoverBoundsRenderStep.cpp`
//! - `CoverageMaskRenderStep.cpp`

use crate::types::{FloatRect, IRect, PaintCap};

const SK_SCALAR_NEARLY_ZERO: f32 = 1.0 / (1 << 12) as f32;
const SK_FLOAT_SQRT2: f32 = 1.41421356_f32;
const SK_SCALAR_PI: f32 = 3.14159265_f32;
const SK_SCALAR_HALF: f32 = 0.5_f32;

/// Helper to read `SkM44::rc(r, c)` from column-major 16-float storage.
#[inline]
pub const fn m44_rc(m: &[f32; 16], r: usize, c: usize) -> f32 {
    m[c * 4 + r]
}

/// Extracts the 3x3 matrix columns `(mat0, mat1, mat2)` dropping Z row/column:
/// `[m.rc(0,0), m.rc(1,0), m.rc(3,0), m.rc(0,1), m.rc(1,1), m.rc(3,1), m.rc(0,3), m.rc(1,3), m.rc(3,3)]`.
#[inline]
pub const fn extract_local_to_device_3x3(m: &[f32; 16]) -> [f32; 9] {
    [
        m44_rc(m, 0, 0),
        m44_rc(m, 1, 0),
        m44_rc(m, 3, 0),
        m44_rc(m, 0, 1),
        m44_rc(m, 1, 1),
        m44_rc(m, 3, 1),
        m44_rc(m, 0, 3),
        m44_rc(m, 1, 3),
        m44_rc(m, 3, 3),
    ]
}

// ============================================================================
// AnalyticBlurRenderStep
// ============================================================================

/// Packed vertex for `AnalyticBlurRenderStep` (`position: float2, ssboIndex: uint`).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct AnalyticBlurVertex {
    pub x: f32,
    pub y: f32,
    pub ssbo_index: u32,
}

/// Exact port of `AnalyticBlurRenderStep::writeVertices`.
pub fn analytic_blur_vertices(r: FloatRect, ssbo_index: u32) -> [AnalyticBlurVertex; 6] {
    [
        AnalyticBlurVertex { x: r.left, y: r.top, ssbo_index },
        AnalyticBlurVertex { x: r.right, y: r.top, ssbo_index },
        AnalyticBlurVertex { x: r.left, y: r.bottom, ssbo_index },
        AnalyticBlurVertex { x: r.right, y: r.top, ssbo_index },
        AnalyticBlurVertex { x: r.right, y: r.bottom, ssbo_index },
        AnalyticBlurVertex { x: r.left, y: r.bottom, ssbo_index },
    ]
}

/// Returns `true` if `AnalyticBlurRenderStep` uses `SkFilterMode::kLinear` (`ShapeType::kRect == 0`),
/// else `false` for `SkFilterMode::kNearest`.
#[inline]
pub const fn analytic_blur_use_linear_filter(shape_type: i32) -> bool {
    shape_type == 0
}

// ============================================================================
// AnalyticRRectBlurRenderStep
// ============================================================================

pub const ANALYTIC_RRECT_BLUR_VERTEX_COUNT: usize = 104;
pub const ANALYTIC_RRECT_BLUR_INDEX_COUNT: usize = 162;
pub const ANALYTIC_RRECT_BLUR_BEVEL_FRAC: f32 = 0.58578644_f32; // 2 - sqrt(2)

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct AnalyticRRectBlurVertex {
    pub grid_and_bevel: [i32; 4],
    pub cell_id: u32,
}

/// Exact port of `write_vertex_buffer` in `AnalyticRRectBlurRenderStep.cpp`.
pub fn analytic_rrect_blur_static_vertices() -> Vec<AnalyticRRectBlurVertex> {
    let mut out = Vec::with_capacity(ANALYTIC_RRECT_BLUR_VERTEX_COUNT);

    // Corner 0: TL, cell 0.
    out.push(AnalyticRRectBlurVertex { grid_and_bevel: [0, 0, 1, 0], cell_id: 0 });
    out.push(AnalyticRRectBlurVertex { grid_and_bevel: [1, 0, 0, 0], cell_id: 0 });
    out.push(AnalyticRRectBlurVertex { grid_and_bevel: [1, 1, 0, 0], cell_id: 0 });
    out.push(AnalyticRRectBlurVertex { grid_and_bevel: [0, 1, 0, 0], cell_id: 0 });
    out.push(AnalyticRRectBlurVertex { grid_and_bevel: [0, 0, 0, 1], cell_id: 0 });

    // Corner 1: TR, cell 4.
    out.push(AnalyticRRectBlurVertex { grid_and_bevel: [4, 0, 0, 0], cell_id: 4 });
    out.push(AnalyticRRectBlurVertex { grid_and_bevel: [5, 0, -1, 0], cell_id: 4 });
    out.push(AnalyticRRectBlurVertex { grid_and_bevel: [5, 0, 0, 1], cell_id: 4 });
    out.push(AnalyticRRectBlurVertex { grid_and_bevel: [5, 1, 0, 0], cell_id: 4 });
    out.push(AnalyticRRectBlurVertex { grid_and_bevel: [4, 1, 0, 0], cell_id: 4 });

    // Corner 2: BR, cell 24.
    out.push(AnalyticRRectBlurVertex { grid_and_bevel: [4, 4, 0, 0], cell_id: 24 });
    out.push(AnalyticRRectBlurVertex { grid_and_bevel: [5, 4, 0, 0], cell_id: 24 });
    out.push(AnalyticRRectBlurVertex { grid_and_bevel: [5, 5, 0, -1], cell_id: 24 });
    out.push(AnalyticRRectBlurVertex { grid_and_bevel: [5, 5, -1, 0], cell_id: 24 });
    out.push(AnalyticRRectBlurVertex { grid_and_bevel: [4, 5, 0, 0], cell_id: 24 });

    // Corner 3: BL, cell 20.
    out.push(AnalyticRRectBlurVertex { grid_and_bevel: [0, 4, 0, 0], cell_id: 20 });
    out.push(AnalyticRRectBlurVertex { grid_and_bevel: [1, 4, 0, 0], cell_id: 20 });
    out.push(AnalyticRRectBlurVertex { grid_and_bevel: [1, 5, 0, 0], cell_id: 20 });
    out.push(AnalyticRRectBlurVertex { grid_and_bevel: [0, 5, 1, 0], cell_id: 20 });
    out.push(AnalyticRRectBlurVertex { grid_and_bevel: [0, 5, 0, -1], cell_id: 20 });

    // 21 quads for the remaining cells.
    for row in 0..5i32 {
        for col in 0..5i32 {
            if (row == 0 && col == 0)
                || (row == 0 && col == 4)
                || (row == 4 && col == 0)
                || (row == 4 && col == 4)
            {
                continue;
            }
            let mut cid = (row * 5 + col) as u32;
            let x0 = col;
            let x1 = col + 1;
            let y0 = row;
            let y1 = row + 1;

            if row == 2 {
                if col == 0 {
                    cid |= 1 << 28; // Left
                } else if col == 4 {
                    cid |= 1 << 29; // Right
                }
            } else if col == 2 {
                if row == 0 {
                    cid |= 1 << 30; // Top
                } else if row == 4 {
                    cid |= 1 << 31; // Bottom
                }
            }

            out.push(AnalyticRRectBlurVertex { grid_and_bevel: [x0, y0, 0, 0], cell_id: cid });
            out.push(AnalyticRRectBlurVertex { grid_and_bevel: [x1, y0, 0, 0], cell_id: cid });
            out.push(AnalyticRRectBlurVertex { grid_and_bevel: [x1, y1, 0, 0], cell_id: cid });
            out.push(AnalyticRRectBlurVertex { grid_and_bevel: [x0, y1, 0, 0], cell_id: cid });
        }
    }

    debug_assert_eq!(out.len(), ANALYTIC_RRECT_BLUR_VERTEX_COUNT);
    out
}

/// Exact port of `write_index_buffer` in `AnalyticRRectBlurRenderStep.cpp`.
pub fn analytic_rrect_blur_static_indices() -> Vec<u16> {
    let mut out = Vec::with_capacity(ANALYTIC_RRECT_BLUR_INDEX_COUNT);

    // Corner 0: TL Corner, fan from v2.
    out.extend_from_slice(&[2, 0, 1, 2, 4, 0, 2, 3, 4]);
    // Corner 1: TR Corner, fan from v9.
    out.extend_from_slice(&[9, 5, 6, 9, 6, 7, 9, 7, 8]);
    // Corner 2: BR Corner, fan from v10.
    out.extend_from_slice(&[10, 11, 12, 10, 12, 13, 10, 13, 14]);
    // Corner 3: BL Corner, fan from v16.
    out.extend_from_slice(&[16, 17, 18, 16, 18, 19, 16, 19, 15]);

    // Remaining 21 quads.
    let mut base: u16 = 20;
    for _ in 0..21 {
        out.extend_from_slice(&[base, base + 1, base + 3, base + 1, base + 2, base + 3]);
        base += 4;
    }

    debug_assert_eq!(out.len(), ANALYTIC_RRECT_BLUR_INDEX_COUNT);
    out
}

/// Packed instance data for `AnalyticRRectBlurRenderStep::writeVertices`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct AnalyticRRectBlurInstance {
    pub x_bounds: [f32; 6],
    pub y_bounds: [f32; 6],
    pub corner_safe_bounds: [f32; 4],
    pub can_saturate_edge: u32,
    pub mat: [f32; 9],
    pub depth: f32,
    pub ssbo_index: u32,
}

/// Exact port of `AnalyticRRectBlurRenderStep::writeVertices`.
#[allow(clippy::too_many_arguments)]
pub fn analytic_rrect_blur_instance(
    rect: FloatRect,
    radii: [[f32; 2]; 4],
    draw_pad_x: f32,
    draw_pad_y: f32,
    is_circle_blur: bool,
    m: &[f32; 16],
    depth: f32,
    ssbo_index: u32,
) -> AnalyticRRectBlurInstance {
    let center_x = 0.5_f32 * rect.left + 0.5_f32 * rect.right;
    let center_y = 0.5_f32 * rect.top + 0.5_f32 * rect.bottom;

    let (x_bounds, y_bounds, corner_safe_bounds, can_saturate_edge) = if is_circle_blur {
        let bevel_x = (radii[0][0] + draw_pad_x) * ANALYTIC_RRECT_BLUR_BEVEL_FRAC;
        let bevel_y = (radii[0][1] + draw_pad_y) * ANALYTIC_RRECT_BLUR_BEVEL_FRAC;
        (
            [
                rect.left - draw_pad_x,
                rect.left - draw_pad_x + bevel_x,
                center_x,
                center_x,
                rect.right + draw_pad_x - bevel_x,
                rect.right + draw_pad_x,
            ],
            [
                rect.top - draw_pad_y,
                rect.top - draw_pad_y + bevel_y,
                center_y,
                center_y,
                rect.bottom + draw_pad_y - bevel_y,
                rect.bottom + draw_pad_y,
            ],
            [center_x, center_y, center_x, center_y],
            0u32,
        )
    } else {
        let safe_offset_left = radii[0][0].max(radii[3][0]) + draw_pad_x;
        let safe_offset_right = radii[1][0].max(radii[2][0]) + draw_pad_x;
        let safe_offset_top = radii[0][1].max(radii[1][1]) + draw_pad_y;
        let safe_offset_bottom = radii[2][1].max(radii[3][1]) + draw_pad_y;

        let mut corner_safe_x_min = rect.left + safe_offset_left;
        let mut corner_safe_x_max = rect.right - safe_offset_right;
        let mut corner_safe_y_min = rect.top + safe_offset_top;
        let mut corner_safe_y_max = rect.bottom - safe_offset_bottom;

        if corner_safe_x_min >= corner_safe_x_max {
            corner_safe_x_min = center_x;
            corner_safe_x_max = center_x;
        }
        if corner_safe_y_min >= corner_safe_y_max {
            corner_safe_y_min = center_y;
            corner_safe_y_max = center_y;
        }

        let edge_ins_x_min = corner_safe_x_min.min(rect.left + draw_pad_x);
        let edge_ins_x_max = corner_safe_x_max.max(rect.right - draw_pad_x);
        let edge_ins_y_min = corner_safe_y_min.min(rect.top + draw_pad_y);
        let edge_ins_y_max = corner_safe_y_max.max(rect.bottom - draw_pad_y);

        let mut can_saturate = 0u32;
        if edge_ins_x_min + draw_pad_x < rect.right {
            can_saturate |= 1;
        }
        if edge_ins_x_max - draw_pad_x > rect.left {
            can_saturate |= 2;
        }
        if edge_ins_y_min + draw_pad_y < rect.bottom {
            can_saturate |= 4;
        }
        if edge_ins_y_max - draw_pad_y > rect.top {
            can_saturate |= 8;
        }

        (
            [
                rect.left - draw_pad_x,
                edge_ins_x_min,
                corner_safe_x_min,
                corner_safe_x_max,
                edge_ins_x_max,
                rect.right + draw_pad_x,
            ],
            [
                rect.top - draw_pad_y,
                edge_ins_y_min,
                corner_safe_y_min,
                corner_safe_y_max,
                edge_ins_y_max,
                rect.bottom + draw_pad_y,
            ],
            [
                corner_safe_x_min,
                corner_safe_y_min,
                corner_safe_x_max,
                corner_safe_y_max,
            ],
            can_saturate,
        )
    };

    AnalyticRRectBlurInstance {
        x_bounds,
        y_bounds,
        corner_safe_bounds,
        can_saturate_edge,
        mat: extract_local_to_device_3x3(m),
        depth,
        ssbo_index,
    }
}

/// Computed uniform values for `AnalyticRRectBlurRenderStep::writeUniformsAndTextures`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct AnalyticRRectBlurUniforms {
    pub do_fast_path: f32,
    pub sqrt_half_over_sigma: [f32; 2],
    pub radii_arr: [[f32; 4]; 2],
    pub blur_radius: [f32; 2],
    pub circle_params: [f32; 2],
}

/// Exact port of `AnalyticRRectBlurRenderStep::writeUniformsAndTextures` math.
pub fn analytic_rrect_blur_uniforms(
    bounds: FloatRect,
    radii: [[f32; 2]; 4],
    local_sigma: [f32; 2],
    is_circle_blur: bool,
    circle_params_in: [f32; 2],
) -> AnalyticRRectBlurUniforms {
    let sqrt_half_over_sigma = [
        (1.0_f32 / SK_FLOAT_SQRT2) / local_sigma[0],
        (1.0_f32 / SK_FLOAT_SQRT2) / local_sigma[1],
    ];
    let blur_radius = [
        (((6.0_f32 * local_sigma[0]).ceil() as f64) / 2.0_f64).floor() as f32,
        (((6.0_f32 * local_sigma[1]).ceil() as f64) / 2.0_f64).floor() as f32,
    ];

    let do_fast_path = if bounds.width() >= 2.0_f32 * blur_radius[0]
        && bounds.height() >= 2.0_f32 * blur_radius[1]
    {
        1.0_f32
    } else {
        0.0_f32
    };

    let radii_arr = [
        [radii[0][0], radii[0][1], radii[1][0], radii[1][1]],
        [radii[2][0], radii[2][1], radii[3][0], radii[3][1]],
    ];

    let circle_params = if is_circle_blur {
        circle_params_in
    } else {
        [-1.0_f32, 0.0_f32]
    };

    AnalyticRRectBlurUniforms {
        do_fast_path,
        sqrt_half_over_sigma,
        radii_arr,
        blur_radius,
        circle_params,
    }
}

// ============================================================================
// AnalyticRRectRenderStep
// ============================================================================

pub const ANALYTIC_RRECT_CORNER_VERTEX_COUNT: usize = 9;
pub const ANALYTIC_RRECT_VERTEX_COUNT: usize = 4 * ANALYTIC_RRECT_CORNER_VERTEX_COUNT;
pub const ANALYTIC_RRECT_INDEX_COUNT: usize = 73;

pub const SOLID_INTERIOR: f32 = 1.0_f32;
pub const STROKE_INTERIOR: f32 = 0.0_f32;
pub const FILLED_STROKE_INTERIOR: f32 = -1.0_f32;
pub const COMPLEX_AA_INSETS: f32 = -1.0_f32;

/// EdgeAAQuad::Flags bitmask values.
pub mod aa_flags {
    pub const NONE: u8 = 0b0000;
    pub const LEFT: u8 = 0b0001;
    pub const TOP: u8 = 0b0010;
    pub const RIGHT: u8 = 0b0100;
    pub const BOTTOM: u8 = 0b1000;
    pub const ALL: u8 = 0b1111;
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct AnalyticRRectVertex {
    pub corner_id: u32,
    pub position: [f32; 2],
    pub normal: [f32; 2],
    pub normal_scale: f32,
    pub center_weight: f32,
}

const fn analytic_rrect_corner_verts(corner_id: u32) -> [AnalyticRRectVertex; 9] {
    const OUTSET: f32 = 1.0;
    const INSET: f32 = -1.0;
    const CENTER: f32 = 1.0;
    const ZERO: f32 = 0.0;
    const HR2: f32 = 0.5 * SK_FLOAT_SQRT2;
    [
        AnalyticRRectVertex { corner_id, position: [1.0, 0.0], normal: [1.0, 0.0], normal_scale: OUTSET, center_weight: ZERO },
        AnalyticRRectVertex { corner_id, position: [1.0, 0.0], normal: [HR2, HR2], normal_scale: OUTSET, center_weight: ZERO },
        AnalyticRRectVertex { corner_id, position: [0.0, 1.0], normal: [HR2, HR2], normal_scale: OUTSET, center_weight: ZERO },
        AnalyticRRectVertex { corner_id, position: [0.0, 1.0], normal: [0.0, 1.0], normal_scale: OUTSET, center_weight: ZERO },
        AnalyticRRectVertex { corner_id, position: [1.0, 0.0], normal: [HR2, HR2], normal_scale: ZERO, center_weight: ZERO },
        AnalyticRRectVertex { corner_id, position: [0.0, 1.0], normal: [HR2, HR2], normal_scale: ZERO, center_weight: ZERO },
        AnalyticRRectVertex { corner_id, position: [1.0, 0.0], normal: [1.0, 0.0], normal_scale: INSET, center_weight: ZERO },
        AnalyticRRectVertex { corner_id, position: [0.0, 1.0], normal: [0.0, 1.0], normal_scale: INSET, center_weight: ZERO },
        AnalyticRRectVertex { corner_id, position: [1.0, 0.0], normal: [1.0, 0.0], normal_scale: INSET, center_weight: CENTER },
    ]
}

pub fn analytic_rrect_static_vertices() -> [AnalyticRRectVertex; ANALYTIC_RRECT_VERTEX_COUNT] {
    let mut out = [analytic_rrect_corner_verts(0)[0]; ANALYTIC_RRECT_VERTEX_COUNT];
    for c in 0..4u32 {
        let cv = analytic_rrect_corner_verts(c);
        let base = (c as usize) * ANALYTIC_RRECT_CORNER_VERTEX_COUNT;
        out[base..base + ANALYTIC_RRECT_CORNER_VERTEX_COUNT].copy_from_slice(&cv);
    }
    out
}

pub const fn analytic_rrect_static_indices() -> [u16; ANALYTIC_RRECT_INDEX_COUNT] {
    const TL: u16 = 0 * 9;
    const TR: u16 = 1 * 9;
    const BR: u16 = 2 * 9;
    const BL: u16 = 3 * 9;
    [
        // Exterior AA ramp outset
        TL, TL + 4, TL + 1, TL + 5, TL + 2, TL + 3, TL + 3, TL + 5,
        TR, TR + 4, TR + 1, TR + 5, TR + 2, TR + 3, TR + 3, TR + 5,
        BR, BR + 4, BR + 1, BR + 5, BR + 2, BR + 3, BR + 3, BR + 5,
        BL, BL + 4, BL + 1, BL + 5, BL + 2, BL + 3, BL + 3, BL + 5,
        TL, TL + 4,
        // Outer to inner edges
        TL + 4, TL + 6, TL + 5, TL + 7,
        TR + 4, TR + 6, TR + 5, TR + 7,
        BR + 4, BR + 6, BR + 5, BR + 7,
        BL + 4, BL + 6, BL + 5, BL + 7,
        TL + 4, TL + 6,
        // Fill triangles
        TL + 6, TL + 8, TL + 7, TL + 7, TR + 8,
        TR + 6, TR + 8, TR + 7, TR + 7, BR + 8,
        BR + 6, BR + 8, BR + 7, BR + 7, BL + 8,
        BL + 6, BL + 8, BL + 7, BL + 7, TL + 8,
        TL + 6,
    ]
}

/// Checks clockwise winding for an `EdgeAAQuad` (exact port of `is_clockwise`).
#[inline]
pub fn quad_is_clockwise(is_rect: bool, xs: [f32; 4], ys: [f32; 4]) -> bool {
    if is_rect {
        return true;
    }
    let mut winding = (xs[0] - xs[3]) * (ys[1] - ys[0]) - (ys[0] - ys[3]) * (xs[1] - xs[0]);
    if winding == 0.0_f32 {
        winding = (xs[2] - xs[1]) * (ys[3] - ys[2]) - (ys[2] - ys[1]) * (xs[3] - xs[2]);
    }
    winding >= 0.0_f32
}

#[inline]
pub fn quad_center(xs: [f32; 4], ys: [f32; 4]) -> [f32; 2] {
    [
        xs[0] * 0.25 + xs[1] * 0.25 + xs[2] * 0.25 + xs[3] * 0.25,
        ys[0] * 0.25 + ys[1] * 0.25 + ys[2] * 0.25 + ys[3] * 0.25,
    ]
}

/// Geometry kind input for `AnalyticRRectRenderStep::writeVertices`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum AnalyticRRectGeomKind {
    EdgeAAQuad = 0,
    ShapeLine = 1,
    ShapeRect = 2,
    ShapeRRect = 3,
}

#[derive(Copy, Clone, Debug)]
pub struct AnalyticRRectInput {
    pub kind: AnalyticRRectGeomKind,
    pub is_stroke: bool,
    pub stroke_half_width: f32,
    pub stroke_join_limit: f32,
    pub stroke_cap: PaintCap,
    pub bounds: FloatRect,
    pub local_aa_radius: f32,
    /// For RRect: `[TL, TR, BR, BL]` X radii; for RRect is_rect check: `rrect_is_rect`.
    pub x_radii: [f32; 4],
    pub y_radii: [f32; 4],
    pub rrect_is_rect: bool,
    /// For Line: `[p0.x, p0.y, p1.x, p1.y]`.
    pub line: [f32; 4],
    /// For EdgeAAQuad:
    pub quad_is_rect: bool,
    pub quad_edge_flags: u8,
    pub quad_xs: [f32; 4],
    pub quad_ys: [f32; 4],
    pub m: [f32; 16],
    pub depth: f32,
    pub ssbo_index: u32,
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct AnalyticRRectInstance {
    pub x_radii_or_flags: [f32; 4],
    pub radii_or_quad_xs: [f32; 4],
    pub ltrb_or_quad_ys: [f32; 4],
    pub center: [f32; 4],
    pub depth: f32,
    pub ssbo_index: u32,
    pub mat: [f32; 9],
}

fn opposite_insets_intersect_rect(w: f32, h: f32, stroke_radius: f32, aa_radius: f32) -> bool {
    let lim = 2.0_f32 * (stroke_radius + aa_radius);
    w <= lim || h <= lim
}

fn opposite_insets_intersect_rrect(
    w: f32,
    h: f32,
    x_radii: [f32; 4],
    y_radii: [f32; 4],
    stroke_radius: f32,
    aa_radius: f32,
) -> bool {
    let max_inset = stroke_radius + 2.0_f32 * aa_radius;
    max_inset >= w - x_radii[3]
        || max_inset >= w - x_radii[2]
        || max_inset >= w - x_radii[0]
        || max_inset >= w - x_radii[1]
        || max_inset >= h - y_radii[3]
        || max_inset >= h - y_radii[2]
        || max_inset >= h - y_radii[0]
        || max_inset >= h - y_radii[1]
}

fn opposite_insets_intersect(input: &AnalyticRRectInput, stroke_radius: f32, aa_radius: f32) -> bool {
    match input.kind {
        AnalyticRRectGeomKind::EdgeAAQuad => {
            debug_assert_eq!(stroke_radius, 0.0);
            if input.quad_edge_flags == aa_flags::NONE {
                false
            } else if input.quad_is_rect && input.quad_edge_flags == aa_flags::ALL {
                opposite_insets_intersect_rect(
                    input.bounds.width(),
                    input.bounds.height(),
                    0.0,
                    aa_radius,
                )
            } else {
                true
            }
        }
        AnalyticRRectGeomKind::ShapeLine => stroke_radius <= aa_radius,
        AnalyticRRectGeomKind::ShapeRect => opposite_insets_intersect_rect(
            input.bounds.width(),
            input.bounds.height(),
            stroke_radius,
            aa_radius,
        ),
        AnalyticRRectGeomKind::ShapeRRect => opposite_insets_intersect_rrect(
            input.bounds.width(),
            input.bounds.height(),
            input.x_radii,
            input.y_radii,
            stroke_radius,
            aa_radius,
        ),
    }
}

/// Exact port of `AnalyticRRectRenderStep::writeVertices`.
pub fn analytic_rrect_instance(input: &AnalyticRRectInput) -> AnalyticRRectInstance {
    let bounds = input.bounds;
    let mut aa_radius = input.local_aa_radius;
    let mut stroke_inset = 0.0_f32;
    let mut center_weight = SOLID_INTERIOR;

    let (x_radii_or_flags, radii_or_quad_xs, ltrb_or_quad_ys) = if input.is_stroke {
        let is_line = input.kind == AnalyticRRectGeomKind::ShapeLine;
        let is_rrect = input.kind == AnalyticRRectGeomKind::ShapeRRect;
        let stroke_radius = input.stroke_half_width;

        let size = if is_line {
            let dx = input.line[2] - input.line[0];
            let dy = input.line[3] - input.line[1];
            [(dx * dx + dy * dy).sqrt(), 0.0_f32]
        } else {
            [bounds.width(), bounds.height()]
        };

        let inner_gap = [size[0] - 2.0_f32 * stroke_radius, size[1] - 2.0_f32 * stroke_radius];
        if (inner_gap[0] <= 0.0_f32 || inner_gap[1] <= 0.0_f32) && stroke_radius > 0.0_f32 {
            stroke_inset = -stroke_radius;
        } else {
            center_weight = STROKE_INTERIOR;
            stroke_inset = stroke_radius;
        }

        let x_radii = if is_rrect { input.x_radii } else { [0.0; 4] };
        if stroke_radius > 0.0_f32 || is_line {
            let mut join_style = input.stroke_join_limit;
            let line_flag = if is_line { 1.0_f32 } else { 0.0_f32 };
            let empty_x = size[0] == 0.0_f32;
            let empty_y = size[1] == 0.0_f32;

            if is_line || (empty_x && empty_y) {
                join_style = match input.stroke_cap {
                    PaintCap::Round => -1.0_f32,
                    PaintCap::Butt => 0.0_f32,
                    PaintCap::Square => 1.0_f32,
                };
            } else if input.stroke_join_limit > 0.0_f32 {
                // isMiterJoin()
                if input.stroke_join_limit < SK_FLOAT_SQRT2 || empty_x || empty_y {
                    join_style = 0.0_f32;
                } else {
                    join_style = 1.0_f32;
                }
            }

            let coords = if is_line {
                input.line
            } else {
                [bounds.left, bounds.top, bounds.right, bounds.bottom]
            };
            ([-2.0_f32, line_flag, stroke_radius, join_style], x_radii, coords)
        } else {
            let y_radii = if is_rrect { input.y_radii } else { [0.0; 4] };
            let neg_x = [
                -2.0_f32 - x_radii[0],
                -2.0_f32 - x_radii[1],
                -2.0_f32 - x_radii[2],
                -2.0_f32 - x_radii[3],
            ];
            (
                neg_x,
                y_radii,
                [bounds.left, bounds.top, bounds.right, bounds.bottom],
            )
        }
    } else if input.kind == AnalyticRRectGeomKind::EdgeAAQuad {
        if input.quad_edge_flags == aa_flags::NONE {
            aa_radius = 0.0_f32;
        }
        let edge_signs = [
            if (input.quad_edge_flags & aa_flags::LEFT) != 0 { -1.0_f32 } else { 0.0_f32 },
            if (input.quad_edge_flags & aa_flags::TOP) != 0 { -1.0_f32 } else { 0.0_f32 },
            if (input.quad_edge_flags & aa_flags::RIGHT) != 0 { -1.0_f32 } else { 0.0_f32 },
            if (input.quad_edge_flags & aa_flags::BOTTOM) != 0 { -1.0_f32 } else { 0.0_f32 },
        ];
        if quad_is_clockwise(input.quad_is_rect, input.quad_xs, input.quad_ys) {
            (edge_signs, input.quad_xs, input.quad_ys)
        } else {
            (
                [edge_signs[2], edge_signs[1], edge_signs[0], edge_signs[3]],
                [input.quad_xs[1], input.quad_xs[0], input.quad_xs[3], input.quad_xs[2]],
                [input.quad_ys[1], input.quad_ys[0], input.quad_ys[3], input.quad_ys[2]],
            )
        }
    } else if input.kind == AnalyticRRectGeomKind::ShapeRect
        || (input.kind == AnalyticRRectGeomKind::ShapeRRect && input.rrect_is_rect)
    {
        (
            [-1.0_f32; 4],
            [bounds.left, bounds.right, bounds.right, bounds.left],
            [bounds.top, bounds.top, bounds.bottom, bounds.bottom],
        )
    } else {
        (
            input.x_radii,
            input.y_radii,
            [bounds.left, bounds.top, bounds.right, bounds.bottom],
        )
    };

    if opposite_insets_intersect(input, stroke_inset, aa_radius) {
        aa_radius = COMPLEX_AA_INSETS;
        if center_weight == STROKE_INTERIOR {
            center_weight = FILLED_STROKE_INTERIOR;
        }
    }

    let c2 = if input.kind == AnalyticRRectGeomKind::EdgeAAQuad {
        quad_center(input.quad_xs, input.quad_ys)
    } else {
        bounds.center()
    };

    AnalyticRRectInstance {
        x_radii_or_flags,
        radii_or_quad_xs,
        ltrb_or_quad_ys,
        center: [c2[0], c2[1], center_weight, aa_radius],
        depth: input.depth,
        ssbo_index: input.ssbo_index,
        mat: extract_local_to_device_3x3(&input.m),
    }
}

// ============================================================================
// PerEdgeAAQuadRenderStep
// ============================================================================

pub const PER_EDGE_AA_QUAD_CORNER_VERTEX_COUNT: usize = 4;
pub const PER_EDGE_AA_QUAD_VERTEX_COUNT: usize = 4 * PER_EDGE_AA_QUAD_CORNER_VERTEX_COUNT;
pub const PER_EDGE_AA_QUAD_INDEX_COUNT: usize = 29;

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct PerEdgeAAQuadVertex {
    pub corner_id: u32,
    pub normal: [f32; 2],
}

const fn per_edge_aa_quad_corner_verts(corner_id: u32) -> [PerEdgeAAQuadVertex; 4] {
    const HR2: f32 = 0.5 * SK_FLOAT_SQRT2;
    [
        PerEdgeAAQuadVertex { corner_id, normal: [1.0, 0.0] },
        PerEdgeAAQuadVertex { corner_id, normal: [HR2, HR2] },
        PerEdgeAAQuadVertex { corner_id, normal: [0.0, 1.0] },
        PerEdgeAAQuadVertex { corner_id, normal: [0.0, 0.0] },
    ]
}

pub fn per_edge_aa_quad_static_vertices() -> [PerEdgeAAQuadVertex; PER_EDGE_AA_QUAD_VERTEX_COUNT] {
    let mut out = [per_edge_aa_quad_corner_verts(0)[0]; PER_EDGE_AA_QUAD_VERTEX_COUNT];
    for c in 0..4u32 {
        let cv = per_edge_aa_quad_corner_verts(c);
        let base = (c as usize) * PER_EDGE_AA_QUAD_CORNER_VERTEX_COUNT;
        out[base..base + PER_EDGE_AA_QUAD_CORNER_VERTEX_COUNT].copy_from_slice(&cv);
    }
    out
}

pub const fn per_edge_aa_quad_static_indices() -> [u16; PER_EDGE_AA_QUAD_INDEX_COUNT] {
    const TL: u16 = 0 * 4;
    const TR: u16 = 1 * 4;
    const BR: u16 = 2 * 4;
    const BL: u16 = 3 * 4;
    [
        // Exterior AA ramp outset
        TL + 1, TL + 2, TL + 3, TR, TR + 3, TR + 1,
        TR + 1, TR + 2, TR + 3, BR, BR + 3, BR + 1,
        BR + 1, BR + 2, BR + 3, BL, BL + 3, BL + 1,
        BL + 1, BL + 2, BL + 3, TL, TL + 3, TL + 1,
        TL + 3,
        // Fill triangles
        TL + 3, TR + 3, BL + 3, BR + 3,
    ]
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct PerEdgeAAQuadInstance {
    pub edge_flags: [u8; 4],
    pub quad_xs: [f32; 4],
    pub quad_ys: [f32; 4],
    pub depth: f32,
    pub ssbo_index: u32,
    pub mat: [f32; 9],
}

/// Exact port of `PerEdgeAAQuadRenderStep::writeVertices`.
pub fn per_edge_aa_quad_instance(
    quad_is_rect: bool,
    edge_flags_mask: u8,
    quad_xs: [f32; 4],
    quad_ys: [f32; 4],
    m: &[f32; 16],
    depth: f32,
    ssbo_index: u32,
) -> PerEdgeAAQuadInstance {
    let edge_signs = [
        if (edge_flags_mask & aa_flags::LEFT) != 0 { 255u8 } else { 0u8 },
        if (edge_flags_mask & aa_flags::TOP) != 0 { 255u8 } else { 0u8 },
        if (edge_flags_mask & aa_flags::RIGHT) != 0 { 255u8 } else { 0u8 },
        if (edge_flags_mask & aa_flags::BOTTOM) != 0 { 255u8 } else { 0u8 },
    ];
    let (ef, xs, ys) = if quad_is_clockwise(quad_is_rect, quad_xs, quad_ys) {
        (edge_signs, quad_xs, quad_ys)
    } else {
        (
            [edge_signs[2], edge_signs[1], edge_signs[0], edge_signs[3]],
            [quad_xs[1], quad_xs[0], quad_xs[3], quad_xs[2]],
            [quad_ys[1], quad_ys[0], quad_ys[3], quad_ys[2]],
        )
    };
    PerEdgeAAQuadInstance {
        edge_flags: ef,
        quad_xs: xs,
        quad_ys: ys,
        depth,
        ssbo_index,
        mat: extract_local_to_device_3x3(m),
    }
}

// ============================================================================
// CircularArcRenderStep
// ============================================================================

pub const CIRCULAR_ARC_VERTEX_COUNT: usize = 18;

pub const fn circular_arc_static_vertices() -> [[f32; 3]; CIRCULAR_ARC_VERTEX_COUNT] {
    const OCT: f32 = 0.41421356237_f32;
    const COS_PI8: f32 = 0.923579533_f32;
    const SIN_PI8: f32 = 0.382683432_f32;
    const OUTER: f32 = 0.5_f32;
    const INNER: f32 = -0.5_f32;
    [
        [-OCT, -1.0, OUTER],
        [-SIN_PI8, -COS_PI8, INNER],
        [OCT, -1.0, OUTER],
        [SIN_PI8, -COS_PI8, INNER],
        [1.0, -OCT, OUTER],
        [COS_PI8, -SIN_PI8, INNER],
        [1.0, OCT, OUTER],
        [COS_PI8, SIN_PI8, INNER],
        [OCT, 1.0, OUTER],
        [SIN_PI8, COS_PI8, INNER],
        [-OCT, 1.0, OUTER],
        [-SIN_PI8, COS_PI8, INNER],
        [-1.0, OCT, OUTER],
        [-COS_PI8, SIN_PI8, INNER],
        [-1.0, -OCT, OUTER],
        [-COS_PI8, -SIN_PI8, INNER],
        [-OCT, -1.0, OUTER],
        [-SIN_PI8, -COS_PI8, INNER],
    ]
}

#[derive(Copy, Clone, Debug)]
pub struct CircularArcInput {
    pub oval: FloatRect,
    pub start_angle_deg: f32,
    pub sweep_angle_deg: f32,
    pub is_wedge: bool,
    pub is_stroke: bool,
    pub stroke_half_width: f32,
    pub stroke_cap: PaintCap,
    pub m: [f32; 16],
    pub max_scale_factor: f32,
    pub depth: f32,
    pub ssbo_index: u32,
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct CircularArcInstance {
    pub center_scales: [f32; 4],
    pub radii_and_flags: [f32; 3],
    pub geo_clip_plane: [f32; 3],
    pub frag_clip_plane0: [f32; 3],
    pub frag_clip_plane1: [f32; 3],
    pub in_round_cap_pos: [f32; 4],
    pub in_round_cap_radius: f32,
    pub depth: f32,
    pub ssbo_index: u32,
    pub mat: [f32; 9],
}

#[inline]
fn normalize_v2(v: [f32; 2]) -> [f32; 2] {
    let len = (v[0] * v[0] + v[1] * v[1]).sqrt();
    let inv = 1.0_f32 / len;
    [v[0] * inv, v[1] * inv]
}

#[inline]
fn map_point_m44(m: &[f32; 16], p: [f32; 2]) -> [f32; 2] {
    [
        m[0] * p[0] + m[4] * p[1] + m[12],
        m[1] * p[0] + m[5] * p[1] + m[13],
    ]
}

/// Exact port of `CircularArcRenderStep::writeVertices`.
pub fn circular_arc_instance(input: &CircularArcInput) -> CircularArcInstance {
    let local_center = [
        0.5_f32 * input.oval.left + 0.5_f32 * input.oval.right,
        0.5_f32 * input.oval.top + 0.5_f32 * input.oval.bottom,
    ];
    let mut local_outer_radius = input.oval.width() / 2.0_f32;
    let mut local_inner_radius = 0.0_f32;

    let radius = local_outer_radius * input.max_scale_factor;
    let mut inner_radius = -SK_SCALAR_HALF;
    let mut outer_radius = radius;

    if input.is_stroke {
        let mut local_half_width = input.stroke_half_width;
        let mut half_width = local_half_width * input.max_scale_factor;
        if half_width.abs() <= SK_SCALAR_NEARLY_ZERO {
            half_width = SK_SCALAR_HALF;
            local_half_width = half_width / input.max_scale_factor;
        }
        outer_radius += half_width;
        inner_radius = radius - half_width;
        local_inner_radius = local_outer_radius - local_half_width;
        local_outer_radius += local_half_width;
    }

    outer_radius += SK_SCALAR_HALF;
    inner_radius -= SK_SCALAR_HALF;

    let start_angle_rad = input.start_angle_deg * (SK_SCALAR_PI / 180.0_f32);
    let sweep_angle_rad = input.sweep_angle_deg * (SK_SCALAR_PI / 180.0_f32);
    let end_angle = start_angle_rad + sweep_angle_rad;

    let local_p0 = [start_angle_rad.cos(), start_angle_rad.sin()];
    let local_p1 = [end_angle.cos(), end_angle.sin()];
    let local_p2 = [0.0_f32, 0.0_f32];

    let dev_p0 = map_point_m44(&input.m, local_p0);
    let dev_p1 = map_point_m44(&input.m, local_p1);
    let dev_p2 = map_point_m44(&input.m, local_p2);

    let mut start_point = normalize_v2([dev_p0[0] - dev_p2[0], dev_p0[1] - dev_p2[1]]);
    let mut stop_point = normalize_v2([dev_p1[0] - dev_p2[0], dev_p1[1] - dev_p2[1]]);

    let upper_left_det = m44_rc(&input.m, 0, 0) * m44_rc(&input.m, 1, 1)
        - m44_rc(&input.m, 0, 1) * m44_rc(&input.m, 1, 0);
    if upper_left_det < 0.0_f32 {
        core::mem::swap(&mut start_point, &mut stop_point);
    }

    let abs_sweep = sweep_angle_rad.abs();
    let use_center = (input.is_wedge || input.is_stroke)
        && (abs_sweep - SK_SCALAR_PI).abs() > SK_SCALAR_NEARLY_ZERO;

    let mut geo_clip_plane = [0.0_f32, 0.0_f32, 1.0_f32];
    let clip_plane0: [f32; 3];
    let clip_plane1: [f32; 3];
    let mut round_cap_pos0 = [0.0_f32, 0.0_f32];
    let mut round_cap_pos1 = [0.0_f32, 0.0_f32];
    let mut round_cap_radius = 0.0_f32;
    let mut flags = 1.0_f32; // kIntersection_NoRoundCaps

    if input.is_stroke && input.stroke_half_width > 0.0_f32 && input.stroke_cap == PaintCap::Round {
        let mid_radius = (inner_radius + outer_radius) / (2.0_f32 * outer_radius);
        round_cap_pos0 = [start_point[0] * mid_radius, start_point[1] * mid_radius];
        round_cap_pos1 = [stop_point[0] * mid_radius, stop_point[1] * mid_radius];
        flags = 2.0_f32; // kIntersection_RoundCaps
        round_cap_radius = (outer_radius - inner_radius) / (2.0_f32 * outer_radius);
    }

    if use_center {
        let mut norm0 = [start_point[1], -start_point[0]];
        let mut norm1 = [stop_point[1], -stop_point[0]];
        if sweep_angle_rad < 0.0_f32 {
            core::mem::swap(&mut norm0, &mut norm1);
        }
        norm0 = [-norm0[0], -norm0[1]];
        clip_plane0 = [norm0[0], norm0[1], 0.5_f32];
        clip_plane1 = [norm1[0], norm1[1], 0.5_f32];
        if abs_sweep > SK_SCALAR_PI {
            flags = -flags;
        } else if !input.is_stroke && abs_sweep < 0.5_f32 * SK_SCALAR_PI {
            let mut local_norm0 = [local_p0[1], -local_p0[0]];
            let mut local_norm1 = [local_p1[1], -local_p1[0]];
            if sweep_angle_rad < 0.0_f32 {
                core::mem::swap(&mut local_norm0, &mut local_norm1);
            }
            let clip_norm = normalize_v2([
                -local_norm0[1] - local_norm1[1],
                local_norm1[0] + local_norm0[0],
            ]);
            let dist = 0.5_f32 / radius / input.max_scale_factor;
            geo_clip_plane = [clip_norm[0], clip_norm[1], dist];
        }
    } else {
        let sp0 = [start_point[0] * radius, start_point[1] * radius];
        let sp1 = [stop_point[0] * radius, stop_point[1] * radius];
        let mut norm = normalize_v2([sp0[1] - sp1[1], sp1[0] - sp0[0]]);
        if sweep_angle_rad > 0.0_f32 {
            norm = [-norm[0], -norm[1]];
        }
        let d = -(norm[0] * sp0[0] + norm[1] * sp0[1]) + 0.5_f32;
        clip_plane0 = [norm[0], norm[1], d];
        clip_plane1 = [0.0_f32, 0.0_f32, 1.0_f32];
    }

    if input.is_stroke && inner_radius < -SK_SCALAR_HALF {
        inner_radius = -SK_SCALAR_HALF;
        local_inner_radius = 0.0_f32;
    }

    inner_radius /= outer_radius;

    CircularArcInstance {
        center_scales: [
            local_center[0],
            local_center[1],
            local_outer_radius,
            local_inner_radius,
        ],
        radii_and_flags: [outer_radius, inner_radius, flags],
        geo_clip_plane,
        frag_clip_plane0: clip_plane0,
        frag_clip_plane1: clip_plane1,
        in_round_cap_pos: [
            round_cap_pos0[0],
            round_cap_pos0[1],
            round_cap_pos1[0],
            round_cap_pos1[1],
        ],
        in_round_cap_radius: round_cap_radius,
        depth: input.depth,
        ssbo_index: input.ssbo_index,
        mat: extract_local_to_device_3x3(&input.m),
    }
}

// ============================================================================
// CoverBoundsRenderStep
// ============================================================================

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct CoverBoundsInstance {
    pub bounds: [f32; 4],
    pub depth: f32,
    pub ssbo_index: u32,
    pub mat: [f32; 9],
}

/// Exact port of `CoverBoundsRenderStep::writeVertices`.
pub fn cover_bounds_instance(
    is_inverted_shape: bool,
    scissor: IRect,
    styled_bounds: FloatRect,
    m: &[f32; 16],
    depth: f32,
    ssbo_index: u32,
) -> CoverBoundsInstance {
    let bounds = if is_inverted_shape {
        [
            scissor.right as f32,
            scissor.bottom as f32,
            scissor.left as f32,
            scissor.top as f32,
        ]
    } else {
        [
            styled_bounds.left,
            styled_bounds.top,
            styled_bounds.right,
            styled_bounds.bottom,
        ]
    };

    CoverBoundsInstance {
        bounds,
        depth,
        ssbo_index,
        mat: extract_local_to_device_3x3(m),
    }
}

// ============================================================================
// CoverageMaskRenderStep
// ============================================================================

/// Exact port of `get_device_translation(const SkM44& localToDevice)` in `CoverageMaskRenderStep.cpp`.
pub fn coverage_mask_device_translation(local_to_device: &[f32; 16]) -> [f32; 2] {
    let m00 = m44_rc(local_to_device, 0, 0);
    let m01 = m44_rc(local_to_device, 0, 1);
    let m10 = m44_rc(local_to_device, 1, 0);
    let m11 = m44_rc(local_to_device, 1, 1);

    let det = m00 * m11 - m01 * m10;
    if det.abs() <= SK_SCALAR_NEARLY_ZERO {
        return [0.0_f32, 0.0_f32];
    }

    let tx = m44_rc(local_to_device, 0, 3);
    let ty = m44_rc(local_to_device, 1, 3);
    let inv0 = m11 * tx;
    let inv1 = -m10 * tx;
    let inv2 = -m01 * ty;
    let inv3 = m00 * ty;
    [(inv0 + inv2) / det, (inv1 + inv3) / det]
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct CoverageMaskInstance {
    pub draw_bounds: [f32; 4],
    pub mask_bounds_unorm16: [u16; 4],
    pub device_origin: [f32; 2],
    pub depth: f32,
    pub ssbo_index: u32,
    pub mat: [f32; 9],
}

/// Exact port of `CoverageMaskRenderStep::writeVertices`.
#[allow(clippy::too_many_arguments)]
pub fn coverage_mask_instance(
    mask_to_device: &[f32; 16],
    mask_bounds_in: FloatRect,
    draw_bounds_in: FloatRect,
    inverted: bool,
    texture_origin: [i32; 2],
    proxy_dims: [i32; 2],
    local_to_device: &[f32; 16],
    depth: f32,
    ssbo_index: u32,
) -> CoverageMaskInstance {
    let mut device_origin = coverage_mask_device_translation(mask_to_device);

    let mut mask_bounds = [
        mask_bounds_in.left,
        mask_bounds_in.top,
        mask_bounds_in.right,
        mask_bounds_in.bottom,
    ];
    let mut draw_bounds: [f32; 4];

    if inverted {
        draw_bounds = [
            draw_bounds_in.left - device_origin[0],
            draw_bounds_in.top - device_origin[1],
            draw_bounds_in.right - device_origin[0],
            draw_bounds_in.bottom - device_origin[1],
        ];
        let empty_mask = mask_bounds == [0.0_f32; 4];
        if empty_mask {
            mask_bounds = [0.0_f32, 0.0_f32, 0.5_f32, 0.5_f32];
        } else {
            mask_bounds[0] -= 0.5_f32;
            mask_bounds[1] -= 0.5_f32;
            mask_bounds[2] += 0.5_f32;
            mask_bounds[3] += 0.5_f32;
        }
        // RBLT shuffle
        mask_bounds = [mask_bounds[2], mask_bounds[3], mask_bounds[0], mask_bounds[1]];
    } else {
        draw_bounds = mask_bounds;
        // maskBounds -= {-0.5, -0.5, 0.5, 0.5}
        mask_bounds[0] += 0.5_f32;
        mask_bounds[1] += 0.5_f32;
        mask_bounds[2] -= 0.5_f32;
        mask_bounds[3] -= 0.5_f32;
    }

    let tex_origin = [texture_origin[0] as f32, texture_origin[1] as f32];
    mask_bounds[0] += tex_origin[0];
    mask_bounds[1] += tex_origin[1];
    mask_bounds[2] += tex_origin[0];
    mask_bounds[3] += tex_origin[1];

    draw_bounds[0] += tex_origin[0];
    draw_bounds[1] += tex_origin[1];
    draw_bounds[2] += tex_origin[0];
    draw_bounds[3] += tex_origin[1];

    device_origin[0] -= tex_origin[0];
    device_origin[1] -= tex_origin[1];

    let inv_w = 1.0_f32 / (proxy_dims[0] as f32);
    let inv_h = 1.0_f32 / (proxy_dims[1] as f32);

    draw_bounds[0] *= inv_w;
    draw_bounds[1] *= inv_h;
    draw_bounds[2] *= inv_w;
    draw_bounds[3] *= inv_h;

    mask_bounds[0] *= inv_w;
    mask_bounds[1] *= inv_h;
    mask_bounds[2] *= inv_w;
    mask_bounds[3] *= inv_h;

    device_origin[0] *= inv_w;
    device_origin[1] *= inv_h;

    let mask_bounds_unorm16 = [
        (65535.0_f32 * mask_bounds[0] + 0.5_f32) as u16,
        (65535.0_f32 * mask_bounds[1] + 0.5_f32) as u16,
        (65535.0_f32 * mask_bounds[2] + 0.5_f32) as u16,
        (65535.0_f32 * mask_bounds[3] + 0.5_f32) as u16,
    ];

    CoverageMaskInstance {
        draw_bounds,
        mask_bounds_unorm16,
        device_origin,
        depth,
        ssbo_index,
        mat: extract_local_to_device_3x3(local_to_device),
    }
}

/// Output of `CoverageMaskRenderStep::writeUniformsAndTextures`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct CoverageMaskUniforms {
    /// Row-major 3x3 matrix matching `SkMatrix` storage (`[scaleX, skewX, transX, skewY, scaleY, transY, persp0, persp1, persp2]`).
    pub mask_to_device_remainder_m33: [f32; 9],
    /// `true` -> `SkFilterMode::kNearest`, `false` -> `SkFilterMode::kLinear`.
    pub pixel_aligned: bool,
}

/// Exact port of `CoverageMaskRenderStep::writeUniformsAndTextures` math.
pub fn coverage_mask_uniforms(
    mask_to_device: &[f32; 16],
    proxy_dims: [i32; 2],
) -> CoverageMaskUniforms {
    let device_origin = coverage_mask_device_translation(mask_to_device);

    // SkM44::asM33() produces row-major 3x3:
    // [rc(0,0), rc(0,1), rc(0,3),
    //  rc(1,0), rc(1,1), rc(1,3),
    //  rc(3,0), rc(3,1), rc(3,3)]
    let mut m = [
        m44_rc(mask_to_device, 0, 0),
        m44_rc(mask_to_device, 0, 1),
        m44_rc(mask_to_device, 0, 3),
        m44_rc(mask_to_device, 1, 0),
        m44_rc(mask_to_device, 1, 1),
        m44_rc(mask_to_device, 1, 3),
        m44_rc(mask_to_device, 3, 0),
        m44_rc(mask_to_device, 3, 1),
        m44_rc(mask_to_device, 3, 3),
    ];

    // preTranslate(-device_origin.x, -device_origin.y):
    // col2 += col0 * dx + col1 * dy
    let dx = -device_origin[0];
    let dy = -device_origin[1];
    m[2] += m[0] * dx + m[1] * dy;
    m[5] += m[3] * dx + m[4] * dy;
    m[8] += m[6] * dx + m[7] * dy;

    let is_identity = m[0] == 1.0
        && m[1] == 0.0
        && m[2] == 0.0
        && m[3] == 0.0
        && m[4] == 1.0
        && m[5] == 0.0
        && m[6] == 0.0
        && m[7] == 0.0
        && m[8] == 1.0;
    let pixel_aligned = is_identity
        && device_origin[0] == (device_origin[0] + SK_SCALAR_NEARLY_ZERO).floor()
        && device_origin[1] == (device_origin[1] + SK_SCALAR_NEARLY_ZERO).floor();

    // preScale(w, h): col0 *= w, col1 *= h
    let sx = proxy_dims[0] as f32;
    let sy = proxy_dims[1] as f32;
    m[0] *= sx;
    m[3] *= sx;
    m[6] *= sx;
    m[1] *= sy;
    m[4] *= sy;
    m[7] *= sy;

    CoverageMaskUniforms {
        mask_to_device_remainder_m33: m,
        pixel_aligned,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const IDENTITY_M44: [f32; 16] = [
        1.0, 0.0, 0.0, 0.0,
        0.0, 1.0, 0.0, 0.0,
        0.0, 0.0, 1.0, 0.0,
        0.0, 0.0, 0.0, 1.0,
    ];

    #[test]
    fn analytic_blur_and_rrect_blur_buffers() {
        let verts = analytic_blur_vertices(FloatRect::new(1.0, 2.0, 5.0, 8.0), 42);
        assert_eq!(verts.len(), 6);
        assert_eq!(verts[0], AnalyticBlurVertex { x: 1.0, y: 2.0, ssbo_index: 42 });
        assert_eq!(verts[4], AnalyticBlurVertex { x: 5.0, y: 8.0, ssbo_index: 42 });
        assert!(analytic_blur_use_linear_filter(0));
        assert!(!analytic_blur_use_linear_filter(1));

        let rb_verts = analytic_rrect_blur_static_vertices();
        let rb_idx = analytic_rrect_blur_static_indices();
        assert_eq!(rb_verts.len(), ANALYTIC_RRECT_BLUR_VERTEX_COUNT);
        assert_eq!(rb_idx.len(), ANALYTIC_RRECT_BLUR_INDEX_COUNT);
        // Check corner safe edge bits on middle cells
        assert!(rb_verts.iter().any(|v| (v.cell_id & (1 << 28)) != 0));
        assert!(rb_verts.iter().any(|v| (v.cell_id & (1 << 29)) != 0));
        assert!(rb_verts.iter().any(|v| (v.cell_id & (1 << 30)) != 0));
        assert!(rb_verts.iter().any(|v| (v.cell_id & (1 << 31)) != 0));

        let inst = analytic_rrect_blur_instance(
            FloatRect::new(0.0, 0.0, 100.0, 100.0),
            [[10.0, 10.0]; 4],
            6.0,
            6.0,
            false,
            &IDENTITY_M44,
            0.5,
            7,
        );
        assert_eq!(inst.can_saturate_edge, 0b1111);
        assert_eq!(inst.x_bounds, [-6.0, 6.0, 16.0, 84.0, 94.0, 106.0]);

        let u = analytic_rrect_blur_uniforms(
            FloatRect::new(0.0, 0.0, 100.0, 100.0),
            [[10.0, 10.0]; 4],
            [2.0, 2.0],
            false,
            [0.0, 0.0],
        );
        assert_eq!(u.blur_radius, [6.0, 6.0]);
        assert_eq!(u.do_fast_path, 1.0);
        assert_eq!(u.circle_params, [-1.0, 0.0]);
    }

    #[test]
    fn analytic_rrect_and_per_edge_aa_quad() {
        let ar_v = analytic_rrect_static_vertices();
        let ar_i = analytic_rrect_static_indices();
        assert_eq!(ar_v.len(), 36);
        assert_eq!(ar_i.len(), 73);

        // Filled rect -> edge flags all -1, xs = [L,R,R,L], ys = [T,T,B,B]
        let inp = AnalyticRRectInput {
            kind: AnalyticRRectGeomKind::ShapeRect,
            is_stroke: false,
            stroke_half_width: 0.0,
            stroke_join_limit: 0.0,
            stroke_cap: PaintCap::Butt,
            bounds: FloatRect::new(10.0, 20.0, 110.0, 120.0),
            local_aa_radius: 0.5,
            x_radii: [0.0; 4],
            y_radii: [0.0; 4],
            rrect_is_rect: false,
            line: [0.0; 4],
            quad_is_rect: false,
            quad_edge_flags: 0,
            quad_xs: [0.0; 4],
            quad_ys: [0.0; 4],
            m: IDENTITY_M44,
            depth: 0.25,
            ssbo_index: 9,
        };
        let inst = analytic_rrect_instance(&inp);
        assert_eq!(inst.x_radii_or_flags, [-1.0; 4]);
        assert_eq!(inst.radii_or_quad_xs, [10.0, 110.0, 110.0, 10.0]);
        assert_eq!(inst.ltrb_or_quad_ys, [20.0, 20.0, 120.0, 120.0]);
        assert_eq!(inst.center, [60.0, 70.0, SOLID_INTERIOR, 0.5]);

        // PerEdgeAAQuad CCW flip test
        let qv = per_edge_aa_quad_static_vertices();
        let qi = per_edge_aa_quad_static_indices();
        assert_eq!(qv.len(), 16);
        assert_eq!(qi.len(), 29);

        // CCW quad: (10,0) -> (0,0) -> (0,10) -> (10,10)
        let ccw_inst = per_edge_aa_quad_instance(
            false,
            aa_flags::LEFT | aa_flags::TOP,
            [10.0, 0.0, 0.0, 10.0],
            [0.0, 0.0, 10.0, 10.0],
            &IDENTITY_M44,
            0.5,
            1,
        );
        // Left and Right swapped -> [0, 255, 255, 0], xs swapped [0,10,10,0]
        assert_eq!(ccw_inst.edge_flags, [0, 255, 255, 0]);
        assert_eq!(ccw_inst.quad_xs, [0.0, 10.0, 10.0, 0.0]);
    }

    #[test]
    fn circular_arc_cover_bounds_and_coverage_mask() {
        let arc_v = circular_arc_static_vertices();
        assert_eq!(arc_v.len(), 18);

        let arc_inst = circular_arc_instance(&CircularArcInput {
            oval: FloatRect::new(0.0, 0.0, 100.0, 100.0),
            start_angle_deg: 0.0,
            sweep_angle_deg: 90.0,
            is_wedge: true,
            is_stroke: false,
            stroke_half_width: 0.0,
            stroke_cap: PaintCap::Butt,
            m: IDENTITY_M44,
            max_scale_factor: 1.0,
            depth: 0.5,
            ssbo_index: 3,
        });
        assert_eq!(arc_inst.center_scales, [50.0, 50.0, 50.0, 0.0]);
        assert_eq!(arc_inst.radii_and_flags[0], 50.5);
        assert_eq!(arc_inst.radii_and_flags[2], 1.0);

        let cb_inv = cover_bounds_instance(
            true,
            IRect::new(10, 20, 30, 40),
            FloatRect::new(0.0, 0.0, 100.0, 100.0),
            &IDENTITY_M44,
            0.75,
            5,
        );
        assert_eq!(cb_inv.bounds, [30.0, 40.0, 10.0, 20.0]);

        let mut trans_m = IDENTITY_M44;
        trans_m[12] = 12.0;
        trans_m[13] = 24.0;
        let cm_u = coverage_mask_uniforms(&trans_m, [512, 256]);
        assert!(cm_u.pixel_aligned);
        assert_eq!(cm_u.mask_to_device_remainder_m33[0], 512.0);
        assert_eq!(cm_u.mask_to_device_remainder_m33[4], 256.0);
        assert_eq!(cm_u.mask_to_device_remainder_m33[2], 0.0);

        let cm_inst = coverage_mask_instance(
            &trans_m,
            FloatRect::new(0.0, 0.0, 64.0, 64.0),
            FloatRect::new(0.0, 0.0, 64.0, 64.0),
            false,
            [16, 32],
            [512, 256],
            &IDENTITY_M44,
            0.5,
            11,
        );
        assert_eq!(cm_inst.device_origin, [(12.0 - 16.0) / 512.0, (24.0 - 32.0) / 256.0]);
    }
}
