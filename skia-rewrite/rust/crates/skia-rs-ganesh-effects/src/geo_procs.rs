//! Safe Rust port of Ganesh Geometry Processors:
//! - `src/gpu/ganesh/effects/GrBezierEffect.cpp` (`GrConicEffect`, `GrQuadEffect`)
//! - `src/gpu/ganesh/effects/GrBitmapTextGeoProc.cpp`
//! - `src/gpu/ganesh/effects/GrDistanceFieldGeoProc.cpp` (`GrDistanceFieldA8TextGeoProc`,
//!   `GrDistanceFieldPathGeoProc`, `GrDistanceFieldLCDTextGeoProc`)
//! - `src/gpu/ganesh/effects/GrShadowGeoProc.cpp` (`GrRRectShadowGeoProc`)

use std::fmt::Write;

// ============================================================================
// Constants matching `GrDistanceFieldGeoProc.h` and `SkDistanceFieldGen.h`
// ============================================================================

pub const DF_SIMILARITY_FLAG: u32 = 0x001;
pub const DF_SCALE_ONLY_FLAG: u32 = 0x002;
pub const DF_PERSPECTIVE_FLAG: u32 = 0x004;
pub const DF_USE_LCD_FLAG: u32 = 0x008;
pub const DF_BGR_FLAG: u32 = 0x010;
pub const DF_PORTRAIT_FLAG: u32 = 0x020;
pub const DF_GAMMA_CORRECT_FLAG: u32 = 0x040;
pub const DF_ALIASED_FLAG: u32 = 0x080;
pub const DF_WIDE_COLOR_FLAG: u32 = 0x100;

pub const DF_UNIFORM_SCALE_MASK: u32 = DF_SIMILARITY_FLAG | DF_SCALE_ONLY_FLAG;
pub const DF_NON_LCD_MASK: u32 = DF_SIMILARITY_FLAG
    | DF_SCALE_ONLY_FLAG
    | DF_PERSPECTIVE_FLAG
    | DF_GAMMA_CORRECT_FLAG
    | DF_ALIASED_FLAG;
pub const DF_PATH_MASK: u32 = DF_NON_LCD_MASK | DF_WIDE_COLOR_FLAG;
pub const DF_LCD_MASK: u32 = DF_SIMILARITY_FLAG
    | DF_SCALE_ONLY_FLAG
    | DF_PERSPECTIVE_FLAG
    | DF_USE_LCD_FLAG
    | DF_BGR_FLAG
    | DF_PORTRAIT_FLAG
    | DF_GAMMA_CORRECT_FLAG;

pub const DF_MULTIPLIER: &str = "7.96875";
pub const DF_THRESHOLD: &str = "0.50196078431";
pub const DF_AA_FACTOR: &str = "0.65";

/// Matches `skgpu::MaskFormat`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum MaskFormat {
    A8 = 0,
    A565 = 1,
    ARGB = 2,
}

impl MaskFormat {
    #[inline]
    pub const fn from_i32(v: i32) -> Self {
        match v {
            0 => Self::A8,
            1 => Self::A565,
            _ => Self::ARGB,
        }
    }
}

// ============================================================================
// 1. GrBezierEffect (`GrConicEffect` & `GrQuadEffect`)
// ============================================================================

/// Exact port of `GrConicEffect::addToKey` base flags (before `AddMatrixKeys`).
#[inline]
pub const fn conic_effect_base_key(coverage_scale: u8, uses_local_coords: bool) -> u32 {
    let mut key = 0u32;
    if coverage_scale == 0xFF {
        key |= 0x8;
    }
    if uses_local_coords {
        key |= 0x10;
    }
    key
}

/// Exact port of `GrQuadEffect::addToKey` base flags (before `AddMatrixKeys`).
/// Notice C++ `GrQuadEffect::addToKey` uses `fCoverageScale != 0xff ? 0x8 : 0x0`,
/// whereas `GrConicEffect::addToKey` uses `fCoverageScale == 0xff ? 0x8 : 0x0`.
#[inline]
pub const fn quad_effect_base_key(coverage_scale: u8, uses_local_coords: bool) -> u32 {
    let mut key = 0u32;
    if coverage_scale != 0xFF {
        key |= 0x8;
    }
    if uses_local_coords {
        key |= 0x10;
    }
    key
}

