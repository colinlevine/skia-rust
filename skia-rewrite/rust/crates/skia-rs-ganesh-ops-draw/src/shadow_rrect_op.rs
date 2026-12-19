//! Safe Rust port of `src/gpu/ganesh/ops/ShadowRRectOp.cpp`.

use crate::{
    matrix_map_rect, matrix_scale_x, matrix_skew_x, point_normalize, sk_scalar_round_to_int,
    IndexSink, VertexSink, SCALAR_SQRT2,
};
use skia_rs_geometry::{Matrix, Point, Rect};

/// Matches `gFillCircleIndices` in `ShadowRRectOp.cpp`.
pub const FILL_CIRCLE_INDICES: [u16; 24] = [
    0, 1, 8, 1, 2, 8, 2, 3, 8, 3, 4, 8, 4, 5, 8, 5, 6, 8, 6, 7, 8, 7, 0, 8,
];

/// Matches `gStrokeCircleIndices` in `ShadowRRectOp.cpp`.
pub const STROKE_CIRCLE_INDICES: [u16; 48] = [
    0, 1, 9, 0, 9, 8, 1, 2, 10, 1, 10, 9, 2, 3, 11, 2, 11, 10, 3, 4, 12, 3, 12, 11,
    4, 5, 13, 4, 13, 12, 5, 6, 14, 5, 14, 13, 6, 7, 15, 6, 15, 14, 7, 0, 8, 7, 8, 15,
];

pub const VERTS_PER_FILL_CIRCLE: i32 = 9;
pub const VERTS_PER_STROKE_CIRCLE: i32 = 16;

/// Matches `gRRectIndices` in `ShadowRRectOp.cpp` (102 entries total).
pub const RRECT_INDICES: [u16; 102] = [
    // Overstroke quads (24)
    0, 6, 25, 0, 25, 24, 6, 18, 27, 6, 27, 25, 18, 12, 26, 18, 26, 27, 12, 0, 24, 12, 24, 26,
    // Corners (48)
    0, 1, 2, 0, 2, 3, 0, 3, 4, 0, 4, 5,
    6, 11, 10, 6, 10, 9, 6, 9, 8, 6, 8, 7,
    12, 17, 16, 12, 16, 15, 12, 15, 14, 12, 14, 13,
    18, 19, 20, 18, 20, 21, 18, 21, 22, 18, 22, 23,
    // Edges (24)
    0, 5, 11, 0, 11, 6, 6, 7, 19, 6, 19, 18, 18, 23, 17, 18, 17, 12, 12, 13, 1, 12, 1, 0,
    // Fill quad (6)
    0, 6, 18, 0, 18, 12,
];

pub const INDICES_PER_OVERSTROKE_RRECT: usize = 102 - 6; // 96
pub const INDICES_PER_STROKE_RRECT: usize = 96 - 24; // 72
pub const INDICES_PER_FILL_RRECT: usize = 72 + 6; // 78
pub const VERTS_PER_STROKE_RRECT: i32 = 24;
pub const VERTS_PER_OVERSTROKE_RRECT: i32 = 28;
pub const VERTS_PER_FILL_RRECT: i32 = 24;

/// Matches `RRectType` in `ShadowRRectOp.cpp`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum ShadowRRectType {
    Fill = 0,
    Stroke = 1,
    Overstroke = 2,
}

impl ShadowRRectType {
    pub fn from_i32(v: i32) -> Self {
        match v {
            0 => Self::Fill,
            1 => Self::Stroke,
            _ => Self::Overstroke,
        }
    }

    #[inline]
    pub fn vert_count(self) -> i32 {
        match self {
            Self::Fill => VERTS_PER_FILL_RRECT,
            Self::Stroke => VERTS_PER_STROKE_RRECT,
            Self::Overstroke => VERTS_PER_OVERSTROKE_RRECT,
        }
    }

    #[inline]
    pub fn index_count(self) -> usize {
        match self {
            Self::Fill => INDICES_PER_FILL_RRECT,
            Self::Stroke => INDICES_PER_STROKE_RRECT,
            Self::Overstroke => INDICES_PER_OVERSTROKE_RRECT,
        }
    }

