//! Safe Rust port of:
//! - `src/gpu/ganesh/GrFragmentProcessor.cpp`
//! - `src/gpu/ganesh/GrFragmentProcessors.cpp`
//! - `src/gpu/ganesh/GrProcessorUnitTest.cpp`

use skia_rs_geometry::Matrix;

use crate::types::{ClipEdgeType, SampleUsageKind};

/// Optimization & private flags matching `GrFragmentProcessor`.
pub mod fp_flags {
    pub const COMPATIBLE_WITH_COVERAGE_AS_ALPHA: u32 = 1 << 0;
    pub const PRESERVES_OPAQUE_INPUT: u32 = 1 << 1;
    pub const CONSTANT_OUTPUT_FOR_CONSTANT_INPUT: u32 = 1 << 2;
    pub const ALL_OPTIMIZATION_FLAGS: u32 =
        COMPATIBLE_WITH_COVERAGE_AS_ALPHA | PRESERVES_OPAQUE_INPUT | CONSTANT_OUTPUT_FOR_CONSTANT_INPUT;
    pub const FIRST_PRIVATE_FLAG: u32 = ALL_OPTIMIZATION_FLAGS + 1; // 8
    pub const USES_SAMPLE_COORDS_INDIRECTLY: u32 = FIRST_PRIVATE_FLAG;
    pub const USES_SAMPLE_COORDS_DIRECTLY: u32 = FIRST_PRIVATE_FLAG << 1;
    pub const IS_BLEND_FUNCTION: u32 = FIRST_PRIVATE_FLAG << 2;
    pub const WILL_READ_DST_COLOR: u32 = FIRST_PRIVATE_FLAG << 3;
}

/// Exact port of flag propagation in `GrFragmentProcessor::registerChild`.
#[inline]
pub fn propagate_register_child_flags(
    mut parent_flags: u32,
    child_will_read_dst_color: bool,
    child_uses_sample_coords: bool,
    sample_kind: SampleUsageKind,
) -> u32 {
    if child_will_read_dst_color {
        parent_flags |= fp_flags::WILL_READ_DST_COLOR;
    }
    if matches!(
        sample_kind,
        SampleUsageKind::PassThrough | SampleUsageKind::UniformMatrix
    ) && child_uses_sample_coords
    {
        parent_flags |= fp_flags::USES_SAMPLE_COORDS_INDIRECTLY;
    }
    parent_flags
}

/// Exact port of `GrFragmentProcessor::ProgramImpl::invokeChild`.
#[allow(clippy::too_many_arguments)]
pub fn format_invoke_child(
    child_func_name: &str,
    child_is_blend_fn: bool,
    child_has_coords_param: bool,
    input_color: &str,
    dest_color: Option<&str>,
    parent_is_blend_fn: bool,
    parent_dest_color: &str,
    sksl_coords: &str,
    args_sample_coord: &str,
) -> String {
    let mut out = format!("{child_func_name}({input_color}");
    if child_is_blend_fn {
        let dst = match dest_color {
            Some(d) => d,
            None => {
                if parent_is_blend_fn {
                    parent_dest_color
                } else {
                    "half4(1)"
                }
            }
        };
        out.push_str(", ");
        out.push_str(dst);
    }
    if child_has_coords_param {
        out.push_str(", ");
        if !sksl_coords.is_empty() {
            out.push_str(sksl_coords);
        } else {
            out.push_str(args_sample_coord);
        }
    }
    out.push(')');
    out
}

/// Exact port of `GrFragmentProcessor::ProgramImpl::invokeChildWithMatrix`.
#[allow(clippy::too_many_arguments)]
pub fn format_invoke_child_with_matrix(
    child_func_name: &str,
    child_is_blend_fn: bool,
    child_has_coords_param: bool,
    child_has_perspective: bool,
    nonsquare_matrix_support: bool,
    matrix_name: &str,
    input_color: &str,
    dest_color: Option<&str>,
    parent_is_blend_fn: bool,
    parent_dest_color: &str,
    args_sample_coord: &str,
) -> String {
    let mut out = format!("{child_func_name}({input_color}");
    if child_is_blend_fn {
        let dst = match dest_color {
            Some(d) => d,
            None => {
                if parent_is_blend_fn {
                    parent_dest_color
                } else {
                    "half4(1)"
                }
            }
        };
        out.push_str(", ");
        out.push_str(dst);
    }
    if child_has_coords_param {
        if child_has_perspective {
            out.push_str(&format!(", proj(({matrix_name}) * {args_sample_coord}.xy1)"));
        } else if nonsquare_matrix_support {
            out.push_str(&format!(
                ", float3x2({matrix_name}) * {args_sample_coord}.xy1"
            ));
        } else {
            out.push_str(&format!(
                ", (({matrix_name}) * {args_sample_coord}.xy1).xy"
            ));
        }
    }
    out.push(')');
    out
}