/// Exact port of `GrNormalizeByteToFloat`.
#[inline]
pub fn normalize_byte_to_float(b: u8) -> f32 {
    (b as f32) * (1.0 / 255.0)
}

/// Exact port of `GrConicEffect::Impl::onEmitCode` fragment body (after variable declarations).
pub fn emit_conic_frag_code(
    v_fs_in: &str,
    output_coverage: &str,
    coverage_scale_uni: Option<&str>,
) -> String {
    let mut code = String::with_capacity(512);
    let _ = write!(code, "dklmdx = dFdx({v_fs_in}.xyz);");
    let _ = write!(code, "dklmdy = dFdy({v_fs_in}.xyz);");
    let _ = write!(
        code,
        "dfdx = 2.0 * {v_fs_in}.x * dklmdx.x - {v_fs_in}.y * dklmdx.z - {v_fs_in}.z * dklmdx.y;"
    );
    let _ = write!(
        code,
        "dfdy = 2.0 * {v_fs_in}.x * dklmdy.x - {v_fs_in}.y * dklmdy.z - {v_fs_in}.z * dklmdy.y;"
    );
    code.push_str("gF = float2(dfdx, dfdy);");
    code.push_str("gFM = sqrt(dot(gF, gF));");
    let _ = write!(
        code,
        "func = {v_fs_in}.x*{v_fs_in}.x - {v_fs_in}.y*{v_fs_in}.z;"
    );
    code.push_str("func = abs(func);");
    code.push_str("edgeAlpha = half(func / gFM);");
    code.push_str("edgeAlpha = max(1.0 - edgeAlpha, 0.0);");
    if let Some(cs) = coverage_scale_uni {
        let _ = write!(
            code,
            "half4 {output_coverage} = half4(half({cs}) * edgeAlpha);"
        );
    } else {
        let _ = write!(code, "half4 {output_coverage} = half4(edgeAlpha);");
    }
    code
}

/// Exact port of `GrQuadEffect::Impl::onEmitCode` fragment body.
pub fn emit_quad_frag_code(
    v_fs_in: &str,
    output_coverage: &str,
    coverage_scale_uni: Option<&str>,
) -> String {
    let mut code = String::with_capacity(512);
    code.push_str("half edgeAlpha;");
    let _ = write!(code, "half2 duvdx = half2(dFdx({v_fs_in}.xy));");
    let _ = write!(code, "half2 duvdy = half2(dFdy({v_fs_in}.xy));");
    let _ = write!(
        code,
        "half2 gF = half2(2.0 * {v_fs_in}.x * duvdx.x - duvdx.y,               2.0 * {v_fs_in}.x * duvdy.x - duvdy.y);"
    );
    let _ = write!(
        code,
        "edgeAlpha = half({v_fs_in}.x * {v_fs_in}.x - {v_fs_in}.y);"
    );
    code.push_str("edgeAlpha = sqrt(edgeAlpha * edgeAlpha / dot(gF, gF));");
    code.push_str("edgeAlpha = max(1.0 - edgeAlpha, 0.0);");
    if let Some(cs) = coverage_scale_uni {
        let _ = write!(code, "half4 {output_coverage} = half4({cs} * edgeAlpha);");
    } else {
        let _ = write!(code, "half4 {output_coverage} = half4(edgeAlpha);");
    }
    code
}

// ============================================================================
// 2. GrBitmapTextGeoProc (`GrBitmapTextGeoProc.cpp`)
// ============================================================================

#[inline]
pub const fn bitmap_text_has_vertex_color(format: MaskFormat) -> bool {
    matches!(format, MaskFormat::A8 | MaskFormat::A565)
}

#[inline]
pub fn atlas_dimensions_inv(width: i32, height: i32) -> [f32; 2] {
    [1.0 / (width as f32), 1.0 / (height as f32)]
}

