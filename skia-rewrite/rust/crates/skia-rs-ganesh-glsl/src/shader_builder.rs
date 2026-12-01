//! Safe Rust port of:
//! - `src/gpu/ganesh/glsl/GrGLSLShaderBuilder.cpp`
//! - `src/gpu/ganesh/glsl/GrGLSLFragmentShaderBuilder.cpp`
//! - `src/gpu/ganesh/glsl/GrGLSLVertexGeoBuilder.cpp`

use skia_rs_color::color_space_xform_steps::TfType;
use skia_rs_gpu_shared::blend::{blend_func_name, BlendEquation, BlendMode};
use skia_rs_gpu_shared::swizzle::Swizzle;

use crate::types::SkSLType;

/// Exact mirror of `GrGLSLShaderBuilder::GLSLPrivateFeature`.
pub mod private_feature {
    pub const FRAG_COORD_CONVENTIONS: u32 = 0;
    pub const BLEND_EQUATION_ADVANCED: u32 = 1;
    pub const BLEND_FUNC_EXTENDED: u32 = 2;
    pub const FRAMEBUFFER_FETCH: u32 = 3;
    pub const NO_PERSPECTIVE_INTERPOLATION: u32 = 4;
    pub const SAMPLE_VARIABLES: u32 = 5;
}

pub const DECLARED_COLOR_OUTPUT_NAME: &str = "sk_FragColor";
pub const DECLARED_SECONDARY_COLOR_OUTPUT_NAME: &str = "fsSecondaryColorOut";
pub const DST_COLOR_NAME: &str = "_dstColor";

/// Checks and sets `feature_bit` in `mask`. Returns `Some("#extension <ext>: require\n")`
/// if the feature bit was newly added, or `None` if already present.
pub fn add_feature(mask: &mut u32, feature_bit: u32, extension_name: &str) -> Option<String> {
    if (feature_bit & *mask) != 0 {
        return None;
    }
    *mask |= feature_bit;
    Some(format!("#extension {extension_name}: require\n"))
}

/// Exact port of `GrGLSLShaderBuilder::compileAndAppendLayoutQualifiers()`.
pub fn compile_layout_qualifiers(in_params: &[&str], out_params: &[&str]) -> String {
    let mut out = String::new();
    let pairs: [(&[&str], &str); 2] = [(in_params, "in"), (out_params, "out")];
    for (params, iface) in pairs {
        if params.is_empty() {
            continue;
        }
        out.push_str("layout(");
        out.push_str(params[0]);
        for p in &params[1..] {
            out.push_str(", ");
            out.push_str(p);
        }
        out.push_str(") ");
        out.push_str(iface);
        out.push_str(";\n");
    }
    out
}

/// Formats a function declaration `"{retType} {mangledName}({arg0}, {arg1}, ...)"`.
pub fn format_function_decl(
    return_type: SkSLType,
    mangled_name: &str,
    arg_decls: &[&str],
) -> String {
    let mut out = format!("{} {}(", return_type.as_str(), mangled_name);
    for (i, decl) in arg_decls.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        out.push_str(decl);
    }
    out.push(')');
    out
}

/// Formats a full function definition `"{decl} {\n{body}}\n\n"`.
pub fn format_function_definition(decl: &str, body: &str) -> String {
    format!("{decl} {{\n{body}}}\n\n")
}

/// Formats a function prototype from return type + name + arg decls: `"{decl};\n"`.
pub fn format_function_prototype_from_parts(
    return_type: SkSLType,
    mangled_name: &str,
    arg_decls: &[&str],
) -> String {
    let mut decl = format_function_decl(return_type, mangled_name, arg_decls);
    decl.push_str(";\n");
    decl
}

/// Formats a raw function prototype `"{declaration}\n"`.
pub fn format_function_prototype_raw(declaration: &str) -> String {
    format!("{declaration}\n")
}

/// Appends `.swizzle` if `swizzle != Swizzle::RGBA()`.
pub fn append_texture_swizzle(out: &mut String, swizzle: Swizzle) {
    if swizzle != Swizzle::RGBA() {
        let s = swizzle.as_string_bytes();
        out.push('.');
        for &b in &s[..4] {
            out.push(b as char);
        }
    }
}