    #[inline]
    pub fn indices(self) -> &'static [u16] {
        match self {
            Self::Fill => &RRECT_INDICES[24..24 + INDICES_PER_FILL_RRECT],
            Self::Stroke => &RRECT_INDICES[24..24 + INDICES_PER_STROKE_RRECT],
            Self::Overstroke => &RRECT_INDICES[0..INDICES_PER_OVERSTROKE_RRECT],
        }
    }
}

/// Geometry descriptor for one shadow circular rrect/circle instance.
#[derive(Clone, Copy, Debug)]
pub struct ShadowGeometry {
    pub color: u32,
    pub outer_radius: f32,
    pub umbra_inset: f32,
    pub inner_radius: f32,
    pub blur_radius: f32,
    pub dev_bounds: Rect,
    pub rrect_type: ShadowRRectType,
    pub is_circle: bool,
}

/// Computes `ShadowGeometry`, `vert_count`, and `index_count` matching
/// `ShadowCircularRRectOp::ShadowCircularRRectOp`.
pub fn shadow_classify_geometry(
    color: u32,
    dev_rect: Rect,
    dev_radius: f32,
    is_circle: bool,
    blur_radius: f32,
    inset_width: f32,
) -> (ShadowGeometry, i32, i32) {
    let mut inner_radius = 0.0_f32;
    let outer_radius = dev_radius;
    let umbra_inset = if is_circle { 0.0 } else { outer_radius.max(blur_radius) };

    let mut rrect_type = ShadowRRectType::Fill;
    if is_circle {
        inner_radius = dev_radius - inset_width;
        rrect_type = if inner_radius > 0.0 {
            ShadowRRectType::Stroke
        } else {
            ShadowRRectType::Fill
        };
    } else if inset_width <= 0.5 * dev_rect.width().min(dev_rect.height()) {
        inner_radius = (inset_width - umbra_inset).max(0.0);
        rrect_type = if inner_radius > 0.0 {
            ShadowRRectType::Overstroke
        } else {
            ShadowRRectType::Stroke
        };
    }

    let (vert_count, index_count) = if is_circle {
        let stroked = rrect_type == ShadowRRectType::Stroke;
        (
            if stroked { VERTS_PER_STROKE_CIRCLE } else { VERTS_PER_FILL_CIRCLE },
            if stroked {
                STROKE_CIRCLE_INDICES.len() as i32
            } else {
                FILL_CIRCLE_INDICES.len() as i32
            },
        )
    } else {
        (rrect_type.vert_count(), rrect_type.index_count() as i32)
    };

    let geo = ShadowGeometry {
        color,
        outer_radius,
        umbra_inset,
        inner_radius,
        blur_radius,
        dev_bounds: dev_rect,
        rrect_type,
        is_circle,
    };
    (geo, vert_count, index_count)
}

/// Computes `(scaled_bounds, scaled_radius, scaled_inset_width)` matching `ShadowRRectOp::Make`.
pub fn shadow_scale_params(
    view_matrix: &Matrix,
    rrect_bounds: Rect,
    simple_radius_x: f32,
    inset_width: f32,
) -> Option<(Rect, f32, f32)> {
    let bounds = matrix_map_rect(view_matrix, rrect_bounds);
    let matrix_factor = matrix_scale_x(view_matrix) + matrix_skew_x(view_matrix);
    let scaled_radius = (simple_radius_x * matrix_factor).abs();
    let scaled_inset_width = (inset_width * matrix_factor).abs();
    if scaled_inset_width <= 0.0 {
        return None;
    }
    Some((bounds, scaled_radius, scaled_inset_width))
}

/// Generates the 128-byte Gaussian falloff LUT matching `create_falloff_texture` in `ShadowRRectOp.cpp`.
pub fn shadow_generate_falloff_lut() -> [u8; 128] {
    let mut lut = [0u8; 128];
    for (i, slot) in lut.iter_mut().enumerate() {
        let d = 1.0_f32 - (i as f32) / 127.0_f32;
        let v = sk_scalar_round_to_int(((-4.0_f32 * d * d).exp() - 0.018_f32) * 255.0_f32);
        *slot = v as u8;
    }
    lut
}

