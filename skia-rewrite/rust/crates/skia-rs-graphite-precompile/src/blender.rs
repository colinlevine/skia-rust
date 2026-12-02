//! Safe Rust port of `src/gpu/graphite/precompile/PrecompileBlender.cpp`.

use skia_rs_gpu_shared::blend::{get_porter_duff_blend_constants, BlendMode};

use crate::types::select_option_index;

/// Classification of a blend mode or blender entry inside `PrecompileBlenderList`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum BlenderCategory {
    /// Porter-Duff constant blend (`kClear..=kXor` or `nullptr` -> consolidated to `kSrcOver`).
    PorterDuff = 0,
    /// HSLC blend (`kHue..=kLuminosity` -> consolidated to `kHue`).
    Hslc = 1,
    /// Fixed blend mode (`kPlus..=kMultiply`) or runtime blender kept in `fFixedBlenderEffects`.
    Fixed = 2,
}

/// Classify an `SkBlendMode` for `PrecompileBlenderList` consolidation.
#[inline]
pub fn classify_blend_mode(mode: BlendMode) -> BlenderCategory {
    if !get_porter_duff_blend_constants(mode).is_empty() {
        BlenderCategory::PorterDuff
    } else if (mode as u8) >= (BlendMode::Hue as u8) {
        BlenderCategory::Hslc
    } else {
        BlenderCategory::Fixed
    }
}

/// Pure-Rust representation of `PrecompileBlenderList` consolidation state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlenderListPlan {
    pub has_porter_duff: bool,
    pub has_hslc: bool,
    /// Original input indices kept as fixed effects, along with their combination counts.
    pub fixed_entries: Vec<(usize, i32)>,
    pub num_combos: i32,
}

/// Selection outcome from `PrecompileBlenderList::selectOption`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum BlenderListSelection {
    /// Representative Porter-Duff mode (`SkBlendMode::kSrcOver`), child combo 0.
    PorterDuffRepresentative,
    /// Representative HSLC mode (`SkBlendMode::kHue`), child combo 0.
    HslcRepresentative,
    /// Fixed effect at `fixed_index` in `fFixedBlenderEffects`, with nested `child_combo`.
    Fixed {
        fixed_index: usize,
        child_combo: i32,
    },
}

/// Input descriptor for building a `PrecompileBlenderList` from `PrecompileBlender` entries.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct BlenderInputDesc {
    /// `true` if the `PrecompileBlender` pointer is null (equivalent to `kSrcOver`).
    pub is_null: bool,
    /// `Some(bm)` if `b->priv().asBlendMode()` is present, `None` for runtime blenders.
    pub as_blend_mode: Option<BlendMode>,
    /// `b->priv().numCombinations()` (ignored when `is_null`).
    pub num_combinations: i32,
}

impl BlenderListPlan {
    /// Exact port of `PrecompileBlenderList(SkSpan<const sk_sp<PrecompileBlender>>)`.
    pub fn from_blenders(inputs: &[BlenderInputDesc]) -> Self {
        let mut has_porter_duff = false;
        let mut has_hslc = false;
        let mut fixed_entries = Vec::new();
        let mut num_combos = 0i32;

        for (idx, desc) in inputs.iter().enumerate() {
            if desc.is_null {
                has_porter_duff = true;
            } else if let Some(bm) = desc.as_blend_mode {
                match classify_blend_mode(bm) {
                    BlenderCategory::PorterDuff => has_porter_duff = true,
                    BlenderCategory::Hslc => has_hslc = true,
                    BlenderCategory::Fixed => {
                        fixed_entries.push((idx, 1));
                        num_combos += 1;
                    }
                }
            } else {
                fixed_entries.push((idx, desc.num_combinations));
                num_combos += desc.num_combinations;
            }
        }

        if !has_porter_duff && !has_hslc && fixed_entries.is_empty() {
            has_porter_duff = true; // Fallback to kSrcOver
        }
        if has_porter_duff {
            num_combos += 1;
        }
        if has_hslc {
            num_combos += 1;
        }

        Self {
            has_porter_duff,
            has_hslc,
            fixed_entries,
            num_combos,
        }
    }

    /// Exact port of `PrecompileBlenderList(SkSpan<const SkBlendMode>)`.
    pub fn from_blend_modes(modes: &[BlendMode]) -> Self {
        let mut has_porter_duff = false;
        let mut has_hslc = false;
        let mut fixed_entries = Vec::new();

        for (idx, &bm) in modes.iter().enumerate() {
            match classify_blend_mode(bm) {
                BlenderCategory::PorterDuff => has_porter_duff = true,
                BlenderCategory::Hslc => has_hslc = true,
                BlenderCategory::Fixed => fixed_entries.push((idx, 1)),
            }
        }

        if !has_porter_duff && !has_hslc && fixed_entries.is_empty() {
            has_porter_duff = true; // Fallback to kSrcOver
        }

        let num_combos =
            (has_porter_duff as i32) + (has_hslc as i32) + (fixed_entries.len() as i32);

        Self {
            has_porter_duff,
            has_hslc,
            fixed_entries,
            num_combos,
        }
    }