/// Exact port of `GrGLSLShaderBuilder::appendTextureLookup(SkString*, ...)`.
pub fn format_texture_lookup(sampler: &str, coord_name: &str, swizzle: Swizzle) -> String {
    let mut out = format!("sample({sampler}, {coord_name})");
    append_texture_swizzle(&mut out, swizzle);
    out
}

/// Exact port of `GrGLSLShaderBuilder::appendInputLoad(SamplerHandle)`.
pub fn format_input_load(input: &str, swizzle: Swizzle) -> String {
    let mut out = format!("subpassLoad({input})");
    append_texture_swizzle(&mut out, swizzle);
    out
}

/// Formats `GrGLSLShaderBuilder::appendTextureLookupAndBlend(...)` given the already-xformed
/// lookup expression.
pub fn format_texture_lookup_and_blend(
    dst: Option<&str>,
    mode: BlendMode,
    xformed_lookup_expr: &str,
) -> String {
    let dst_str = dst.unwrap_or("half4(1)");
    format!("{}({}, {})", blend_func_name(mode), xformed_lookup_expr, dst_str)
}

/// Emits the body of a transfer function helper (`src_tf` or `dst_tf`) matching
/// `GrGLSLShaderBuilder::appendColorGamutXform`.
pub fn emit_tf_func_body(coeffs_uniform: &str, tf_type: TfType) -> String {
    let mut body = String::new();
    body.push_str(&format!("float G = {coeffs_uniform}[0];"));
    body.push_str(&format!("float A = {coeffs_uniform}[1];"));
    body.push_str(&format!("float B = {coeffs_uniform}[2];"));
    body.push_str(&format!("float C = {coeffs_uniform}[3];"));
    body.push_str(&format!("float D = {coeffs_uniform}[4];"));
    body.push_str(&format!("float E = {coeffs_uniform}[5];"));
    body.push_str(&format!("float F = {coeffs_uniform}[6];"));
    body.push_str("float s = sign(x);");
    body.push_str("x = abs(x);");
    match tf_type {
        TfType::SRGBish => {
            body.push_str("x = (x < D) ? (C * x) + F : pow(A * x + B, G) + E;");
        }
        TfType::PQish => {
            body.push_str("x = pow(max(A + B * pow(x, C), 0) / (D + E * pow(x, C)), F);");
        }
        TfType::HLGish => {
            body.push_str("x = (x*A <= 1) ? pow(x*A, B) : exp((x-E)*C) + D; x *= (F+1);");
        }
        TfType::HLGinvish => {
            body.push_str("x /= (F+1); x = (x <= 1) ? A * pow(x, B) : C * log(x - D) + E;");
        }
        _ => {
            debug_assert!(false, "Unsupported TfType in emit_tf_func_body");
        }
    }
    body.push_str("return s * x;");
    body
}

/// Emits the body of an OOTF helper (`src_ootf` or `dst_ootf`).
pub fn emit_ootf_func_body(coeffs_uniform: &str) -> String {
    format!(
        "float Y = dot(color, {coeffs_uniform}.rgb);return color * sign(Y) * pow(abs(Y), {coeffs_uniform}.a);"
    )
}

/// Emits the body of the `gamut_xform` helper.
pub fn emit_gamut_xform_func_body(xform_uniform: &str) -> String {
    format!("color.rgb = ({xform_uniform} * color.rgb);return color;")
}

/// Input specification for `emit_color_gamut_xform`.
pub struct ColorGamutXformInput<'a> {
    pub apply_unpremul: bool,
    pub apply_src_tf: bool,
    pub src_tf_type: TfType,
    pub src_tf_uniform: &'a str,
    pub src_tf_mangled: &'a str,
    pub apply_dst_tf: bool,
    pub dst_tf_type: TfType,
    pub dst_tf_uniform: &'a str,
    pub dst_tf_mangled: &'a str,
    pub apply_src_ootf: bool,
    pub src_ootf_uniform: &'a str,
    pub src_ootf_mangled: &'a str,
    pub apply_dst_ootf: bool,
    pub dst_ootf_uniform: &'a str,
    pub dst_ootf_mangled: &'a str,
    pub apply_gamut_xform: bool,
    pub gamut_xform_uniform: &'a str,
    pub gamut_xform_mangled: &'a str,
    pub apply_premul: bool,
    pub wrapper_mangled: &'a str,
    pub src_color: &'a str,
}

