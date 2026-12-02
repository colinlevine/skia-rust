//! Safe Rust port of `src/gpu/graphite/geom/Shape.cpp`.

use skia_rs_geometry::{Point, RRect, Rect as SkRect};
use skia_rs_path::builder::draw_arc_is_convex;
use skia_rs_path::stroke::StrokeRec;
use skia_rs_path::{ArcType, Cap, FillType, Join};

use crate::align4_usize;
use crate::rect::GraphiteRect;

/// Matches `skgpu::graphite::Shape::Type`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ShapeType {
    Empty = 0,
    Line = 1,
    Rect = 2,
    RRect = 3,
    Arc = 4,
    Path = 5,
}

impl ShapeType {
    #[inline]
    pub const fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Empty,
            1 => Self::Line,
            2 => Self::Rect,
            3 => Self::RRect,
            4 => Self::Arc,
            _ => Self::Path,
        }
    }
}

/// Matches `kMaxKeyFromDataVerbCnt = 10` in `Shape.cpp`.
pub const MAX_KEY_FROM_DATA_VERB_CNT: usize = 10;

/// Representation of `SkArc` fields for pure-Rust shape logic.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ArcData {
    pub oval: SkRect,
    pub start_angle: f32,
    pub sweep_angle: f32,
    pub is_wedge: bool,
}

/// Computes `Shape::bounds()` for non-path shapes.
#[inline]
pub fn non_path_bounds(
    shape_type: ShapeType,
    rect: GraphiteRect,
    rrect: &RRect,
    arc: &ArcData,
) -> GraphiteRect {
    match shape_type {
        ShapeType::Empty => GraphiteRect::new(0.0, 0.0, 0.0, 0.0),
        ShapeType::Line => rect.make_sorted(),
        ShapeType::Rect => rect,
        ShapeType::RRect => GraphiteRect::from_sk_rect(rrect.rect),
        ShapeType::Arc => GraphiteRect::from_sk_rect(arc.oval),
        ShapeType::Path => GraphiteRect::new(0.0, 0.0, 0.0, 0.0),
    }
}

/// Computes `Shape::conservativeContains(const Rect&)` for non-path, non-wedge-arc shapes.
#[inline]
pub fn non_path_conservative_contains_rect(
    shape_type: ShapeType,
    shape_rect: GraphiteRect,
    rrect: &RRect,
    query: GraphiteRect,
) -> bool {
    match shape_type {
        ShapeType::Empty | ShapeType::Line | ShapeType::Arc => false,
        ShapeType::Rect => shape_rect.contains(query),
        ShapeType::RRect => rrect.contains_rect(query.as_sk_rect()),
        ShapeType::Path => false,
    }
}

/// Computes `Shape::conservativeContains(float2)` for non-path shapes.
#[inline]
pub fn non_path_conservative_contains_point(
    shape_type: ShapeType,
    shape_rect: GraphiteRect,
    rrect: &RRect,
    x: f32,
    y: f32,
) -> bool {
    match shape_type {
        ShapeType::Empty | ShapeType::Line | ShapeType::Arc => false,
        ShapeType::Rect => shape_rect.contains(GraphiteRect::point(x, y)),
        ShapeType::RRect => rrect.contains_point(Point::new(x, y)),
        ShapeType::Path => false,
    }
}

/// Computes `Shape::convex(bool simpleFill)`.
/// For `ShapeType::Path`, pass `path_is_convex` and `path_last_contour_closed`.
#[inline]
pub fn is_convex(
    shape_type: ShapeType,
    simple_fill: bool,
    arc_sweep_angle: f32,
    arc_is_wedge: bool,
    path_is_convex: bool,
    path_last_contour_closed: bool,
) -> bool {
    match shape_type {
        ShapeType::Path => (simple_fill || path_last_contour_closed) && path_is_convex,
        ShapeType::Arc => {
            let arc_type = if arc_is_wedge {
                ArcType::Wedge
            } else {
                ArcType::Arc
            };
            draw_arc_is_convex(arc_sweep_angle, arc_type, simple_fill)
        }
        _ => true,
    }
}

