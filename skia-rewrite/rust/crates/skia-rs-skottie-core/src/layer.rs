//! Layer classification, visibility/in-out timing, mask mode resolution,
//! track matte resolution, and animation timeline clamping
//! (`modules/skottie/src/Layer.cpp`, `Composition.cpp`, `Skottie.cpp`).

use crate::blend_modes::sk_blend_mode;
use crate::{ieee_float_divide, nextafter_f32, pin_f32};

/// Layer builder dispatch tag matching `gLayerBuildInfo` in `Layer.cpp`.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayerBuildKind {
    None = 0,
    Precomp = 1,
    Solid = 2,
    Footage = 3,
    Null = 4,
    Shape = 5,
    Text = 6,
    Audio = 7,
}

/// Layer builder flags matching `Layer.cpp`.
pub const LAYER_FLAG_TRANSFORM_EFFECTS: u32 = 0x01;
pub const LAYER_FLAG_FORCE_SEEK: u32 = 0x02;

/// Camera layer type constant (`Layer.cpp`: `kCameraLayerType = 13`).
pub const CAMERA_LAYER_TYPE: i32 = 13;

/// Mask feather to Gaussian blur sigma factor (`Layer.cpp`: `kFeatherToSigma = 0.38f`).
pub const MASK_FEATHER_TO_SIGMA: f32 = 0.38_f32;

/// Returns `(LayerBuildKind, flags)` for a Lottie layer `"ty"` integer.
pub fn layer_build_info(layer_type: i32) -> (LayerBuildKind, u32) {
    match layer_type {
        0 => (LayerBuildKind::Precomp, LAYER_FLAG_TRANSFORM_EFFECTS),
        1 => (LayerBuildKind::Solid, LAYER_FLAG_TRANSFORM_EFFECTS),
        2 => (LayerBuildKind::Footage, LAYER_FLAG_TRANSFORM_EFFECTS),
        3 => (LayerBuildKind::Null, 0),
        4 => (LayerBuildKind::Shape, 0),
        5 => (LayerBuildKind::Text, 0),
        6 => (LayerBuildKind::Audio, LAYER_FLAG_FORCE_SEEK),
        9 => (LayerBuildKind::Footage, LAYER_FLAG_TRANSFORM_EFFECTS),
        13 => (LayerBuildKind::Null, 0),
        _ => (LayerBuildKind::None, 0),
    }
}

/// Returns `true` if `layer_type` is a camera layer (`ty == 13`).
#[inline]
pub const fn is_camera_layer(layer_type: i32) -> bool {
    layer_type == CAMERA_LAYER_TYPE
}

/// Evaluates whether a layer is active at composition time `t`,
/// handling both normal (`in < out`) and time-reversed (`in > out`) layers.
#[inline]
pub fn is_layer_active(t: f32, in_point: f32, out_point: f32) -> bool {
    (t >= in_point && t < out_point) || (t > out_point && t <= in_point)
}

/// `sksg::Merge::Mode` discriminant constants matching `SkSGMerge.h`.
pub mod sksg_merge_mode {
    pub const MERGE: u32 = 0;
    pub const UNION: u32 = 1;
    pub const INTERSECT: u32 = 2;
    pub const DIFFERENCE: u32 = 3;
    pub const REVERSE_DIFFERENCE: u32 = 4;
    pub const XOR: u32 = 5;
}

/// `sksg::MaskEffect::Mode` discriminant constants matching `SkSGMaskEffect.h`.
pub mod sksg_mask_mode {
    pub const ALPHA_NORMAL: u32 = 0;
    pub const ALPHA_INVERT: u32 = 1;
    pub const LUMA_NORMAL: u32 = 2;
    pub const LUMA_INVERT: u32 = 3;
}

/// Mask mode resolution result matching `GetMaskInfo` + first-mask adjustments in `Layer.cpp`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MaskModeResolution {
    /// `0` = valid mask, `1` = none (`'n'`, skip silently), `2` = unsupported (warn).
    pub status: u8,
    pub blend_mode: u32,
    pub merge_mode: u32,
    pub inverted: bool,
}

/// Resolves a Lottie mask mode character (`'a'`, `'f'`, `'i'`, `'s'`, `'n'`),
/// applying first-mask adjustments when `is_first_mask == true`.
pub fn resolve_mask_mode(mode: u8, raw_inverted: bool, is_first_mask: bool) -> MaskModeResolution {
    if mode == b'n' {
        return MaskModeResolution {
            status: 1,
            blend_mode: 0,
            merge_mode: 0,
            inverted: false,
        };
    }

    let (mut bm, mut mm, invert_geo) = match mode {
        b'a' => (sk_blend_mode::SRC_OVER, sksg_merge_mode::UNION, false),
        b'f' => (sk_blend_mode::XOR, sksg_merge_mode::XOR, false),
        b'i' => (sk_blend_mode::SRC_IN, sksg_merge_mode::INTERSECT, false),
        b's' => (sk_blend_mode::DST_OUT, sksg_merge_mode::DIFFERENCE, true),
        _ => {
            return MaskModeResolution {
                status: 2,
                blend_mode: 0,
                merge_mode: 0,
                inverted: false,
            };
        }
    };

    let mut inverted = raw_inverted;
    if is_first_mask {
        bm = sk_blend_mode::SRC;
        mm = sksg_merge_mode::MERGE;
        inverted = raw_inverted != invert_geo;
    }

    MaskModeResolution {
        status: 0,
        blend_mode: bm,
        merge_mode: mm,
        inverted,
    }
}