/// A single helper function to emit for color gamut xform.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmittedHelperFunction {
    pub return_type: SkSLType,
    pub mangled_name: String,
    pub arg_name: &'static str,
    pub arg_type: SkSLType,
    pub body: String,
}

/// Full output of `emit_color_gamut_xform`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ColorGamutXformOutput {
    pub functions: Vec<EmittedHelperFunction>,
    pub call_expr: String,
}

/// Exact port of `GrGLSLShaderBuilder::appendColorGamutXform` (when helper is non-null and not noop).
pub fn emit_color_gamut_xform(spec: &ColorGamutXformInput<'_>) -> ColorGamutXformOutput {
    let mut functions = Vec::with_capacity(6);

    if spec.apply_src_tf {
        functions.push(EmittedHelperFunction {
            return_type: SkSLType::Float,
            mangled_name: spec.src_tf_mangled.to_string(),
            arg_name: "x",
            arg_type: SkSLType::Float,
            body: emit_tf_func_body(spec.src_tf_uniform, spec.src_tf_type),
        });
    }

    if spec.apply_dst_tf {
        functions.push(EmittedHelperFunction {
            return_type: SkSLType::Float,
            mangled_name: spec.dst_tf_mangled.to_string(),
            arg_name: "x",
            arg_type: SkSLType::Float,
            body: emit_tf_func_body(spec.dst_tf_uniform, spec.dst_tf_type),
        });
    }

    if spec.apply_src_ootf {
        functions.push(EmittedHelperFunction {
            return_type: SkSLType::Float3,
            mangled_name: spec.src_ootf_mangled.to_string(),
            arg_name: "color",
            arg_type: SkSLType::Float3,
            body: emit_ootf_func_body(spec.src_ootf_uniform),
        });
    }

    if spec.apply_dst_ootf {
        functions.push(EmittedHelperFunction {
            return_type: SkSLType::Float3,
            mangled_name: spec.dst_ootf_mangled.to_string(),
            arg_name: "color",
            arg_type: SkSLType::Float3,
            body: emit_ootf_func_body(spec.dst_ootf_uniform),
        });
    }

    if spec.apply_gamut_xform {
        functions.push(EmittedHelperFunction {
            return_type: SkSLType::Float4,
            mangled_name: spec.gamut_xform_mangled.to_string(),
            arg_name: "color",
            arg_type: SkSLType::Float4,
            body: emit_gamut_xform_func_body(spec.gamut_xform_uniform),
        });
    }

    let mut body = String::new();
    if spec.apply_unpremul {
        body.push_str("color = unpremul(color);");
    }
    if spec.apply_src_tf {
        body.push_str(&format!("color.r = {}(color.r);", spec.src_tf_mangled));
        body.push_str(&format!("color.g = {}(color.g);", spec.src_tf_mangled));
        body.push_str(&format!("color.b = {}(color.b);", spec.src_tf_mangled));
    }
    if spec.apply_src_ootf {
        body.push_str(&format!(
            "color.rgb = {}(color.rgb);",
            spec.src_ootf_mangled
        ));
    }
    if spec.apply_gamut_xform {
        body.push_str(&format!("color = {}(color);", spec.gamut_xform_mangled));
    }
    if spec.apply_dst_ootf {
        body.push_str(&format!(
            "color.rgb = {}(color.rgb);",
            spec.dst_ootf_mangled
        ));
    }
    if spec.apply_dst_tf {
        body.push_str(&format!("color.r = {}(color.r);", spec.dst_tf_mangled));
        body.push_str(&format!("color.g = {}(color.g);", spec.dst_tf_mangled));
        body.push_str(&format!("color.b = {}(color.b);", spec.dst_tf_mangled));
    }
    if spec.apply_premul {
        body.push_str("color.rgb *= color.a;");
    }
    body.push_str("return half4(color);");

    functions.push(EmittedHelperFunction {
        return_type: SkSLType::Half4,
        mangled_name: spec.wrapper_mangled.to_string(),
        arg_name: "color",
        arg_type: SkSLType::Float4,
        body,
    });

    let call_expr = format!("{}({})", spec.wrapper_mangled, spec.src_color);
    ColorGamutXformOutput {
        functions,
        call_expr,
    }
}

// ============================================================================
// GrGLSLFragmentShaderBuilder
// ============================================================================

/// Decision returned by `dst_color_plan`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DstColorPlan {
    pub add_fb_fetch_feature: bool,
    pub set_primary_color_is_in_out: bool,
    pub emit_code: Option<String>,
    pub returned_name: &'static str,
}

