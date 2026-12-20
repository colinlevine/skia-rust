#![forbid(unsafe_code)]

//! Safe AVX2 SIMD kernels for `skia-rs-geometry` (`Matrix`, `Rect`, `all_finite`).
//!
//! Uses only safe value-level `core::arch::x86_64` intrinsics inside
//! `#[target_feature(enable = "avx2")]` functions (zero pointer intrinsics,
//! zero `unsafe`, 100% bit-exact IEEE-754 parity with scalar implementations).

use core::arch::x86_64::*;

use crate::matrix::{
    Matrix, AFFINE_MASK, MPERSP_0, MPERSP_1, MPERSP_2, MSCALE_X, MSCALE_Y, MSKEW_X, MSKEW_Y,
    MTRANS_X, MTRANS_Y, PERSPECTIVE_MASK, RECT_STAYS_RECT_MASK, SCALE_MASK, TRANSLATE_MASK,
    UNKNOWN_MASK,
};
use crate::{Point, Point3, Rect};

// ============================================================================
// Safe 256-bit / 128-bit Point load & store primitives
// (Compile to single `vmovups` / `vmovdqu` instructions under opt-level >= 2.)
// ============================================================================

#[inline]
#[target_feature(enable = "avx2")]
fn load_pts4(p: &[Point; 4]) -> __m256 {
    _mm256_setr_ps(
        p[0].x, p[0].y, p[1].x, p[1].y, p[2].x, p[2].y, p[3].x, p[3].y,
    )
}

#[inline]
#[target_feature(enable = "avx2")]
fn store_pts4(v: __m256, d: &mut [Point; 4]) {
    let lo = _mm256_castps256_ps128(v);
    let hi = _mm256_extractf128_ps::<1>(v);
    d[0] = Point::new(
        f32::from_bits(_mm_extract_ps::<0>(lo) as u32),
        f32::from_bits(_mm_extract_ps::<1>(lo) as u32),
    );
    d[1] = Point::new(
        f32::from_bits(_mm_extract_ps::<2>(lo) as u32),
        f32::from_bits(_mm_extract_ps::<3>(lo) as u32),
    );
    d[2] = Point::new(
        f32::from_bits(_mm_extract_ps::<0>(hi) as u32),
        f32::from_bits(_mm_extract_ps::<1>(hi) as u32),
    );
    d[3] = Point::new(
        f32::from_bits(_mm_extract_ps::<2>(hi) as u32),
        f32::from_bits(_mm_extract_ps::<3>(hi) as u32),
    );
}

#[inline]
#[target_feature(enable = "avx2")]
fn load_pts2(p: &[Point; 2]) -> __m128 {
    _mm_setr_ps(p[0].x, p[0].y, p[1].x, p[1].y)
}

#[inline]
#[target_feature(enable = "avx2")]
fn store_pts2(v: __m128, d: &mut [Point; 2]) {
    d[0] = Point::new(
        f32::from_bits(_mm_extract_ps::<0>(v) as u32),
        f32::from_bits(_mm_extract_ps::<1>(v) as u32),
    );
    d[1] = Point::new(
        f32::from_bits(_mm_extract_ps::<2>(v) as u32),
        f32::from_bits(_mm_extract_ps::<3>(v) as u32),
    );
}

#[inline]
#[target_feature(enable = "avx2")]
fn load_f32x8(a: &[f32; 8]) -> __m256 {
    _mm256_setr_ps(a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7])
}

// ============================================================================
// Safe AVX2 finiteness check
// ============================================================================

/// Safe AVX2 equivalent of `crate::all_finite` (16 floats/iter dual-accumulator).
#[target_feature(enable = "avx2")]
pub fn all_finite_avx2(vals: &[f32]) -> bool {
    let zero = _mm256_setzero_ps();
    let (chunks16, rem16) = vals.as_chunks::<16>();
    let mut acc0 = zero;
    let mut acc1 = zero;
    for chunk in chunks16 {
        let (halves, _) = chunk.as_chunks::<8>();
        acc0 = _mm256_mul_ps(acc0, load_f32x8(&halves[0]));
        acc1 = _mm256_mul_ps(acc1, load_f32x8(&halves[1]));
    }
    let (chunks8, tail) = rem16.as_chunks::<8>();
    for chunk in chunks8 {
        acc0 = _mm256_mul_ps(acc0, load_f32x8(chunk));
    }
    let prod = _mm256_add_ps(acc0, acc1);
    if _mm256_movemask_ps(_mm256_cmp_ps::<_CMP_EQ_OQ>(prod, zero)) != 0xFF {
        return false;
    }
    let mut scalar = 0.0_f32;
    for &v in tail {
        scalar *= v;
    }
    scalar == 0.0
}

