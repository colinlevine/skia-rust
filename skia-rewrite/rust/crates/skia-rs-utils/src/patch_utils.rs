#![forbid(unsafe_code)]

//! Safe Rust port of `src/utils/SkPatchUtils.cpp`.

use skia_rs_geometry::{cpp_max_f32, pin_f32, ISize, Matrix, Point};

pub const NUM_CTRL_PTS: usize = 12;
pub const NUM_CORNERS: usize = 4;
pub const NUM_PTS_CUBIC: usize = 4;

const K_PARTITION_SIZE: f32 = 10.0;

// Corner indices (clockwise)
const TOP_LEFT: usize = 0;
const TOP_RIGHT: usize = 1;
const BOTTOM_RIGHT: usize = 2;
const BOTTOM_LEFT: usize = 3;

/// Port of `SkPatchUtils::GetTopCubic`.
#[inline]
pub fn get_top_cubic(cubics: &[Point; 12]) -> [Point; 4] {
    [cubics[0], cubics[1], cubics[2], cubics[3]]
}

/// Port of `SkPatchUtils::GetBottomCubic`.
#[inline]
pub fn get_bottom_cubic(cubics: &[Point; 12]) -> [Point; 4] {
    [cubics[9], cubics[8], cubics[7], cubics[6]]
}

/// Port of `SkPatchUtils::GetLeftCubic`.
#[inline]
pub fn get_left_cubic(cubics: &[Point; 12]) -> [Point; 4] {
    [cubics[0], cubics[11], cubics[10], cubics[9]]
}

/// Port of `SkPatchUtils::GetRightCubic`.
#[inline]
pub fn get_right_cubic(cubics: &[Point; 12]) -> [Point; 4] {
    [cubics[3], cubics[4], cubics[5], cubics[6]]
}

#[inline]
fn approx_arc_length(points: &[Point]) -> f32 {
    if points.len() < 2 {
        return 0.0;
    }
    let mut arc_length = 0.0_f32;
    for i in 0..points.len() - 1 {
        let d = points[i] - points[i + 1];
        arc_length += Point::length(d.x, d.y);
    }
    if arc_length.is_finite() {
        arc_length
    } else {
        -1.0
    }
}

/// Port of `SkPatchUtils::GetLevelOfDetail`.
pub fn get_level_of_detail(cubics: &[Point; 12], matrix: &Matrix) -> ISize {
    let mut pts = get_top_cubic(cubics);
    matrix.map_points_in_place(&mut pts);
    let top_length = approx_arc_length(&pts);

    let mut pts = get_bottom_cubic(cubics);
    matrix.map_points_in_place(&mut pts);
    let bottom_length = approx_arc_length(&pts);

    let mut pts = get_left_cubic(cubics);
    matrix.map_points_in_place(&mut pts);
    let left_length = approx_arc_length(&pts);

    let mut pts = get_right_cubic(cubics);
    matrix.map_points_in_place(&mut pts);
    let right_length = approx_arc_length(&pts);

    if top_length < 0.0 || bottom_length < 0.0 || left_length < 0.0 || right_length < 0.0 {
        return ISize {
            width: 0,
            height: 0,
        };
    }

    let lod_x = (cpp_max_f32(top_length, bottom_length) / K_PARTITION_SIZE) as i32;
    let lod_y = (cpp_max_f32(left_length, right_length) / K_PARTITION_SIZE) as i32;

    ISize {
        width: lod_x.max(8),
        height: lod_y.max(8),
    }
}

/// Forward-difference cubic bezier evaluator matching `FwDCubicEvaluator` in `SkPatchUtils.cpp`.
struct FwDCubicEvaluator {
    a: Point,
    b: Point,
    c: Point,
    d: Point,
    fw_diff: [Point; 4],
    points: [Point; 4],
}