/// Exact port of `GrGLSLFragmentShaderBuilder::dstColor()`.
pub fn dst_color_plan(fb_fetch_support: bool, fb_fetch_needs_custom_output: bool) -> DstColorPlan {
    if fb_fetch_support {
        if fb_fetch_needs_custom_output {
            DstColorPlan {
                add_fb_fetch_feature: true,
                set_primary_color_is_in_out: true,
                emit_code: Some(format!(
                    "half4 {DST_COLOR_NAME} = {DECLARED_COLOR_OUTPUT_NAME};"
                )),
                returned_name: DST_COLOR_NAME,
            }
        } else {
            DstColorPlan {
                add_fb_fetch_feature: true,
                set_primary_color_is_in_out: false,
                emit_code: None,
                returned_name: "sk_LastFragColor",
            }
        }
    } else {
        DstColorPlan {
            add_fb_fetch_feature: false,
            set_primary_color_is_in_out: false,
            emit_code: None,
            returned_name: DST_COLOR_NAME,
        }
    }
}

/// Returns whether `enableAdvancedBlendEquationIfNeeded` should add the
/// `GL_KHR_blend_equation_advanced` extension and `blend_support_all_equations` out qualifier.
#[inline]
pub fn should_enable_advanced_blend_equation(
    equation: BlendEquation,
    must_enable_adv_blend_eqs: bool,
) -> bool {
    debug_assert!(equation.is_advanced());
    must_enable_adv_blend_eqs
}

/// Exact port of `GrGLSLFragmentShaderBuilder::getSecondaryColorOutputName()`.
#[inline]
pub const fn secondary_color_output_name(
    has_secondary_output: bool,
    must_declare_fs_output: bool,
) -> Option<&'static str> {
    if has_secondary_output {
        if must_declare_fs_output {
            Some(DECLARED_SECONDARY_COLOR_OUTPUT_NAME)
        } else {
            Some("sk_SecondaryFragColor")
        }
    } else {
        None
    }
}

// ============================================================================
// GrGLSLVertexGeoBuilder
// ============================================================================

/// Exact port of `GrGLSLVertexGeoBuilder::emitNormalizedSkPosition(...)`.
pub fn emit_normalized_sk_position(
    dev_pos: &str,
    dev_pos_type: SkSLType,
    snap_vertices_to_pixel_centers: bool,
) -> String {
    if snap_vertices_to_pixel_centers {
        let mut out = if dev_pos_type == SkSLType::Float3 {
            format!("{{float2 _posTmp = {dev_pos}.xy / {dev_pos}.z;")
        } else {
            debug_assert_eq!(dev_pos_type, SkSLType::Float2);
            format!("{{float2 _posTmp = {dev_pos};")
        };
        out.push_str("_posTmp = floor(_posTmp) + float2(0.5);sk_Position = _posTmp.xy01;}");
        out
    } else if dev_pos_type == SkSLType::Float3 {
        format!("sk_Position = {dev_pos}.xy0z;")
    } else {
        debug_assert_eq!(dev_pos_type, SkSLType::Float2);
        format!("sk_Position = {dev_pos}.xy01;")
    }
}