/// Exact port of `GrBitmapTextGeoProc::Impl::onEmitCode` final color/coverage modulation.
pub fn emit_bitmap_text_output_code(
    format: MaskFormat,
    output_color: &str,
    output_coverage: &str,
) -> String {
    if format == MaskFormat::ARGB {
        format!(
            "{output_color} = {output_color} * texColor;\
             const half4 {output_coverage} = half4(1);"
        )
    } else {
        format!("half4 {output_coverage} = texColor;")
    }
}

// ============================================================================
// 3. GrDistanceFieldGeoProc (`GrDistanceFieldGeoProc.cpp`)
// ============================================================================

/// Exact port of `GrDistanceFieldA8TextGeoProc::addToKey` first 32-bit word.
#[inline]
pub const fn df_a8_text_key_word0(flags: u32, matrix_key: u32) -> u32 {
    flags | (matrix_key << 16)
}

/// Exact port of `GrDistanceFieldPathGeoProc::addToKey` first 32-bit word.
#[inline]
pub const fn df_path_key_word0(
    flags: u32,
    matrix_key: u32,
    matrix_key_bits: u32,
    has_perspective: bool,
) -> u32 {
    flags | (matrix_key << 16) | ((has_perspective as u32) << (16 + matrix_key_bits))
}

/// Exact port of `GrDistanceFieldLCDTextGeoProc::addToKey` first 32-bit word.
#[inline]
pub const fn df_lcd_text_key_word0(flags: u32, matrix_key: u32) -> u32 {
    matrix_key | (flags << 16)
}

/// Exact port of `GrDistanceFieldA8TextGeoProc::Impl::onEmitCode` SDF distance/coverage code
/// (after `append_multitexture_lookup`).
pub fn emit_df_a8_frag_code(
    flags: u32,
    avoid_dfdx: bool,
    st_fs_in: &str,
    distance_adjust_uni: Option<&str>,
    output_coverage: &str,
) -> String {
    let is_uniform_scale = (flags & DF_UNIFORM_SCALE_MASK) == DF_UNIFORM_SCALE_MASK;
    let is_similarity = (flags & DF_SIMILARITY_FLAG) != 0;
    let is_gamma_correct = (flags & DF_GAMMA_CORRECT_FLAG) != 0;
    let is_aliased = (flags & DF_ALIASED_FLAG) != 0;

    let mut code = String::with_capacity(512);
    let _ = write!(
        code,
        "half distance = {DF_MULTIPLIER}*(texColor.r - {DF_THRESHOLD});"
    );
    if let Some(da) = distance_adjust_uni {
        let _ = write!(code, "distance -= {da};");
    }
    code.push_str("half afwidth;");
    if is_uniform_scale {
        if avoid_dfdx {
            let _ = write!(
                code,
                "afwidth = abs({DF_AA_FACTOR}*half(dFdy({st_fs_in}.y)));"
            );
        } else {
            let _ = write!(
                code,
                "afwidth = abs({DF_AA_FACTOR}*half(dFdx({st_fs_in}.x)));"
            );
        }
    } else if is_similarity {
        if avoid_dfdx {
            let _ = write!(code, "half st_grad_len = length(half2(dFdy({st_fs_in})));");
        } else {
            let _ = write!(code, "half st_grad_len = length(half2(dFdx({st_fs_in})));");
        }
        let _ = write!(code, "afwidth = abs({DF_AA_FACTOR}*st_grad_len);");
    } else {
        code.push_str("half2 dist_grad = half2(dFdx(distance), dFdy(distance));");
        code.push_str(
            "half dg_len2 = dot(dist_grad, dist_grad);\
             if (dg_len2 < 0.0001) {\
                 dist_grad = half2(0.7071, 0.7071);\
             } else {\
                 dist_grad = dist_grad*half(inversesqrt(dg_len2));\
             }",
        );
        let _ = write!(
            code,
            "float2x2 jacobian = float2x2(dFdx({st_fs_in}), dFdy({st_fs_in}));"
        );
        code.push_str("half2 grad = half2(jacobian * dist_grad);");
        let _ = write!(code, "afwidth = {DF_AA_FACTOR}*length(grad);");
    }

    if is_aliased {
        code.push_str("half val = distance > 0 ? 1.0 : 0.0;");
    } else if is_gamma_correct {
        code.push_str("half val = saturate((distance + afwidth) / (2.0 * afwidth));");
    } else {
        code.push_str("half val = smoothstep(-afwidth, afwidth, distance);");
    }
    let _ = write!(code, "half4 {output_coverage} = half4(val);");
    code
}