/// Writes circle shadow vertices (`CircleVertex`: fPos[2], fColor u32, fOffset[2], fDistanceCorrection f32 = 24 bytes)
/// and indices offset by `start_vertex`.
pub fn shadow_emit_circle<W: VertexSink, I: IndexSink>(
    geo: &ShadowGeometry,
    start_vertex: u16,
    verts: &mut W,
    indices: &mut I,
) -> i32 {
    let is_stroked = geo.rrect_type == ShadowRRectType::Stroke;
    let color = geo.color;
    let outer_radius = geo.outer_radius;
    let norm_inner_radius = geo.inner_radius / outer_radius;
    let distance_correction = outer_radius / geo.blur_radius;
    let center = Point::new(geo.dev_bounds.center_x(), geo.dev_bounds.center_y());
    let half_width = 0.5 * geo.dev_bounds.width();
    let oct_offset: f32 = 0.41421356237;

    let outer_offsets: [(f32, f32); 8] = [
        (-oct_offset, -1.0),
        (oct_offset, -1.0),
        (1.0, -oct_offset),
        (1.0, oct_offset),
        (oct_offset, 1.0),
        (-oct_offset, 1.0),
        (-1.0, oct_offset),
        (-1.0, -oct_offset),
    ];

    for (ox, oy) in outer_offsets {
        verts.write_f32(center.x + ox * half_width);
        verts.write_f32(center.y + oy * half_width);
        verts.write_u32(color);
        verts.write_f32(ox);
        verts.write_f32(oy);
        verts.write_f32(distance_correction);
    }

    if is_stroked {
        let c: f32 = 0.923579533;
        let s: f32 = 0.382683432;
        let r = geo.inner_radius;
        let inner_dirs: [(f32, f32); 8] = [
            (-s, -c),
            (s, -c),
            (c, -s),
            (c, s),
            (s, c),
            (-s, c),
            (-c, s),
            (-c, -s),
        ];
        for (dx, dy) in inner_dirs {
            verts.write_f32(center.x + dx * r);
            verts.write_f32(center.y + dy * r);
            verts.write_u32(color);
            verts.write_f32(dx * norm_inner_radius);
            verts.write_f32(dy * norm_inner_radius);
            verts.write_f32(distance_correction);
        }
        indices.extend_offset(&STROKE_CIRCLE_INDICES, start_vertex);
        VERTS_PER_STROKE_CIRCLE
    } else {
        verts.write_f32(center.x);
        verts.write_f32(center.y);
        verts.write_u32(color);
        verts.write_f32(0.0);
        verts.write_f32(0.0);
        verts.write_f32(distance_correction);
        indices.extend_offset(&FILL_CIRCLE_INDICES, start_vertex);
        VERTS_PER_FILL_CIRCLE
    }
}

/// Writes rrect shadow vertices and indices offset by `start_vertex`.
pub fn shadow_emit_rrect<W: VertexSink, I: IndexSink>(
    geo: &ShadowGeometry,
    start_vertex: u16,
    verts: &mut W,
    indices: &mut I,
) -> i32 {
    let color = geo.color;
    let outer_radius = geo.outer_radius;
    let bounds = geo.dev_bounds;
    let min_dim = 0.5 * bounds.width().min(bounds.height());
    let umbra_inset = geo.umbra_inset.min(min_dim);

    let x_inner = [
        bounds.left + umbra_inset,
        bounds.right - umbra_inset,
        bounds.left + umbra_inset,
        bounds.right - umbra_inset,
    ];
    let x_mid = [
        bounds.left + outer_radius,
        bounds.right - outer_radius,
        bounds.left + outer_radius,
        bounds.right - outer_radius,
    ];
    let x_outer = [bounds.left, bounds.right, bounds.left, bounds.right];
    let y_inner = [
        bounds.top + umbra_inset,
        bounds.top + umbra_inset,
        bounds.bottom - umbra_inset,
        bounds.bottom - umbra_inset,
    ];
    let y_mid = [
        bounds.top + outer_radius,
        bounds.top + outer_radius,
        bounds.bottom - outer_radius,
        bounds.bottom - outer_radius,
    ];
    let y_outer = [bounds.top, bounds.top, bounds.bottom, bounds.bottom];

    let mut outer_vec = Point::new(outer_radius - umbra_inset, -outer_radius - umbra_inset);
    point_normalize(&mut outer_vec);
    let diag_val = umbra_inset / (SCALAR_SQRT2 * (outer_radius - umbra_inset) - outer_radius);
    let diag_vec = Point::new(diag_val, diag_val);
    let distance_correction = umbra_inset / geo.blur_radius;

    let mut push_vert = |px: f32, py: f32, ox: f32, oy: f32| {
        verts.write_f32(px);
        verts.write_f32(py);
        verts.write_u32(color);
        verts.write_f32(ox);
        verts.write_f32(oy);
        verts.write_f32(distance_correction);
    };

    for i in 0..4 {
        push_vert(x_inner[i], y_inner[i], 0.0, 0.0);
        push_vert(x_outer[i], y_inner[i], 0.0, -1.0);
        push_vert(x_outer[i], y_mid[i], outer_vec.x, outer_vec.y);
        push_vert(x_outer[i], y_outer[i], diag_vec.x, diag_vec.y);
        push_vert(x_mid[i], y_outer[i], outer_vec.x, outer_vec.y);
        push_vert(x_inner[i], y_outer[i], 0.0, -1.0);
    }

    if geo.rrect_type == ShadowRRectType::Overstroke {
        let inset = umbra_inset + geo.inner_radius;
        push_vert(bounds.left + inset, bounds.top + inset, 0.0, 0.0);
        push_vert(bounds.right - inset, bounds.top + inset, 0.0, 0.0);
        push_vert(bounds.left + inset, bounds.bottom - inset, 0.0, 0.0);
        push_vert(bounds.right - inset, bounds.bottom - inset, 0.0, 0.0);
    }

    indices.extend_offset(geo.rrect_type.indices(), start_vertex);

    geo.rrect_type.vert_count()
}