/// Decision for `GrFragmentProcessor::Compose` after `GrColorFragmentProcessorAnalysis`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ComposeDecision {
    ComposeBoth = 0,
    ReplaceFirstWithColor = 1,
    ReplaceAllWithColor = 2,
}

#[inline]
pub fn compose_decision(leading_fps_to_eliminate: i32) -> ComposeDecision {
    match leading_fps_to_eliminate {
        1 => ComposeDecision::ReplaceFirstWithColor,
        2 => ComposeDecision::ReplaceAllWithColor,
        _ => ComposeDecision::ComposeBoth,
    }
}

/// Exact port of `GrFragmentProcessor::ColorMatrix` 20-float split into `m44` (row-major 16) + `v4`.
#[inline]
pub fn split_color_matrix_20(matrix: &[f32; 20]) -> ([f32; 16], [f32; 4]) {
    let m44 = [
        matrix[0], matrix[1], matrix[2], matrix[3],
        matrix[5], matrix[6], matrix[7], matrix[8],
        matrix[10], matrix[11], matrix[12], matrix[13],
        matrix[15], matrix[16], matrix[17], matrix[18],
    ];
    let v4 = [matrix[4], matrix[9], matrix[14], matrix[19]];
    (m44, v4)
}

/// Exact port of `GrFragmentProcessor::Rect` uniform computation (`[l, t, r, b]`).
#[inline]
pub fn rect_fp_uniform(edge_type: ClipEdgeType, rect: [f32; 4]) -> [f32; 4] {
    if edge_type.is_aa() {
        [rect[0] - 0.5, rect[1] - 0.5, rect[2] + 0.5, rect[3] + 0.5]
    } else {
        rect
    }
}

/// Exact port of `GrFragmentProcessor::Circle` validation and uniform computation.
/// Returns `None` on failure (`radius < 0.5 && is_inverse_fill`).
#[inline]
pub fn circle_fp_uniform(
    edge_type: ClipEdgeType,
    center: [f32; 2],
    radius: f32,
) -> Option<[f32; 4]> {
    if radius < 0.5 && edge_type.is_inverse_fill() {
        return None;
    }
    let effective_radius = if edge_type.is_inverse_fill() {
        (radius - 0.5).max(0.001)
    } else {
        radius + 0.5
    };
    Some([center[0], center[1], effective_radius, 1.0 / effective_radius])
}

/// Exact port of `GrFragmentProcessor::Ellipse` validation and uniform computation.
/// Returns `Some((ellipse_v4, scale_v2))` or `None` if unsupported at medium precision.
pub fn ellipse_fp_uniforms(
    center: [f32; 2],
    radii: [f32; 2],
    float_is_32bits: bool,
) -> Option<([f32; 4], [f32; 2])> {
    let med_precision = !float_is_32bits;
    if med_precision && (radii[0] < 0.5 || radii[1] < 0.5) {
        return None;
    }
    if med_precision && (radii[0] > 255.0 * radii[1] || radii[1] > 255.0 * radii[0]) {
        return None;
    }
    if med_precision && (radii[0] > 16384.0 || radii[1] > 16384.0) {
        return None;
    }

    let (inv_rx_sqd, inv_ry_sqd, scale) = if med_precision {
        if radii[0] > radii[1] {
            (
                1.0f32,
                (radii[0] * radii[0]) / (radii[1] * radii[1]),
                [radii[0], 1.0 / radii[0]],
            )
        } else {
            (
                (radii[1] * radii[1]) / (radii[0] * radii[0]),
                1.0f32,
                [radii[1], 1.0 / radii[1]],
            )
        }
    } else {
        (
            1.0f32 / (radii[0] * radii[0]),
            1.0f32 / (radii[1] * radii[1]),
            [1.0f32, 1.0f32],
        )
    };

    Some(([center[0], center[1], inv_rx_sqd, inv_ry_sqd], scale))
}