/// Exact port of `GrDistanceFieldPathGeoProc::Impl::onEmitCode` SDF distance/coverage code
/// (after `append_multitexture_lookup`).
pub fn emit_df_path_frag_code(
    flags: u32,
    avoid_dfdx: bool,
    st_fs_in: &str,
    output_coverage: &str,
) -> String {
    let is_uniform_scale = (flags & DF_UNIFORM_SCALE_MASK) == DF_UNIFORM_SCALE_MASK;
    let is_similarity = (flags & DF_SIMILARITY_FLAG) != 0;
    let is_gamma_correct = (flags & DF_GAMMA_CORRECT_FLAG) != 0;

    let mut code = String::with_capacity(512);
    let _ = write!(
        code,
        "half distance = {DF_MULTIPLIER}*(texColor.r - {DF_THRESHOLD});"
    );
    code.push_str("half afwidth;");
    if is_uniform_scale {
        if avoid_dfdx {
            let _ = write!(
                code,
                "afwidth = abs({DF_AA_FACTOR}*half(dFdy({st_fs_in}.y)));"
            );
        } else {
            let _ = write!(
                code,
                "afwidth = abs({DF_AA_FACTOR}*half(dFdx({st_fs_in}.x)));"
            );
        }
    } else if is_similarity {
        if avoid_dfdx {
            let _ = write!(code, "half st_grad_len = half(length(dFdy({st_fs_in})));");
        } else {
            let _ = write!(code, "half st_grad_len = half(length(dFdx({st_fs_in})));");
        }
        let _ = write!(code, "afwidth = abs({DF_AA_FACTOR}*st_grad_len);");
    } else {
        code.push_str("half2 dist_grad = half2(dFdx(distance), dFdy(distance));");
        code.push_str(
            "half dg_len2 = dot(dist_grad, dist_grad);\
             if (dg_len2 < 0.0001) {\
                 dist_grad = half2(0.7071, 0.7071);\
             } else {\
                 dist_grad = dist_grad*half(inversesqrt(dg_len2));\
             }",
        );
        let _ = write!(
            code,
            "float2x2 jacobian = float2x2(dFdx({st_fs_in}), dFdy({st_fs_in}));"
        );
        code.push_str("half2 grad = half2(jacobian * dist_grad);");
        let _ = write!(code, "afwidth = {DF_AA_FACTOR}*length(grad);");
    }
    if is_gamma_correct {
        code.push_str("half val = saturate((distance + afwidth) / (2.0 * afwidth));");
    } else {
        code.push_str("half val = smoothstep(-afwidth, afwidth, distance);");
    }
    let _ = write!(code, "half4 {output_coverage} = half4(val);");
    code
}

/// Exact port of `GrDistanceFieldLCDTextGeoProc::Impl::onEmitCode` vertex delta expression.
pub fn emit_df_lcd_vert_delta(
    flags: u32,
    delta_vs_out: &str,
    atlas_dims_inv_name: &str,
) -> String {
    let portrait = (flags & DF_PORTRAIT_FLAG) != 0;
    let bgr = (flags & DF_BGR_FLAG) != 0;
    match (portrait, bgr) {
        (true, true) => format!("{delta_vs_out} = -{atlas_dims_inv_name}.y/3.0;"),
        (true, false) => format!("{delta_vs_out} = {atlas_dims_inv_name}.y/3.0;"),
        (false, true) => format!("{delta_vs_out} = -{atlas_dims_inv_name}.x/3.0;"),
        (false, false) => format!("{delta_vs_out} = {atlas_dims_inv_name}.x/3.0;"),
    }
}