/// Computes `Shape::getInflationRadius(join, miterLimit, cap, strokeWidth)`.
pub fn get_inflation_radius(
    shape_type: ShapeType,
    arc_is_wedge: bool,
    join: Join,
    miter_limit: f32,
    cap: Cap,
    stroke_width: f32,
) -> f32 {
    debug_assert!(miter_limit >= 0.0 && stroke_width > 0.0);
    let effective_miter_limit =
        if shape_type == ShapeType::Path || (shape_type == ShapeType::Arc && arc_is_wedge) {
            miter_limit
        } else {
            1.0
        };
    let effective_cap = if shape_type == ShapeType::Rect || shape_type == ShapeType::RRect {
        Cap::Butt
    } else {
        cap
    };
    StrokeRec::compute_inflation_radius(join, effective_miter_limit, effective_cap, stroke_width)
}

#[inline]
pub const fn noninverted_fill_type(ft: FillType) -> FillType {
    match ft {
        FillType::Winding | FillType::InverseWinding => FillType::Winding,
        FillType::EvenOdd | FillType::InverseEvenOdd => FillType::EvenOdd,
    }
}

/// Matches `Shape::stateKey(bool includeInverted)`.
#[inline]
pub fn state_key(
    shape_type: ShapeType,
    inverted: bool,
    path_fill_type: FillType,
    include_inverted: bool,
) -> u32 {
    let mut key = if include_inverted {
        if shape_type == ShapeType::Path {
            path_fill_type as u32
        } else if inverted {
            1
        } else {
            0
        }
    } else if shape_type == ShapeType::Path {
        noninverted_fill_type(path_fill_type) as u32
    } else {
        0
    };
    key |= (shape_type as u32) << 2;
    key
}

/// Matches `path_key_from_data_size` in `Shape.cpp`.
/// Returns `-1` if `verb_cnt > MAX_KEY_FROM_DATA_VERB_CNT`.
#[inline]
pub fn path_key_from_data_size(verb_cnt: usize, point_cnt: usize, conic_weight_cnt: usize) -> i32 {
    if verb_cnt > MAX_KEY_FROM_DATA_VERB_CNT {
        return -1;
    }
    (1 + (align4_usize(verb_cnt) >> 2) + 2 * point_cnt + conic_weight_cnt) as i32
}

/// Matches `write_path_key_from_data` in `Shape.cpp`.
/// Writes `path_key_from_data_size` u32 words into `out`.
pub fn write_path_key_from_data(
    verbs: &[u8],
    points: &[Point],
    conic_weights: &[f32],
    out: &mut [u32],
) -> usize {
    debug_assert!(verbs.len() <= MAX_KEY_FROM_DATA_VERB_CNT);
    debug_assert!(!points.is_empty() && !verbs.is_empty());

    let mut pos = 0;
    out[pos] = verbs.len() as u32;
    pos += 1;

    let verb_words = align4_usize(verbs.len()) >> 2;
    for w in 0..verb_words {
        let mut bytes = [0xDEu8; 4];
        for b in 0..4 {
            let idx = w * 4 + b;
            if idx < verbs.len() {
                bytes[b] = verbs[idx];
            }
        }
        out[pos] = u32::from_ne_bytes(bytes);
        pos += 1;
    }

    for pt in points {
        out[pos] = pt.x.to_bits();
        out[pos + 1] = pt.y.to_bits();
        pos += 2;
    }

    for &w in conic_weights {
        out[pos] = w.to_bits();
        pos += 1;
    }

    debug_assert_eq!(
        pos as i32,
        path_key_from_data_size(verbs.len(), points.len(), conic_weights.len())
    );
    pos
}

