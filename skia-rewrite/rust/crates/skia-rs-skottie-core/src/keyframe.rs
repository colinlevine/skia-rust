//! Keyframe binary search, easing weight calculation, and scalar/vec2/vector/color
//! interpolation (`modules/skottie/src/animator/*KeyframeAnimator.cpp`).

use crate::cubic_bezier::{classify_mapping, CubicMapRaw, CONSTANT_MAPPING, CUBIC_INDEX_OFFSET};
use crate::{pin_f32, radians_to_degrees, scalar_nearly_equal};

/// Exact C-ABI match for `skottie::internal::Keyframe`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct KeyframeRec {
    pub t: f32,
    pub val_bits: u32,
    pub mapping: u32,
}

impl KeyframeRec {
    #[inline]
    pub fn from_scalar(t: f32, val: f32, mapping: u32) -> Self {
        Self {
            t,
            val_bits: val.to_bits(),
            mapping,
        }
    }

    #[inline]
    pub fn from_index(t: f32, idx: u32, mapping: u32) -> Self {
        Self {
            t,
            val_bits: idx,
            mapping,
        }
    }

    #[inline]
    pub fn as_scalar(self) -> f32 {
        f32::from_bits(self.val_bits)
    }
}

/// Exact C-ABI match for `KeyframeAnimator::LERPInfo`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LerpInfo {
    pub weight: f32,
    pub v0_bits: u32,
    pub v1_bits: u32,
}

/// Exact match for `Keyframe::Value::equals(other, ty)`.
#[inline]
pub fn keyframe_value_equals(a_bits: u32, b_bits: u32, is_scalar: bool) -> bool {
    if is_scalar {
        f32::from_bits(a_bits) == f32::from_bits(b_bits)
    } else {
        a_bits == b_bits
    }
}

/// Binary-searches `kfs` (with `kfs.len() > 1` and `kfs[0].t < t < kfs[last].t`)
/// to locate the sequential segment `(lo, lo + 1)` with `kfs[lo].t <= t < kfs[lo + 1].t`.
pub fn find_segment(kfs: &[KeyframeRec], t: f32) -> (usize, usize) {
    debug_assert!(kfs.len() > 1);
    debug_assert!(t > kfs[0].t);
    debug_assert!(t < kfs[kfs.len() - 1].t);

    let mut lo = 0usize;
    let mut hi = kfs.len() - 1;

    while lo + 1 != hi {
        let mid = lo + (hi - lo) / 2;
        if t >= kfs[mid].t {
            lo = mid;
        } else {
            hi = mid;
        }
    }

    (lo, hi)
}

/// Computes the local interpolation weight within `[kf0, kf1)` at time `t`,
/// applying the optional cubic Bezier easing mapper.
#[inline]
pub fn compute_weight(kf0: KeyframeRec, kf1: KeyframeRec, t: f32, cms: &[CubicMapRaw]) -> f32 {
    let mut w = (t - kf0.t) / (kf1.t - kf0.t);
    if kf0.mapping >= CUBIC_INDEX_OFFSET {
        let mapper_index = (kf0.mapping - CUBIC_INDEX_OFFSET) as usize;
        if let Some(cm) = cms.get(mapper_index) {
            w = cm.compute_y_from_x(w);
        }
    }
    w
}

/// Main keyframe lookup matching `KeyframeAnimator::getLERPInfo(float t)`.
///
/// `cached_seg` holds the previous segment's starting keyframe index (if any),
/// and the updated cache index is returned alongside `LerpInfo`.
pub fn get_lerp_info(
    kfs: &[KeyframeRec],
    cms: &[CubicMapRaw],
    cached_seg: Option<usize>,
    t: f32,
) -> (LerpInfo, Option<usize>) {
    debug_assert!(!kfs.is_empty());

    let first = kfs[0];
    if t <= first.t {
        return (
            LerpInfo {
                weight: 0.0,
                v0_bits: first.val_bits,
                v1_bits: first.val_bits,
            },
            cached_seg,
        );
    }

    let last = kfs[kfs.len() - 1];
    if t >= last.t {
        return (
            LerpInfo {
                weight: 0.0,
                v0_bits: last.val_bits,
                v1_bits: last.val_bits,
            },
            cached_seg,
        );
    }

    let seg_lo = match cached_seg {
        Some(idx) if idx + 1 < kfs.len() && kfs[idx].t <= t && t < kfs[idx + 1].t => idx,
        Some(idx) if idx + 2 < kfs.len() && kfs[idx + 1].t <= t && t < kfs[idx + 2].t => idx + 1,
        _ => find_segment(kfs, t).0,
    };

    let kf0 = kfs[seg_lo];
    let kf1 = kfs[seg_lo + 1];

    if kf0.mapping == CONSTANT_MAPPING {
        return (
            LerpInfo {
                weight: 0.0,
                v0_bits: kf0.val_bits,
                v1_bits: kf0.val_bits,
            },
            Some(seg_lo),
        );
    }

    let w = compute_weight(kf0, kf1, t, cms);
    (
        LerpInfo {
            weight: w,
            v0_bits: kf0.val_bits,
            v1_bits: kf1.val_bits,
        },
        Some(seg_lo),
    )
}

