//! Safe Rust port of:
//! - `src/gpu/ganesh/effects/GrMatrixEffect.cpp`
//! - `src/gpu/ganesh/effects/GrModulateAtlasCoverageEffect.cpp`
//! - `src/gpu/ganesh/effects/GrColorTableEffect.cpp`
//! - `src/gpu/ganesh/effects/GrBlendFragmentProcessor.cpp`
//! - `src/gpu/ganesh/effects/GrSkSLFP.cpp`

use std::fmt::Write;

use skia_rs_geometry::Matrix;
use skia_rs_gpu_shared::blend::{blend_func_name, BlendMode};
use skia_rs_sksl_core::string::to_string_f32;

/// Matches `GrFragmentProcessor::OptimizationFlags`.
pub const OPT_NONE: u32 = 0;
pub const OPT_COMPATIBLE_WITH_COVERAGE_AS_ALPHA: u32 = 0x1;
pub const OPT_PRESERVES_OPAQUE_INPUT: u32 = 0x2;
pub const OPT_CONSTANT_OUTPUT_FOR_CONSTANT_INPUT: u32 = 0x4;

// ============================================================================
// 1. GrMatrixEffect (`GrMatrixEffect.cpp`)
// ============================================================================

/// Exact port of `GrMatrixEffect::Make` collapse check.
/// Returns `true` if `outer_matrix` can be pre-concatenated onto an existing child `GrMatrixEffect`
/// with `child_matrix` (cannot add perspective if child didn't already have it).
#[inline]
pub fn matrix_effect_can_collapse(child_has_perspective: bool, outer_has_perspective: bool) -> bool {
    child_has_perspective || !outer_has_perspective
}

/// Computes `coord_adj.preConcat(mtx)` matching `GrMatrixEffect::Impl::onSetData`.
pub fn matrix_effect_compute_uniform(coord_adj_9: &[f32; 9], mtx_9: &[f32; 9]) -> [f32; 9] {
    let mut m = Matrix::identity();
    m.set9(coord_adj_9);
    let mut rhs = Matrix::identity();
    rhs.set9(mtx_9);
    m.pre_concat(&rhs);
    m.mat
}

// ============================================================================
// 2. GrModulateAtlasCoverageEffect (`GrModulateAtlasCoverageEffect.cpp`)
// ============================================================================

pub const ATLAS_FLAG_NONE: u32 = 0;
pub const ATLAS_FLAG_INVERT_COVERAGE: u32 = 1 << 0;
pub const ATLAS_FLAG_CHECK_BOUNDS: u32 = 1 << 1;

#[inline]
pub const fn modulate_atlas_key(flags: u32) -> u32 {
    flags & ATLAS_FLAG_CHECK_BOUNDS
}

#[inline]
pub const fn modulate_atlas_invert_uniform(flags: u32) -> [f32; 2] {
    if (flags & ATLAS_FLAG_INVERT_COVERAGE) != 0 {
        [-1.0, 1.0]
    } else {
        [1.0, 0.0]
    }
}

/// Exact port of `GrModulateAtlasCoverageEffect::Impl::emitCode`.
pub fn emit_modulate_atlas_code(
    flags: u32,
    input_color: &str,
    atlas_coverage: &str,
    bounds_name: Option<&str>,
    coverage_invert_name: &str,
) -> String {
    let mut code = String::with_capacity(256);
    code.push_str("half coverage = 0;");
    if (flags & ATLAS_FLAG_CHECK_BOUNDS) != 0 {
        let bn = bounds_name.unwrap_or("");
        let _ = write!(
            code,
            "if (all(greaterThan(sk_FragCoord.xy, {bn}.xy)) && all(lessThan(sk_FragCoord.xy, {bn}.zw))) "
        );
    }
    code.push('{');
    let _ = write!(code, "coverage = {atlas_coverage}.a;");
    code.push('}');
    let _ = write!(
        code,
        "coverage = coverage * {coverage_invert_name}.x + {coverage_invert_name}.y;"
    );
    let _ = write!(code, "return {input_color} * coverage;");
    code
}

// ============================================================================
// 3. ColorTableEffect (`GrColorTableEffect.cpp`)
// ============================================================================

/// Exact port of `ColorTableEffect::Impl::emitCode`.
pub fn emit_color_table_code(
    input_color: &str,
    a_sample: &str,
    r_sample: &str,
    g_sample: &str,
    b_sample: &str,
) -> String {
    format!(
        "half4 coord = 255 * unpremul({input_color}) + 0.5;\n\
         half4 color = half4({r_sample}.a, {g_sample}.a, {b_sample}.a, 1);\n\
         return color * {a_sample}.a;\n"
    )
}

