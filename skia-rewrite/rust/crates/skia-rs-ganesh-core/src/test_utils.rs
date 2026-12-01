//! Safe Rust port of `src/gpu/ganesh/GrTestUtils.cpp`.

use skia_rs_geometry::{Matrix, Rect};

/// Exact port of `SkRandom` (Marsaglia's multiply-with-carry PRNG) so all
/// `GrTest::*` random helpers advance the PRNG state bit-for-bit identically.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct SkRandomState {
    pub k: u32,
    pub j: u32,
}

impl SkRandomState {
    const MUL: u32 = 1664525;
    const ADD: u32 = 1013904223;
    const K_MUL: u32 = 30345;
    const J_MUL: u32 = 18000;

    fn next_lcg(seed: u32) -> u32 {
        Self::MUL.wrapping_mul(seed).wrapping_add(Self::ADD)
    }

    pub fn from_seed(seed: u32) -> Self {
        let mut k = Self::next_lcg(seed);
        if k == 0 {
            k = Self::next_lcg(k);
        }
        let mut j = Self::next_lcg(k);
        if j == 0 {
            j = Self::next_lcg(j);
        }
        Self { k, j }
    }

    #[inline]
    pub fn next_u(&mut self) -> u32 {
        self.k = Self::K_MUL.wrapping_mul(self.k & 0xFFFF).wrapping_add(self.k >> 16);
        self.j = Self::J_MUL.wrapping_mul(self.j & 0xFFFF).wrapping_add(self.j >> 16);
        self.k.rotate_left(16).wrapping_add(self.j)
    }

    #[inline]
    pub fn next_range_u(&mut self, min: u32, max: u32) -> u32 {
        debug_assert!(min <= max);
        let range = max.wrapping_sub(min).wrapping_add(1);
        if range == 0 {
            self.next_u()
        } else {
            min.wrapping_add(self.next_u() % range)
        }
    }

    #[inline]
    pub fn next_u_less_than(&mut self, count: u32) -> u32 {
        debug_assert!(count > 0);
        self.next_range_u(0, count - 1)
    }

    #[inline]
    pub fn next_bool(&mut self) -> bool {
        self.next_u() >= 0x8000_0000
    }

    #[inline]
    pub fn next_u_scalar1(&mut self) -> f32 {
        let fixed = (self.next_u() >> 16) as i32;
        (fixed as f32) * (1.0 / 65536.0)
    }

    #[inline]
    pub fn next_range_scalar(&mut self, min: f32, max: f32) -> f32 {
        self.next_u_scalar1() * (max - min) + min
    }
}

/// Exact port of `GrColorPackRGBA`.
#[inline]
pub const fn gr_color_pack_rgba(r: u32, g: u32, b: u32, a: u32) -> u32 {
    (r & 0xFF) | ((g & 0xFF) << 8) | ((b & 0xFF) << 16) | ((a & 0xFF) << 24)
}

/// Exact port of `GrTest::RandomColor`.
pub fn random_color(rng: &mut SkRandomState) -> u32 {
    match rng.next_u_less_than(4) {
        0 => gr_color_pack_rgba(0xFF, 0xFF, 0xFF, 0xFF),
        1 => gr_color_pack_rgba(0, 0, 0, 0),
        2 => {
            let r = rng.next_u_less_than(256);
            let g = rng.next_u_less_than(256);
            let b = rng.next_u_less_than(256);
            gr_color_pack_rgba(r, g, b, 0xFF)
        }
        _ => {
            let alpha = rng.next_u_less_than(256) as u8 as u32;
            let r = rng.next_range_u(0, alpha);
            let g = rng.next_range_u(0, alpha);
            let b = rng.next_range_u(0, alpha);
            gr_color_pack_rgba(r, g, b, alpha)
        }
    }
}

/// Exact port of `GrTest::RandomCoverage`.
pub fn random_coverage(rng: &mut SkRandomState) -> u8 {
    match rng.next_u_less_than(3) {
        0 => 0,
        1 => 0xFF,
        _ => rng.next_u_less_than(256) as u8,
    }
}

/// Exact port of `GrTest::TestWrapModes` (returns `[wrap0, wrap1]` matching `GrSamplerState::WrapMode`:
/// `kClamp = 0`, `kRepeat = 1`, `kMirrorRepeat = 2`).
pub fn test_wrap_modes(rng: &mut SkRandomState) -> [u32; 2] {
    const MODES: [u32; 3] = [0, 1, 2];
    let a = MODES[rng.next_u_less_than(3) as usize];
    let b = MODES[rng.next_u_less_than(3) as usize];
    [a, b]
}

/// Selects matrix index for `test_matrix(random, includeNonPerspective, includePerspective)`.
pub fn select_test_matrix_index(
    rng: &mut SkRandomState,
    include_non_perspective: bool,
    include_perspective: bool,
) -> usize {
    const COUNT: u32 = 5;
    const PERSPECTIVE_COUNT: u32 = 1;
    if include_non_perspective && include_perspective {
        rng.next_u_less_than(COUNT) as usize
    } else if !include_non_perspective {
        (COUNT - 1 - rng.next_u_less_than(PERSPECTIVE_COUNT)) as usize
    } else {
        rng.next_u_less_than(COUNT - PERSPECTIVE_COUNT) as usize
    }
}

