#![forbid(unsafe_code)]

//! Safe AVX2 SIMD kernels for `skia-rs-path` bounds, verb analysis, convexity,
//! first-direction, point interpolation, and non-perspective in-place transforms.
//!
//! Uses only safe value-level `core::arch::x86_64` intrinsics inside
//! `#[target_feature(enable = "avx2")]` functions (zero pointer intrinsics,
//! zero `unsafe`, 100% bit-exact IEEE-754 parity with scalar implementations).

use core::arch::x86_64::*;

use crate::analysis::{
    compute_tight_bounds, cross_prod, find_diff_pt, find_min_max_x_at_y, sign_neg,
    trim_trailing_moves, Convexicator, FirstDirContourIter, VALUE_NEVER_RETURNED_BY_SIGN,
};
use crate::iter::PathIter;
use crate::shapes::transform_dir_and_start;
use crate::types::{
    Convexity, Direction, FirstDirection, PathIsAType, PathRaw, Verb, SEG_LINE,
};
use skia_rs_geometry::{Matrix, Point, Rect};

// ============================================================================
// Safe 256-bit load/store helpers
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
fn load_u8x32(b: &[u8; 32]) -> __m256i {
    let q0 = i64::from_ne_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]);
    let q1 = i64::from_ne_bytes([b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]]);
    let q2 = i64::from_ne_bytes([b[16], b[17], b[18], b[19], b[20], b[21], b[22], b[23]]);
    let q3 = i64::from_ne_bytes([b[24], b[25], b[26], b[27], b[28], b[29], b[30], b[31]]);
    _mm256_setr_epi64x(q0, q1, q2, q3)
}

#[inline]
#[target_feature(enable = "avx2")]
fn load_verbs32(v: &[Verb; 32]) -> __m256i {
    let q0 = i64::from_ne_bytes([
        v[0] as u8, v[1] as u8, v[2] as u8, v[3] as u8,
        v[4] as u8, v[5] as u8, v[6] as u8, v[7] as u8,
    ]);
    let q1 = i64::from_ne_bytes([
        v[8] as u8, v[9] as u8, v[10] as u8, v[11] as u8,
        v[12] as u8, v[13] as u8, v[14] as u8, v[15] as u8,
    ]);
    let q2 = i64::from_ne_bytes([
        v[16] as u8, v[17] as u8, v[18] as u8, v[19] as u8,
        v[20] as u8, v[21] as u8, v[22] as u8, v[23] as u8,
    ]);
    let q3 = i64::from_ne_bytes([
        v[24] as u8, v[25] as u8, v[26] as u8, v[27] as u8,
        v[28] as u8, v[29] as u8, v[30] as u8, v[31] as u8,
    ]);
    _mm256_setr_epi64x(q0, q1, q2, q3)
}

// ============================================================================
// Safe AVX2 Verb Validation & Segment Mask (32 verbs/iter)
// ============================================================================

/// Validates that all raw verb bytes are `<= 5` (`Verb::Move..=Verb::Close`) at 32 bytes/iter.
#[target_feature(enable = "avx2")]
pub fn all_verbs_valid_avx2(raw: &[u8]) -> bool {
    let five = _mm256_set1_epi8(5);
    let (chunks, tail) = raw.as_chunks::<32>();
    for chunk in chunks {
        let v = load_u8x32(chunk);
        // Unsigned max(v, 5) == 5 iff every byte is in 0..=5.
        let ok = _mm256_cmpeq_epi8(_mm256_max_epu8(v, five), five);
        if _mm256_movemask_epi8(ok) != -1 {
            return false;
        }
    }
    tail.iter().all(|&b| b <= 5)
}

/// Safe AVX2 `compute_segment_mask` (32 verbs/iter via `vpshufb` LUT).
#[target_feature(enable = "avx2")]
pub fn compute_segment_mask_avx2(verbs: &[Verb]) -> u8 {
    let (chunks, tail) = verbs.as_chunks::<32>();
    let mut mask = 0u8;
    if !chunks.is_empty() {
        // Move(0)->0, Line(1)->1, Quad(2)->2, Conic(3)->4, Cubic(4)->8, Close(5)->0
        let lut = _mm256_setr_epi8(
            0, 1, 2, 4, 8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
            0, 1, 2, 4, 8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        );
        let mut acc = _mm256_setzero_si256();
        for chunk in chunks {
            let v = load_verbs32(chunk);
            acc = _mm256_or_si256(acc, _mm256_shuffle_epi8(lut, v));
        }
        // Horizontal byte-OR across 32 lanes
        let lo = _mm256_castsi256_si128(acc);
        let hi = _mm256_extracti128_si256::<1>(acc);
        let o16 = _mm_or_si128(lo, hi);
        let q0 = _mm_extract_epi64::<0>(o16) as u64;
        let q1 = _mm_extract_epi64::<1>(o16) as u64;
        let q = q0 | q1;
        let w = (q as u32) | ((q >> 32) as u32);
        let h = (w as u16) | ((w >> 16) as u16);
        mask = (h as u8) | ((h >> 8) as u8);
    }
    for &v in tail {
        mask |= v.segment_mask();
    }
    mask
}