// ============================================================================
// 4. GrBlendFragmentProcessor (`GrBlendFragmentProcessor.cpp`)
// ============================================================================

/// Exact port of `does_cpu_blend_impl_match_gpu`.
#[inline]
pub fn does_cpu_blend_impl_match_gpu(mode: BlendMode) -> bool {
    (mode as i32) <= (BlendMode::LAST_SEPARABLE_MODE as i32)
        && mode != BlendMode::SoftLight
        && mode != BlendMode::ColorBurn
}

/// Exact port of `GrBlendFragmentProcessor::Make` share-logic override.
#[inline]
pub fn blend_effective_share_logic(mode: BlendMode, share_blend_logic: bool) -> bool {
    if matches!(mode, BlendMode::Clear | BlendMode::Src | BlendMode::Dst) {
        false
    } else {
        share_blend_logic
    }
}

/// Exact port of `BlendFragmentProcessor::OptFlags`.
pub fn blend_opt_flags(
    has_src: bool,
    src_opt_flags: u32,
    src_const_out: bool,
    has_dst: bool,
    dst_opt_flags: u32,
    dst_const_out: bool,
    mode: BlendMode,
) -> u32 {
    let mut flags = match mode {
        BlendMode::Clear => OPT_NONE,
        BlendMode::Src => src_opt_flags & !OPT_CONSTANT_OUTPUT_FOR_CONSTANT_INPUT,
        BlendMode::Dst => dst_opt_flags & !OPT_CONSTANT_OUTPUT_FOR_CONSTANT_INPUT,
        BlendMode::SrcIn | BlendMode::DstIn | BlendMode::Modulate => {
            if has_src && has_dst {
                src_opt_flags & dst_opt_flags & OPT_PRESERVES_OPAQUE_INPUT
            } else if has_src {
                src_opt_flags & !OPT_CONSTANT_OUTPUT_FOR_CONSTANT_INPUT
            } else if has_dst {
                dst_opt_flags & !OPT_CONSTANT_OUTPUT_FOR_CONSTANT_INPUT
            } else {
                OPT_NONE
            }
        }
        BlendMode::SrcOut | BlendMode::DstOut | BlendMode::Xor => OPT_NONE,
        BlendMode::SrcATop => dst_opt_flags & OPT_PRESERVES_OPAQUE_INPUT,
        BlendMode::DstATop | BlendMode::Screen => src_opt_flags & OPT_PRESERVES_OPAQUE_INPUT,
        BlendMode::SrcOver
        | BlendMode::DstOver
        | BlendMode::Plus
        | BlendMode::Overlay
        | BlendMode::Darken
        | BlendMode::Lighten
        | BlendMode::ColorDodge
        | BlendMode::ColorBurn
        | BlendMode::HardLight
        | BlendMode::SoftLight
        | BlendMode::Difference
        | BlendMode::Exclusion
        | BlendMode::Multiply
        | BlendMode::Hue
        | BlendMode::Saturation
        | BlendMode::Color
        | BlendMode::Luminosity => (src_opt_flags | dst_opt_flags) & OPT_PRESERVES_OPAQUE_INPUT,
    };

    if does_cpu_blend_impl_match_gpu(mode)
        && (!has_src || src_const_out)
        && (!has_dst || dst_const_out)
    {
        flags |= OPT_CONSTANT_OUTPUT_FOR_CONSTANT_INPUT;
    }
    flags
}

/// Exact port of `BlendFragmentProcessor::Impl::emitCode` for the non-shared built-in branch.
pub fn emit_blend_builtin_code(mode: BlendMode, src_color: &str, dst_color: &str) -> String {
    format!("return {}({src_color}, {dst_color});", blend_func_name(mode))
}

// ============================================================================
// 5. GrSkSLFP (`GrSkSLFP.cpp`)
// ============================================================================

/// Exact port of `GrSkSLFP::DetermineOptimizationFlags`.
#[inline]
pub const fn sksl_fp_opt_flags(opt_flags: u32, supports_const_output: bool) -> u32 {
    if supports_const_output {
        opt_flags | OPT_CONSTANT_OUTPUT_FOR_CONSTANT_INPUT
    } else {
        opt_flags
    }
}