/// Matches `Shape::keySize()`.
pub fn key_size(
    shape_type: ShapeType,
    path_is_empty: bool,
    path_verb_cnt: usize,
    path_point_cnt: usize,
    path_conic_cnt: usize,
) -> u16 {
    let mut count: u16 = 1;
    match shape_type {
        ShapeType::Empty => {}
        ShapeType::Line => {
            count += 4; // sizeof(float4) / sizeof(u32)
        }
        ShapeType::Rect => {
            count += 4; // sizeof(Rect) / sizeof(u32)
        }
        ShapeType::RRect => {
            count += 12; // SkRRect::kSizeInMemory (48) / sizeof(u32)
        }
        ShapeType::Arc => {
            count += 7; // sizeof(SkArc) (28) / sizeof(u32)
        }
        ShapeType::Path => {
            if !path_is_empty {
                let data_key_size =
                    path_key_from_data_size(path_verb_cnt, path_point_cnt, path_conic_cnt);
                if data_key_size >= 0 {
                    count += data_key_size as u16;
                } else {
                    count += 2; // sizeof(uint64_t) / sizeof(uint32_t)
                }
            }
        }
    }
    count
}

/// Matches `Shape::writeKey(uint32_t* key, bool includeInverted)` for non-path shapes
/// and paths (using either verb/point/conic slices or generation ID).
#[allow(clippy::too_many_arguments)]
pub fn write_key(
    shape_type: ShapeType,
    inverted: bool,
    include_inverted: bool,
    rect: GraphiteRect,
    rrect: &RRect,
    arc: &ArcData,
    path_fill_type: FillType,
    path_is_empty: bool,
    path_verbs: &[u8],
    path_points: &[Point],
    path_conics: &[f32],
    path_gen_id: u64,
    out: &mut [u32],
) -> usize {
    let mut pos = 0;
    out[pos] = state_key(shape_type, inverted, path_fill_type, include_inverted);
    pos += 1;

    match shape_type {
        ShapeType::Empty => {}
        ShapeType::Line => {
            let line = rect.ltrb();
            for v in line {
                out[pos] = v.to_bits();
                pos += 1;
            }
        }
        ShapeType::Rect => {
            for v in rect.vals {
                out[pos] = v.to_bits();
                pos += 1;
            }
        }
        ShapeType::RRect => {
            let mut bytes = [0u8; 48];
            rrect.write_to_bytes(&mut bytes);
            for chunk in bytes.chunks_exact(4) {
                out[pos] = u32::from_ne_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
                pos += 1;
            }
        }
        ShapeType::Arc => {
            out[pos] = arc.oval.left.to_bits();
            out[pos + 1] = arc.oval.top.to_bits();
            out[pos + 2] = arc.oval.right.to_bits();
            out[pos + 3] = arc.oval.bottom.to_bits();
            out[pos + 4] = arc.start_angle.to_bits();
            out[pos + 5] = arc.sweep_angle.to_bits();
            out[pos + 6] = if arc.is_wedge { 1 } else { 0 };
            pos += 7;
        }
        ShapeType::Path => {
            if !path_is_empty {
                let data_key_size = path_key_from_data_size(
                    path_verbs.len(),
                    path_points.len(),
                    path_conics.len(),
                );
                if data_key_size >= 0 {
                    pos += write_path_key_from_data(
                        path_verbs,
                        path_points,
                        path_conics,
                        &mut out[pos..],
                    );
                } else {
                    let bytes = path_gen_id.to_ne_bytes();
                    out[pos] = u32::from_ne_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
                    out[pos + 1] = u32::from_ne_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
                    pos += 2;
                }
            }
        }
    }

    pos
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shape_bounds_and_containment() {
        let line_rect = GraphiteRect::new(10.0, 20.0, 2.0, 5.0);
        let dummy_rr = RRect::make_empty();
        let dummy_arc = ArcData {
            oval: SkRect::make_empty(),
            start_angle: 0.0,
            sweep_angle: 90.0,
            is_wedge: false,
        };
        let lb = non_path_bounds(ShapeType::Line, line_rect, &dummy_rr, &dummy_arc);
        assert_eq!(lb.ltrb(), [2.0, 5.0, 10.0, 20.0]);

        let rect = GraphiteRect::new(0.0, 0.0, 100.0, 50.0);
        assert!(non_path_conservative_contains_rect(
            ShapeType::Rect,
            rect,
            &dummy_rr,
            GraphiteRect::new(10.0, 10.0, 90.0, 40.0)
        ));
        assert!(non_path_conservative_contains_point(
            ShapeType::Rect,
            rect,
            &dummy_rr,
            50.0,
            25.0
        ));
        assert!(!non_path_conservative_contains_point(
            ShapeType::Line,
            line_rect,
            &dummy_rr,
            5.0,
            10.0
        ));
    }

    #[test]
    fn shape_keys_and_path_padding() {
        assert_eq!(
            state_key(ShapeType::Rect, true, FillType::Winding, true),
            ((ShapeType::Rect as u32) << 2) | 1
        );
        assert_eq!(
            state_key(ShapeType::Rect, true, FillType::Winding, false),
            (ShapeType::Rect as u32) << 2
        );
        assert_eq!(
            state_key(ShapeType::Path, true, FillType::InverseEvenOdd, false),
            ((ShapeType::Path as u32) << 2) | (FillType::EvenOdd as u32)
        );

        // Path with 2 verbs -> 1 word with 0xDE padding in upper 2 bytes
        let verbs = [0u8, 1u8];
        let pts = [Point::new(1.0, 2.0), Point::new(3.0, 4.0)];
        let conics: [f32; 0] = [];
        let sz = key_size(ShapeType::Path, false, verbs.len(), pts.len(), conics.len());
        assert_eq!(sz, 1 + 1 + 1 + 4);
        let mut buf = [0u32; 16];
        let written = write_key(
            ShapeType::Path,
            false,
            true,
            GraphiteRect::default(),
            &RRect::make_empty(),
            &ArcData {
                oval: SkRect::make_empty(),
                start_angle: 0.0,
                sweep_angle: 0.0,
                is_wedge: false,
            },
            FillType::Winding,
            false,
            &verbs,
            &pts,
            &conics,
            999,
            &mut buf,
        );
        assert_eq!(written, sz as usize);
        assert_eq!(buf[1], 2);
        assert_eq!(buf[2], u32::from_ne_bytes([0, 1, 0xDE, 0xDE]));

        // Path with >10 verbs falls back to genID
        let many_verbs = [1u8; 12];
        let sz_big = key_size(ShapeType::Path, false, many_verbs.len(), 12, 0);
        assert_eq!(sz_big, 3);
        let written_big = write_key(
            ShapeType::Path,
            false,
            true,
            GraphiteRect::default(),
            &RRect::make_empty(),
            &ArcData {
                oval: SkRect::make_empty(),
                start_angle: 0.0,
                sweep_angle: 0.0,
                is_wedge: false,
            },
            FillType::Winding,
            false,
            &many_verbs,
            &pts,
            &conics,
            0x0102_0304_0506_0708u64,
            &mut buf,
        );
        assert_eq!(written_big, 3);
    }

    #[test]
    fn shape_inflation_radius() {
        let r_rect = get_inflation_radius(
            ShapeType::Rect,
            false,
            Join::Miter,
            10.0,
            Cap::Square,
            4.0,
        );
        let r_path = get_inflation_radius(
            ShapeType::Path,
            false,
            Join::Miter,
            10.0,
            Cap::Square,
            4.0,
        );
        assert!(r_rect < r_path);
        assert!((r_rect - 2.0).abs() < 1e-5);
        assert!((r_path - 20.0).abs() < 1e-5);
    }
}