/// Matches `skottie::internal::Lerp(a, b, t)`.
#[inline]
pub fn lerp_f32(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Interpolates a scalar keyframe and updates `target`, returning `true` if changed.
#[inline]
pub fn lerp_scalar(v0: f32, v1: f32, weight: f32, target: &mut f32) -> bool {
    let old = *target;
    let new_val = lerp_f32(v0, v1, weight);
    *target = new_val;
    new_val != old
}

/// Scalar reference implementation of [`lerp_vector`] matching
/// `VectorKeyframeAnimator::onSeek` bit-for-bit.
pub fn lerp_vector_scalar(
    v0: &[f32],
    v1: &[f32],
    weight: f32,
    is_constant: bool,
    dst: &mut [f32],
) -> bool {
    let len = dst.len();
    debug_assert_eq!(v0.len(), len);
    debug_assert_eq!(v1.len(), len);

    if is_constant {
        let mut differs = false;
        for i in 0..len {
            if dst[i].to_bits() != v0[i].to_bits() {
                differs = true;
                break;
            }
        }
        if differs {
            dst.copy_from_slice(v0);
            return true;
        }
        return false;
    }

    let mut changed = false;
    for i in 0..len {
        let new_val = lerp_f32(v0[i], v1[i], weight);
        changed |= new_val != dst[i];
        dst[i] = new_val;
    }
    changed
}

#[cfg(target_arch = "x86_64")]
mod simd_x86 {
    use core::arch::x86_64::*;

    #[inline]
    #[target_feature(enable = "sse2")]
    fn load_f32x4(a: &[f32; 4]) -> __m128 {
        _mm_setr_ps(a[0], a[1], a[2], a[3])
    }

    #[inline]
    #[target_feature(enable = "sse2")]
    fn store_f32x4(v: __m128, out: &mut [f32; 4]) {
        let vi = _mm_castps_si128(v);
        let lo = _mm_cvtsi128_si64(vi) as u64;
        let hi = _mm_cvtsi128_si64(_mm_srli_si128::<8>(vi)) as u64;
        out[0] = f32::from_bits(lo as u32);
        out[1] = f32::from_bits((lo >> 32) as u32);
        out[2] = f32::from_bits(hi as u32);
        out[3] = f32::from_bits((hi >> 32) as u32);
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    fn load_f32x8(a: &[f32; 8]) -> __m256 {
        _mm256_setr_ps(a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7])
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    fn store_f32x8(v: __m256, out: &mut [f32; 8]) {
        let vi = _mm256_castps_si256(v);
        let lo = _mm256_castsi256_si128(vi);
        let hi = _mm256_extracti128_si256::<1>(vi);
        out[0] = f32::from_bits(_mm_extract_epi32::<0>(lo) as u32);
        out[1] = f32::from_bits(_mm_extract_epi32::<1>(lo) as u32);
        out[2] = f32::from_bits(_mm_extract_epi32::<2>(lo) as u32);
        out[3] = f32::from_bits(_mm_extract_epi32::<3>(lo) as u32);
        out[4] = f32::from_bits(_mm_extract_epi32::<0>(hi) as u32);
        out[5] = f32::from_bits(_mm_extract_epi32::<1>(hi) as u32);
        out[6] = f32::from_bits(_mm_extract_epi32::<2>(hi) as u32);
        out[7] = f32::from_bits(_mm_extract_epi32::<3>(hi) as u32);
    }

    /// Safe 4-wide SSE2 vector lerp (baseline on `x86_64`), 100% bit-exact with scalar.
    #[target_feature(enable = "sse2")]
    pub fn lerp_vector_sse2(
        v0: &[f32],
        v1: &[f32],
        weight: f32,
        is_constant: bool,
        dst: &mut [f32],
    ) -> bool {
        let len = dst.len();
        debug_assert_eq!(v0.len(), len);
        debug_assert_eq!(v1.len(), len);

        if is_constant {
            let (c0, r0) = v0.as_chunks::<4>();
            let (cd, rd) = dst.as_chunks::<4>();
            let mut differs = false;
            for (a, d) in c0.iter().zip(cd.iter()) {
                let ai = _mm_castps_si128(load_f32x4(a));
                let di = _mm_castps_si128(load_f32x4(d));
                if _mm_movemask_epi8(_mm_cmpeq_epi32(ai, di)) != 0xFFFF {
                    differs = true;
                    break;
                }
            }
            if !differs {
                for (&a, &d) in r0.iter().zip(rd.iter()) {
                    if d.to_bits() != a.to_bits() {
                        differs = true;
                        break;
                    }
                }
            }
            if differs {
                dst.copy_from_slice(v0);
                return true;
            }
            return false;
        }

        let (c0, r0) = v0.as_chunks::<4>();
        let (c1, r1) = v1.as_chunks::<4>();
        let (cd, rd) = dst.as_chunks_mut::<4>();

        let vt = _mm_set1_ps(weight);
        let mut v_diff = _mm_setzero_ps();

        for ((a, b), d) in c0.iter().zip(c1.iter()).zip(cd.iter_mut()) {
            let va = load_f32x4(a);
            let vb = load_f32x4(b);
            let vd = load_f32x4(d);
            // Exact IEEE-754 order: a + (b - a) * t (no FMA)
            let v_new = _mm_add_ps(va, _mm_mul_ps(_mm_sub_ps(vb, va), vt));
            v_diff = _mm_or_ps(v_diff, _mm_cmpneq_ps(v_new, vd));
            store_f32x4(v_new, d);
        }

        let mut changed = _mm_movemask_ps(v_diff) != 0;
        for ((&a, &b), d) in r0.iter().zip(r1.iter()).zip(rd.iter_mut()) {
            let new_val = super::lerp_f32(a, b, weight);
            changed |= new_val != *d;
            *d = new_val;
        }
        changed
    }

    /// Safe 8-wide AVX2 vector lerp (`#![forbid(unsafe_code)]`), 100% bit-exact with scalar.
    #[target_feature(enable = "avx2")]
    pub fn lerp_vector_avx2(
        v0: &[f32],
        v1: &[f32],
        weight: f32,
        is_constant: bool,
        dst: &mut [f32],
    ) -> bool {
        let len = dst.len();
        debug_assert_eq!(v0.len(), len);
        debug_assert_eq!(v1.len(), len);

        if is_constant {
            let (c0, r0) = v0.as_chunks::<8>();
            let (cd, rd) = dst.as_chunks::<8>();
            let mut differs = false;
            for (a, d) in c0.iter().zip(cd.iter()) {
                let ai = _mm256_castps_si256(load_f32x8(a));
                let di = _mm256_castps_si256(load_f32x8(d));
                let xor = _mm256_xor_si256(ai, di);
                if _mm256_testz_si256(xor, xor) == 0 {
                    differs = true;
                    break;
                }
            }
            if !differs {
                for (&a, &d) in r0.iter().zip(rd.iter()) {
                    if d.to_bits() != a.to_bits() {
                        differs = true;
                        break;
                    }
                }
            }
            if differs {
                dst.copy_from_slice(v0);
                return true;
            }
            return false;
        }

        let (c0, r0) = v0.as_chunks::<8>();
        let (c1, r1) = v1.as_chunks::<8>();
        let (cd, rd) = dst.as_chunks_mut::<8>();

        let vt = _mm256_set1_ps(weight);
        let mut v_diff = _mm256_setzero_ps();

        for ((a, b), d) in c0.iter().zip(c1.iter()).zip(cd.iter_mut()) {
            let va = load_f32x8(a);
            let vb = load_f32x8(b);
            let vd = load_f32x8(d);
            // Exact IEEE-754 order: a + (b - a) * t (no FMA -> 100% bit-exact with scalar)
            let v_new = _mm256_add_ps(va, _mm256_mul_ps(_mm256_sub_ps(vb, va), vt));
            v_diff = _mm256_or_ps(v_diff, _mm256_cmp_ps::<_CMP_NEQ_UQ>(v_new, vd));
            store_f32x8(v_new, d);
        }

        let mut changed = _mm256_movemask_ps(v_diff) != 0;

        // 4-wide SSE2 tail for remaining 4..7 floats, then scalar for 0..3 floats.
        let (t0, s0) = r0.as_chunks::<4>();
        let (t1, s1) = r1.as_chunks::<4>();
        let (td, sd) = rd.as_chunks_mut::<4>();
        if !t0.is_empty() {
            let vt4 = _mm_set1_ps(weight);
            let va = load_f32x4(&t0[0]);
            let vb = load_f32x4(&t1[0]);
            let vd = load_f32x4(&td[0]);
            let v_new = _mm_add_ps(va, _mm_mul_ps(_mm_sub_ps(vb, va), vt4));
            changed |= _mm_movemask_ps(_mm_cmpneq_ps(v_new, vd)) != 0;
            store_f32x4(v_new, &mut td[0]);
        }
        for ((&a, &b), d) in s0.iter().zip(s1.iter()).zip(sd.iter_mut()) {
            let new_val = super::lerp_f32(a, b, weight);
            changed |= new_val != *d;
            *d = new_val;
        }
        changed
    }
}

/// Safe SSE2 4-wide vector keyframe interpolation, 100% bit-exact with [`lerp_vector_scalar`].
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "sse2")]
pub fn lerp_vector_sse2(
    v0: &[f32],
    v1: &[f32],
    weight: f32,
    is_constant: bool,
    dst: &mut [f32],
) -> bool {
    simd_x86::lerp_vector_sse2(v0, v1, weight, is_constant, dst)
}