/// Exact port of `GrGLSLVertexBuilder::onFinalize()` point-size statement.
#[inline]
pub const fn vertex_finalize_point_size(has_point_size: bool) -> Option<&'static str> {
    if has_point_size {
        Some("sk_PointSize = 1.0;")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn feature_mask_deduplication() {
        let mut mask = 0u32;
        let bit = 1u32 << private_feature::FRAMEBUFFER_FETCH;
        assert_eq!(
            add_feature(&mut mask, bit, "GL_EXT_shader_framebuffer_fetch"),
            Some("#extension GL_EXT_shader_framebuffer_fetch: require\n".to_string())
        );
        assert_eq!(
            add_feature(&mut mask, bit, "GL_EXT_shader_framebuffer_fetch"),
            None
        );
    }

    #[test]
    fn layout_qualifiers_formatting() {
        assert_eq!(compile_layout_qualifiers(&[], &[]), "");
        assert_eq!(
            compile_layout_qualifiers(&["origin_upper_left"], &["blend_support_all_equations"]),
            "layout(origin_upper_left) in;\nlayout(blend_support_all_equations) out;\n"
        );
        assert_eq!(
            compile_layout_qualifiers(&["a", "b", "c"], &[]),
            "layout(a, b, c) in;\n"
        );
    }

    #[test]
    fn texture_lookup_and_input_load() {
        assert_eq!(
            format_texture_lookup("uTex_S0", "coords", Swizzle::RGBA()),
            "sample(uTex_S0, coords)"
        );
        assert_eq!(
            format_texture_lookup("uTex_S0", "coords", Swizzle::BGRA()),
            "sample(uTex_S0, coords).bgra"
        );
        assert_eq!(
            format_input_load("uInput_S0", Swizzle::RRRA()),
            "subpassLoad(uInput_S0).rrra"
        );
        assert_eq!(
            format_texture_lookup_and_blend(None, BlendMode::SrcOver, "sample(uTex, c)"),
            "blend_src_over(sample(uTex, c), half4(1))"
        );
    }

    #[test]
    fn color_gamut_xform_codegen() {
        let out = emit_color_gamut_xform(&ColorGamutXformInput {
            apply_unpremul: true,
            apply_src_tf: true,
            src_tf_type: TfType::SRGBish,
            src_tf_uniform: "uSrcTF",
            src_tf_mangled: "src_tf_S0",
            apply_dst_tf: false,
            dst_tf_type: TfType::Invalid,
            dst_tf_uniform: "",
            dst_tf_mangled: "",
            apply_src_ootf: false,
            src_ootf_uniform: "",
            src_ootf_mangled: "",
            apply_dst_ootf: false,
            dst_ootf_uniform: "",
            dst_ootf_mangled: "",
            apply_gamut_xform: true,
            gamut_xform_uniform: "uGamut",
            gamut_xform_mangled: "gamut_xform_S0",
            apply_premul: true,
            wrapper_mangled: "color_xform_S0",
            src_color: "sample(uTex, uv)",
        });
        assert_eq!(out.functions.len(), 3);
        assert_eq!(out.call_expr, "color_xform_S0(sample(uTex, uv))");
        assert!(out.functions[0].body.contains("pow(A * x + B, G) + E"));
        assert_eq!(
            out.functions[1].body,
            "color.rgb = (uGamut * color.rgb);return color;"
        );
        assert!(out.functions[2].body.starts_with("color = unpremul(color);"));
        assert!(out.functions[2]
            .body
            .ends_with("color.rgb *= color.a;return half4(color);"));
    }

    #[test]
    fn dst_color_and_secondary_output() {
        let p1 = dst_color_plan(false, false);
        assert!(!p1.add_fb_fetch_feature);
        assert_eq!(p1.returned_name, "_dstColor");

        let p2 = dst_color_plan(true, false);
        assert!(p2.add_fb_fetch_feature);
        assert!(!p2.set_primary_color_is_in_out);
        assert_eq!(p2.returned_name, "sk_LastFragColor");

        let p3 = dst_color_plan(true, true);
        assert!(p3.set_primary_color_is_in_out);
        assert_eq!(
            p3.emit_code.as_deref(),
            Some("half4 _dstColor = sk_FragColor;")
        );
        assert_eq!(p3.returned_name, "_dstColor");

        assert_eq!(secondary_color_output_name(false, true), None);
        assert_eq!(
            secondary_color_output_name(true, true),
            Some("fsSecondaryColorOut")
        );
        assert_eq!(
            secondary_color_output_name(true, false),
            Some("sk_SecondaryFragColor")
        );
    }

    #[test]
    fn normalized_sk_position_variants() {
        assert_eq!(
            emit_normalized_sk_position("pos", SkSLType::Float2, false),
            "sk_Position = pos.xy01;"
        );
        assert_eq!(
            emit_normalized_sk_position("pos", SkSLType::Float3, false),
            "sk_Position = pos.xy0z;"
        );
        assert_eq!(
            emit_normalized_sk_position("pos", SkSLType::Float2, true),
            "{float2 _posTmp = pos;_posTmp = floor(_posTmp) + float2(0.5);sk_Position = _posTmp.xy01;}"
        );
        assert_eq!(
            emit_normalized_sk_position("pos", SkSLType::Float3, true),
            "{float2 _posTmp = pos.xy / pos.z;_posTmp = floor(_posTmp) + float2(0.5);sk_Position = _posTmp.xy01;}"
        );
    }
}