// ============================================================================
// Safe AVX2 Rect::bounds (8 points/iter dual-accumulator)
// ============================================================================

/// Safe AVX2 equivalent of `Rect::bounds`.
///
/// Returns `Some(Rect::make_empty())` for empty input, `None` if any coordinate
/// is NaN or ±Inf, and exact bounding box otherwise.
#[target_feature(enable = "avx2")]
pub fn rect_bounds_avx2(points: &[Point]) -> Option<Rect> {
    if points.is_empty() {
        return Some(Rect::make_empty());
    }
    if points.len() < 4 {
        return Rect::bounds(points);
    }

    let zero = _mm256_setzero_ps();
    let (chunks4, tail) = points.as_chunks::<4>();
    let first = load_pts4(&chunks4[0]);
    let mut min0 = first;
    let mut max0 = first;
    let mut prod0 = _mm256_mul_ps(zero, first);

    let rest = &chunks4[1..];
    let (pairs, rem_pair) = rest.as_chunks::<2>();
    if !pairs.is_empty() {
        let mut min1 = min0;
        let mut max1 = max0;
        let mut prod1 = prod0;
        for pair in pairs {
            let v0 = load_pts4(&pair[0]);
            let v1 = load_pts4(&pair[1]);
            min0 = _mm256_min_ps(min0, v0);
            max0 = _mm256_max_ps(max0, v0);
            prod0 = _mm256_mul_ps(prod0, v0);
            min1 = _mm256_min_ps(min1, v1);
            max1 = _mm256_max_ps(max1, v1);
            prod1 = _mm256_mul_ps(prod1, v1);
        }
        min0 = _mm256_min_ps(min0, min1);
        max0 = _mm256_max_ps(max0, max1);
        prod0 = _mm256_add_ps(prod0, prod1);
    }
    if let Some(last4) = rem_pair.first() {
        let v = load_pts4(last4);
        min0 = _mm256_min_ps(min0, v);
        max0 = _mm256_max_ps(max0, v);
        prod0 = _mm256_mul_ps(prod0, v);
    }

    let finite_mask = _mm256_movemask_ps(_mm256_cmp_ps::<_CMP_EQ_OQ>(prod0, zero));
    if finite_mask != 0xFF {
        return None;
    }

    // Horizontal fold of 4 points (x0,y0, x1,y1 | x2,y2, x3,y3) -> (min_x, min_y) / (max_x, max_y).
    let min_lo = _mm256_castps256_ps128(min0);
    let min_hi = _mm256_extractf128_ps::<1>(min0);
    let min2 = _mm_min_ps(min_lo, min_hi);
    let min1 = _mm_min_ps(min2, _mm_movehl_ps(min2, min2));

    let max_lo = _mm256_castps256_ps128(max0);
    let max_hi = _mm256_extractf128_ps::<1>(max0);
    let max2 = _mm_max_ps(max_lo, max_hi);
    let max1 = _mm_max_ps(max2, _mm_movehl_ps(max2, max2));

    let mut l = _mm_cvtss_f32(min1);
    let mut t = f32::from_bits(_mm_extract_ps::<1>(min1) as u32);
    let mut r = _mm_cvtss_f32(max1);
    let mut b = f32::from_bits(_mm_extract_ps::<1>(max1) as u32);

    if !tail.is_empty() {
        let mut nx = 0.0_f32;
        let mut ny = 0.0_f32;
        for &p in tail {
            l = p.x.min(l);
            t = p.y.min(t);
            r = p.x.max(r);
            b = p.y.max(b);
            nx *= p.x;
            ny *= p.y;
        }
        if nx != 0.0 || ny != 0.0 {
            return None;
        }
    }

    Some(Rect::make_ltrb(l, t, r, b))
}

// ============================================================================
// Safe AVX2 Matrix bulk point transforms (out-of-place & in-place)
// ============================================================================

/// Safe AVX2 4-points/iter translation (`dst[i] = src[i] + (tx, ty)`).
#[target_feature(enable = "avx2")]
pub fn trans_pts_avx2(m: &Matrix, dst: &mut [Point], src: &[Point]) {
    let n = dst.len().min(src.len());
    let tx = m.mat[MTRANS_X];
    let ty = m.mat[MTRANS_Y];
    let t8 = _mm256_setr_ps(tx, ty, tx, ty, tx, ty, tx, ty);

    let (dc, dtail) = dst[..n].as_chunks_mut::<4>();
    let (sc, stail) = src[..n].as_chunks::<4>();
    for (d, s) in dc.iter_mut().zip(sc.iter()) {
        store_pts4(_mm256_add_ps(load_pts4(s), t8), d);
    }
    for (d, s) in dtail.iter_mut().zip(stail.iter()) {
        *d = Point::new(s.x + tx, s.y + ty);
    }
}