/// Safe AVX2 8-wide vector keyframe interpolation, 100% bit-exact with [`lerp_vector_scalar`].
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
pub fn lerp_vector_avx2(
    v0: &[f32],
    v1: &[f32],
    weight: f32,
    is_constant: bool,
    dst: &mut [f32],
) -> bool {
    simd_x86::lerp_vector_avx2(v0, v1, weight, is_constant, dst)
}

/// Interpolates a float vector keyframe matching `VectorKeyframeAnimator::onSeek`.
pub fn lerp_vector(
    v0: &[f32],
    v1: &[f32],
    weight: f32,
    is_constant: bool,
    dst: &mut [f32],
) -> bool {
    lerp_vector_scalar(v0, v1, weight, is_constant, dst)
}

/// Applies an expression-evaluated float slice to `dst` matching
/// `VectorExpressionAnimator::onSeek`.
pub fn apply_vector_expression(result: &[f32], dst: &mut [f32]) -> bool {
    let mut changed = false;
    for (i, d) in dst.iter_mut().enumerate() {
        let val = if i < result.len() { result[i] } else { 0.0 };
        if !scalar_nearly_equal(val, *d) {
            changed = true;
        }
        *d = val;
    }
    changed
}

/// Validates consolidated vector storage size (`vec_len * kf_count`),
/// checking both arithmetic overflow and `u32` index fit.
#[inline]
pub fn validate_vector_storage_size(vec_len: usize, kf_count: usize) -> Option<usize> {
    let total = vec_len.checked_mul(kf_count)?;
    if total <= u32::MAX as usize {
        Some(total)
    } else {
        None
    }
}