/// Exact port of `GrSkSLFP::Impl::FPCallbacks::declareUniform` specialized uniform formatting.
/// Formats `gpu_type_str(v0,v1,...)` using `skstd::to_string(float)` for float types and
/// `std::to_string(int)` for integer types.
pub fn sksl_fp_format_specialized_uniform(
    gpu_type_str: &str,
    is_float: bool,
    slots: usize,
    raw_bytes: &[u8],
) -> String {
    let mut value = String::with_capacity(gpu_type_str.len() + slots * 12 + 2);
    value.push_str(gpu_type_str);
    value.push('(');
    for i in 0..slots {
        let start = i * 4;
        if start + 4 <= raw_bytes.len() {
            let chunk = [
                raw_bytes[start],
                raw_bytes[start + 1],
                raw_bytes[start + 2],
                raw_bytes[start + 3],
            ];
            if is_float {
                let f = f32::from_ne_bytes(chunk);
                value.push_str(&to_string_f32(f));
            } else {
                let iv = i32::from_ne_bytes(chunk);
                let _ = write!(value, "{iv}");
            }
        }
        if i + 1 < slots {
            value.push(',');
        }
    }
    value.push(')');
    value
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matrix_collapse_rules() {
        assert!(matrix_effect_can_collapse(true, true));
        assert!(matrix_effect_can_collapse(true, false));
        assert!(matrix_effect_can_collapse(false, false));
        assert!(!matrix_effect_can_collapse(false, true));

        let adj = [0.5, 0.0, 0.0, 0.0, 0.5, 0.0, 0.0, 0.0, 1.0];
        let mtx = [2.0, 0.0, 4.0, 0.0, 2.0, 6.0, 0.0, 0.0, 1.0];
        let out = matrix_effect_compute_uniform(&adj, &mtx);
        assert!((out[0] - 1.0).abs() < 1e-6);
        assert!((out[2] - 2.0).abs() < 1e-6);
        assert!((out[5] - 3.0).abs() < 1e-6);
    }

    #[test]
    fn blend_flags_and_codegen() {
        assert!(!does_cpu_blend_impl_match_gpu(BlendMode::SoftLight));
        assert!(!does_cpu_blend_impl_match_gpu(BlendMode::ColorBurn));
        assert!(!does_cpu_blend_impl_match_gpu(BlendMode::Hue));
        assert!(does_cpu_blend_impl_match_gpu(BlendMode::SrcOver));

        assert!(!blend_effective_share_logic(BlendMode::Clear, true));
        assert!(blend_effective_share_logic(BlendMode::SrcOver, true));

        let flags = blend_opt_flags(
            true,
            OPT_PRESERVES_OPAQUE_INPUT,
            true,
            true,
            OPT_NONE,
            true,
            BlendMode::SrcOver,
        );
        assert_eq!(
            flags,
            OPT_PRESERVES_OPAQUE_INPUT | OPT_CONSTANT_OUTPUT_FOR_CONSTANT_INPUT
        );

        assert_eq!(
            emit_blend_builtin_code(BlendMode::SrcOver, "s", "d"),
            "return blend_src_over(s, d);"
        );
    }

    #[test]
    fn sksl_specialized_uniform_formatting() {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&1.0f32.to_ne_bytes());
        bytes.extend_from_slice(&2.5f32.to_ne_bytes());
        let s = sksl_fp_format_specialized_uniform("half2", true, 2, &bytes);
        assert_eq!(s, "half2(1.0,2.5)");

        let ib = 42i32.to_ne_bytes();
        let si = sksl_fp_format_specialized_uniform("int", false, 1, &ib);
        assert_eq!(si, "int(42)");
    }

    #[test]
    fn atlas_and_color_table_codegen() {
        assert_eq!(modulate_atlas_invert_uniform(ATLAS_FLAG_INVERT_COVERAGE), [-1.0, 1.0]);
        assert_eq!(modulate_atlas_invert_uniform(ATLAS_FLAG_NONE), [1.0, 0.0]);
        let code = emit_modulate_atlas_code(
            ATLAS_FLAG_CHECK_BOUNDS,
            "inC",
            "atlC",
            Some("uB"),
            "uInv",
        );
        assert!(code.contains("greaterThan(sk_FragCoord.xy, uB.xy)"));
        assert!(code.contains("return inC * coverage;"));

        let ct = emit_color_table_code("c", "sa", "sr", "sg", "sb");
        assert!(ct.contains("255 * unpremul(c) + 0.5"));
    }
}