/// Safe AVX2 4-points/iter in-place translation (`pts[i] += (tx, ty)`).
#[target_feature(enable = "avx2")]
pub fn trans_pts_in_place_avx2(m: &Matrix, pts: &mut [Point]) {
    let tx = m.mat[MTRANS_X];
    let ty = m.mat[MTRANS_Y];
    let t8 = _mm256_setr_ps(tx, ty, tx, ty, tx, ty, tx, ty);

    let (chunks, tail) = pts.as_chunks_mut::<4>();
    for c in chunks {
        store_pts4(_mm256_add_ps(load_pts4(c), t8), c);
    }
    for p in tail {
        p.x += tx;
        p.y += ty;
    }
}

/// Safe AVX2 4-points/iter scale+translate (`dst[i] = src[i] * (sx, sy) + (tx, ty)`).
/// Uses separate `vmulps` + `vaddps` (no FMA) for 100% bit-exact parity.
#[target_feature(enable = "avx2")]
pub fn scale_pts_avx2(m: &Matrix, dst: &mut [Point], src: &[Point]) {
    let n = dst.len().min(src.len());
    let sx = m.mat[MSCALE_X];
    let sy = m.mat[MSCALE_Y];
    let tx = m.mat[MTRANS_X];
    let ty = m.mat[MTRANS_Y];
    let s8 = _mm256_setr_ps(sx, sy, sx, sy, sx, sy, sx, sy);
    let t8 = _mm256_setr_ps(tx, ty, tx, ty, tx, ty, tx, ty);

    let (dc, dtail) = dst[..n].as_chunks_mut::<4>();
    let (sc, stail) = src[..n].as_chunks::<4>();
    for (d, s) in dc.iter_mut().zip(sc.iter()) {
        let v = _mm256_add_ps(_mm256_mul_ps(load_pts4(s), s8), t8);
        store_pts4(v, d);
    }
    for (d, s) in dtail.iter_mut().zip(stail.iter()) {
        *d = Point::new(s.x * sx + tx, s.y * sy + ty);
    }
}

/// Safe AVX2 4-points/iter in-place scale+translate.
#[target_feature(enable = "avx2")]
pub fn scale_pts_in_place_avx2(m: &Matrix, pts: &mut [Point]) {
    let sx = m.mat[MSCALE_X];
    let sy = m.mat[MSCALE_Y];
    let tx = m.mat[MTRANS_X];
    let ty = m.mat[MTRANS_Y];
    let s8 = _mm256_setr_ps(sx, sy, sx, sy, sx, sy, sx, sy);
    let t8 = _mm256_setr_ps(tx, ty, tx, ty, tx, ty, tx, ty);

    let (chunks, tail) = pts.as_chunks_mut::<4>();
    for c in chunks {
        let v = _mm256_add_ps(_mm256_mul_ps(load_pts4(c), s8), t8);
        store_pts4(v, c);
    }
    for p in tail {
        p.x = p.x * sx + tx;
        p.y = p.y * sy + ty;
    }
}

/// Safe AVX2 4-points/iter affine transform:
/// `x' = (x * sx + y * kx) + tx`, `y' = (y * sy + x * ky) + ty`.
/// Exact operation order & separate `vmulps` + `vaddps` match `SkMatrix::Affine_vpts`.
#[target_feature(enable = "avx2")]
pub fn affine_vpts_avx2(m: &Matrix, dst: &mut [Point], src: &[Point]) {
    let n = dst.len().min(src.len());
    let sx = m.mat[MSCALE_X];
    let sy = m.mat[MSCALE_Y];
    let kx = m.mat[MSKEW_X];
    let ky = m.mat[MSKEW_Y];
    let tx = m.mat[MTRANS_X];
    let ty = m.mat[MTRANS_Y];
    let scale8 = _mm256_setr_ps(sx, sy, sx, sy, sx, sy, sx, sy);
    let skew8 = _mm256_setr_ps(kx, ky, kx, ky, kx, ky, kx, ky);
    let trans8 = _mm256_setr_ps(tx, ty, tx, ty, tx, ty, tx, ty);

    let (dc, dtail) = dst[..n].as_chunks_mut::<4>();
    let (sc, stail) = src[..n].as_chunks::<4>();
    for (d, s) in dc.iter_mut().zip(sc.iter()) {
        let v = load_pts4(s);
        let swz = _mm256_permute_ps::<0b10_11_00_01>(v);
        let out = _mm256_add_ps(
            _mm256_add_ps(_mm256_mul_ps(v, scale8), _mm256_mul_ps(swz, skew8)),
            trans8,
        );
        store_pts4(out, d);
    }
    for (d, s) in dtail.iter_mut().zip(stail.iter()) {
        let x = s.x;
        let y = s.y;
        *d = Point::new(x * sx + y * kx + tx, y * sy + x * ky + ty);
    }
}

