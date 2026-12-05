//! Cubic Bezier easing and mapper classification for Lottie keyframes
//! (`modules/skottie/src/animator/KeyframeAnimator.cpp`).

use crate::scalar_nearly_equal;
use skia_rs_math::cubic_map::{CubicMap, CubicMapType};

/// Raw C-compatible representation matching `SkCubicMap`'s memory layout.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CubicMapRaw {
    pub coeff: [[f32; 2]; 3],
    pub map_type: i32,
}

impl CubicMapRaw {
    #[inline]
    pub fn new(p1: [f32; 2], p2: [f32; 2]) -> Self {
        let cm = CubicMap::new(p1, p2);
        Self {
            coeff: cm.coeff,
            map_type: cm.map_type as i32,
        }
    }

    #[inline]
    pub fn to_cubic_map(self) -> CubicMap {
        let map_type = match self.map_type {
            0 => CubicMapType::Line,
            1 => CubicMapType::CubeRoot,
            _ => CubicMapType::Solver,
        };
        CubicMap {
            coeff: self.coeff,
            map_type,
        }
    }

    #[inline]
    pub fn compute_y_from_x(self, x: f32) -> f32 {
        self.to_cubic_map().compute_y_from_x(x)
    }
}

/// Constant mapping encoding constants matching `skottie::internal::Keyframe`.
pub const CONSTANT_MAPPING: u32 = 0;
pub const LINEAR_MAPPING: u32 = 1;
pub const CUBIC_INDEX_OFFSET: u32 = 2;

/// Matches `SkCubicMap::IsLinear(c0, c1)`.
#[inline]
pub fn is_linear(c0: [f32; 2], c1: [f32; 2]) -> bool {
    scalar_nearly_equal(c0[0], c0[1]) && scalar_nearly_equal(c1[0], c1[1])
}

/// Decision returned when classifying a keyframe's interpolation mapping.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MappingDecision {
    /// Mapping field to store in `Keyframe::mapping`.
    pub mapping: u32,
    /// If `true`, caller should append a new `SkCubicMap(c0, c1)` to `fCMs`
    /// and update `prev_c0` / `prev_c1`.
    pub append_cubic: bool,
    /// Precomputed cubic map parameters when `append_cubic == true`.
    pub cubic_map: CubicMapRaw,
}

/// Classifies a keyframe's mapping (`h`, `o`, `i`) with sequential cubic-map deduplication.
pub fn classify_mapping(
    is_hold: bool,
    has_handles: bool,
    c0: [f32; 2],
    c1: [f32; 2],
    prev_c0: [f32; 2],
    prev_c1: [f32; 2],
    cm_count: usize,
) -> MappingDecision {
    let empty_cm = CubicMapRaw {
        coeff: [[0.0; 2]; 3],
        map_type: 0,
    };

    if is_hold {
        return MappingDecision {
            mapping: CONSTANT_MAPPING,
            append_cubic: false,
            cubic_map: empty_cm,
        };
    }

    if !has_handles || is_linear(c0, c1) {
        return MappingDecision {
            mapping: LINEAR_MAPPING,
            append_cubic: false,
            cubic_map: empty_cm,
        };
    }

    let need_new = c0 != prev_c0 || c1 != prev_c1 || cm_count == 0;
    if need_new {
        let new_count = cm_count + 1;
        MappingDecision {
            mapping: (new_count as u32) - 1 + CUBIC_INDEX_OFFSET,
            append_cubic: true,
            cubic_map: CubicMapRaw::new(c0, c1),
        }
    } else {
        MappingDecision {
            mapping: (cm_count as u32) - 1 + CUBIC_INDEX_OFFSET,
            append_cubic: false,
            cubic_map: empty_cm,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_linear() {
        assert!(is_linear([0.0, 0.0], [1.0, 1.0]));
        assert!(is_linear([0.25, 0.25], [0.75, 0.75]));
        assert!(!is_linear([0.5, 0.0], [0.5, 1.0]));
    }

    #[test]
    fn test_classify_mapping_dedup() {
        let d_hold = classify_mapping(true, true, [0.5, 0.0], [0.5, 1.0], [0.0, 0.0], [0.0, 0.0], 0);
        assert_eq!(d_hold.mapping, CONSTANT_MAPPING);
        assert!(!d_hold.append_cubic);

        let d_lin = classify_mapping(false, true, [0.2, 0.2], [0.8, 0.8], [0.0, 0.0], [0.0, 0.0], 0);
        assert_eq!(d_lin.mapping, LINEAR_MAPPING);
        assert!(!d_lin.append_cubic);

        let d1 = classify_mapping(false, true, [0.5, -0.5], [0.5, 1.5], [0.0, 0.0], [0.0, 0.0], 0);
        assert_eq!(d1.mapping, CUBIC_INDEX_OFFSET);
        assert!(d1.append_cubic);

        // Same handles immediately after -> deduped!
        let d2 = classify_mapping(false, true, [0.5, -0.5], [0.5, 1.5], [0.5, -0.5], [0.5, 1.5], 1);
        assert_eq!(d2.mapping, CUBIC_INDEX_OFFSET);
        assert!(!d2.append_cubic);

        // Different handles -> new index
        let d3 = classify_mapping(false, true, [0.4, 0.0], [0.2, 1.0], [0.5, -0.5], [0.5, 1.5], 1);
        assert_eq!(d3.mapping, CUBIC_INDEX_OFFSET + 1);
        assert!(d3.append_cubic);
    }

    #[test]
    fn test_cubic_eval_sub_super_normal() {
        // https://cubic-bezier.com/#.5,-0.5,.5,1.5 (from Skottie_Keyframe test)
        let cm = CubicMapRaw::new([0.5, -0.5], [0.5, 1.5]);
        assert!(cm.compute_y_from_x(0.15) < 0.0);
        assert!(cm.compute_y_from_x(0.85) > 1.0);
        assert!((cm.compute_y_from_x(0.5) - 0.5).abs() < 1e-4);
    }
}