/// Builds the 5 canonical `GrTest::TestMatrix` matrices.
pub fn build_test_matrices() -> [Matrix; 5] {
    let m0 = Matrix::identity();
    let m1 = Matrix::translate(-100.0, 100.0);
    let mut m2 = Matrix::identity();
    m2.set_rotate(17.0);
    let mut m3 = Matrix::identity();
    m3.set_rotate(185.0);
    m3.post_translate(66.0, -33.0);
    m3.post_scale(2.0, 0.5);

    let mut m4 = Matrix::identity();
    m4.set_rotate(215.0);
    let mut vals = m4.mat;
    vals[6] = 0.00013;
    vals[7] = -0.000039;
    m4.set9(&vals);
    [m0, m1, m2, m3, m4]
}

/// Exact port of `GrTest::TestRect` table (7 entries, note index 6 is zero-initialized in Skia).
pub fn build_test_rects() -> [Rect; 7] {
    const SK_SCALAR_MAX: f32 = 3.402823466e+38_f32;
    const LARGEST: f32 = SK_SCALAR_MAX * 0.5;
    [
        Rect::from_ltrb(0.0, 0.0, 1.0, 1.0),
        Rect::from_ltrb(0.0, 0.0, 1.0, 256.0),
        Rect::from_ltrb(0.0, 0.0, 256.0, 1.0),
        Rect::from_ltrb(-LARGEST, -LARGEST, LARGEST, LARGEST),
        Rect::from_ltrb(-65535.0, -65535.0, 65535.0, 65535.0),
        Rect::from_ltrb(-10.0, -10.0, 10.0, 10.0),
        Rect::from_ltrb(0.0, 0.0, 0.0, 0.0),
    ]
}

/// Randomized stroke rec parameters matching `randomize_stroke_rec` + `TestStrokeRec`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct RandomStrokeRecParams {
    pub init_style: i32,
    pub stroke_width: f32,
    pub stroke_and_fill: bool,
    pub cap: u32,
    pub join: u32,
    pub miter_limit: f32,
}

/// Exact port of `TestStrokeRec` random generation sequence.
pub fn random_stroke_rec_params(rng: &mut SkRandomState) -> RandomStrokeRecParams {
    let init_style = rng.next_u_less_than(2) as i32;
    let stroke_and_fill = rng.next_bool();
    let stroke_width = if rng.next_bool() { 0.0 } else { 1.0 };
    let cap = rng.next_u_less_than(3);
    let join = rng.next_u_less_than(3);
    let miter_limit = rng.next_range_scalar(1.0, 5.0);
    RandomStrokeRecParams {
        init_style,
        stroke_width,
        stroke_and_fill,
        cap,
        join,
        miter_limit,
    }
}

/// Randomized dash parameters matching `GrTest::TestStyle`.
#[derive(Clone, Debug, PartialEq)]
pub struct RandomStyleParams {
    pub stroke: RandomStrokeRecParams,
    pub dash_intervals: Option<(Vec<f32>, f32)>,
}

/// Exact port of `GrTest::TestStyle` random generation sequence.
pub fn random_style_params(rng: &mut SkRandomState) -> RandomStyleParams {
    let stroke = random_stroke_rec_params(rng);
    let dash_intervals = if rng.next_bool() {
        let cnt = (rng.next_range_u(1, 50) * 2) as usize;
        let mut intervals = Vec::with_capacity(cnt);
        let mut sum = 0.0f32;
        for _ in 0..cnt {
            let v = rng.next_range_scalar(0.01f32, 10.0f32);
            intervals.push(v);
            sum += v;
        }
        let phase = rng.next_range_scalar(0.0, sum);
        Some((intervals, phase))
    } else {
        None
    };
    RandomStyleParams { stroke, dash_intervals }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn random_determinism_and_ranges() {
        let mut rng = SkRandomState::from_seed(12345);
        for _ in 0..50 {
            let c = random_color(&mut rng);
            let r = c & 0xFF;
            let g = (c >> 8) & 0xFF;
            let b = (c >> 16) & 0xFF;
            let a = (c >> 24) & 0xFF;
            assert!(r <= a && g <= a && b <= a);
            let _cov = random_coverage(&mut rng);
            let wm = test_wrap_modes(&mut rng);
            assert!(wm[0] < 3 && wm[1] < 3);
        }
        let st = random_style_params(&mut rng);
        assert!(st.stroke.cap < 3 && st.stroke.join < 3);
        assert!(st.stroke.miter_limit >= 1.0 && st.stroke.miter_limit <= 5.0);
        if let Some((intervals, _phase)) = st.dash_intervals {
            assert_eq!(intervals.len() % 2, 0);
            assert!(!intervals.is_empty());
        }
    }

    #[test]
    fn test_matrix_selection() {
        let mut rng = SkRandomState::from_seed(7);
        for _ in 0..20 {
            assert!(select_test_matrix_index(&mut rng, true, false) < 4);
            assert_eq!(select_test_matrix_index(&mut rng, false, true), 4);
            assert!(select_test_matrix_index(&mut rng, true, true) < 5);
        }
    }
}