/// Safe AVX2 4-points/iter in-place affine transform.
#[target_feature(enable = "avx2")]
pub fn affine_vpts_in_place_avx2(m: &Matrix, pts: &mut [Point]) {
    let sx = m.mat[MSCALE_X];
    let sy = m.mat[MSCALE_Y];
    let kx = m.mat[MSKEW_X];
    let ky = m.mat[MSKEW_Y];
    let tx = m.mat[MTRANS_X];
    let ty = m.mat[MTRANS_Y];
    let scale8 = _mm256_setr_ps(sx, sy, sx, sy, sx, sy, sx, sy);
    let skew8 = _mm256_setr_ps(kx, ky, kx, ky, kx, ky, kx, ky);
    let trans8 = _mm256_setr_ps(tx, ty, tx, ty, tx, ty, tx, ty);

    let (chunks, tail) = pts.as_chunks_mut::<4>();
    for c in chunks {
        let v = load_pts4(c);
        let swz = _mm256_permute_ps::<0b10_11_00_01>(v);
        let out = _mm256_add_ps(
            _mm256_add_ps(_mm256_mul_ps(v, scale8), _mm256_mul_ps(swz, skew8)),
            trans8,
        );
        store_pts4(out, c);
    }
    for p in tail {
        let x = p.x;
        let y = p.y;
        p.x = x * sx + y * kx + tx;
        p.y = y * sy + x * ky + ty;
    }
}

#[inline]
#[target_feature(enable = "avx2")]
fn persp_block8(
    p0: __m256,
    p1: __m256,
    m0: __m256,
    m1: __m256,
    m2: __m256,
    m3: __m256,
    m4: __m256,
    m5: __m256,
    m6: __m256,
    m7: __m256,
    m8: __m256,
    zero: __m256,
    one: __m256,
) -> (__m256, __m256) {
    // Deinterleave without cross-lane permutes:
    // vx = [x0, x1, x4, x5 | x2, x3, x6, x7]
    // vy = [y0, y1, y4, y5 | y2, y3, y6, y7]
    let vx = _mm256_shuffle_ps::<0b10_00_10_00>(p0, p1);
    let vy = _mm256_shuffle_ps::<0b11_01_11_01>(p0, p1);

    let x = _mm256_add_ps(
        _mm256_add_ps(_mm256_mul_ps(vx, m0), _mm256_mul_ps(vy, m1)),
        m2,
    );
    let y = _mm256_add_ps(
        _mm256_add_ps(_mm256_mul_ps(vx, m3), _mm256_mul_ps(vy, m4)),
        m5,
    );
    let z = _mm256_add_ps(
        _mm256_add_ps(_mm256_mul_ps(vx, m6), _mm256_mul_ps(vy, m7)),
        m8,
    );
    let inv_z = _mm256_div_ps(one, z);
    let nz = _mm256_cmp_ps::<_CMP_NEQ_UQ>(z, zero);
    let z_scale = _mm256_blendv_ps(z, inv_z, nz);

    let rx = _mm256_mul_ps(x, z_scale);
    let ry = _mm256_mul_ps(y, z_scale);

    // Re-interleave directly back to [rx0,ry0,rx1,ry1 | rx2,ry2,rx3,ry3] and [rx4..ry7].
    (_mm256_unpacklo_ps(rx, ry), _mm256_unpackhi_ps(rx, ry))
}