/// Exact port of `GrDistanceFieldLCDTextGeoProc::Impl::onEmitCode` pre-lookup fragment code
/// (computes `uv` and `offset`).
pub fn emit_df_lcd_pre_lookup_code(
    flags: u32,
    avoid_dfdx: bool,
    uv_fs_in: &str,
    st_fs_in: &str,
    delta_fs_in: &str,
) -> String {
    let is_uniform_scale = (flags & DF_UNIFORM_SCALE_MASK) == DF_UNIFORM_SCALE_MASK;
    let is_similarity = (flags & DF_SIMILARITY_FLAG) != 0;
    let is_portrait = (flags & DF_PORTRAIT_FLAG) != 0;

    let mut code = String::with_capacity(512);
    let _ = write!(code, "float2 uv = {uv_fs_in};\n");
    if is_uniform_scale {
        if avoid_dfdx {
            let _ = write!(code, "float st_grad_len = abs(dFdy({st_fs_in}.y));");
        } else {
            let _ = write!(code, "float st_grad_len = abs(dFdx({st_fs_in}.x));");
        }
        if is_portrait {
            let _ = write!(code, "float2 offset = float2(0.0, st_grad_len*{delta_fs_in});");
        } else {
            let _ = write!(code, "float2 offset = float2(st_grad_len*{delta_fs_in}, 0.0);");
        }
    } else if is_similarity {
        if avoid_dfdx {
            let _ = write!(code, "float2 st_grad = dFdy({st_fs_in});");
            if is_portrait {
                let _ = write!(code, "float2 offset = {delta_fs_in}*st_grad;");
            } else {
                let _ = write!(
                    code,
                    "float2 offset = {delta_fs_in}*float2(st_grad.y,-st_grad.x);"
                );
            }
        } else {
            let _ = write!(code, "float2 st_grad = dFdx({st_fs_in});");
            if is_portrait {
                let _ = write!(
                    code,
                    "float2 offset = {delta_fs_in}*float2(-st_grad.y,st_grad.x);"
                );
            } else {
                let _ = write!(code, "float2 offset = {delta_fs_in}*st_grad;");
            }
        }
        code.push_str("float st_grad_len = length(st_grad);");
    } else {
        let _ = write!(code, "float2 st = {st_fs_in};\n");
        code.push_str("float2x2 jacobian = float2x2(dFdx(st), dFdy(st));");
        if is_portrait {
            let _ = write!(code, "float2 offset = jacobian * float2(0, {delta_fs_in});");
        } else {
            let _ = write!(code, "float2 offset = jacobian * float2({delta_fs_in}, 0);");
        }
    }
    code.push_str("half3 distance;");
    code
}

/// Exact port of `GrDistanceFieldLCDTextGeoProc::Impl::onEmitCode` post-lookup fragment code.
pub fn emit_df_lcd_post_lookup_code(
    flags: u32,
    distance_adjust_uni: &str,
    output_coverage: &str,
) -> String {
    let is_similarity = (flags & DF_SIMILARITY_FLAG) != 0;
    let is_gamma_correct = (flags & DF_GAMMA_CORRECT_FLAG) != 0;

    let mut code = String::with_capacity(512);
    let _ = write!(
        code,
        "distance = half3({DF_MULTIPLIER})*(distance - half3({DF_THRESHOLD}));"
    );
    let _ = write!(code, "distance -= {distance_adjust_uni};");
    code.push_str("half afwidth;");
    if is_similarity {
        let _ = write!(code, "afwidth = half({DF_AA_FACTOR}*st_grad_len);");
    } else {
        code.push_str("half2 dist_grad = half2(dFdx(distance.r), dFdy(distance.r));");
        code.push_str(
            "half dg_len2 = dot(dist_grad, dist_grad);\
             if (dg_len2 < 0.0001) {\
                 dist_grad = half2(0.7071, 0.7071);\
             } else {\
                 dist_grad = dist_grad*half(inversesqrt(dg_len2));\
             }\
             half2 grad = half2(jacobian * dist_grad);",
        );
        let _ = write!(code, "afwidth = {DF_AA_FACTOR}*length(grad);");
    }
    if is_gamma_correct {
        let _ = write!(
            code,
            "half4 {output_coverage} = half4(saturate((distance + half3(afwidth)) / half3(2.0 * afwidth)), 1.0);"
        );
    } else {
        let _ = write!(
            code,
            "half4 {output_coverage} = half4(smoothstep(half3(-afwidth), half3(afwidth), distance), 1.0);"
        );
    }
    code
}