/// Returns `true` if a mask blend mode touches pixels outside immediate draw geometry
/// and therefore requires a `LayerEffect` (`SkBlendMode::kSrcIn`).
#[inline]
pub const fn mask_requires_isolation(blend_mode: u32) -> bool {
    blend_mode == sk_blend_mode::SRC_IN
}

/// Converts mask feather `[fx, fy]` to Gaussian blur sigma `[sx, sy]`.
#[inline]
pub fn mask_feather_to_sigma(feather: [f32; 2]) -> [f32; 2] {
    [
        feather[0] * MASK_FEATHER_TO_SIGMA,
        feather[1] * MASK_FEATHER_TO_SIGMA,
    ]
}

/// Resolves a Lottie track matte mode (`tt` in `1..=4`) to `sksg::MaskEffect::Mode`.
#[inline]
pub fn resolve_track_matte_mode(matte_mode: usize) -> Option<u32> {
    match matte_mode {
        1 => Some(sksg_mask_mode::ALPHA_NORMAL),
        2 => Some(sksg_mask_mode::ALPHA_INVERT),
        3 => Some(sksg_mask_mode::LUMA_NORMAL),
        4 => Some(sksg_mask_mode::LUMA_INVERT),
        _ => None,
    }
}

/// Validated animation timing parameters matching `Animation::Builder::make`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AnimationTiming {
    pub in_point: f32,
    pub out_point: f32,
    pub duration: f32,
    pub fps: f32,
}

/// Validates animation dimensions, frame rate, and in/out points.
pub fn validate_animation_params(
    width: f32,
    height: f32,
    fps: f32,
    in_point: f32,
    out_point_raw: f32,
) -> Option<AnimationTiming> {
    let out_point = if out_point_raw < in_point {
        in_point
    } else {
        out_point_raw
    };
    let duration = ieee_float_divide(out_point - in_point, fps);

    let is_empty = width <= 0.0 || height <= 0.0;
    if is_empty
        || fps <= 0.0
        || !in_point.is_finite()
        || !out_point.is_finite()
        || !duration.is_finite()
    {
        return None;
    }

    Some(AnimationTiming {
        in_point,
        out_point,
        duration,
        fps,
    })
}

/// Computes the clamped composition frame time for `Animation::seekFrame(double t)`.
///
/// Per AE/Lottie semantics `out_point` is exclusive, so the upper bound is
/// `nextafterf(out_point, in_point)`.
#[inline]
pub fn compute_seek_frame_time(t: f64, in_point: f64, out_point: f64) -> f32 {
    let in_f = in_point as f32;
    let out_f = out_point as f32;
    let last_valid_frame = nextafter_f32(out_f, in_f);
    pin_f32((in_point + t) as f32, in_f, last_valid_frame)
}

/// Computes normalized marker `(t0, t1)` in `Animation::seek()` domain.
#[inline]
pub fn compute_marker_range(
    time: f32,
    duration: f32,
    frame_rate: f32,
    anim_duration: f32,
) -> Option<(f32, f32)> {
    if time < 0.0 || duration < 0.0 {
        return None;
    }
    let frame_ratio = 1.0_f32 / (frame_rate * anim_duration);
    Some((time * frame_ratio, (time + duration) * frame_ratio))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_layer_active_normal_and_reversed() {
        assert!(!is_layer_active(-1.0, 0.0, 10.0));
        assert!(is_layer_active(0.0, 0.0, 10.0));
        assert!(is_layer_active(9.99, 0.0, 10.0));
        assert!(!is_layer_active(10.0, 0.0, 10.0));

        // Time-reversed layer (in > out)
        assert!(!is_layer_active(0.0, 10.0, 0.0));
        assert!(is_layer_active(0.01, 10.0, 0.0));
        assert!(is_layer_active(10.0, 10.0, 0.0));
        assert!(!is_layer_active(10.01, 10.0, 0.0));
    }

    #[test]
    fn test_mask_modes() {
        // First mask with 's' (subtract) inverts geometry and uses Src / Merge
        let r = resolve_mask_mode(b's', false, true);
        assert_eq!(r.status, 0);
        assert_eq!(r.blend_mode, sk_blend_mode::SRC);
        assert_eq!(r.merge_mode, sksg_merge_mode::MERGE);
        assert!(r.inverted);

        // Subsequent mask with 'i' (intersect) requires isolation
        let r2 = resolve_mask_mode(b'i', false, false);
        assert_eq!(r2.status, 0);
        assert_eq!(r2.blend_mode, sk_blend_mode::SRC_IN);
        assert!(mask_requires_isolation(r2.blend_mode));

        assert_eq!(resolve_mask_mode(b'n', false, true).status, 1);
        assert_eq!(resolve_mask_mode(b'z', false, false).status, 2);
    }

    #[test]
    fn test_seek_frame_time_exclusive_out_point() {
        let ct = compute_seek_frame_time(100.0, 0.0, 60.0);
        assert!(ct < 60.0);
        assert_eq!(ct.next_up(), 60.0);
        assert_eq!(compute_seek_frame_time(-5.0, 10.0, 60.0), 10.0);
        assert_eq!(compute_seek_frame_time(5.0, 10.0, 60.0), 15.0);
    }

    #[test]
    fn test_validate_animation_params() {
        let t = validate_animation_params(100.0, 200.0, 30.0, 0.0, 60.0).unwrap();
        assert_eq!(t.duration, 2.0);
        assert!(validate_animation_params(0.0, 200.0, 30.0, 0.0, 60.0).is_none());
        assert!(validate_animation_params(100.0, 200.0, 0.0, 0.0, 60.0).is_none());
        assert!(validate_animation_params(100.0, 200.0, 30.0, f32::NAN, 60.0).is_none());
    }
}