#[inline]
#[target_feature(enable = "avx2")]
fn persp_block4(p: &[Point; 4], m: &Matrix) -> [Point; 4] {
    let lo = load_pts2(&[p[0], p[1]]);
    let hi = load_pts2(&[p[2], p[3]]);
    let vx = _mm_shuffle_ps::<0b10_00_10_00>(lo, hi); // [x0, x1, x2, x3]
    let vy = _mm_shuffle_ps::<0b11_01_11_01>(lo, hi); // [y0, y1, y2, y3]

    let x = _mm_add_ps(
        _mm_add_ps(
            _mm_mul_ps(vx, _mm_set1_ps(m.mat[MSCALE_X])),
            _mm_mul_ps(vy, _mm_set1_ps(m.mat[MSKEW_X])),
        ),
        _mm_set1_ps(m.mat[MTRANS_X]),
    );
    let y = _mm_add_ps(
        _mm_add_ps(
            _mm_mul_ps(vx, _mm_set1_ps(m.mat[MSKEW_Y])),
            _mm_mul_ps(vy, _mm_set1_ps(m.mat[MSCALE_Y])),
        ),
        _mm_set1_ps(m.mat[MTRANS_Y]),
    );
    let z = _mm_add_ps(
        _mm_add_ps(
            _mm_mul_ps(vx, _mm_set1_ps(m.mat[MPERSP_0])),
            _mm_mul_ps(vy, _mm_set1_ps(m.mat[MPERSP_1])),
        ),
        _mm_set1_ps(m.mat[MPERSP_2]),
    );
    let inv_z = _mm_div_ps(_mm_set1_ps(1.0), z);
    let nz = _mm_cmp_ps::<_CMP_NEQ_UQ>(z, _mm_setzero_ps());
    let z_scale = _mm_blendv_ps(z, inv_z, nz);

    let rx = _mm_mul_ps(x, z_scale);
    let ry = _mm_mul_ps(y, z_scale);

    let out_lo = _mm_unpacklo_ps(rx, ry);
    let out_hi = _mm_unpackhi_ps(rx, ry);
    let mut out = [Point::ZERO; 4];
    let (halves, _) = out.as_chunks_mut::<2>();
    store_pts2(out_lo, &mut halves[0]);
    store_pts2(out_hi, &mut halves[1]);
    out
}

/// Safe AVX2 8-points/iter perspective transform (100% bit-exact including `z == ±0`, `Inf`, `NaN`).
#[target_feature(enable = "avx2")]
pub fn persp_pts_avx2(m: &Matrix, dst: &mut [Point], src: &[Point]) {
    let n = dst.len().min(src.len());
    let (dc8, drem8) = dst[..n].as_chunks_mut::<8>();
    let (sc8, srem8) = src[..n].as_chunks::<8>();

    if !dc8.is_empty() {
        let m0 = _mm256_set1_ps(m.mat[MSCALE_X]);
        let m1 = _mm256_set1_ps(m.mat[MSKEW_X]);
        let m2 = _mm256_set1_ps(m.mat[MTRANS_X]);
        let m3 = _mm256_set1_ps(m.mat[MSKEW_Y]);
        let m4 = _mm256_set1_ps(m.mat[MSCALE_Y]);
        let m5 = _mm256_set1_ps(m.mat[MTRANS_Y]);
        let m6 = _mm256_set1_ps(m.mat[MPERSP_0]);
        let m7 = _mm256_set1_ps(m.mat[MPERSP_1]);
        let m8 = _mm256_set1_ps(m.mat[MPERSP_2]);
        let zero = _mm256_setzero_ps();
        let one = _mm256_set1_ps(1.0);
        for (d, s) in dc8.iter_mut().zip(sc8.iter()) {
            let (sh, _) = s.as_chunks::<4>();
            let (dh, _) = d.as_chunks_mut::<4>();
            let (o0, o1) = persp_block8(
                load_pts4(&sh[0]),
                load_pts4(&sh[1]),
                m0,
                m1,
                m2,
                m3,
                m4,
                m5,
                m6,
                m7,
                m8,
                zero,
                one,
            );
            store_pts4(o0, &mut dh[0]);
            store_pts4(o1, &mut dh[1]);
        }
    }

    let (dc4, dtail) = drem8.as_chunks_mut::<4>();
    let (sc4, stail) = srem8.as_chunks::<4>();
    for (d, s) in dc4.iter_mut().zip(sc4.iter()) {
        *d = persp_block4(s, m);
    }
    for (d, s) in dtail.iter_mut().zip(stail.iter()) {
        *d = m.map_point_perspective(*s);
    }
}

/// Safe AVX2 8-points/iter in-place perspective transform.
#[target_feature(enable = "avx2")]
pub fn persp_pts_in_place_avx2(m: &Matrix, pts: &mut [Point]) {
    let (c8, rem8) = pts.as_chunks_mut::<8>();
    if !c8.is_empty() {
        let m0 = _mm256_set1_ps(m.mat[MSCALE_X]);
        let m1 = _mm256_set1_ps(m.mat[MSKEW_X]);
        let m2 = _mm256_set1_ps(m.mat[MTRANS_X]);
        let m3 = _mm256_set1_ps(m.mat[MSKEW_Y]);
        let m4 = _mm256_set1_ps(m.mat[MSCALE_Y]);
        let m5 = _mm256_set1_ps(m.mat[MTRANS_Y]);
        let m6 = _mm256_set1_ps(m.mat[MPERSP_0]);
        let m7 = _mm256_set1_ps(m.mat[MPERSP_1]);
        let m8 = _mm256_set1_ps(m.mat[MPERSP_2]);
        let zero = _mm256_setzero_ps();
        let one = _mm256_set1_ps(1.0);
        for c in c8 {
            let (h, _) = c.as_chunks_mut::<4>();
            let (o0, o1) = persp_block8(
                load_pts4(&h[0]),
                load_pts4(&h[1]),
                m0,
                m1,
                m2,
                m3,
                m4,
                m5,
                m6,
                m7,
                m8,
                zero,
                one,
            );
            store_pts4(o0, &mut h[0]);
            store_pts4(o1, &mut h[1]);
        }
    }
    let (c4, tail) = rem8.as_chunks_mut::<4>();
    for c in c4 {
        *c = persp_block4(c, m);
    }
    for p in tail {
        *p = m.map_point_perspective(*p);
    }
}