// ============================================================================
// Safe AVX2 Bounds & Finiteness
// ============================================================================

/// Safe AVX2 `trimmed_bounds` using 8-points/iter AVX2 `Rect::bounds_avx2`.
#[target_feature(enable = "avx2")]
pub fn trimmed_bounds_avx2(pts: &[Point], vbs: &[Verb]) -> Option<Rect> {
    let slice = if vbs.len() > 1 && *vbs.last().unwrap() == Verb::Close {
        pts
    } else if vbs.len() > 1 && *vbs.last().unwrap() == Verb::Move {
        if pts.is_empty() || !pts.last().unwrap().is_finite() {
            return None;
        }
        &pts[..pts.len() - 1]
    } else {
        pts
    };
    Rect::bounds_avx2(slice)
}

/// O(1)-verb `trimmed_bounds` variant taking only the verb count and last verb,
/// avoiding a full-path verb validation scan when only the trailing verb matters.
#[target_feature(enable = "avx2")]
pub fn trimmed_bounds_last_verb_avx2(
    pts: &[Point],
    vb_count: usize,
    last_verb: Option<Verb>,
) -> Option<Rect> {
    let slice = if vb_count > 1 && last_verb == Some(Verb::Close) {
        pts
    } else if vb_count > 1 && last_verb == Some(Verb::Move) {
        if pts.is_empty() || !pts.last().unwrap().is_finite() {
            return None;
        }
        &pts[..pts.len() - 1]
    } else {
        pts
    };
    Rect::bounds_avx2(slice)
}

/// Safe AVX2 finiteness check for point slices (8 points/iter dual-accumulator).
#[target_feature(enable = "avx2")]
pub fn points_is_finite_avx2(pts: &[Point]) -> bool {
    let zero = _mm256_setzero_ps();
    let (chunks8, rem8) = pts.as_chunks::<8>();
    let mut acc0 = zero;
    let mut acc1 = zero;
    for chunk in chunks8 {
        let (halves, _) = chunk.as_chunks::<4>();
        acc0 = _mm256_mul_ps(acc0, load_pts4(&halves[0]));
        acc1 = _mm256_mul_ps(acc1, load_pts4(&halves[1]));
    }
    let (chunks4, tail) = rem8.as_chunks::<4>();
    for chunk in chunks4 {
        acc0 = _mm256_mul_ps(acc0, load_pts4(chunk));
    }
    let prod = _mm256_add_ps(acc0, acc1);
    if _mm256_movemask_ps(_mm256_cmp_ps::<_CMP_EQ_OQ>(prod, zero)) != 0xFF {
        return false;
    }
    let mut accum = 0.0_f32;
    for &p in tail {
        accum *= p.x;
        accum *= p.y;
    }
    accum == 0.0
}

// ============================================================================
// Safe AVX2 Point Geometry Predicates
// ============================================================================

/// Safe AVX2 `is_axis_aligned` (4 consecutive segments/iter, 100% bit-exact including NaN).
#[target_feature(enable = "avx2")]
pub fn is_axis_aligned_avx2(pts: &[Point]) -> bool {
    let n = pts.len();
    if n <= 1 {
        return true;
    }
    let mut i = 0usize;
    while i + 4 < n {
        let p_prev = _mm256_setr_ps(
            pts[i].x, pts[i].y, pts[i + 1].x, pts[i + 1].y,
            pts[i + 2].x, pts[i + 2].y, pts[i + 3].x, pts[i + 3].y,
        );
        let p_curr = _mm256_setr_ps(
            pts[i + 1].x, pts[i + 1].y, pts[i + 2].x, pts[i + 2].y,
            pts[i + 3].x, pts[i + 3].y, pts[i + 4].x, pts[i + 4].y,
        );
        let eq = _mm256_cmp_ps::<_CMP_EQ_OQ>(p_prev, p_curr);
        let eq_swz = _mm256_permute_ps::<0b10_11_00_01>(eq);
        let either = _mm256_or_ps(eq, eq_swz);
        if _mm256_movemask_ps(either) != 0xFF {
            return false;
        }
        i += 4;
    }
    while i + 1 < n {
        if pts[i].x != pts[i + 1].x && pts[i].y != pts[i + 1].y {
            return false;
        }
        i += 1;
    }
    true
}