impl FwDCubicEvaluator {
    fn new(points: [Point; 4]) -> Self {
        let p0 = points[0];
        let p1 = points[1];
        let p2 = points[2];
        let p3 = points[3];
        // Exact SkCubicCoeff formula:
        // fA = P3 + 3*(P1 - P2) - P0
        // fB = 3*(P2 - (P1 + P1) + P0)
        // fC = 3*(P1 - P0)
        // fD = P0
        let a = Point::new(
            p3.x + 3.0 * (p1.x - p2.x) - p0.x,
            p3.y + 3.0 * (p1.y - p2.y) - p0.y,
        );
        let b = Point::new(
            3.0 * (p2.x - (p1.x + p1.x) + p0.x),
            3.0 * (p2.y - (p1.y + p1.y) + p0.y),
        );
        let c = Point::new(3.0 * (p1.x - p0.x), 3.0 * (p1.y - p0.y));
        let d = p0;

        let mut eval = Self {
            a,
            b,
            c,
            d,
            fw_diff: [Point::ZERO; 4],
            points,
        };
        eval.restart(1);
        eval
    }

    fn restart(&mut self, divisions: i32) {
        let h = 1.0_f32 / (divisions as f32);
        let h2 = h * h;
        let h3 = h2 * h;
        let fw3_x = 6.0 * self.a.x * h3;
        let fw3_y = 6.0 * self.a.y * h3;
        self.fw_diff[3] = Point::new(fw3_x, fw3_y);
        self.fw_diff[2] = Point::new(
            fw3_x + (self.b.x + self.b.x) * h2,
            fw3_y + (self.b.y + self.b.y) * h2,
        );
        self.fw_diff[1] = Point::new(
            self.a.x * h3 + self.b.x * h2 + self.c.x * h,
            self.a.y * h3 + self.b.y * h2 + self.c.y * h,
        );
        self.fw_diff[0] = self.d;
    }

    #[inline]
    fn next(&mut self) -> Point {
        let point = self.fw_diff[0];
        self.fw_diff[0] += self.fw_diff[1];
        self.fw_diff[1] += self.fw_diff[2];
        self.fw_diff[2] += self.fw_diff[3];
        point
    }

    #[inline]
    fn ctrl_points(&self) -> &[Point; 4] {
        &self.points
    }
}

#[inline]
fn bilerp_f32(tx: f32, ty: f32, c00: f32, c10: f32, c01: f32, c11: f32) -> f32 {
    let a = c00 * (1.0 - tx) + c10 * tx;
    let b = c01 * (1.0 - tx) + c11 * tx;
    a * (1.0 - ty) + b * ty
}

#[inline]
fn bilerp_f32x4(
    tx: f32,
    ty: f32,
    c00: [f32; 4],
    c10: [f32; 4],
    c01: [f32; 4],
    c11: [f32; 4],
) -> [f32; 4] {
    [
        bilerp_f32(tx, ty, c00[0], c10[0], c01[0], c11[0]),
        bilerp_f32(tx, ty, c00[1], c10[1], c01[1], c11[1]),
        bilerp_f32(tx, ty, c00[2], c10[2], c01[2], c11[2]),
        bilerp_f32(tx, ty, c00[3], c10[3], c01[3], c11[3]),
    ]
}

/// Clamped LOD and buffer counts for `SkPatchUtils::MakeVertices`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct PatchLodPlan {
    pub lod_x: i32,
    pub lod_y: i32,
    pub vertex_count: i32,
    pub index_count: i32,
}

/// Validates and clamps `(lod_x, lod_y)` matching `SkPatchUtils::MakeVertices`.
pub fn compute_lod_plan(mut lod_x: i32, mut lod_y: i32) -> Option<PatchLodPlan> {
    if lod_x < 1 || lod_y < 1 {
        return None;
    }
    let lod_x64 = lod_x as i64 + 1;
    let lod_y64 = lod_y as i64 + 1;
    let mult64 = lod_x64.checked_mul(lod_y64)?;
    if mult64 > i32::MAX as i64 {
        return None;
    }

    let mut vertex_count = mult64 as i32;
    if vertex_count > 10000 || lod_x > 200 || lod_y > 200 {
        let sum = (lod_x as i64 + lod_y as i64) as f32;
        let weight_x = (lod_x as f32) / sum;
        let weight_y = (lod_y as f32) / sum;
        lod_x = 1.max((weight_x * 200.0).floor() as i32);
        lod_y = 1.max((weight_y * 200.0).floor() as i32);
        vertex_count = (lod_x + 1) * (lod_y + 1);
    }
    let index_count = lod_x * lod_y * 6;
    Some(PatchLodPlan {
        lod_x,
        lod_y,
        vertex_count,
        index_count,
    })
}