/// Checks if two `ShadowCircularRRectOp`s can be combined without index/vertex overflow.
#[inline]
pub fn shadow_can_combine(
    vert_count_a: i32,
    index_count_a: i32,
    vert_count_b: i32,
    index_count_b: i32,
) -> bool {
    index_count_a <= i32::MAX - index_count_b
        && vert_count_a <= (u16::MAX as i32) - vert_count_b
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{SliceIndexWriter, SliceVertexWriter, VertexBufWriter};

    #[test]
    fn test_falloff_lut_monotonic() {
        let lut = shadow_generate_falloff_lut();
        assert_eq!(lut[0], 0);
        assert!(lut[127] >= 250);
        for i in 1..128 {
            assert!(lut[i] >= lut[i - 1]);
        }
    }

    #[test]
    fn test_circle_and_rrect_emission_counts() {
        let (geo_c, vc, ic) = shadow_classify_geometry(
            0x80000000,
            Rect::from_ltrb(0.0, 0.0, 100.0, 100.0),
            50.0,
            true,
            10.0,
            20.0,
        );
        assert_eq!(geo_c.rrect_type, ShadowRRectType::Stroke);
        let mut vb = VertexBufWriter::new();
        let mut ib = Vec::new();
        let emitted = shadow_emit_circle(&geo_c, 0, &mut vb, &mut ib);
        assert_eq!(emitted, vc);
        assert_eq!(vb.len(), (vc as usize) * 24);
        assert_eq!(ib.len(), ic as usize);

        let (geo_r, vr, ir) = shadow_classify_geometry(
            0x80000000,
            Rect::from_ltrb(0.0, 0.0, 100.0, 100.0),
            10.0,
            false,
            5.0,
            25.0,
        );
        assert_eq!(geo_r.rrect_type, ShadowRRectType::Overstroke);
        let mut vb2 = VertexBufWriter::new();
        let mut ib2 = Vec::new();
        let emitted_r = shadow_emit_rrect(&geo_r, 0, &mut vb2, &mut ib2);
        assert_eq!(emitted_r, vr);
        assert_eq!(vb2.len(), (vr as usize) * 24);
        assert_eq!(ib2.len(), ir as usize);

        // Verify zero-alloc direct-slice writers match byte-for-byte
        let mut raw_v = [0u8; 28 * 24];
        let mut raw_i = [0u16; 96];
        let mut sv = SliceVertexWriter::new(&mut raw_v);
        let mut si = SliceIndexWriter::new(&mut raw_i);
        assert_eq!(shadow_emit_rrect(&geo_r, 0, &mut sv, &mut si), vr);
        assert_eq!(sv.as_slice(), vb2.as_slice());
        assert_eq!(si.as_slice(), ib2.as_slice());
    }
}
