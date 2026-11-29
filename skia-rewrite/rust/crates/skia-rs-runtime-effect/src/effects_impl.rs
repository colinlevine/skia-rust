//! Safe Rust implementation of logic for `SkRuntimeBlender`, `SkRuntimeShader`,
//! `SkRuntimeColorFilter` (including `SkColorFilters::Lerp`, `SkLumaColorFilter`,
//! `SkOverdrawColorFilter`), and `SkRuntimeImageFilter`.

use crate::known_effects::is_skia_known_runtime_effect;
use crate::types::{
    picture_versions, ChildType, LerpDecision, RuntimeIRect, RuntimeISize, RuntimeRectF,
    OVERDRAW_NUM_COLORS,
};

/// Mirrors `SkRuntimeShader::Flags::kHasLegacyLocalMatrix_Flag`.
pub const SHADER_FLAG_HAS_LEGACY_LOCAL_MATRIX: u32 = 1 << 1;

/// Mirrors `SkRectPriv::MakeILarge()` half-extent (`1 << 29`).
pub const LARGE_S32_EXTENT: i32 = 1 << 29;

// ---------------------------------------------------------------------------
// Shared serialization / deserialization logic (Blender, Shader, ColorFilter)
// ---------------------------------------------------------------------------

/// Mirrors the stable-key serialization check in `flatten()`.
/// Only Skia-internal stable keys are serialized; first-party stable keys serialize as 0.
#[inline]
pub const fn should_serialize_stable_key(stable_key: u32) -> bool {
    is_skia_known_runtime_effect(stable_key as i32)
}

/// Mirrors `SkReadBuffer::isVersionLT(targetVersion)`:
/// `version == 0` represents the current version (outside an SkPicture), so it is never older.
#[inline]
pub const fn is_picture_version_lt(picture_version: u32, target_version: u32) -> bool {
    picture_version > 0 && picture_version < target_version
}

/// Mirrors the `CreateProc` version check for reading a serialized stable key.
#[inline]
pub const fn should_read_stable_key(picture_version: u32) -> bool {
    !is_picture_version_lt(picture_version, picture_versions::SERIALIZE_STABLE_KEYS)
}

/// Mirrors the `CreateProc` check: if `MaybeGetKnownRuntimeEffect` returned null,
/// `candidateStableKey` must be 0.
#[inline]
pub const fn is_valid_missing_known_effect_key(candidate_stable_key: u32) -> bool {
    candidate_stable_key == 0
}

/// Mirrors the `SkRuntimeShader::CreateProc` legacy local matrix check.
#[inline]
pub const fn should_read_legacy_local_matrix(picture_version: u32) -> bool {
    is_picture_version_lt(picture_version, picture_versions::NO_SHADER_LOCAL_MATRIX)
}

/// Returns true if legacy shader flags indicate a local matrix follows in the stream.
#[inline]
pub const fn has_legacy_local_matrix_flag(flags: u32) -> bool {
    (flags & SHADER_FLAG_HAS_LEGACY_LOCAL_MATRIX) != 0
}

// ---------------------------------------------------------------------------
// SkRuntimeColorFilter helpers: Lerp & Overdraw
// ---------------------------------------------------------------------------

/// Mirrors `SkColorFilters::Lerp` decision logic.
pub fn classify_lerp_color_filter(
    weight: f32,
    has_cf0: bool,
    has_cf1: bool,
    same_cf: bool,
) -> LerpDecision {
    if !has_cf0 && !has_cf1 {
        return LerpDecision::ReturnNull;
    }
    if weight.is_nan() {
        return LerpDecision::ReturnNull;
    }
    if same_cf {
        return LerpDecision::ReturnCf0;
    }
    if weight <= 0.0 {
        return LerpDecision::ReturnCf0;
    }
    if weight >= 1.0 {
        return LerpDecision::ReturnCf1;
    }
    LerpDecision::MakeLerpEffect
}

