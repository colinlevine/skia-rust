//! Safe Rust port of `src/gpu/ganesh/GrStyle.cpp`.

use crate::util::{
    STROKE_STYLE_FILL, STROKE_STYLE_HAIRLINE, STROKE_STYLE_STROKE_AND_FILL,
};

/// Matches `GrStyle::Apply`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum StyleApply {
    PathEffectOnly = 0,
    PathEffectAndStrokeRec = 1,
}

impl StyleApply {
    pub const fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::PathEffectOnly),
            1 => Some(Self::PathEffectAndStrokeRec),
            _ => None,
        }
    }
}

/// Matches `GrStyle::KeyFlags`.
pub const CLOSED_KEY_FLAG: u32 = 0x1;
pub const NO_JOINS_KEY_FLAG: u32 = 0x2;

/// Matches `kDashIntervalKeyLimit` in `GrStyle.cpp`.
pub const DASH_INTERVAL_KEY_LIMIT: usize = 512;

/// Matches `SkPaint::Cap`.
pub const DEFAULT_CAP: u32 = 0; // kButt_Cap
/// Matches `SkPaint::Join`.
pub const MITER_JOIN: u32 = 0; // kMiter_Join
pub const DEFAULT_JOIN: u32 = 0; // kMiter_Join

/// Matches `SkStrokeRec::InitStyle`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum StrokeInitStyle {
    Hairline = 0,
    Fill = 1,
}

/// Input parameters describing a `GrStyle` for key sizing & generation.
#[derive(Copy, Clone, Debug)]
pub struct StyleKeyParams<'a> {
    pub is_dashed: bool,
    pub has_path_effect: bool,
    pub has_non_dash_path_effect: bool,
    pub dash_phase: f32,
    pub dash_intervals: &'a [f32],
    pub stroke_need_to_apply: bool,
    pub stroke_style: u32,
    pub stroke_cap: u32,
    pub stroke_join: u32,
    pub stroke_miter: f32,
    pub stroke_width: f32,
}

/// Exact port of `GrStyle::KeySize`.
pub fn key_size(params: &StyleKeyParams<'_>, apply: StyleApply, _flags: u32) -> i32 {
    let mut size: i32 = 0;
    if params.is_dashed {
        if params.dash_intervals.len() > DASH_INTERVAL_KEY_LIMIT {
            return -1;
        }
        size += 2 + params.dash_intervals.len() as i32;
    } else if params.has_path_effect {
        return -1;
    }

    if apply == StyleApply::PathEffectOnly {
        return size;
    }

    if params.stroke_need_to_apply {
        size += 4;
    }
    size
}

/// Exact port of `GrStyle::WriteKey`.
/// Returns `None` if the style is not keyable (`key_size < 0`).
pub fn write_key(
    params: &StyleKeyParams<'_>,
    apply: StyleApply,
    scale: f32,
    flags: u32,
) -> Option<Vec<u32>> {
    let expected = key_size(params, apply, flags);
    if expected < 0 {
        return None;
    }
    let mut key = Vec::with_capacity(expected as usize);

    if params.is_dashed {
        debug_assert!((params.dash_intervals.len() & 1) == 0);
        key.push(scale.to_bits());
        key.push(params.dash_phase.to_bits());
        for &interval in params.dash_intervals {
            key.push(interval.to_bits());
        }
    } else {
        debug_assert!(!params.has_path_effect);
    }

    if apply == StyleApply::PathEffectAndStrokeRec && params.stroke_need_to_apply {
        key.push(scale.to_bits());
        const STYLE_BITS: u32 = 2;
        const JOIN_BITS: u32 = 2;
        const JOIN_SHIFT: u32 = STYLE_BITS;
        const CAP_SHIFT: u32 = JOIN_SHIFT + JOIN_BITS;

        let cap = if (flags & CLOSED_KEY_FLAG) == 0 || params.has_path_effect {
            params.stroke_cap
        } else {
            DEFAULT_CAP
        };

        let mut miter: f32 = -1.0;
        let mut join = DEFAULT_JOIN;
        if (flags & NO_JOINS_KEY_FLAG) == 0 || params.has_non_dash_path_effect {
            join = params.stroke_join;
            if join == MITER_JOIN {
                miter = params.stroke_miter;
            }
        }

        key.push(params.stroke_style | (join << JOIN_SHIFT) | (cap << CAP_SHIFT));
        key.push(miter.to_bits());
        key.push(params.stroke_width.to_bits());
    }

    debug_assert_eq!(key.len() as i32, expected);
    Some(key)
}

