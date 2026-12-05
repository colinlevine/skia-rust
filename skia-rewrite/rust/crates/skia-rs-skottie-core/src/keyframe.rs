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

/// Interpolates a float vector keyframe matching `VectorKeyframeAnimator::onSeek`.
pub fn lerp_vector(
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

/// Rust-owned keyframe track replacing C++ `KeyframeAnimator`'s `fKFs`/`fCMs`/`fCurrentSegment`
/// and `VectorKeyframeAnimator`'s flat `fStorage`.
#[derive(Debug, Clone)]
pub struct KeyframeTrack {
    kfs: Vec<KeyframeRec>,
    cms: Vec<CubicMapRaw>,
    cached_seg: Option<usize>,
    is_scalar: bool,
    constant_value: bool,
    prev_c0: [f32; 2],
    prev_c1: [f32; 2],
    vec_len: usize,
    vec_storage: Vec<f32>,
}

impl KeyframeTrack {
    pub fn new(is_scalar: bool, vec_len: usize, kf_cap: usize) -> Self {
        Self {
            kfs: Vec::with_capacity(kf_cap),
            cms: Vec::new(),
            cached_seg: None,
            is_scalar,
            constant_value: true,
            prev_c0: [0.0, 0.0],
            prev_c1: [0.0, 0.0],
            vec_len,
            vec_storage: Vec::new(),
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
        if let Some(prev) = self.kfs.last_mut() {
            if t < prev.t {
                return false;
            }
            if keyframe_value_equals(val_bits, prev.val_bits, self.is_scalar) {
                prev.mapping = CONSTANT_MAPPING;
            }
        }
        let dec = classify_mapping(
            is_hold,
            has_handles,
            c0,
            c1,
            self.prev_c0,
            self.prev_c1,
            self.cms.len(),
        );
        if dec.append_cubic {
            self.cms.push(dec.cubic_map);
            self.prev_c0 = c0;
            self.prev_c1 = c1;
        }
        self.kfs.push(KeyframeRec {
            t,
            val_bits,
            mapping: dec.mapping,
        });
        let first_bits = self.kfs[0].val_bits;
        self.constant_value =
            self.constant_value && keyframe_value_equals(val_bits, first_bits, self.is_scalar);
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
        if data.len() != self.vec_len {
            return false;
        }
        let offset = if self.vec_storage.len() >= self.vec_len && self.vec_len > 0 {
            let prev_start = self.vec_storage.len() - self.vec_len;
            let same = self.vec_storage[prev_start..]
                .iter()
                .zip(data.iter())
                .all(|(a, b)| a.to_bits() == b.to_bits());
            if same {
                prev_start
            } else {
                let off = self.vec_storage.len();
                self.vec_storage.extend_from_slice(data);
                off
            }
        } else if self.vec_len == 0 {
            0
        } else {
            let off = self.vec_storage.len();
            self.vec_storage.extend_from_slice(data);
            off
        };
        self.push_keyframe(t, offset as u32, is_hold, has_handles, c0, c1)
    }

    pub fn finish(&mut self) -> bool {
        if self.kfs.is_empty() {
            return false;
        }
        self.cms.shrink_to_fit();
        if self.constant_value {
            self.kfs.truncate(1);
        }
        self.kfs.shrink_to_fit();
        self.vec_storage.shrink_to_fit();
        true
    }

    #[inline]
    pub fn is_constant(&self) -> bool {
        self.kfs.len() == 1
    }

    #[inline]
    pub fn vec_len(&self) -> usize {
        self.vec_len
    }

    #[inline]
    pub fn seek_lerp(&mut self, t: f32) -> LerpInfo {
        if self.kfs.is_empty() {
            return LerpInfo {
                weight: 0.0,
                v0_bits: 0,
                v1_bits: 0,
            };
        }
        let (info, next) = get_lerp_info(&self.kfs, &self.cms, self.cached_seg, t);
        self.cached_seg = next;
        info
    }

    #[inline]
    pub fn seek_scalar(&mut self, t: f32, target: &mut f32) -> bool {
        let li = self.seek_lerp(t);
        lerp_scalar(f32::from_bits(li.v0_bits), f32::from_bits(li.v1_bits), li.weight, target)
    }

    #[inline]
    pub fn seek_vector(&mut self, t: f32, dst: &mut [f32]) -> bool {
        if self.vec_len == 0 || dst.len() != self.vec_len {
            return false;
        }
        let li = self.seek_lerp(t);
        let i0 = li.v0_bits as usize;
        let i1 = li.v1_bits as usize;
        if i0 + self.vec_len > self.vec_storage.len() || i1 + self.vec_len > self.vec_storage.len() {
            return false;
        }
        lerp_vector(
            &self.vec_storage[i0..i0 + self.vec_len],
            &self.vec_storage[i1..i1 + self.vec_len],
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
}
