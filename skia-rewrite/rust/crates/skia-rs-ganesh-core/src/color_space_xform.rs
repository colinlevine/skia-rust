//! Safe Rust port of `src/gpu/ganesh/GrColorSpaceXform.cpp`.

use skia_rs_color::color_space_xform_steps::{ColorSpaceXformSteps, TfType};

/// Matches `GrFragmentProcessor::OptimizationFlags` bits used by `GrColorSpaceXformEffect::OptFlags`.
pub const OPT_FLAG_COMPATIBLE_WITH_COVERAGE_AS_ALPHA: u32 = 1 << 0;
pub const OPT_FLAG_PRESERVES_OPAQUE_INPUT: u32 = 1 << 1;
pub const OPT_FLAG_CONSTANT_OUTPUT_FOR_CONSTANT_INPUT: u32 = 1 << 2;

/// Exact port of `GrColorSpaceXform::Make` no-op check (`steps.fFlags.mask() == 0`).
#[inline]
pub const fn xform_is_noop(steps: &ColorSpaceXformSteps) -> bool {
    steps.flags.mask() == 0
}

/// Exact port of `GrColorSpaceXform::XformKey`.
#[inline]
pub const fn xform_key(
    steps_flags_mask: u32,
    linearize: bool,
    src_tf_type: TfType,
    encode: bool,
    dst_tf_inv_type: TfType,
) -> u32 {
    let mut key = steps_flags_mask;
    if linearize {
        key |= (src_tf_type as u32) << 8;
    }
    if encode {
        key |= (dst_tf_inv_type as u32) << 16;
    }
    key
}

#[inline]
fn tf_bit_equal(
    a: &skia_rs_color::color_space::TransferFunction,
    b: &skia_rs_color::color_space::TransferFunction,
) -> bool {
    a.g.to_bits() == b.g.to_bits()
        && a.a.to_bits() == b.a.to_bits()
        && a.b.to_bits() == b.b.to_bits()
        && a.c.to_bits() == b.c.to_bits()
        && a.d.to_bits() == b.d.to_bits()
        && a.e.to_bits() == b.e.to_bits()
        && a.f.to_bits() == b.f.to_bits()
}

#[inline]
fn mat9_bit_equal(a: &[f32; 9], b: &[f32; 9]) -> bool {
    let mut i = 0;
    while i < 9 {
        if a[i].to_bits() != b[i].to_bits() {
            return false;
        }
        i += 1;
    }
    true
}

/// Exact port of `GrColorSpaceXform::Equals` (using exact IEEE bit equality matching `memcmp`).
pub fn xform_steps_equals(a: &ColorSpaceXformSteps, b: &ColorSpaceXformSteps) -> bool {
    if a.flags.mask() != b.flags.mask() {
        return false;
    }
    if a.flags.linearize && !tf_bit_equal(&a.src_tf, &b.src_tf) {
        return false;
    }
    if a.flags.gamut_transform && !mat9_bit_equal(&a.src_to_dst_matrix, &b.src_to_dst_matrix) {
        return false;
    }
    if a.flags.encode && !tf_bit_equal(&a.dst_tf_inv, &b.dst_tf_inv) {
        return false;
    }
    true
}

/// Pure Rust sRGBish transfer function evaluation (`sign(x) * ...`).
pub fn eval_srgbish_tf(tf: &skia_rs_color::color_space::TransferFunction, x: f32) -> f32 {
    let sign = if x < 0.0 { -1.0_f32 } else { 1.0_f32 };
    let ax = x.abs();
    let v = if ax < tf.d {
        tf.c * ax + tf.f
    } else {
        (tf.a * ax + tf.b).powf(tf.g) + tf.e
    };
    sign * v
}

/// Exact port of `GrColorSpaceXform::apply` with caller-supplied transfer function evaluator
/// (e.g. `skcms_TransferFunction_eval` from C++).
pub fn xform_apply_with_tf(
    steps: &ColorSpaceXformSteps,
    src_color: [f32; 4],
    eval_tf: impl FnMut(&skia_rs_color::color_space::TransferFunction, f32) -> f32,
) -> [f32; 4] {
    let mut rgba = src_color;
    steps.apply_with_tf_eval(&mut rgba, eval_tf);
    rgba
}

/// Pure Rust `GrColorSpaceXform::apply` using `eval_srgbish_tf`.
pub fn xform_apply(steps: &ColorSpaceXformSteps, src_color: [f32; 4]) -> [f32; 4] {
    xform_apply_with_tf(steps, src_color, eval_srgbish_tf)
}

/// Exact port of `GrColorSpaceXformEffect::OptFlags`.
pub const fn xform_effect_opt_flags(child_flags: u32) -> u32 {
    child_flags
        & (OPT_FLAG_COMPATIBLE_WITH_COVERAGE_AS_ALPHA
            | OPT_FLAG_PRESERVES_OPAQUE_INPUT
            | OPT_FLAG_CONSTANT_OUTPUT_FOR_CONSTANT_INPUT)
}

/// Exact port of `GrColorSpaceXformEffect::constantOutputForConstantInput` color math:
/// unpremul `c0`, apply `steps`, then premul.
pub fn xform_constant_pm_color(steps: &ColorSpaceXformSteps, c0_premul: [f32; 4]) -> [f32; 4] {
    let a = c0_premul[3];
    let unpremul = if a == 0.0 {
        [0.0, 0.0, 0.0, 0.0]
    } else {
        let inv_a = 1.0 / a;
        [
            c0_premul[0] * inv_a,
            c0_premul[1] * inv_a,
            c0_premul[2] * inv_a,
            a,
        ]
    };
    let xformed = xform_apply(steps, unpremul);
    [
        xformed[0] * xformed[3],
        xformed[1] * xformed[3],
        xformed[2] * xformed[3],
        xformed[3],
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use skia_rs_color::color_space::TF_SRGB;

    #[test]
    fn xform_key_and_equals() {
        let mut a = ColorSpaceXformSteps::default();
        assert!(xform_is_noop(&a));
        a.flags.linearize = true;
        a.flags.encode = true;
        a.src_tf = TF_SRGB;
        a.dst_tf_inv = TF_SRGB;
        assert!(!xform_is_noop(&a));

        let k = xform_key(a.flags.mask(), true, TfType::SRGBish, true, TfType::SRGBish);
        assert_eq!(k, (2 | 8) | (1 << 8) | (1 << 16));

        let mut b = a;
        assert!(xform_steps_equals(&a, &b));
        b.src_tf.g = 2.2;
        assert!(!xform_steps_equals(&a, &b));
    }

    #[test]
    fn opt_flags_mask() {
        assert_eq!(xform_effect_opt_flags(0xFFFF_FFFF), 0b111);
        assert_eq!(xform_effect_opt_flags(0b010), 0b010);
    }
}
