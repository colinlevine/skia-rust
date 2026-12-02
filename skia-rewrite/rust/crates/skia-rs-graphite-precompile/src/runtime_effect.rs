//! Safe Rust port of `src/gpu/graphite/precompile/PrecompileRuntimeEffect.cpp`.

use crate::types::{PrecompileBaseType, RuntimeChildType};

/// Validate whether a single child option's type matches the `SkRuntimeEffect::ChildType`.
///
/// Null child options (`child_type == None`) are always valid (fall back to a no-op effect).
#[inline]
pub const fn child_option_matches_slot(
    expected_child_type: RuntimeChildType,
    actual_precompile_type: Option<PrecompileBaseType>,
) -> bool {
    match actual_precompile_type {
        None => true,
        Some(actual) => actual as i32 == expected_child_type.to_precompile_type() as i32,
    }
}

/// Exact port of `precompilebase_is_valid_as_child`.
#[inline]
pub const fn is_valid_as_runtime_child(precompile_type: Option<PrecompileBaseType>) -> bool {
    match precompile_type {
        None => true,
        Some(
            PrecompileBaseType::Shader
            | PrecompileBaseType::ColorFilter
            | PrecompileBaseType::Blender,
        ) => true,
        Some(PrecompileBaseType::ImageFilter | PrecompileBaseType::MaskFilter) => false,
    }
}

/// Exact port of `children_are_valid(SkRuntimeEffect*, SkSpan<const PrecompileChildOptions>)`.
///
/// `expected_slot_types` has one entry per runtime effect child slot.
/// `slot_option_types` is a slice of slices, where each inner slice holds `Option<PrecompileBaseType>`
/// for every option in that slot (`None` for nullptr).
pub fn validate_runtime_children(
    expected_slot_types: &[RuntimeChildType],
    slot_option_types: &[&[Option<PrecompileBaseType>]],
) -> bool {
    if slot_option_types.len() != expected_slot_types.len() {
        return false;
    }
    for (&expected, &options) in expected_slot_types.iter().zip(slot_option_types.iter()) {
        for &opt_ty in options {
            if !child_option_matches_slot(expected, opt_ty) {
                return false;
            }
        }
    }
    true
}

/// Compute `num_options_in_set`: each non-null child contributes `child->numCombinations()`,
/// each null child contributes `1`.
#[inline]
pub fn num_options_in_slot(option_combos: &[i32]) -> i32 {
    option_combos.iter().copied().sum()
}

/// Compute total child combinations across all slots (`product(fNumSlotCombinations)`).
#[inline]
pub fn total_runtime_child_combinations(slot_combo_counts: &[i32]) -> i32 {
    slot_combo_counts.iter().copied().product()
}

/// Decompose `desired_combination` into one `slot_option` index per child slot,
/// matching the exact loop order in `PrecompileRTEffectBase::addToKey`.
pub fn decompose_runtime_slots(
    desired_combination: i32,
    slot_combo_counts: &[i32],
    out_slot_options: &mut [i32],
) {
    let mut remaining = desired_combination;
    for (slot_count, out_slot) in slot_combo_counts.iter().zip(out_slot_options.iter_mut()) {
        *out_slot = remaining % *slot_count;
        remaining /= *slot_count;
    }
}

/// No-op substitution emitted when a runtime effect child option is null.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum RuntimeChildNoOp {
    /// Shader -> `SolidColorShaderBlock(SK_PMColor4fTRANSPARENT)`.
    TransparentSolidColor = 0,
    /// ColorFilter -> `BuiltInCodeSnippetID::kPriorOutput`.
    PriorOutput = 1,
    /// Blender -> `AddFixedBlendMode(SkBlendMode::kSrcOver)`.
    FixedSrcOverBlend = 2,
}

#[inline]
pub const fn runtime_child_noop(child_type: RuntimeChildType) -> RuntimeChildNoOp {
    match child_type {
        RuntimeChildType::Shader => RuntimeChildNoOp::TransparentSolidColor,
        RuntimeChildType::ColorFilter => RuntimeChildNoOp::PriorOutput,
        RuntimeChildType::Blender => RuntimeChildNoOp::FixedSrcOverBlend,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_children_checks_count_and_types() {
        let expected = [RuntimeChildType::Shader, RuntimeChildType::ColorFilter];
        let s_opts = [Some(PrecompileBaseType::Shader), None];
        let cf_opts = [Some(PrecompileBaseType::ColorFilter)];
        assert!(validate_runtime_children(&expected, &[&s_opts, &cf_opts]));
        assert!(!validate_runtime_children(&expected, &[&s_opts]));

        let bad_opts = [Some(PrecompileBaseType::Blender)];
        assert!(!validate_runtime_children(&expected, &[&s_opts, &bad_opts]));
    }

    #[test]
    fn slot_decomposition_roundtrips() {
        let counts = [3, 2, 4];
        assert_eq!(total_runtime_child_combinations(&counts), 24);
        let mut out = [0i32; 3];
        for i in 0..24 {
            decompose_runtime_slots(i, &counts, &mut out);
            assert!(out[0] < 3 && out[1] < 2 && out[2] < 4);
            let recomposed = out[0] + 3 * (out[1] + 2 * out[2]);
            assert_eq!(recomposed, i);
        }
    }

    #[test]
    fn empty_slot_gives_zero_total_combinations() {
        assert_eq!(num_options_in_slot(&[]), 0);
        assert_eq!(total_runtime_child_combinations(&[2, 0, 3]), 0);
        assert_eq!(total_runtime_child_combinations(&[]), 1);
    }

    #[test]
    fn child_noops() {
        assert_eq!(
            runtime_child_noop(RuntimeChildType::Shader),
            RuntimeChildNoOp::TransparentSolidColor
        );
        assert_eq!(
            runtime_child_noop(RuntimeChildType::ColorFilter),
            RuntimeChildNoOp::PriorOutput
        );
        assert_eq!(
            runtime_child_noop(RuntimeChildType::Blender),
            RuntimeChildNoOp::FixedSrcOverBlend
        );
    }
}