/// Adjusts `LerpInfo` on the final Vec2 keyframe when tracking auto-orientation,
/// preserving the incoming tangent per AE semantics.
#[inline]
pub fn vec2_adjust_for_rotation(
    mut lerp: LerpInfo,
    values_len: usize,
    track_rotation: bool,
) -> LerpInfo {
    let vidx = lerp.v0_bits as usize;
    if track_rotation && values_len > 1 && vidx == values_len - 1 && vidx > 0 {
        lerp.weight = 1.0;
        lerp.v0_bits = (vidx - 1) as u32;
    }
    lerp
}

/// Extrapolates a spatial Bezier position along its endpoint tangent when cubic
/// easing produces a subnormal (`< 0`) or supernormal (`> 1`) weight.
#[inline]
pub fn vec2_extrapolate_spatial(
    pos: [f32; 2],
    tan: [f32; 2],
    path_len: f32,
    weight: f32,
) -> [f32; 2] {
    let distance = path_len * weight;
    if distance < 0.0 || distance > path_len {
        let mag = (-distance).max(distance - path_len);
        let overshoot = mag.copysign(distance);
        [pos[0] + tan[0] * overshoot, pos[1] + tan[1] * overshoot]
    } else {
        pos
    }
}

/// Computes auto-orientation angle in degrees from a 2D motion tangent.
#[inline]
pub fn vec2_tangent_to_degrees(tan: [f32; 2]) -> f32 {
    radians_to_degrees(tan[1].atan2(tan[0]))
}

/// Determines whether a spatial Vec2 keyframe segment requires a Bezier
/// `SkContourMeasure` (`true`) or can be power-reduced to a straight line (`false`).
///
/// Exact port of `Vec2AnimatorBuilder::backfill_spatial` collinearity check.
pub fn vec2_needs_spatial_curve(
    prev: [f32; 2],
    curr: [f32; 2],
    to: [f32; 2],
    ti: [f32; 2],
) -> bool {
    if curr == prev {
        return false;
    }

    let check_vecs = |v0: [f32; 2], v1: [f32; 2]| -> bool {
        let v0_len2 = v0[0] * v0[0] + v0[1] * v0[1];
        let v1_len2 = v1[0] * v1[0] + v1[1] * v1[1];
        if v0_len2 < v1_len2 {
            return false;
        }
        let dot = v0[0] * v1[0] + v0[1] * v1[1];
        scalar_nearly_equal(dot * dot, v0_len2 * v1_len2)
    };

    let d_fwd = [curr[0] - prev[0], curr[1] - prev[1]];
    let d_rev = [prev[0] - curr[0], prev[1] - curr[1]];

    !(check_vecs(d_fwd, to) && check_vecs(d_rev, ti))
}

/// Converts a `VectorValue` slice to `SkV3` (`[x, y, z]`, missing elements default to 0).
#[inline]
pub fn vector_value_to_v3(vec: &[f32]) -> [f32; 3] {
    [
        if !vec.is_empty() { vec[0] } else { 0.0 },
        if vec.len() > 1 { vec[1] } else { 0.0 },
        if vec.len() > 2 { vec[2] } else { 0.0 },
    ]
}

/// Converts a `ColorValue` float slice to `SkColor4f` (`[r, g, b, a]` pinned to `[0..1]`,
/// missing RGB default to 0, missing A defaults to 1).
#[inline]
pub fn color_value_to_rgba4f(vec: &[f32]) -> [f32; 4] {
    [
        if !vec.is_empty() {
            pin_f32(vec[0], 0.0, 1.0)
        } else {
            0.0
        },
        if vec.len() > 1 {
            pin_f32(vec[1], 0.0, 1.0)
        } else {
            0.0
        },
        if vec.len() > 2 {
            pin_f32(vec[2], 0.0, 1.0)
        } else {
            0.0
        },
        if vec.len() > 3 {
            pin_f32(vec[3], 0.0, 1.0)
        } else {
            1.0
        },
    ]
}

/// Temporary builder state dropped on [`KeyframeTrack::finish`].
#[derive(Debug, Clone)]
struct KeyframeTrackBuilder {
    kfs: Vec<KeyframeRec>,
    cms: Vec<CubicMapRaw>,
    vec_storage: Vec<f32>,
    prev_c0: [f32; 2],
    prev_c1: [f32; 2],
    is_scalar: bool,
    constant_value: bool,
}