    /// Exact port of `PrecompileBlenderList::selectOption(int desiredCombination)`.
    pub fn select_option(
        has_porter_duff: bool,
        has_hslc: bool,
        fixed_combos: &[i32],
        mut desired_combination: i32,
    ) -> Option<BlenderListSelection> {
        if has_porter_duff {
            if desired_combination == 0 {
                return Some(BlenderListSelection::PorterDuffRepresentative);
            }
            desired_combination -= 1;
        }
        if has_hslc {
            if desired_combination == 0 {
                return Some(BlenderListSelection::HslcRepresentative);
            }
            desired_combination -= 1;
        }
        select_option_index(fixed_combos, desired_combination).map(|(fixed_index, child_combo)| {
            BlenderListSelection::Fixed {
                fixed_index,
                child_combo,
            }
        })
    }
}

/// The 15 representative blend modes used by `PrecompileColorFilters::Blend()`.
pub const ALL_REPRESENTATIVE_BLEND_MODES: [BlendMode; 15] = [
    BlendMode::SrcOver,    // Trigger porter-duff blends
    BlendMode::Hue,        // Trigger HSLC blends
    BlendMode::Plus,
    BlendMode::Modulate,
    BlendMode::Screen,
    BlendMode::Overlay,
    BlendMode::Darken,
    BlendMode::Lighten,
    BlendMode::ColorDodge,
    BlendMode::ColorBurn,
    BlendMode::HardLight,
    BlendMode::SoftLight,
    BlendMode::Difference,
    BlendMode::Exclusion,
    BlendMode::Multiply,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn consolidates_porter_duff_and_hslc() {
        let plan = BlenderListPlan::from_blend_modes(&[
            BlendMode::Clear,
            BlendMode::SrcOver,
            BlendMode::Xor,
            BlendMode::Hue,
            BlendMode::Luminosity,
            BlendMode::Multiply,
            BlendMode::Screen,
        ]);
        assert!(plan.has_porter_duff);
        assert!(plan.has_hslc);
        assert_eq!(plan.fixed_entries, vec![(5, 1), (6, 1)]);
        assert_eq!(plan.num_combos, 4);

        let fixed_combos = [1, 1];
        assert_eq!(
            BlenderListPlan::select_option(true, true, &fixed_combos, 0),
            Some(BlenderListSelection::PorterDuffRepresentative)
        );
        assert_eq!(
            BlenderListPlan::select_option(true, true, &fixed_combos, 1),
            Some(BlenderListSelection::HslcRepresentative)
        );
        assert_eq!(
            BlenderListPlan::select_option(true, true, &fixed_combos, 2),
            Some(BlenderListSelection::Fixed {
                fixed_index: 0,
                child_combo: 0
            })
        );
        assert_eq!(
            BlenderListPlan::select_option(true, true, &fixed_combos, 3),
            Some(BlenderListSelection::Fixed {
                fixed_index: 1,
                child_combo: 0
            })
        );
    }

    #[test]
    fn empty_list_falls_back_to_porter_duff() {
        let plan = BlenderListPlan::from_blend_modes(&[]);
        assert!(plan.has_porter_duff);
        assert!(!plan.has_hslc);
        assert!(plan.fixed_entries.is_empty());
        assert_eq!(plan.num_combos, 1);
    }

    #[test]
    fn all_15_blend_modes_give_15_combinations() {
        let plan = BlenderListPlan::from_blend_modes(&ALL_REPRESENTATIVE_BLEND_MODES);
        assert_eq!(plan.num_combos, 15);
    }

    #[test]
    fn runtime_blenders_preserve_child_counts() {
        let plan = BlenderListPlan::from_blenders(&[
            BlenderInputDesc {
                is_null: true,
                as_blend_mode: None,
                num_combinations: 0,
            },
            BlenderInputDesc {
                is_null: false,
                as_blend_mode: None,
                num_combinations: 4,
            },
        ]);
        assert!(plan.has_porter_duff);
        assert_eq!(plan.num_combos, 5);
        assert_eq!(
            BlenderListPlan::select_option(true, false, &[4], 3),
            Some(BlenderListSelection::Fixed {
                fixed_index: 0,
                child_combo: 2
            })
        );
    }
}