// ============================================================================
// 4. GrShadowGeoProc (`GrShadowGeoProc.cpp`)
// ============================================================================

/// Exact port of `GrRRectShadowGeoProc::Impl::onEmitCode` fragment shader lookup body.
pub fn emit_rrect_shadow_frag_code(tex_lookup_expr: &str, output_coverage: &str) -> String {
    format!(
        "half d = length(shadowParams.xy);\
         float2 uv = float2(shadowParams.z * (1.0 - d), 0.5);\
         half factor = {tex_lookup_expr}.a;\
         half4 {output_coverage} = half4(factor);"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bezier_keys_and_codegen() {
        assert_eq!(conic_effect_base_key(0xFF, true), 0x18);
        assert_eq!(conic_effect_base_key(0x80, false), 0x0);
        assert_eq!(quad_effect_base_key(0xFF, true), 0x10);
        assert_eq!(quad_effect_base_key(0x80, true), 0x18);

        let c = emit_conic_frag_code("vConic", "outCov", Some("uCov"));
        assert!(c.contains("half4 outCov = half4(half(uCov) * edgeAlpha);"));
        let q = emit_quad_frag_code("vQuad", "outCov", None);
        assert!(q.contains("half4 outCov = half4(edgeAlpha);"));
    }

    #[test]
    fn distance_field_keys_and_codegen() {
        assert_eq!(df_a8_text_key_word0(0x3, 0x2), 0x0002_0003);
        assert_eq!(df_path_key_word0(0x1, 0x3, 2, true), 0x0007_0001);
        assert_eq!(df_lcd_text_key_word0(0x9, 0x2), 0x0009_0002);

        let a8 = emit_df_a8_frag_code(
            DF_UNIFORM_SCALE_MASK | DF_GAMMA_CORRECT_FLAG,
            true,
            "vST",
            Some("uDA"),
            "outCov",
        );
        assert!(a8.contains("dFdy(vST.y)"));
        assert!(a8.contains("distance -= uDA;"));
        assert!(a8.contains("saturate((distance + afwidth)"));

        let lcd_d = emit_df_lcd_vert_delta(DF_PORTRAIT_FLAG | DF_BGR_FLAG, "vDelta", "uInv");
        assert_eq!(lcd_d, "vDelta = -uInv.y/3.0;");
        let lcd_pre = emit_df_lcd_pre_lookup_code(DF_USE_LCD_FLAG, false, "vUV", "vST", "vDelta");
        assert!(lcd_pre.contains("jacobian * float2(vDelta, 0)"));
        let lcd_post = emit_df_lcd_post_lookup_code(DF_USE_LCD_FLAG, "uDA", "outCov");
        assert!(lcd_post.contains("smoothstep(half3(-afwidth)"));
    }

    #[test]
    fn bitmap_text_and_shadow_codegen() {
        assert!(bitmap_text_has_vertex_color(MaskFormat::A8));
        assert!(bitmap_text_has_vertex_color(MaskFormat::A565));
        assert!(!bitmap_text_has_vertex_color(MaskFormat::ARGB));
        assert_eq!(atlas_dimensions_inv(512, 256), [1.0 / 512.0, 1.0 / 256.0]);

        let sh = emit_rrect_shadow_frag_code("sample(lut, uv)", "outCov");
        assert!(sh.contains("half factor = sample(lut, uv).a;"));
    }
}