/// Mirrors `SkOverdrawColorFilter::MakeWithSkColors` conversion of 6 ARGB `SkColor`s
/// into 6 premultiplied `SkPMColor4f` values (24 floats).
/// Matches `SkColor4f::FromColor(c).premul()` bit-for-bit.
pub fn overdraw_colors_to_premul_f32(colors: &[u32; OVERDRAW_NUM_COLORS]) -> [f32; 24] {
    let inv255 = 1.0_f32 / 255.0_f32;
    let mut out = [0.0_f32; 24];
    for (i, &c) in colors.iter().enumerate() {
        let b = ((c & 0xFF) as f32) * inv255;
        let g = (((c >> 8) & 0xFF) as f32) * inv255;
        let r = (((c >> 16) & 0xFF) as f32) * inv255;
        let a = (((c >> 24) & 0xFF) as f32) * inv255;
        out[i * 4] = r * a;
        out[i * 4 + 1] = g * a;
        out[i * 4 + 2] = b * a;
        out[i * 4 + 3] = a;
    }
    out
}

// ---------------------------------------------------------------------------
// SkRuntimeImageFilter validation, bounds, and versioning
// ---------------------------------------------------------------------------

/// Mirrors the single-child overload of `SkImageFilters::RuntimeShader`:
/// If `requested` is empty, implicitly binds to the single child if there is exactly 1 child;
/// otherwise returns `None`.
pub fn resolve_single_child_shader_name<'a>(
    requested: &'a [u8],
    effect_child_names: &[&'a [u8]],
) -> Option<&'a [u8]> {
    if requested.is_empty() {
        if effect_child_names.len() != 1 {
            return None;
        }
        Some(effect_child_names[0])
    } else {
        Some(requested)
    }
}

/// Mirrors the multi-child validation in `SkImageFilters::RuntimeShader`:
/// - `max_sample_radius` must not be `< 0.0`
/// - `child_shader_names.len() == input_count`
/// - every name must be non-empty, present in `effect_children` with `ChildType::Shader`,
///   and unique (no duplicates).
pub fn validate_runtime_image_filter_args(
    max_sample_radius: f32,
    child_shader_names: &[&[u8]],
    input_count: usize,
    effect_children: &[(&[u8], i32)],
) -> bool {
    if max_sample_radius < 0.0 {
        return false;
    }
    if child_shader_names.len() != input_count {
        return false;
    }

    for (i, &name) in child_shader_names.iter().enumerate() {
        if name.is_empty() {
            return false;
        }
        let is_shader = effect_children
            .iter()
            .find(|&&(cname, _)| cname == name)
            .map(|&(_, ctype)| ctype == ChildType::Shader as i32)
            .unwrap_or(false);
        if !is_shader {
            return false;
        }
        for &prev in &child_shader_names[..i] {
            if name == prev {
                return false;
            }
        }
    }

    true
}

/// Mirrors `SkRuntimeImageFilter::onAffectsTransparentBlack()`.
#[inline]
pub const fn runtime_image_filter_affects_transparent_black(
    restrict_output_to_input_bounds: bool,
) -> bool {
    !restrict_output_to_input_bounds
}

/// Mirrors `SkIRect::inset(-dx, -dy)` / `SkIRect::outset(dx, dy)` using saturating
/// 32-bit arithmetic matching `Sk32_sat_add` / `Sk32_sat_sub` in `SkRect.h`.
#[inline]
pub const fn irect_outset(r: RuntimeIRect, delta: RuntimeISize) -> RuntimeIRect {
    RuntimeIRect {
        left: r.left.saturating_sub(delta.width),
        top: r.top.saturating_sub(delta.height),
        right: r.right.saturating_add(delta.width),
        bottom: r.bottom.saturating_add(delta.height),
    }
}

/// Mirrors `SkIRect::isEmpty()`.
#[inline]
pub const fn irect_is_empty(r: RuntimeIRect) -> bool {
    r.left >= r.right || r.top >= r.bottom
}

/// Mirrors `SkIRect::join(const SkIRect&)` (used for `actualInputBounds.join(...)`
/// and `LayerSpace<SkIRect>::Union`).
pub const fn irect_join(a: RuntimeIRect, b: RuntimeIRect) -> RuntimeIRect {
    if irect_is_empty(b) {
        return a;
    }
    if irect_is_empty(a) {
        return b;
    }
    RuntimeIRect {
        left: if a.left < b.left { a.left } else { b.left },
        top: if a.top < b.top { a.top } else { b.top },
        right: if a.right > b.right { a.right } else { b.right },
        bottom: if a.bottom > b.bottom { a.bottom } else { b.bottom },
    }
}