// ============================================================================
// GrFragmentProcessors helpers
// ============================================================================

/// Exact port of `GrFragmentProcessors::IsSupported(const SkMaskFilter*)`.
/// `SkMaskFilterBase::Type::kShader == 4`? Let's accept boolean directly or match enum via bridge;
/// here we provide helper math for conical gradients, subset check, and test-factory selection.

/// Exact port of `needs_subset` in `GrFragmentProcessors.cpp`.
#[inline]
pub fn image_shader_needs_subset(img_w: i32, img_h: i32, subset: [f32; 4]) -> bool {
    subset != [0.0, 0.0, img_w as f32, img_h as f32]
}

/// Exact port of 2-point conical strip layout uniform (`r0_2`) in `GrFragmentProcessors.cpp`.
#[inline]
pub fn conical_strip_r0_squared(start_radius: f32, center_x1: f32) -> f32 {
    let r0 = start_radius / center_x1;
    r0 * r0
}

/// Exact port of 2-point conical radial layout uniforms & matrix in `GrFragmentProcessors.cpp`.
/// Returns `(r0, length_scale, matrix_9)`.
pub fn conical_radial_params(
    start_radius: f32,
    diff_radius: f32,
    start_center: [f32; 2],
) -> (f32, f32, [f32; 9]) {
    let r0 = start_radius / diff_radius;
    let length_scale = if diff_radius >= 0.0 { 1.0f32 } else { -1.0f32 };
    let mut m = Matrix::translate(-start_center[0], -start_center[1]);
    m.post_scale(1.0 / diff_radius, 1.0 / diff_radius);
    (r0, length_scale, m.mat)
}

/// Exact port of 2-point conical focal layout derived parameters in `GrFragmentProcessors.cpp`.
/// Returns `(is_radius_increasing, inv_r1)`.
#[inline]
pub fn conical_focal_derived(focal_x: f32, r1: f32) -> (bool, f32) {
    ((1.0 - focal_x) > 0.0, 1.0 / r1)
}

// ============================================================================
// GrProcessorUnitTest helpers
// ============================================================================

/// Exact expected factory counts in `GrProcessorUnitTest.cpp`.
pub const EXPECTED_FP_FACTORY_COUNT: usize = 10;
pub const EXPECTED_GP_FACTORY_COUNT: usize = 14;
pub const EXPECTED_XP_FACTORY_COUNT: usize = 4;

/// Exact port of `GrProcessorTestData::randomAlphaOnlyView()` index selection.
/// Given `is_alpha_only` flags and a random index in `0..num_alpha_only`, returns the view index.
pub fn select_alpha_only_view_index(is_alpha_only: &[bool], pick: usize) -> Option<usize> {
    let mut rem = pick;
    for (idx, &is_alpha) in is_alpha_only.iter().enumerate() {
        if is_alpha {
            if rem == 0 {
                return Some(idx);
            }
            rem -= 1;
        }
    }
    None
}