const NO_CACHED_SEG: u32 = u32::MAX;

/// Rust-owned keyframe track replacing C++ `KeyframeAnimator`'s `fKFs`/`fCMs`/`fCurrentSegment`
/// and `VectorKeyframeAnimator`'s flat `fStorage`.
///
/// Once finalized via [`Self::finish`], the temporary builder is dropped and the entire
/// struct fits in a single 64-byte L1 cache line (on 64-bit targets).
#[derive(Debug, Clone)]
pub struct KeyframeTrack {
    kfs: Box<[KeyframeRec]>,
    cms: Box<[CubicMapRaw]>,
    vec_storage: Box<[f32]>,
    build: Option<Box<KeyframeTrackBuilder>>,
    cached_seg: u32,
    vec_len: u32,
}

#[cfg(target_pointer_width = "64")]
const _: () = assert!(core::mem::size_of::<KeyframeTrack>() == 64);

impl KeyframeTrack {
    pub fn new(is_scalar: bool, vec_len: usize, kf_cap: usize) -> Self {
        Self {
            kfs: Box::default(),
            cms: Box::default(),
            vec_storage: Box::default(),
            build: Some(Box::new(KeyframeTrackBuilder {
                kfs: Vec::with_capacity(kf_cap),
                cms: Vec::new(),
                vec_storage: Vec::new(),
                prev_c0: [0.0, 0.0],
                prev_c1: [0.0, 0.0],
                is_scalar,
                constant_value: true,
            })),
            cached_seg: NO_CACHED_SEG,
            vec_len: vec_len as u32,
        }
    }

    pub fn push_keyframe(
        &mut self,
        t: f32,
        val_bits: u32,
        is_hold: bool,
        has_handles: bool,
        c0: [f32; 2],
        c1: [f32; 2],
    ) -> bool {
        let Some(b) = self.build.as_deref_mut() else {
            return false;
        };
        if let Some(prev) = b.kfs.last_mut() {
            if t < prev.t {
                return false;
            }
            if keyframe_value_equals(val_bits, prev.val_bits, b.is_scalar) {
                prev.mapping = CONSTANT_MAPPING;
            }
        }
        let dec = classify_mapping(
            is_hold,
            has_handles,
            c0,
            c1,
            b.prev_c0,
            b.prev_c1,
            b.cms.len(),
        );
        if dec.append_cubic {
            b.cms.push(dec.cubic_map);
            b.prev_c0 = c0;
            b.prev_c1 = c1;
        }
        b.kfs.push(KeyframeRec {
            t,
            val_bits,
            mapping: dec.mapping,
        });
        let first_bits = b.kfs[0].val_bits;
        b.constant_value =
            b.constant_value && keyframe_value_equals(val_bits, first_bits, b.is_scalar);
        true
    }

    pub fn push_vector_keyframe(
        &mut self,
        t: f32,
        data: &[f32],
        is_hold: bool,
        has_handles: bool,
        c0: [f32; 2],
        c1: [f32; 2],
    ) -> bool {
        let vec_len = self.vec_len as usize;
        if data.len() != vec_len {
            return false;
        }
        let offset = {
            let Some(b) = self.build.as_deref_mut() else {
                return false;
            };
            if b.vec_storage.len() >= vec_len && vec_len > 0 {
                let prev_start = b.vec_storage.len() - vec_len;
                let same = b.vec_storage[prev_start..]
                    .iter()
                    .zip(data.iter())
                    .all(|(a, b)| a.to_bits() == b.to_bits());
                if same {
                    prev_start
                } else {
                    let off = b.vec_storage.len();
                    b.vec_storage.extend_from_slice(data);
                    off
                }
            } else if vec_len == 0 {
                0
            } else {
                let off = b.vec_storage.len();
                b.vec_storage.extend_from_slice(data);
                off
            }
        };
        self.push_keyframe(t, offset as u32, is_hold, has_handles, c0, c1)
    }

    pub fn finish(&mut self) -> bool {
        let Some(mut b) = self.build.take() else {
            return !self.kfs.is_empty();
        };
        if b.kfs.is_empty() {
            return false;
        }
        if b.constant_value {
            b.kfs.truncate(1);
            b.cms.clear();
        }
        self.kfs = b.kfs.into_boxed_slice();
        self.cms = b.cms.into_boxed_slice();
        self.vec_storage = b.vec_storage.into_boxed_slice();
        true
    }

    #[inline]
    pub fn is_constant(&self) -> bool {
        let len = match self.build.as_deref() {
            Some(b) => b.kfs.len(),
            None => self.kfs.len(),
        };
        len == 1
    }

    #[inline]
    pub fn vec_len(&self) -> usize {
        self.vec_len as usize
    }