/// Mirrors `SkRectPriv::MakeLargeS32()`.
#[inline]
pub const fn rect_large_s32() -> RuntimeRectF {
    let large = LARGE_S32_EXTENT as f32;
    RuntimeRectF {
        left: -large,
        top: -large,
        right: large,
        bottom: large,
    }
}

/// Mirrors `SkRuntimeImageFilter::computeFastBounds`.
/// `base_fast_bounds` is the result of `SkImageFilter::computeFastBounds(src)`.
#[inline]
pub fn runtime_image_filter_compute_fast_bounds(
    base_fast_bounds: RuntimeRectF,
    max_sample_radius: f32,
    restrict_output_to_input_bounds: bool,
) -> RuntimeRectF {
    if restrict_output_to_input_bounds {
        RuntimeRectF {
            left: base_fast_bounds.left - max_sample_radius,
            top: base_fast_bounds.top - max_sample_radius,
            right: base_fast_bounds.right + max_sample_radius,
            bottom: base_fast_bounds.bottom + max_sample_radius,
        }
    } else {
        rect_large_s32()
    }
}

/// Mirrors `SkRuntimeImageFilter::CreateProc` version check for `maxSampleRadius`.
#[inline]
pub const fn should_read_image_filter_sample_radius(picture_version: u32) -> bool {
    !is_picture_version_lt(
        picture_version,
        picture_versions::RUNTIME_IMAGE_FILTER_SAMPLE_RADIUS,
    )
}