/// Formats a child line for `recursive_dump_tree_info` in `GrFragmentProcessor.cpp`.
pub fn format_dump_tree_child_prefix(indent_depth: usize, child_index: i32) -> String {
    let mut out = String::with_capacity(indent_depth + 16);
    out.push('\n');
    for _ in 0..indent_depth {
        out.push('\t');
    }
    out.push_str(&format!("(#{child_index}) -> "));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn register_child_flag_propagation() {
        let f = propagate_register_child_flags(0, true, true, SampleUsageKind::UniformMatrix);
        assert_ne!(f & fp_flags::WILL_READ_DST_COLOR, 0);
        assert_ne!(f & fp_flags::USES_SAMPLE_COORDS_INDIRECTLY, 0);

        let f2 = propagate_register_child_flags(0, false, true, SampleUsageKind::Explicit);
        assert_eq!(f2 & fp_flags::USES_SAMPLE_COORDS_INDIRECTLY, 0);
    }

    #[test]
    fn invoke_child_and_with_matrix() {
        assert_eq!(
            format_invoke_child(
                "child_S0",
                false,
                true,
                "_input",
                None,
                false,
                "_dst",
                "sk_FragCoord.xy",
                "_coords"
            ),
            "child_S0(_input, sk_FragCoord.xy)"
        );
        assert_eq!(
            format_invoke_child(
                "blend_S0",
                true,
                false,
                "_input",
                None,
                false,
                "_dst",
                "",
                "_coords"
            ),
            "blend_S0(_input, half4(1))"
        );
        assert_eq!(
            format_invoke_child_with_matrix(
                "child_S0",
                false,
                true,
                true,
                true,
                "uMat",
                "_input",
                None,
                false,
                "_dst",
                "_coords"
            ),
            "child_S0(_input, proj((uMat) * _coords.xy1))"
        );
        assert_eq!(
            format_invoke_child_with_matrix(
                "child_S0",
                false,
                true,
                false,
                true,
                "uMat",
                "_input",
                None,
                false,
                "_dst",
                "_coords"
            ),
            "child_S0(_input, float3x2(uMat) * _coords.xy1)"
        );
        assert_eq!(
            format_invoke_child_with_matrix(
                "child_S0",
                false,
                true,
                false,
                false,
                "uMat",
                "_input",
                None,
                false,
                "_dst",
                "_coords"
            ),
            "child_S0(_input, ((uMat) * _coords.xy1).xy)"
        );
    }

    #[test]
    fn rect_circle_ellipse_uniforms() {
        assert_eq!(
            rect_fp_uniform(ClipEdgeType::FillAA, [10.0, 20.0, 30.0, 40.0]),
            [9.5, 19.5, 30.5, 40.5]
        );
        assert_eq!(
            rect_fp_uniform(ClipEdgeType::FillBW, [10.0, 20.0, 30.0, 40.0]),
            [10.0, 20.0, 30.0, 40.0]
        );

        assert!(circle_fp_uniform(ClipEdgeType::InverseFillAA, [0.0, 0.0], 0.25).is_none());
        let c = circle_fp_uniform(ClipEdgeType::InverseFillAA, [1.0, 2.0], 0.5).unwrap();
        assert_eq!(c, [1.0, 2.0, 0.001, 1.0f32 / 0.001f32]);
        let c2 = circle_fp_uniform(ClipEdgeType::FillAA, [1.0, 2.0], 3.5).unwrap();
        assert_eq!(c2, [1.0, 2.0, 4.0, 0.25]);

        // Medium precision rejection checks
        assert!(ellipse_fp_uniforms([0.0, 0.0], [0.25, 10.0], false).is_none());
        assert!(ellipse_fp_uniforms([0.0, 0.0], [300.0, 1.0], false).is_none());
        assert!(ellipse_fp_uniforms([0.0, 0.0], [20000.0, 20000.0], false).is_none());

        // Full precision succeeds
        let (e, s) = ellipse_fp_uniforms([5.0, 6.0], [2.0, 4.0], true).unwrap();
        assert_eq!(e, [5.0, 6.0, 0.25, 0.0625]);
        assert_eq!(s, [1.0, 1.0]);

        // Medium precision scaling
        let (em, sm) = ellipse_fp_uniforms([5.0, 6.0], [4.0, 2.0], false).unwrap();
        assert_eq!(em, [5.0, 6.0, 1.0, 4.0]);
        assert_eq!(sm, [4.0, 0.25]);
    }

    #[test]
    fn conical_and_alpha_view_helpers() {
        assert!((conical_strip_r0_squared(3.0, 2.0) - 2.25).abs() < 1e-6);
        let (r0, ls, m) = conical_radial_params(2.0, -4.0, [10.0, 20.0]);
        assert!((r0 - (-0.5)).abs() < 1e-6);
        assert_eq!(ls, -1.0);
        assert!((m[0] - (-0.25)).abs() < 1e-6);
        assert!((m[2] - 2.5).abs() < 1e-6);

        assert_eq!(
            select_alpha_only_view_index(&[false, true, false, true], 0),
            Some(1)
        );
        assert_eq!(
            select_alpha_only_view_index(&[false, true, false, true], 1),
            Some(3)
        );
        assert_eq!(
            select_alpha_only_view_index(&[false, true, false, true], 2),
            None
        );
    }
}