/// Safe AVX2 `Matrix::map_points`.
#[target_feature(enable = "avx2")]
pub fn map_points_avx2(m: &Matrix, dst: &mut [Point], src: &[Point]) {
    let mask = m.get_type_cached();
    if (mask & PERSPECTIVE_MASK) != 0 {
        persp_pts_avx2(m, dst, src);
    } else if (mask & AFFINE_MASK) != 0 {
        affine_vpts_avx2(m, dst, src);
    } else if (mask & SCALE_MASK) != 0 {
        scale_pts_avx2(m, dst, src);
    } else if (mask & TRANSLATE_MASK) != 0 {
        trans_pts_avx2(m, dst, src);
    } else {
        Matrix::identity_pts(dst, src);
    }
}

/// Safe AVX2 `Matrix::map_points_in_place`.
#[target_feature(enable = "avx2")]
pub fn map_points_in_place_avx2(m: &Matrix, pts: &mut [Point]) {
    let mask = m.get_type_cached();
    if (mask & PERSPECTIVE_MASK) != 0 {
        persp_pts_in_place_avx2(m, pts);
    } else if (mask & AFFINE_MASK) != 0 {
        affine_vpts_in_place_avx2(m, pts);
    } else if (mask & SCALE_MASK) != 0 {
        scale_pts_in_place_avx2(m, pts);
    } else if (mask & TRANSLATE_MASK) != 0 {
        trans_pts_in_place_avx2(m, pts);
    }
}

/// Safe AVX2 `Matrix::map_vectors`.
#[target_feature(enable = "avx2")]
pub fn map_vectors_avx2(m: &Matrix, dst: &mut [Point], src: &[Point]) {
    let count = dst.len().min(src.len());
    if m.has_perspective() {
        let origin = m.map_point_perspective(Point::ZERO);
        persp_pts_avx2(m, &mut dst[..count], &src[..count]);
        let orig8 = _mm256_setr_ps(
            origin.x, origin.y, origin.x, origin.y, origin.x, origin.y, origin.x, origin.y,
        );
        let (chunks, tail) = dst[..count].as_chunks_mut::<4>();
        for c in chunks {
            store_pts4(_mm256_sub_ps(load_pts4(c), orig8), c);
        }
        for p in tail {
            *p = *p - origin;
        }
    } else {
        let mut tmp = *m;
        tmp.mat[MTRANS_X] = 0.0;
        tmp.mat[MTRANS_Y] = 0.0;
        tmp.type_mask &= !TRANSLATE_MASK;
        map_points_avx2(&tmp, &mut dst[..count], &src[..count]);
    }
}

/// Safe AVX2 `Matrix::map_vectors_in_place`.
#[target_feature(enable = "avx2")]
pub fn map_vectors_in_place_avx2(m: &Matrix, vecs: &mut [Point]) {
    if m.has_perspective() {
        let origin = m.map_point_perspective(Point::ZERO);
        persp_pts_in_place_avx2(m, vecs);
        let orig8 = _mm256_setr_ps(
            origin.x, origin.y, origin.x, origin.y, origin.x, origin.y, origin.x, origin.y,
        );
        let (chunks, tail) = vecs.as_chunks_mut::<4>();
        for c in chunks {
            store_pts4(_mm256_sub_ps(load_pts4(c), orig8), c);
        }
        for p in tail {
            *p = *p - origin;
        }
    } else {
        let mut tmp = *m;
        tmp.mat[MTRANS_X] = 0.0;
        tmp.mat[MTRANS_Y] = 0.0;
        tmp.type_mask &= !TRANSLATE_MASK;
        map_points_in_place_avx2(&tmp, vecs);
    }
}