/// Mirrors `SkRuntimeImageFilter::CreateProc` version check for `restrictOutputToInputBounds`.
#[inline]
pub const fn should_read_image_filter_restricted_output(picture_version: u32) -> bool {
    !is_picture_version_lt(
        picture_version,
        picture_versions::RUNTIME_IMAGE_FILTER_RESTRICTED_OUTPUT,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_serialization_helpers() {
        assert!(!should_serialize_stable_key(0));
        assert!(should_serialize_stable_key(500));
        assert!(should_serialize_stable_key(528));
        assert!(!should_serialize_stable_key(1000)); // first-party key not serialized
        assert!(!should_serialize_stable_key(1100));

        assert!(should_read_stable_key(0));
        assert!(!should_read_stable_key(107));
        assert!(should_read_stable_key(108));
        assert!(is_valid_missing_known_effect_key(0));
        assert!(!is_valid_missing_known_effect_key(501));

        assert!(!should_read_legacy_local_matrix(0));
        assert!(should_read_legacy_local_matrix(93));
        assert!(!should_read_legacy_local_matrix(94));
        assert!(has_legacy_local_matrix_flag(2));
        assert!(!has_legacy_local_matrix_flag(1));

        assert!(should_read_image_filter_sample_radius(0));
        assert!(!should_read_image_filter_sample_radius(96));
        assert!(should_read_image_filter_sample_radius(97));

        assert!(should_read_image_filter_restricted_output(0));
        assert!(!should_read_image_filter_restricted_output(109));
        assert!(should_read_image_filter_restricted_output(110));
    }

    #[test]
    fn test_lerp_classification() {
        assert_eq!(
            classify_lerp_color_filter(0.5, false, false, false),
            LerpDecision::ReturnNull
        );
        assert_eq!(
            classify_lerp_color_filter(f32::NAN, true, true, false),
            LerpDecision::ReturnNull
        );
        assert_eq!(
            classify_lerp_color_filter(0.5, true, true, true),
            LerpDecision::ReturnCf0
        );
        assert_eq!(
            classify_lerp_color_filter(0.0, true, true, false),
            LerpDecision::ReturnCf0
        );
        assert_eq!(
            classify_lerp_color_filter(-0.25, true, true, false),
            LerpDecision::ReturnCf0
        );
        assert_eq!(
            classify_lerp_color_filter(1.0, true, true, false),
            LerpDecision::ReturnCf1
        );
        assert_eq!(
            classify_lerp_color_filter(2.0, true, true, false),
            LerpDecision::ReturnCf1
        );
        assert_eq!(
            classify_lerp_color_filter(0.25, true, false, false),
            LerpDecision::MakeLerpEffect
        );
    }

    #[test]
    fn test_overdraw_premul_conversion() {
        // ARGB: opaque red, 50% green (0x80), transparent blue, white, black, cyan
        let colors = [
            0xFFFF0000,
            0x8000FF00,
            0x000000FF,
            0xFFFFFFFF,
            0xFF000000,
            0xFF00FFFF,
        ];
        let out = overdraw_colors_to_premul_f32(&colors);
        // Opaque red
        assert_eq!(&out[0..4], &[1.0, 0.0, 0.0, 1.0]);
        // 50% green
        let a = 128.0_f32 * (1.0_f32 / 255.0_f32);
        assert_eq!(out[4], 0.0);
        assert_eq!(out[5], 1.0_f32 * a);
        assert_eq!(out[6], 0.0);
        assert_eq!(out[7], a);
        // Transparent blue -> premul rgb all 0
        assert_eq!(&out[8..12], &[0.0, 0.0, 0.0, 0.0]);
        // Opaque white
        assert_eq!(&out[12..16], &[1.0, 1.0, 1.0, 1.0]);
        // Opaque black
        assert_eq!(&out[16..20], &[0.0, 0.0, 0.0, 1.0]);
        // Opaque cyan
        assert_eq!(&out[20..24], &[0.0, 1.0, 1.0, 1.0]);
    }

    #[test]
    fn test_runtime_image_filter_validation_and_bounds() {
        let single = [b"src".as_slice()];
        assert_eq!(
            resolve_single_child_shader_name(b"", &single),
            Some(b"src".as_slice())
        );
        assert_eq!(
            resolve_single_child_shader_name(b"explicit", &single),
            Some(b"explicit".as_slice())
        );
        let two = [b"a".as_slice(), b"b".as_slice()];
        assert_eq!(resolve_single_child_shader_name(b"", &two), None);

        let children = [
            (b"s0".as_slice(), ChildType::Shader as i32),
            (b"s1".as_slice(), ChildType::Shader as i32),
            (b"cf".as_slice(), ChildType::ColorFilter as i32),
        ];
        assert!(validate_runtime_image_filter_args(
            4.0,
            &[b"s0", b"s1"],
            2,
            &children
        ));
        assert!(!validate_runtime_image_filter_args(
            -1.0,
            &[b"s0"],
            1,
            &children
        ));
        assert!(!validate_runtime_image_filter_args(
            0.0,
            &[b"s0"],
            2,
            &children
        ));
        assert!(!validate_runtime_image_filter_args(
            0.0,
            &[b"cf"],
            1,
            &children
        ));
        assert!(!validate_runtime_image_filter_args(
            0.0,
            &[b"s0", b"s0"],
            2,
            &children
        ));
        assert!(!validate_runtime_image_filter_args(
            0.0,
            &[b""],
            1,
            &children
        ));

        assert!(runtime_image_filter_affects_transparent_black(false));
        assert!(!runtime_image_filter_affects_transparent_black(true));

        let r = RuntimeIRect {
            left: 10,
            top: 20,
            right: 50,
            bottom: 60,
        };
        assert_eq!(
            irect_outset(r, RuntimeISize { width: 3, height: 5 }),
            RuntimeIRect {
                left: 7,
                top: 15,
                right: 53,
                bottom: 65
            }
        );

        let empty = RuntimeIRect {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        assert_eq!(irect_join(empty, r), r);
        assert_eq!(irect_join(r, empty), r);

        let base = RuntimeRectF {
            left: 1.0,
            top: 2.0,
            right: 10.0,
            bottom: 20.0,
        };
        assert_eq!(
            runtime_image_filter_compute_fast_bounds(base, 3.0, true),
            RuntimeRectF {
                left: -2.0,
                top: -1.0,
                right: 13.0,
                bottom: 23.0,
            }
        );
        assert_eq!(
            runtime_image_filter_compute_fast_bounds(base, 3.0, false),
            rect_large_s32()
        );
    }
}