/// Safe AVX2 `all_points_eq` (4 points/iter, 100% bit-exact including NaN).
#[target_feature(enable = "avx2")]
pub fn all_points_eq_avx2(pts: &[Point]) -> bool {
    if pts.len() <= 1 {
        return true;
    }
    let first = pts[0];
    let first8 = _mm256_setr_ps(
        first.x, first.y, first.x, first.y, first.x, first.y, first.x, first.y,
    );
    let (chunks, tail) = pts[1..].as_chunks::<4>();
    for chunk in chunks {
        let eq = _mm256_cmp_ps::<_CMP_EQ_OQ>(load_pts4(chunk), first8);
        if _mm256_movemask_ps(eq) != 0xFF {
            return false;
        }
    }
    for &p in tail {
        if first != p {
            return false;
        }
    }
    true
}

// ============================================================================
// Safe AVX2 Convexity, First-Direction & Tight Bounds
// ============================================================================

/// Safe AVX2 equivalent of `Convexicator::is_concave_by_sign` (4 segments/iter fast monotonic skip).
#[target_feature(enable = "avx2")]
pub fn is_concave_by_sign_avx2(points: &[Point]) -> bool {
    if points.len() <= 3 {
        return false;
    }
    let first_pt = points[0];
    let mut curr_pt = first_pt;
    let mut dxes = 0i32;
    let mut dyes = 0i32;
    let mut last_sx = VALUE_NEVER_RETURNED_BY_SIGN;
    let mut last_sy = VALUE_NEVER_RETURNED_BY_SIGN;

    #[inline]
    fn scalar_step(
        pt: Point,
        curr_pt: &mut Point,
        dxes: &mut i32,
        dyes: &mut i32,
        last_sx: &mut i32,
        last_sy: &mut i32,
    ) -> bool {
        let vec = pt - *curr_pt;
        if !vec.is_zero() {
            if !vec.is_finite() {
                return true;
            }
            let sx = sign_neg(vec.x);
            let sy = sign_neg(vec.y);
            *dxes += i32::from(sx != *last_sx);
            *dyes += i32::from(sy != *last_sy);
            if *dxes > 3 || *dyes > 3 {
                return true;
            }
            *last_sx = sx;
            *last_sy = sy;
        }
        *curr_pt = pt;
        false
    }

    let zero = _mm256_setzero_ps();
    let (chunks, tail) = points[1..].as_chunks::<4>();
    for chunk in chunks {
        if last_sx != VALUE_NEVER_RETURNED_BY_SIGN {
            let prev_v = _mm256_setr_ps(
                curr_pt.x, curr_pt.y, chunk[0].x, chunk[0].y,
                chunk[1].x, chunk[1].y, chunk[2].x, chunk[2].y,
            );
            let curr_v = load_pts4(chunk);
            let dv = _mm256_sub_ps(curr_v, prev_v);
            let fin_mask =
                _mm256_movemask_ps(_mm256_cmp_ps::<_CMP_EQ_OQ>(_mm256_mul_ps(dv, zero), zero));
            if fin_mask == 0xFF {
                let eq0_mask = _mm256_movemask_ps(_mm256_cmp_ps::<_CMP_EQ_OQ>(dv, zero));
                // Check if all 4 vectors are non-zero (`!(dx == 0 && dy == 0)` for each lane pair).
                if (eq0_mask & (eq0_mask >> 1) & 0x55) == 0 {
                    let lt0_mask = _mm256_movemask_ps(_mm256_cmp_ps::<_CMP_LT_OQ>(dv, zero));
                    let want_pair = (last_sx & 1) | ((last_sy & 1) << 1);
                    let want_all = want_pair * 0x55;
                    if lt0_mask == want_all {
                        curr_pt = chunk[3];
                        continue;
                    }
                }
            }
        }
        for &pt in chunk {
            if scalar_step(
                pt,
                &mut curr_pt,
                &mut dxes,
                &mut dyes,
                &mut last_sx,
                &mut last_sy,
            ) {
                return true;
            }
        }
    }

    for &pt in tail {
        if scalar_step(
            pt,
            &mut curr_pt,
            &mut dxes,
            &mut dyes,
            &mut last_sx,
            &mut last_sy,
        ) {
            return true;
        }
    }
    scalar_step(
        first_pt,
        &mut curr_pt,
        &mut dxes,
        &mut dyes,
        &mut last_sx,
        &mut last_sy,
    )
}