/// Safe AVX2 `Matrix::map_points_to_homogeneous` (4 points/iter).
#[target_feature(enable = "avx2")]
pub fn map_points_to_homogeneous_avx2(m: &Matrix, dst: &mut [Point3], src: &[Point]) {
    let count = dst.len().min(src.len());
    if m.is_identity() {
        for i in 0..count {
            dst[i] = Point3::new(src[i].x, src[i].y, 1.0);
        }
        return;
    }

    let is_persp = m.has_perspective();
    let m0 = _mm_set1_ps(m.mat[0]);
    let m1 = _mm_set1_ps(m.mat[1]);
    let m2 = _mm_set1_ps(m.mat[2]);
    let m3 = _mm_set1_ps(m.mat[3]);
    let m4 = _mm_set1_ps(m.mat[4]);
    let m5 = _mm_set1_ps(m.mat[5]);
    let m6 = _mm_set1_ps(m.mat[6]);
    let m7 = _mm_set1_ps(m.mat[7]);
    let m8 = _mm_set1_ps(m.mat[8]);

    let (dc, dtail) = dst[..count].as_chunks_mut::<4>();
    let (sc, stail) = src[..count].as_chunks::<4>();
    for (d, s) in dc.iter_mut().zip(sc.iter()) {
        let lo = load_pts2(&[s[0], s[1]]);
        let hi = load_pts2(&[s[2], s[3]]);
        let vx = _mm_shuffle_ps::<0b10_00_10_00>(lo, hi);
        let vy = _mm_shuffle_ps::<0b11_01_11_01>(lo, hi);

        let rx = _mm_add_ps(_mm_add_ps(_mm_mul_ps(m0, vx), _mm_mul_ps(m1, vy)), m2);
        let ry = _mm_add_ps(_mm_add_ps(_mm_mul_ps(m3, vx), _mm_mul_ps(m4, vy)), m5);

        let rx0 = f32::from_bits(_mm_extract_ps::<0>(rx) as u32);
        let rx1 = f32::from_bits(_mm_extract_ps::<1>(rx) as u32);
        let rx2 = f32::from_bits(_mm_extract_ps::<2>(rx) as u32);
        let rx3 = f32::from_bits(_mm_extract_ps::<3>(rx) as u32);
        let ry0 = f32::from_bits(_mm_extract_ps::<0>(ry) as u32);
        let ry1 = f32::from_bits(_mm_extract_ps::<1>(ry) as u32);
        let ry2 = f32::from_bits(_mm_extract_ps::<2>(ry) as u32);
        let ry3 = f32::from_bits(_mm_extract_ps::<3>(ry) as u32);

        if is_persp {
            let rw = _mm_add_ps(_mm_add_ps(_mm_mul_ps(m6, vx), _mm_mul_ps(m7, vy)), m8);
            d[0] = Point3::new(rx0, ry0, f32::from_bits(_mm_extract_ps::<0>(rw) as u32));
            d[1] = Point3::new(rx1, ry1, f32::from_bits(_mm_extract_ps::<1>(rw) as u32));
            d[2] = Point3::new(rx2, ry2, f32::from_bits(_mm_extract_ps::<2>(rw) as u32));
            d[3] = Point3::new(rx3, ry3, f32::from_bits(_mm_extract_ps::<3>(rw) as u32));
        } else {
            d[0] = Point3::new(rx0, ry0, 1.0);
            d[1] = Point3::new(rx1, ry1, 1.0);
            d[2] = Point3::new(rx2, ry2, 1.0);
            d[3] = Point3::new(rx3, ry3, 1.0);
        }
    }

    if is_persp {
        for (d, s) in dtail.iter_mut().zip(stail.iter()) {
            *d = Point3::new(
                m.mat[0] * s.x + m.mat[1] * s.y + m.mat[2],
                m.mat[3] * s.x + m.mat[4] * s.y + m.mat[5],
                m.mat[6] * s.x + m.mat[7] * s.y + m.mat[8],
            );
        }
    } else {
        for (d, s) in dtail.iter_mut().zip(stail.iter()) {
            *d = Point3::new(
                m.mat[0] * s.x + m.mat[1] * s.y + m.mat[2],
                m.mat[3] * s.x + m.mat[4] * s.y + m.mat[5],
                1.0,
            );
        }
    }
}

// ============================================================================
// Safe AVX2 Matrix::map_rect (single-register 4-corner affine + bounds)
// ============================================================================

#[inline]
#[target_feature(enable = "avx2")]
fn sort_as_rect_xmm(ltrb: __m128) -> Rect {
    // rblt = [ltrb[2], ltrb[3], ltrb[0], ltrb[1]]
    let rblt = _mm_shuffle_ps::<0b01_00_11_10>(ltrb, ltrb);
    // Match `cpp_min_f32(ltrb[2], rblt[2])` = `if rblt[2] < ltrb[2] { rblt[2] } else { ltrb[2] }`
    // and `cpp_max_f32(ltrb[0], rblt[0])` = `if rblt[0] > ltrb[0] { rblt[0] } else { ltrb[0] }`.
    let min_v = _mm_min_ps(rblt, ltrb);
    let max_v = _mm_max_ps(rblt, ltrb);
    Rect::make_ltrb(
        f32::from_bits(_mm_extract_ps::<2>(min_v) as u32),
        f32::from_bits(_mm_extract_ps::<3>(min_v) as u32),
        f32::from_bits(_mm_extract_ps::<0>(max_v) as u32),
        f32::from_bits(_mm_extract_ps::<1>(max_v) as u32),
    )
}

