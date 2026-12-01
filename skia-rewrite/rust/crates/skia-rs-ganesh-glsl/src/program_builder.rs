//! Safe Rust port of `src/gpu/ganesh/glsl/GrGLSLProgramBuilder.cpp`.

use crate::types::{SurfaceOrigin, TextureType};

pub const VARS_PER_BLOCK: i32 = 8;

/// Exact port of `GrGLSLProgramBuilder::getMangleSuffix()`.
pub fn get_mangle_suffix(stage_index: i32, substage_indices: &[i32]) -> String {
    debug_assert!(stage_index >= 0);
    let mut suffix = format!("_S{stage_index}");
    for &c in substage_indices {
        suffix.push_str(&format!("_c{c}"));
    }
    suffix
}

/// Exact port of `GrGLSLProgramBuilder::nameVariable(char prefix, const char* name, bool mangle)`.
pub fn name_variable(
    prefix: u8,
    name: &str,
    mangle: bool,
    stage_index: i32,
    substage_indices: &[i32],
) -> String {
    let mut out = if prefix == 0 {
        name.to_string()
    } else {
        let mut s = String::with_capacity(1 + name.len());
        s.push(prefix as char);
        s.push_str(name);
        s
    };
    if mangle {
        let suffix = get_mangle_suffix(stage_index, substage_indices);
        // Names containing "__" are reserved; add "x" if needed to avoid consecutive underscores.
        if out.ends_with('_') {
            out.push('x');
        }
        out.push_str(&suffix);
    }
    out
}

/// Exact port of `GrGLSLProgramBuilder::invokeFP(...)`.
pub fn invoke_fp(
    func_name: &str,
    is_blend_function: bool,
    has_coords_param: bool,
    input_color: &str,
    dest_color: &str,
    coords: &str,
) -> String {
    if is_blend_function {
        if has_coords_param {
            format!("{func_name}({input_color}, {dest_color}, {coords})")
        } else {
            format!("{func_name}({input_color}, {dest_color})")
        }
    } else if has_coords_param {
        format!("{func_name}({input_color}, {coords})")
    } else {
        format!("{func_name}({input_color})")
    }
}

/// Exact port of the destination texture coordinate computation in
/// `GrGLSLProgramBuilder::emitAndInstallDstTexture()`.
pub fn emit_dst_texture_coord_code(
    tex_type: TextureType,
    origin: SurfaceOrigin,
    dst_texture_coords_name: &str,
    include_debug_comment: bool,
) -> String {
    let mut out = String::new();
    if include_debug_comment {
        out.push_str("// Read color from copy of the destination\n");
    }
    if tex_type == TextureType::K2D {
        out.push_str(&format!(
            "float2 _dstTexCoord = (sk_FragCoord.xy - {dst_texture_coords_name}.xy) * {dst_texture_coords_name}.zw;\n"
        ));
        if origin == SurfaceOrigin::BottomLeft {
            out.push_str("_dstTexCoord.y = 1.0 - _dstTexCoord.y;\n");
        }
    } else {
        debug_assert_eq!(tex_type, TextureType::KRectangle);
        out.push_str(&format!(
            "float2 _dstTexCoord = sk_FragCoord.xy - {dst_texture_coords_name}.xy;\n"
        ));
        if origin == SurfaceOrigin::BottomLeft {
            out.push_str(&format!(
                "_dstTexCoord.y = {dst_texture_coords_name}.z - _dstTexCoord.y;\n"
            ));
        }
    }
    out
}

/// Exact port of the perspective-divide varying coordinate setup in
/// `GrGLSLProgramBuilder::writeFPFunction()`.
pub fn emit_fp_float3_coord_divide(sample_coords_name: &str, varying_name: &str) -> String {
    format!("float2 {sample_coords_name} = {varying_name}.xy / {varying_name}.z;\n")
}

/// Exact port of `GrGLSLProgramBuilder::checkSamplerCounts()`.
#[inline]
pub const fn check_sampler_counts(num_fragment_samplers: i32, max_fragment_samplers: i32) -> bool {
    num_fragment_samplers <= max_fragment_samplers
}

/// Exact port of `emitAndInstallXferProc` color/coverage fallback to `"float4(1)"`.
#[inline]
pub fn resolve_xfer_input(input: &str) -> &str {
    if input.is_empty() {
        "float4(1)"
    } else {
        input
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn variable_mangling_avoids_double_underscore() {
        assert_eq!(get_mangle_suffix(0, &[]), "_S0");
        assert_eq!(get_mangle_suffix(2, &[0, 3]), "_S2_c0_c3");

        assert_eq!(name_variable(b'u', "Color", true, 0, &[]), "uColor_S0");
        assert_eq!(
            name_variable(0, "output_", true, 1, &[2]),
            "output_x_S1_c2"
        );
        assert_eq!(name_variable(b'v', "Pos", false, 3, &[]), "vPos");
        assert_eq!(name_variable(0, "raw", false, 3, &[]), "raw");
    }

    #[test]
    fn invoke_fp_variants() {
        assert_eq!(
            invoke_fp("fn_S0", false, false, "inC", "_dst", "_coords"),
            "fn_S0(inC)"
        );
        assert_eq!(
            invoke_fp("fn_S0", false, true, "inC", "_dst", "_coords"),
            "fn_S0(inC, _coords)"
        );
        assert_eq!(
            invoke_fp("fn_S0", true, false, "inC", "_dst", "_coords"),
            "fn_S0(inC, _dst)"
        );
        assert_eq!(
            invoke_fp("fn_S0", true, true, "inC", "_dst", "_coords"),
            "fn_S0(inC, _dst, _coords)"
        );
    }

    #[test]
    fn dst_texture_coord_variants() {
        let code_2d_bl = emit_dst_texture_coord_code(
            TextureType::K2D,
            SurfaceOrigin::BottomLeft,
            "uDstTex",
            false,
        );
        assert_eq!(
            code_2d_bl,
            "float2 _dstTexCoord = (sk_FragCoord.xy - uDstTex.xy) * uDstTex.zw;\n_dstTexCoord.y = 1.0 - _dstTexCoord.y;\n"
        );

        let code_rect_bl = emit_dst_texture_coord_code(
            TextureType::KRectangle,
            SurfaceOrigin::BottomLeft,
            "uDstTex",
            false,
        );
        assert_eq!(
            code_rect_bl,
            "float2 _dstTexCoord = sk_FragCoord.xy - uDstTex.xy;\n_dstTexCoord.y = uDstTex.z - _dstTexCoord.y;\n"
        );
    }

    #[test]
    fn sampler_counts_and_xfer_fallback() {
        assert!(check_sampler_counts(16, 16));
        assert!(!check_sampler_counts(17, 16));
        assert_eq!(resolve_xfer_input(""), "float4(1)");
        assert_eq!(resolve_xfer_input("output_S1"), "output_S1");
    }
}