/// Safe AVX2 `compute_convexity` using `is_concave_by_sign_avx2`.
#[target_feature(enable = "avx2")]
pub fn compute_convexity_avx2(
    points: &[Point],
    vbs: &[Verb],
    conic_weights: &[f32],
) -> Convexity {
    let (points, vbs) = trim_trailing_moves(points, vbs);
    if vbs.is_empty() {
        return Convexity::ConvexDegenerate;
    }
    if is_concave_by_sign_avx2(points) {
        return Convexity::Concave;
    }

    let mut contour_count = 0;
    let mut needs_close = false;
    let mut state = Convexicator::new();
    let mut iter = PathIter::new(points, vbs, conic_weights);

    while let Some(rec) = iter.next_rec() {
        let verb = rec.verb;
        let pts = rec.pts();

        if contour_count == 0 {
            if verb == Verb::Move {
                state.set_move_pt(pts[0]);
            } else {
                contour_count += 1;
                needs_close = true;
            }
        }
        if contour_count == 1 {
            if verb == Verb::Close || verb == Verb::Move {
                if !state.close() {
                    return Convexity::Concave;
                }
                needs_close = false;
                contour_count += 1;
            } else {
                let count = verb.pts_in_verb();
                for i in 1..=count {
                    if !state.add_pt(pts[i]) {
                        return Convexity::Concave;
                    }
                }
            }
        } else if verb != Verb::Move {
            return Convexity::Concave;
        }
    }

    if needs_close && !state.close() {
        return Convexity::Concave;
    }

    let first_dir = state.first_direction;
    if first_dir == FirstDirection::Unknown && state.reversals >= 3 {
        return Convexity::Concave;
    }
    first_dir.to_convexity()
}

/// Safe AVX2 `find_max_y` (4 points/iter fast skip, 100% bit-exact ties & NaN).
#[target_feature(enable = "avx2")]
pub fn find_max_y_avx2(pts: &[Point]) -> usize {
    let mut max_y = pts[0].y;
    let mut first_index = 0usize;
    let mut max_v = _mm256_set1_ps(max_y);

    let (chunks, tail) = pts[1..].as_chunks::<4>();
    for (ci, chunk) in chunks.iter().enumerate() {
        let v = load_pts4(chunk);
        // Odd lanes (bits 1, 3, 5, 7 -> mask 0xAA) hold y coordinates.
        let gt_mask = _mm256_movemask_ps(_mm256_cmp_ps::<_CMP_GT_OQ>(v, max_v)) & 0xAA;
        if gt_mask != 0 {
            let base = 1 + ci * 4;
            for (j, p) in chunk.iter().enumerate() {
                if p.y > max_y {
                    max_y = p.y;
                    first_index = base + j;
                }
            }
            max_v = _mm256_set1_ps(max_y);
        }
    }
    let tail_base = 1 + chunks.len() * 4;
    for (j, p) in tail.iter().enumerate() {
        if p.y > max_y {
            max_y = p.y;
            first_index = tail_base + j;
        }
    }
    first_index
}

/// Safe AVX2 `compute_first_direction` using `find_max_y_avx2`.
#[target_feature(enable = "avx2")]
pub fn compute_first_direction_avx2(raw: &PathRaw<'_>) -> FirstDirection {
    let mut iter = FirstDirContourIter::new(raw.points, raw.verbs);
    let mut ymax = raw.bounds.top;
    let mut ymax_cross = 0.0_f32;

    while let Some(pts) = iter.next_pts() {
        let n = pts.len();
        if n < 3 {
            continue;
        }
        let index = find_max_y_avx2(pts);
        if pts[index].y < ymax {
            continue;
        }

        let mut cross: Option<f32> = None;
        if pts[(index + 1) % n].y == pts[index].y {
            let (min_idx, max_idx) = find_min_max_x_at_y(pts, index);
            if min_idx != max_idx {
                cross = Some((min_idx as isize - max_idx as isize) as f32);
            }
        }
        let cross = match cross {
            Some(c) => c,
            None => {
                let prev = find_diff_pt(pts, index, n - 1);
                if prev == index {
                    continue;
                }
                let next = find_diff_pt(pts, index, 1);
                let mut c = cross_prod(pts[prev], pts[index], pts[next]);
                if c == 0.0 && pts[prev].y == pts[index].y && pts[next].y == pts[index].y {
                    c = pts[index].x - pts[next].x;
                }
                c
            }
        };

        if cross != 0.0 {
            ymax = pts[index].y;
            ymax_cross = cross;
        }
    }

    if ymax_cross != 0.0 {
        if ymax_cross > 0.0 {
            FirstDirection::Cw
        } else {
            FirstDirection::Ccw
        }
    } else {
        FirstDirection::Unknown
    }
}

