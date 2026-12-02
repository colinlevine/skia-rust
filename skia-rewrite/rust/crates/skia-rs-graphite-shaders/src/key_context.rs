//! Safe Rust port of `src/gpu/graphite/KeyContext.cpp`.
//!
//! Computes `KeyGenFlags` for initial draw contexts, runtime effect children, and mesh spec
//! children.

use crate::types::key_gen_flags;

/// Runtime effects always disable paint-color colorization of alpha-only image shaders.
pub const RUNTIME_EFFECT_CHILD_DEFAULT_FLAGS: u8 =
    key_gen_flags::DISABLE_ALPHA_ONLY_IMAGE_COLORIZATION;

/// Computes initial `KeyGenFlags` for the `Recorder`-backed `KeyContext` constructor.
pub const fn compute_initial_key_gen_flags(
    initial_flags: u8,
    translation_has_half_int_precision: bool,
) -> u8 {
    if !translation_has_half_int_precision {
        initial_flags | key_gen_flags::DISABLE_SAMPLING_OPTIMIZATION
    } else {
        initial_flags
    }
}

/// Computes extra `KeyGenFlags` for `KeyContext::forRuntimeEffect(effect, child)`.
pub const fn runtime_effect_child_extra_flags(child_sample_usage_is_explicit: bool) -> u8 {
    let mut xtra = RUNTIME_EFFECT_CHILD_DEFAULT_FLAGS;
    if child_sample_usage_is_explicit {
        xtra |= key_gen_flags::SPECIALIZE_COLOR_SPACE_XFORM
            | key_gen_flags::DISABLE_SAMPLING_OPTIMIZATION;
    }
    xtra
}

/// Computes extra `KeyGenFlags` for `KeyContext::forMeshSpecChild()`.
pub const fn mesh_spec_child_extra_flags() -> u8 {
    RUNTIME_EFFECT_CHILD_DEFAULT_FLAGS | key_gen_flags::DISABLE_SAMPLING_OPTIMIZATION
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_context_flag_rules() {
        assert_eq!(compute_initial_key_gen_flags(0, true), 0);
        assert_eq!(
            compute_initial_key_gen_flags(0, false),
            key_gen_flags::DISABLE_SAMPLING_OPTIMIZATION
        );
        assert_eq!(
            runtime_effect_child_extra_flags(false),
            key_gen_flags::DISABLE_ALPHA_ONLY_IMAGE_COLORIZATION
        );
        assert_eq!(
            runtime_effect_child_extra_flags(true),
            key_gen_flags::DISABLE_ALPHA_ONLY_IMAGE_COLORIZATION
                | key_gen_flags::SPECIALIZE_COLOR_SPACE_XFORM
                | key_gen_flags::DISABLE_SAMPLING_OPTIMIZATION
        );
        assert_eq!(
            mesh_spec_child_extra_flags(),
            key_gen_flags::DISABLE_ALPHA_ONLY_IMAGE_COLORIZATION
                | key_gen_flags::DISABLE_SAMPLING_OPTIMIZATION
        );
    }
}