/// Safe AVX2 `Matrix::map_rect_scale_translate`.
#[target_feature(enable = "avx2")]
pub fn map_rect_scale_translate_avx2(m: &Matrix, src: Rect) -> Rect {
    let r = _mm_setr_ps(src.left, src.top, src.right, src.bottom);
    let s = _mm_setr_ps(
        m.mat[MSCALE_X],
        m.mat[MSCALE_Y],
        m.mat[MSCALE_X],
        m.mat[MSCALE_Y],
    );
    let t = _mm_setr_ps(
        m.mat[MTRANS_X],
        m.mat[MTRANS_Y],
        m.mat[MTRANS_X],
        m.mat[MTRANS_Y],
    );
    sort_as_rect_xmm(_mm_add_ps(_mm_mul_ps(r, s), t))
}

/// Safe AVX2 `Matrix::map_rect_non_perspective`.
/// Evaluates `type_mask` once and transforms+bounds all 4 affine corners in one `__m256`.
#[target_feature(enable = "avx2")]
pub fn map_rect_non_perspective_avx2(m: &Matrix, src: Rect) -> Option<(Rect, bool)> {
    let full_mask = if (m.type_mask & UNKNOWN_MASK) != 0 {
        m.compute_type_mask() as i32
    } else {
        m.type_mask
    };
    let ty = full_mask & 0xF;
    if ty <= TRANSLATE_MASK {
        let r = _mm_setr_ps(src.left, src.top, src.right, src.bottom);
        let t = _mm_setr_ps(
            m.mat[MTRANS_X],
            m.mat[MTRANS_Y],
            m.mat[MTRANS_X],
            m.mat[MTRANS_Y],
        );
        return Some((sort_as_rect_xmm(_mm_add_ps(r, t)), true));
    }
    if (ty & !(SCALE_MASK | TRANSLATE_MASK)) == 0 {
        return Some((map_rect_scale_translate_avx2(m, src), true));
    }
    if (ty & PERSPECTIVE_MASK) != 0 {
        return None;
    }

    // Affine: all 4 quad corners in a single __m256!
    let quad = _mm256_setr_ps(
        src.left, src.top, src.right, src.top, src.right, src.bottom, src.left, src.bottom,
    );
    let sx = m.mat[MSCALE_X];
    let sy = m.mat[MSCALE_Y];
    let kx = m.mat[MSKEW_X];
    let ky = m.mat[MSKEW_Y];
    let tx = m.mat[MTRANS_X];
    let ty_m = m.mat[MTRANS_Y];

    let scale8 = _mm256_setr_ps(sx, sy, sx, sy, sx, sy, sx, sy);
    let skew8 = _mm256_setr_ps(kx, ky, kx, ky, kx, ky, kx, ky);
    let trans8 = _mm256_setr_ps(tx, ty_m, tx, ty_m, tx, ty_m, tx, ty_m);
    let swz = _mm256_permute_ps::<0b10_11_00_01>(quad);
    let mapped = _mm256_add_ps(
        _mm256_add_ps(_mm256_mul_ps(quad, scale8), _mm256_mul_ps(swz, skew8)),
        trans8,
    );

    let zero = _mm256_setzero_ps();
    let finite_mask =
        _mm256_movemask_ps(_mm256_cmp_ps::<_CMP_EQ_OQ>(_mm256_mul_ps(mapped, zero), zero));
    let stays = (full_mask & RECT_STAYS_RECT_MASK) != 0;
    if finite_mask != 0xFF {
        return Some((Rect::make_ltrb(f32::NAN, f32::NAN, f32::NAN, f32::NAN), stays));
    }

    let lo = _mm256_castps256_ps128(mapped);
    let hi = _mm256_extractf128_ps::<1>(mapped);
    let min2 = _mm_min_ps(lo, hi);
    let min1 = _mm_min_ps(min2, _mm_movehl_ps(min2, min2));
    let max2 = _mm_max_ps(lo, hi);
    let max1 = _mm_max_ps(max2, _mm_movehl_ps(max2, max2));

    let dst = Rect::make_ltrb(
        _mm_cvtss_f32(min1),
        f32::from_bits(_mm_extract_ps::<1>(min1) as u32),
        _mm_cvtss_f32(max1),
        f32::from_bits(_mm_extract_ps::<1>(max1) as u32),
    );
    Some((dst, stays))
}