/// Exact port of `GrStyle::initPathEffect` dash extraction condition:
/// dashing is only extracted when style is neither Fill nor StrokeAndFill.
pub const fn should_extract_dash_for_stroke_style(stroke_style: i32) -> bool {
    stroke_style != STROKE_STYLE_FILL && stroke_style != STROKE_STYLE_STROKE_AND_FILL
}

/// Action to take in `GrStyle::applyToPath` after attempting path effect application.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ApplyToPathPostStep {
    /// Fail immediately (path effect present but failed, or nothing to apply).
    Fail = 0,
    /// Apply `strokeRec.applyToPath(...)` and output `kFill_InitStyle`.
    ApplyStrokeThenFill = 1,
    /// No stroke to apply; output `kFill_InitStyle`.
    ResultFill = 2,
    /// No stroke to apply; output `kHairline_InitStyle`.
    ResultHairline = 3,
}

/// Exact decision tree for `GrStyle::applyToPath`.
pub const fn decide_apply_to_path(
    has_path_effect: bool,
    path_effect_applied: bool,
    stroke_need_to_apply: bool,
    remaining_stroke_style: i32,
) -> ApplyToPathPostStep {
    if !path_effect_applied && has_path_effect {
        return ApplyToPathPostStep::Fail;
    }
    if stroke_need_to_apply {
        ApplyToPathPostStep::ApplyStrokeThenFill
    } else if !has_path_effect {
        ApplyToPathPostStep::Fail
    } else if remaining_stroke_style == STROKE_STYLE_FILL {
        ApplyToPathPostStep::ResultFill
    } else {
        debug_assert!(remaining_stroke_style == STROKE_STYLE_HAIRLINE);
        ApplyToPathPostStep::ResultHairline
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn style_key_size_and_write() {
        let intervals = [4.0f32, 2.0f32];
        let params = StyleKeyParams {
            is_dashed: true,
            has_path_effect: true,
            has_non_dash_path_effect: false,
            dash_phase: 1.5,
            dash_intervals: &intervals,
            stroke_need_to_apply: true,
            stroke_style: 2,
            stroke_cap: 1,
            stroke_join: 0,
            stroke_miter: 4.0,
            stroke_width: 3.0,
        };
        assert_eq!(key_size(&params, StyleApply::PathEffectOnly, 0), 4);
        assert_eq!(key_size(&params, StyleApply::PathEffectAndStrokeRec, 0), 8);

        let key = write_key(&params, StyleApply::PathEffectAndStrokeRec, 2.0, 0).unwrap();
        assert_eq!(key.len(), 8);
        assert_eq!(f32::from_bits(key[0]), 2.0);
        assert_eq!(f32::from_bits(key[1]), 1.5);
        assert_eq!(f32::from_bits(key[2]), 4.0);
        assert_eq!(f32::from_bits(key[3]), 2.0);
        assert_eq!(f32::from_bits(key[4]), 2.0);
        assert_eq!(key[5], 2 | (0 << 2) | (1 << 4));
        assert_eq!(f32::from_bits(key[6]), 4.0);
        assert_eq!(f32::from_bits(key[7]), 3.0);

        // Non-dash path effect is unkeyable
        let non_dash = StyleKeyParams {
            is_dashed: false,
            has_path_effect: true,
            has_non_dash_path_effect: true,
            dash_intervals: &[],
            ..params
        };
        assert_eq!(key_size(&non_dash, StyleApply::PathEffectAndStrokeRec, 0), -1);
    }

    #[test]
    fn dash_extraction_and_apply_to_path_rules() {
        assert!(!should_extract_dash_for_stroke_style(STROKE_STYLE_FILL));
        assert!(!should_extract_dash_for_stroke_style(STROKE_STYLE_STROKE_AND_FILL));
        assert!(should_extract_dash_for_stroke_style(STROKE_STYLE_HAIRLINE));
        assert_eq!(
            decide_apply_to_path(false, false, false, STROKE_STYLE_FILL),
            ApplyToPathPostStep::Fail
        );
        assert_eq!(
            decide_apply_to_path(true, true, false, STROKE_STYLE_HAIRLINE),
            ApplyToPathPostStep::ResultHairline
        );
    }
}