    #[inline]
    pub fn seek_lerp(&mut self, t: f32) -> LerpInfo {
        let (kfs, cms): (&[KeyframeRec], &[CubicMapRaw]) = match self.build.as_deref() {
            Some(b) => (&b.kfs, &b.cms),
            None => (&self.kfs, &self.cms),
        };
        if kfs.is_empty() {
            return LerpInfo {
                weight: 0.0,
                v0_bits: 0,
                v1_bits: 0,
            };
        }
        let cached = if self.cached_seg == NO_CACHED_SEG {
            None
        } else {
            Some(self.cached_seg as usize)
        };
        let (info, next) = get_lerp_info(kfs, cms, cached, t);
        self.cached_seg = next.map_or(NO_CACHED_SEG, |i| i as u32);
        info
    }

    #[inline]
    pub fn seek_scalar(&mut self, t: f32, target: &mut f32) -> bool {
        let li = self.seek_lerp(t);
        lerp_scalar(f32::from_bits(li.v0_bits), f32::from_bits(li.v1_bits), li.weight, target)
    }

    #[inline]
    pub fn seek_vector(&mut self, t: f32, dst: &mut [f32]) -> bool {
        let vec_len = self.vec_len as usize;
        if vec_len == 0 || dst.len() != vec_len {
            return false;
        }
        let li = self.seek_lerp(t);
        let i0 = li.v0_bits as usize;
        let i1 = li.v1_bits as usize;
        let storage: &[f32] = match self.build.as_deref() {
            Some(b) => &b.vec_storage,
            None => &self.vec_storage,
        };
        if i0 + vec_len > storage.len() || i1 + vec_len > storage.len() {
            return false;
        }
        lerp_vector(
            &storage[i0..i0 + vec_len],
            &storage[i1..i1 + vec_len],
            li.weight,
            i0 == i1,
            dst,
        )
    }