/// Evaluates the Coons patch mesh into caller-provided buffers (sizes matching `compute_lod_plan`).
pub fn fill_patch_mesh(
    cubics: &[Point; 12],
    corner_colors: Option<&[[f32; 4]; 4]>,
    tex_coords: Option<&[Point; 4]>,
    lod_x: i32,
    lod_y: i32,
    out_positions: &mut [Point],
    mut out_colors: Option<&mut [[f32; 4]]>,
    mut out_tex_coords: Option<&mut [Point]>,
    out_indices: &mut [u16],
) {
    let mut f_bottom = FwDCubicEvaluator::new(get_bottom_cubic(cubics));
    let mut f_top = FwDCubicEvaluator::new(get_top_cubic(cubics));
    let mut f_left = FwDCubicEvaluator::new(get_left_cubic(cubics));
    let mut f_right = FwDCubicEvaluator::new(get_right_cubic(cubics));

    f_bottom.restart(lod_x);
    f_top.restart(lod_x);

    let top0 = f_top.ctrl_points()[0];
    let top3 = f_top.ctrl_points()[3];
    let bot0 = f_bottom.ctrl_points()[0];
    let bot3 = f_bottom.ctrl_points()[3];

    let mut u = 0.0_f32;
    let stride = (lod_y + 1) as usize;
    let lod_x_u = lod_x as usize;
    let lod_y_u = lod_y as usize;
    let inv_lod_x = 1.0_f32 / (lod_x as f32);
    let inv_lod_y = 1.0_f32 / (lod_y as f32);

    for x in 0..=lod_x_u {
        let bottom = f_bottom.next();
        let top = f_top.next();
        f_left.restart(lod_y);
        f_right.restart(lod_y);
        let mut v = 0.0_f32;
        for y in 0..=lod_y_u {
            let data_index = x * stride + y;

            let left = f_left.next();
            let right = f_right.next();

            let s0 = Point::new(
                (1.0 - v) * top.x + v * bottom.x,
                (1.0 - v) * top.y + v * bottom.y,
            );
            let s1 = Point::new(
                (1.0 - u) * left.x + u * right.x,
                (1.0 - u) * left.y + u * right.y,
            );
            let s2 = Point::new(
                (1.0 - v) * ((1.0 - u) * top0.x + u * top3.x)
                    + v * ((1.0 - u) * bot0.x + u * bot3.x),
                (1.0 - v) * ((1.0 - u) * top0.y + u * top3.y)
                    + v * ((1.0 - u) * bot0.y + u * bot3.y),
            );
            out_positions[data_index] = s0 + s1 - s2;

            if let (Some(cc), Some(ref mut dst_c)) = (corner_colors, out_colors.as_mut()) {
                dst_c[data_index] = bilerp_f32x4(
                    u,
                    v,
                    cc[TOP_LEFT],
                    cc[TOP_RIGHT],
                    cc[BOTTOM_LEFT],
                    cc[BOTTOM_RIGHT],
                );
            }

            if let (Some(tc), Some(ref mut dst_t)) = (tex_coords, out_tex_coords.as_mut()) {
                dst_t[data_index] = Point::new(
                    bilerp_f32(
                        u,
                        v,
                        tc[TOP_LEFT].x,
                        tc[TOP_RIGHT].x,
                        tc[BOTTOM_LEFT].x,
                        tc[BOTTOM_RIGHT].x,
                    ),
                    bilerp_f32(
                        u,
                        v,
                        tc[TOP_LEFT].y,
                        tc[TOP_RIGHT].y,
                        tc[BOTTOM_LEFT].y,
                        tc[BOTTOM_RIGHT].y,
                    ),
                );
            }

            if x < lod_x_u && y < lod_y_u {
                let i = 6 * (x * lod_y_u + y);
                out_indices[i] = (x * stride + y) as u16;
                out_indices[i + 1] = (x * stride + 1 + y) as u16;
                out_indices[i + 2] = ((x + 1) * stride + 1 + y) as u16;
                out_indices[i + 3] = out_indices[i];
                out_indices[i + 4] = out_indices[i + 2];
                out_indices[i + 5] = ((x + 1) * stride + y) as u16;
            }
            v = pin_f32(v + inv_lod_y, 0.0, 1.0);
        }
        u = pin_f32(u + inv_lod_x, 0.0, 1.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit_square_cubics() -> [Point; 12] {
        // Clockwise unit square [0, 100] x [0, 100]
        [
            Point::new(0.0, 0.0),      // 0: TL
            Point::new(33.33, 0.0),    // 1
            Point::new(66.66, 0.0),    // 2
            Point::new(100.0, 0.0),    // 3: TR
            Point::new(100.0, 33.33),  // 4
            Point::new(100.0, 66.66),  // 5
            Point::new(100.0, 100.0),  // 6: BR
            Point::new(66.66, 100.0),  // 7
            Point::new(33.33, 100.0),  // 8
            Point::new(0.0, 100.0),    // 9: BL
            Point::new(0.0, 66.66),    // 10
            Point::new(0.0, 33.33),    // 11
        ]
    }

    #[test]
    fn test_cubic_extraction_and_lod() {
        let cubics = unit_square_cubics();
        assert_eq!(get_top_cubic(&cubics)[0], Point::new(0.0, 0.0));
        assert_eq!(get_top_cubic(&cubics)[3], Point::new(100.0, 0.0));
        assert_eq!(get_bottom_cubic(&cubics)[0], Point::new(0.0, 100.0));
        assert_eq!(get_bottom_cubic(&cubics)[3], Point::new(100.0, 100.0));
        assert_eq!(get_left_cubic(&cubics)[0], Point::new(0.0, 0.0));
        assert_eq!(get_left_cubic(&cubics)[3], Point::new(0.0, 100.0));
        assert_eq!(get_right_cubic(&cubics)[0], Point::new(100.0, 0.0));
        assert_eq!(get_right_cubic(&cubics)[3], Point::new(100.0, 100.0));

        let lod = get_level_of_detail(&cubics, &Matrix::identity());
        assert_eq!(lod, ISize { width: 10, height: 10 });

        let mut bad = cubics;
        bad[0] = Point::new(f32::NAN, 0.0);
        assert_eq!(
            get_level_of_detail(&bad, &Matrix::identity()),
            ISize { width: 0, height: 0 }
        );
    }

    #[test]
    fn test_lod_plan_and_fill_mesh() {
        assert_eq!(compute_lod_plan(0, 5), None);
        assert_eq!(compute_lod_plan(5, 0), None);
        let huge = compute_lod_plan(500, 500).unwrap();
        assert_eq!(huge.lod_x, 100);
        assert_eq!(huge.lod_y, 100);
        assert_eq!(huge.vertex_count, 101 * 101);
        assert_eq!(huge.index_count, 60000);

        let cubics = unit_square_cubics();
        let plan = compute_lod_plan(2, 2).unwrap();
        let mut pos = vec![Point::ZERO; plan.vertex_count as usize];
        let mut cols = vec![[0.0f32; 4]; plan.vertex_count as usize];
        let mut texs = vec![Point::ZERO; plan.vertex_count as usize];
        let mut indices = vec![0u16; plan.index_count as usize];
        let corner_colors = [
            [1.0, 0.0, 0.0, 1.0],
            [0.0, 1.0, 0.0, 1.0],
            [0.0, 0.0, 1.0, 1.0],
            [1.0, 1.0, 0.0, 1.0],
        ];
        let tex_coords = [
            Point::new(0.0, 0.0),
            Point::new(1.0, 0.0),
            Point::new(1.0, 1.0),
            Point::new(0.0, 1.0),
        ];
        fill_patch_mesh(
            &cubics,
            Some(&corner_colors),
            Some(&tex_coords),
            plan.lod_x,
            plan.lod_y,
            &mut pos,
            Some(&mut cols),
            Some(&mut texs),
            &mut indices,
        );
        // Center point (x=1, y=1) -> index 1*3 + 1 = 4
        assert!((pos[4].x - 50.0).abs() < 1e-2);
        assert!((pos[4].y - 50.0).abs() < 1e-2);
        assert!((texs[4].x - 0.5).abs() < 1e-6);
        assert!((texs[4].y - 0.5).abs() < 1e-6);
        // Average of all 4 corner colors: R=0.5, G=0.5, B=0.25, A=1.0
        assert!((cols[4][0] - 0.5).abs() < 1e-6);
        assert!((cols[4][1] - 0.5).abs() < 1e-6);
        assert!((cols[4][2] - 0.25).abs() < 1e-6);
        assert!((cols[4][3] - 1.0).abs() < 1e-6);
        assert_eq!(indices[..6], [0, 1, 4, 0, 4, 3]);
    }
}