/// Safe AVX2 `compute_tight_bounds`.
/// For polyline paths (only Move/Line/Close) with finite points, computes exact bounds
/// at 8 points/iter via `Rect::bounds_avx2`, falling back to full curve extrema otherwise.
#[target_feature(enable = "avx2")]
pub fn compute_tight_bounds_avx2(
    points: &[Point],
    verbs: &[Verb],
    conic_weights: &[f32],
) -> Rect {
    if verbs.is_empty() {
        return Rect::EMPTY;
    }
    if compute_segment_mask_avx2(verbs) <= SEG_LINE && !points.is_empty() {
        // Count non-Close verbs (Move=1pt, Line=1pt, Close=0pt) so we only take the
        // bulk bounds fast path when `points` matches exact RangeIter point consumption.
        let five = _mm256_set1_epi8(Verb::Close as i8);
        let (chunks, tail) = verbs.as_chunks::<32>();
        let mut close_count = 0usize;
        for chunk in chunks {
            let eq = _mm256_cmpeq_epi8(load_verbs32(chunk), five);
            close_count += (_mm256_movemask_epi8(eq) as u32).count_ones() as usize;
        }
        for &v in tail {
            close_count += usize::from(v == Verb::Close);
        }
        if verbs.len() - close_count == points.len() {
            if let Some(r) = Rect::bounds_avx2(points) {
                return r;
            }
        }
    }
    compute_tight_bounds(points, verbs, conic_weights)
}

// ============================================================================
// Safe AVX2 Point Interpolation & Non-Perspective Transform
// ============================================================================

/// Safe AVX2 zero-alloc point interpolation (`from + (to - from) * t`, 4 points/iter).
/// Separate `vsubps` / `vmulps` / `vaddps` (no FMA) for 100% bit-exact parity.
#[target_feature(enable = "avx2")]
pub fn interpolate_points_into_avx2(
    from_pts: &[Point],
    to_pts: &[Point],
    t: f32,
    out: &mut [Point],
) {
    let n = from_pts.len().min(to_pts.len()).min(out.len());
    let tv = _mm256_set1_ps(t);
    let (fc, ftail) = from_pts[..n].as_chunks::<4>();
    let (tc, ttail) = to_pts[..n].as_chunks::<4>();
    let (oc, otail) = out[..n].as_chunks_mut::<4>();
    for ((f, to), o) in fc.iter().zip(tc.iter()).zip(oc.iter_mut()) {
        let fv = load_pts4(f);
        let tov = load_pts4(to);
        let diff = _mm256_sub_ps(tov, fv);
        store_pts4(_mm256_add_ps(fv, _mm256_mul_ps(diff, tv)), o);
    }
    for i in 0..ftail.len() {
        let diff = ttail[i] - ftail[i];
        otail[i] = Point::new(ftail[i].x + diff.x * t, ftail[i].y + diff.y * t);
    }
}

/// Single-call, zero-allocation non-perspective `SkPathBuilder::transform` helper
/// combining AVX2 `is_axis_aligned_avx2` + AVX2 `map_points_in_place_avx2`.
#[target_feature(enable = "avx2")]
pub fn transform_non_persp_in_place_avx2(
    matrix: &Matrix,
    pts: &mut [Point],
    is_a_type: &mut PathIsAType,
    is_a_dir: &mut Direction,
    is_a_start_index: &mut u8,
    convexity: &mut Convexity,
) {
    if !matrix.rect_stays_rect() || !is_axis_aligned_avx2(pts) {
        *is_a_type = PathIsAType::General;
        if convexity.is_convex() {
            *convexity = Convexity::Unknown;
        }
    }
    if *is_a_type == PathIsAType::Oval || *is_a_type == PathIsAType::RRect {
        let (dir, start) = transform_dir_and_start(
            matrix,
            *is_a_type == PathIsAType::RRect,
            *is_a_dir,
            *is_a_start_index as u32,
        );
        *is_a_dir = dir;
        *is_a_start_index = start as u8;
    }
    matrix.map_points_in_place_avx2(pts);
}