    /// Safe SSE2 4-wide accelerated [`Self::seek_vector`], 100% bit-exact with scalar.
    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "sse2")]
    pub fn seek_vector_sse2(&mut self, t: f32, dst: &mut [f32]) -> bool {
        let vec_len = self.vec_len as usize;
        if vec_len == 0 || dst.len() != vec_len {
            return false;
        }
        let li = self.seek_lerp(t);
        let i0 = li.v0_bits as usize;
        let i1 = li.v1_bits as usize;
        let storage: &[f32] = match self.build.as_deref() {
            Some(b) => &b.vec_storage,
            None => &self.vec_storage,
        };
        if i0 + vec_len > storage.len() || i1 + vec_len > storage.len() {
            return false;
        }
        lerp_vector_sse2(
            &storage[i0..i0 + vec_len],
            &storage[i1..i1 + vec_len],
            li.weight,
            i0 == i1,
            dst,
        )
    }

    /// Safe AVX2 8-wide accelerated [`Self::seek_vector`], 100% bit-exact with scalar.
    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2")]
    pub fn seek_vector_avx2(&mut self, t: f32, dst: &mut [f32]) -> bool {
        let vec_len = self.vec_len as usize;
        if vec_len == 0 || dst.len() != vec_len {
            return false;
        }
        let li = self.seek_lerp(t);
        let i0 = li.v0_bits as usize;
        let i1 = li.v1_bits as usize;
        let storage: &[f32] = match self.build.as_deref() {
            Some(b) => &b.vec_storage,
            None => &self.vec_storage,
        };
        if i0 + vec_len > storage.len() || i1 + vec_len > storage.len() {
            return false;
        }
        lerp_vector_avx2(
            &storage[i0..i0 + vec_len],
            &storage[i1..i1 + vec_len],
            li.weight,
            i0 == i1,
            dst,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cubic_bezier::LINEAR_MAPPING;

    #[test]
    fn test_keyframe_linear_and_clamped() {
        let kfs = [
            KeyframeRec::from_scalar(1.0, 1.0, LINEAR_MAPPING),
            KeyframeRec::from_scalar(2.0, 2.0, LINEAR_MAPPING),
            KeyframeRec::from_scalar(3.0, 4.0, LINEAR_MAPPING),
        ];

        let eval = |t: f32| {
            let (li, _) = get_lerp_info(&kfs, &[], None, t);
            lerp_f32(f32::from_bits(li.v0_bits), f32::from_bits(li.v1_bits), li.weight)
        };

        assert_eq!(eval(-1.0), 1.0);
        assert_eq!(eval(0.0), 1.0);
        assert_eq!(eval(1.0), 1.0);
        assert!((eval(1.5) - 1.5).abs() < 1e-6);
        assert_eq!(eval(2.0), 2.0);
        assert!((eval(2.5) - 3.0).abs() < 1e-6);
        assert_eq!(eval(3.0), 4.0);
        assert_eq!(eval(4.0), 4.0);
    }

    #[test]
    fn test_keyframe_hold() {
        let kfs = [
            KeyframeRec::from_scalar(1.0, 1.0, CONSTANT_MAPPING),
            KeyframeRec::from_scalar(2.0, 2.0, CONSTANT_MAPPING),
            KeyframeRec::from_scalar(3.0, 4.0, CONSTANT_MAPPING),
        ];

        let eval = |t: f32| {
            let (li, _) = get_lerp_info(&kfs, &[], None, t);
            lerp_f32(f32::from_bits(li.v0_bits), f32::from_bits(li.v1_bits), li.weight)
        };

        assert_eq!(eval(0.0), 1.0);
        assert_eq!(eval(1.5), 1.0);
        assert_eq!(eval(2.0_f32.next_down()), 1.0);
        assert_eq!(eval(2.0), 2.0);
        assert_eq!(eval(3.0_f32.next_down()), 2.0);
        assert_eq!(eval(3.0), 4.0);
    }

    #[test]
    fn test_coincident_keyframes() {
        // Mirrors Skottie_Keyframe coincident keyframe test:
        // [0..1) -> [100..200), [1..2) -> [300..400)
        let kfs = [
            KeyframeRec::from_scalar(0.0, 100.0, LINEAR_MAPPING),
            KeyframeRec::from_scalar(1.0, 200.0, LINEAR_MAPPING),
            KeyframeRec::from_scalar(1.0, 1000.0, LINEAR_MAPPING),
            KeyframeRec::from_scalar(1.0, 300.0, LINEAR_MAPPING),
            KeyframeRec::from_scalar(2.0, 400.0, LINEAR_MAPPING),
        ];

        let eval = |t: f32| {
            let (li, _) = get_lerp_info(&kfs, &[], None, t);
            lerp_f32(f32::from_bits(li.v0_bits), f32::from_bits(li.v1_bits), li.weight)
        };

        assert!(eval(0.9999) > 100.0 && eval(0.9999) < 200.0);
        assert_eq!(eval(1.0), 300.0);
        assert!(eval(1.0001) > 300.0 && eval(1.0001) < 400.0);
    }

    #[test]
    fn test_vector_lerp_and_color_conversion() {
        let v0 = [0.0, 1.0, 0.5, 1.0, 2.0];
        let v1 = [1.0, 0.0, 1.5, 1.0, 4.0];
        let mut dst = [0.0; 5];
        assert!(lerp_vector(&v0, &v1, 0.5, false, &mut dst));
        assert_eq!(dst, [0.5, 0.5, 1.0, 1.0, 3.0]);
        assert!(!lerp_vector(&v0, &v1, 0.5, false, &mut dst));

        assert_eq!(color_value_to_rgba4f(&[]), [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(color_value_to_rgba4f(&[1.5, -0.2, 0.5]), [1.0, 0.0, 0.5, 1.0]);
        assert_eq!(color_value_to_rgba4f(&[0.2, 0.4, 0.6, 0.8]), [0.2, 0.4, 0.6, 0.8]);
        assert_eq!(vector_value_to_v3(&[1.0, 2.0]), [1.0, 2.0, 0.0]);
    }

    #[test]
    fn test_vec2_spatial_checks_and_extrapolation() {
        // Collinear tangents inside segment -> linear (no curve needed)
        assert!(!vec2_needs_spatial_curve(
            [0.0, 0.0],
            [100.0, 0.0],
            [25.0, 0.0],
            [-25.0, 0.0]
        ));
        // Non-collinear tangents -> spatial curve needed
        assert!(vec2_needs_spatial_curve(
            [100.0, 100.0],
            [200.0, 200.0],
            [10.0, 15.0],
            [-10.0, -5.0]
        ));
        // Coincident endpoints -> no curve needed
        assert!(!vec2_needs_spatial_curve(
            [50.0, 50.0],
            [50.0, 50.0],
            [10.0, 10.0],
            [-10.0, -10.0]
        ));

        // Subnormal extrapolation
        let p_sub = vec2_extrapolate_spatial([10.0, 20.0], [1.0, 0.0], 100.0, -0.2);
        assert!((p_sub[0] - (-10.0)).abs() < 1e-5);
        assert_eq!(p_sub[1], 20.0);

        // Supernormal extrapolation
        let p_sup = vec2_extrapolate_spatial([110.0, 20.0], [1.0, 0.0], 100.0, 1.3);
        assert!((p_sup[0] - 140.0).abs() < 1e-5);
        assert_eq!(p_sup[1], 20.0);

        // Rotation from tangent
        assert!((vec2_tangent_to_degrees([0.0, 1.0]) - 90.0).abs() < 1e-4);
    }

    #[test]
    fn test_keyframe_track_scalar_and_vector() {
        let mut tr = KeyframeTrack::new(true, 0, 3);
        assert!(tr.push_keyframe(1.0, 1.0f32.to_bits(), false, false, [0.0; 2], [0.0; 2]));
        assert!(tr.push_keyframe(2.0, 2.0f32.to_bits(), false, false, [0.0; 2], [0.0; 2]));
        assert!(tr.push_keyframe(3.0, 4.0f32.to_bits(), false, false, [0.0; 2], [0.0; 2]));
        assert!(tr.finish());
        assert!(!tr.is_constant());
        let mut v = 0.0f32;
        assert!(tr.seek_scalar(2.5, &mut v));
        assert!((v - 3.0).abs() < 1e-5);

        let mut vtr = KeyframeTrack::new(false, 2, 2);
        assert!(vtr.push_vector_keyframe(0.0, &[10.0, 20.0], false, false, [0.0; 2], [0.0; 2]));
        assert!(vtr.push_vector_keyframe(1.0, &[30.0, 60.0], false, false, [0.0; 2], [0.0; 2]));
        assert!(vtr.finish());
        let mut dst = [0.0f32; 2];
        assert!(vtr.seek_vector(0.5, &mut dst));
        assert_eq!(dst, [20.0, 40.0]);
    }

    #[test]
    fn test_lerp_vector_simd_bit_exact_lengths_0_to_67() {
        let weights = [-0.37_f32, 0.0, 0.1234567, 0.5, 0.9999999, 1.0, 1.42];
        for len in 0..=67 {
            let v0: Vec<f32> = (0..len)
                .map(|i| match i % 11 {
                    0 => -0.0_f32,
                    1 => 0.0_f32,
                    2 => f32::from_bits(0x0000_0001), // smallest subnormal
                    3 => -1.0e-38_f32,
                    4 => 1.0e20_f32,
                    5 => -3.1415927_f32,
                    _ => (i as f32) * 1.37 - 17.25,
                })
                .collect();
            let v1: Vec<f32> = (0..len)
                .map(|i| match i % 13 {
                    0 => 0.0_f32,
                    1 => -0.0_f32,
                    2 => 1.0e-38_f32,
                    3 => -1.0e20_f32,
                    _ => (i as f32) * -2.71 + 42.125,
                })
                .collect();

            for &w in &weights {
                for &is_const in &[false, true] {
                    // Initial dst differs from result
                    let mut dst_scalar: Vec<f32> = (0..len).map(|i| (i as f32) * 0.5 + 99.0).collect();
                    let mut dst_simd = dst_scalar.clone();

                    let ch_s = lerp_vector_scalar(&v0, &v1, w, is_const, &mut dst_scalar);
                    let ch_v = lerp_vector(&v0, &v1, w, is_const, &mut dst_simd);
                    assert_eq!(ch_s, ch_v, "changed mismatch len={len} w={w} const={is_const}");
                    for i in 0..len {
                        assert_eq!(
                            dst_scalar[i].to_bits(),
                            dst_simd[i].to_bits(),
                            "bit mismatch at i={i} len={len} w={w} const={is_const}"
                        );
                    }

                    // Second pass: dst already matches result -> changed must match (false)
                    let ch_s2 = lerp_vector_scalar(&v0, &v1, w, is_const, &mut dst_scalar);
                    let ch_v2 = lerp_vector(&v0, &v1, w, is_const, &mut dst_simd);
                    assert_eq!(ch_s2, ch_v2, "repeat changed mismatch len={len} w={w} const={is_const}");

                    // Flip last element's sign bit (-0.0 vs +0.0) to verify constant-mode bitwise diff
                    if len > 0 {
                        let last = len - 1;
                        let flipped = f32::from_bits(dst_scalar[last].to_bits() ^ 0x8000_0000);
                        dst_scalar[last] = flipped;
                        dst_simd[last] = flipped;
                        let ch_s3 = lerp_vector_scalar(&v0, &v1, w, is_const, &mut dst_scalar);
                        let ch_v3 = lerp_vector(&v0, &v1, w, is_const, &mut dst_simd);
                        assert_eq!(ch_s3, ch_v3, "sign-flip changed mismatch len={len} w={w} const={is_const}");
                        for i in 0..len {
                            assert_eq!(dst_scalar[i].to_bits(), dst_simd[i].to_bits());
                        }
                    }
                }
            }

            // NaN handling parity
            if len > 0 {
                let mut v0_nan = v0.clone();
                v0_nan[len / 2] = f32::NAN;
                let mut dst_s = v0_nan.clone();
                let mut dst_v = v0_nan.clone();
                let ch_s = lerp_vector_scalar(&v0_nan, &v1, 0.5, false, &mut dst_s);
                let ch_v = lerp_vector(&v0_nan, &v1, 0.5, false, &mut dst_v);
                assert_eq!(ch_s, ch_v);
                let ch_cs = lerp_vector_scalar(&v0_nan, &v1, 0.0, true, &mut dst_s);
                let ch_cv = lerp_vector(&v0_nan, &v1, 0.0, true, &mut dst_v);
                assert_eq!(ch_cs, ch_cv);
            }
        }
    }

    #[test]
    fn test_sequential_next_segment_cache_with_coincident_keyframes() {
        let kfs = [
            KeyframeRec::from_scalar(0.0, 10.0, LINEAR_MAPPING),
            KeyframeRec::from_scalar(1.0, 20.0, LINEAR_MAPPING),
            KeyframeRec::from_scalar(1.0, 999.0, LINEAR_MAPPING),
            KeyframeRec::from_scalar(1.0, 30.0, LINEAR_MAPPING),
            KeyframeRec::from_scalar(2.0, 40.0, LINEAR_MAPPING),
            KeyframeRec::from_scalar(3.0, 60.0, LINEAR_MAPPING),
        ];
        let mut cached = None;
        for step in 0..=35 {
            let t = (step as f32) * 0.1 - 0.2;
            let (fresh, _) = get_lerp_info(&kfs, &[], None, t);
            let (with_cache, next) = get_lerp_info(&kfs, &[], cached, t);
            cached = next;
            assert_eq!(fresh, with_cache, "mismatch at t={t}");
        }
    }
}
