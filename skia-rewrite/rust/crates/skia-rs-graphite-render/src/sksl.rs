//! Exact SkSL shader snippet code generation for all 16 Graphite RenderSteps.

use std::fmt::Write as _;

use crate::types::{emit_sampler_layout, SamplerBindingRequirements};

/// Constants from `MeshRenderStep`.
pub const MESH_VS_MAIN_NAME: &str = "drawMeshVSMain";
pub const MESH_FS_MAIN_NAME: &str = "drawMeshFSMain";
pub const MESH_VARYING_MANGLE_SUFFIX: &str = "_SkMeshSpecificationUniform";
pub const MESH_FS_LOCAL_COORDS_NAME: &str = "meshLocalCoordsOverride";
pub const MESH_FS_LOCAL_COORDS_NAME_NUL: &[u8] = b"meshLocalCoordsOverride\0";

pub const NUM_TEXT_ATLAS_TEXTURES: u32 = 4;
pub const NUM_SDF_ATLAS_TEXTURES: u32 = 4;

// ============================================================================
// AnalyticBlurRenderStep
// ============================================================================

pub const ANALYTIC_BLUR_VERTEX_SKSL: &str =
    "float4 devPosition = localToDevice * float4(position, depth, 1.0);\n\
     stepLocalCoords = position;\n\
     scaledShapeCoords = (deviceToScaledShape * devPosition.xy1).xy;\n";

pub fn analytic_blur_textures_and_samplers_sksl(
    reqs: SamplerBindingRequirements,
    next_binding_index: &mut i32,
) -> String {
    let mut out = emit_sampler_layout(reqs, next_binding_index);
    out.push_str(" sampler2D s;");
    out
}

pub const ANALYTIC_BLUR_FRAGMENT_COVERAGE_SKSL: &str =
    "outputCoverage = blur_coverage_fn(scaledShapeCoords, shapeData, blurData, shapeType, s);";
pub const ANALYTIC_BLUR_FRAGMENT_COVERAGE_SKSL_NUL: &[u8] =
    b"outputCoverage = blur_coverage_fn(scaledShapeCoords, shapeData, blurData, shapeType, s);\0";

// ============================================================================
// AnalyticRRectBlurRenderStep
// ============================================================================

pub const ANALYTIC_RRECT_BLUR_VERTEX_SKSL: &str =
    "float4 devPosition = analytic_rrect_blur_vertex_fn(\
     gridAndBevel, cellID, rect, \
     bounds0, bounds1, bounds2, \
     cornerSafeBounds, canSaturateEdge, drawPad, rrectRadii, circleParams, depth, \
     localToDevice0, localToDevice1, localToDevice2, \
     scaledShapeCoords, vFlags, stepLocalCoords);\n";

pub fn analytic_rrect_blur_textures_and_samplers_sksl(
    reqs: SamplerBindingRequirements,
    next_binding_index: &mut i32,
) -> String {
    let mut out = emit_sampler_layout(reqs, next_binding_index);
    out.push_str(" sampler2D cdfLut;");
    out
}

pub const ANALYTIC_RRECT_BLUR_FRAGMENT_COVERAGE_SKSL: &str =
    "outputCoverage = analytic_rrect_blur_coverage_fn(\
     scaledShapeCoords, vFlags, rect, sqrtHalfOverSigma, rrectRadii, \
     blurRadius, doFastPath, circleParams, cdfLut);";
pub const ANALYTIC_RRECT_BLUR_FRAGMENT_COVERAGE_SKSL_NUL: &[u8] =
    b"outputCoverage = analytic_rrect_blur_coverage_fn(scaledShapeCoords, vFlags, rect, sqrtHalfOverSigma, rrectRadii, blurRadius, doFastPath, circleParams, cdfLut);\0";

// ============================================================================
// AnalyticRRectRenderStep
// ============================================================================

pub const ANALYTIC_RRECT_VERTEX_SKSL: &str =
    "float4 devPosition = analytic_rrect_vertex_fn(\
     cornerID, position, normal, normalScale, centerWeight, \
     xRadiiOrFlags, radiiOrQuadXs, ltrbOrQuadYs, center, depth, \
     float3x3(mat0, mat1, mat2), \
     jacobian, edgeDistances, xRadii, yRadii, strokeParams, perPixelControl, \
     stepLocalCoords);\n";

pub const ANALYTIC_RRECT_FRAGMENT_COVERAGE_SKSL: &str =
    "outputCoverage = analytic_rrect_coverage_fn(\
     sk_FragCoord, jacobian, edgeDistances, xRadii, yRadii, strokeParams, perPixelControl);";
pub const ANALYTIC_RRECT_FRAGMENT_COVERAGE_SKSL_NUL: &[u8] =
    b"outputCoverage = analytic_rrect_coverage_fn(sk_FragCoord, jacobian, edgeDistances, xRadii, yRadii, strokeParams, perPixelControl);\0";

// ============================================================================
// BitmapTextRenderStep
// ============================================================================

pub const BITMAP_TEXT_VERTEX_SKSL: &str =
    "texIndex = half(indexAndFlags.x);\
     maskFormat = half(indexAndFlags.y);\
     float2 unormTexCoords;\
     float4 devPosition = text_vertex_fn(float2(sk_VertexID >> 1, sk_VertexID & 1), \
     maskToDevice, localToDevice, atlasSizeInv, float2(size), float2(uvPos), xyPos, \
     strikeToSourceScale, depth, textureCoords, unormTexCoords, stepLocalCoords);";

pub fn bitmap_text_textures_and_samplers_sksl(
    reqs: SamplerBindingRequirements,
    next_binding_index: &mut i32,
) -> String {
    let mut result = String::new();
    for i in 0..NUM_TEXT_ATLAS_TEXTURES {
        result.push_str(&emit_sampler_layout(reqs, next_binding_index));
        let _ = writeln!(result, " sampler2D text_atlas_{i};");
    }
    result
}

pub const BITMAP_TEXT_FRAGMENT_COLOR_SKSL_FLAT: &str =
    "primitiveColor = sample_indexed_atlas(textureCoords, int(texIndex), \
     text_atlas_0, text_atlas_1, text_atlas_2, text_atlas_3);";

pub const BITMAP_TEXT_FRAGMENT_COLOR_SKSL_NONFLAT: &str =
    "primitiveColor = sample_indexed_atlas(textureCoords, int(texIndex + 0.5), \
     text_atlas_0, text_atlas_1, text_atlas_2, text_atlas_3);";

#[inline]
pub const fn bitmap_text_fragment_color_sksl(disable_flat_interp: bool) -> &'static str {
    if disable_flat_interp {
        BITMAP_TEXT_FRAGMENT_COLOR_SKSL_NONFLAT
    } else {
        BITMAP_TEXT_FRAGMENT_COLOR_SKSL_FLAT
    }
}

pub const BITMAP_TEXT_FRAGMENT_COVERAGE_SKSL_FLAT_NUL: &[u8] =
    b"outputCoverage = bitmap_text_coverage_fn(sample_indexed_atlas(textureCoords, int(texIndex), text_atlas_0, text_atlas_1, text_atlas_2, text_atlas_3), int(maskFormat));\0";

pub const BITMAP_TEXT_FRAGMENT_COVERAGE_SKSL_NONFLAT_NUL: &[u8] =
    b"outputCoverage = bitmap_text_coverage_fn(sample_indexed_atlas(textureCoords, int(texIndex + 0.5), text_atlas_0, text_atlas_1, text_atlas_2, text_atlas_3), int(maskFormat));\0";

#[inline]
pub const fn bitmap_text_fragment_coverage_sksl_nul(disable_flat_interp: bool) -> &'static [u8] {
    if disable_flat_interp {
        BITMAP_TEXT_FRAGMENT_COVERAGE_SKSL_NONFLAT_NUL
    } else {
        BITMAP_TEXT_FRAGMENT_COVERAGE_SKSL_FLAT_NUL
    }
}

// ============================================================================
// CircularArcRenderStep
// ============================================================================

pub const CIRCULAR_ARC_VERTEX_SKSL: &str =
    "float4 devPosition = circular_arc_vertex_fn(\
     position, \
     centerScales, radiiAndFlags, geoClipPlane, fragClipPlane0, fragClipPlane1, \
     inRoundCapPos, inRoundCapRadius, depth, float3x3(mat0, mat1, mat2), \
     circleEdge, clipPlane, isectPlane, unionPlane, \
     roundCapRadius, roundCapPos, \
     stepLocalCoords);\n";

pub const CIRCULAR_ARC_FRAGMENT_COVERAGE_SKSL: &str =
    "outputCoverage = circular_arc_coverage_fn(\
     circleEdge, clipPlane, isectPlane, unionPlane, roundCapRadius, roundCapPos);";
pub const CIRCULAR_ARC_FRAGMENT_COVERAGE_SKSL_NUL: &[u8] =
    b"outputCoverage = circular_arc_coverage_fn(circleEdge, clipPlane, isectPlane, unionPlane, roundCapRadius, roundCapPos);\0";

// ============================================================================
// CoverBoundsRenderStep
// ============================================================================

pub const COVER_BOUNDS_VERTEX_SKSL: &str =
    "float4 devPosition = cover_bounds_vertex_fn(\
     float2(sk_VertexID / 2, sk_VertexID % 2), \
     bounds, depth, float3x3(mat0, mat1, mat2), \
     stepLocalCoords);\n";

// ============================================================================
// CoverageMaskRenderStep
// ============================================================================

pub const COVERAGE_MASK_VERTEX_SKSL: &str =
    "float4 devPosition = coverage_mask_vertex_fn(\
     float2(sk_VertexID >> 1, sk_VertexID & 1), \
     maskToDeviceRemainder, drawBounds, maskBoundsIn, deviceOrigin, \
     depth, float3x3(mat0, mat1, mat2), \
     maskBounds, textureCoords, invert, stepLocalCoords);\n";

pub fn coverage_mask_textures_and_samplers_sksl(
    reqs: SamplerBindingRequirements,
    next_binding_index: &mut i32,
) -> String {
    let mut out = emit_sampler_layout(reqs, next_binding_index);
    out.push_str(" sampler2D pathAtlas;");
    out
}

pub const COVERAGE_MASK_FRAGMENT_COVERAGE_SKSL: &str =
    "half c = sample(pathAtlas, clamp(textureCoords, maskBounds.LT, maskBounds.RB)).r;\n\
     outputCoverage = half4(mix(c, 1 - c, invert));\n";
pub const COVERAGE_MASK_FRAGMENT_COVERAGE_SKSL_NUL: &[u8] =
    b"half c = sample(pathAtlas, clamp(textureCoords, maskBounds.LT, maskBounds.RB)).r;\noutputCoverage = half4(mix(c, 1 - c, invert));\n\0";

// ============================================================================
// MeshRenderStep
// ============================================================================

pub fn mesh_vertex_sksl(attr_names: &[&str], varying_names: &[&str]) -> String {
    let mut attrs = String::from("Attributes attributes;\n");
    for &name in attr_names {
        let _ = writeln!(attrs, "attributes.{name} = {name};");
    }

    let mut varying_assignments = String::new();
    for &name in varying_names {
        let _ = writeln!(
            varying_assignments,
            "{name}{MESH_VARYING_MANGLE_SUFFIX} = varyings.{name};"
        );
    }

    format!(
        "{attrs}\n\
         Varyings varyings = {MESH_VS_MAIN_NAME}(attributes);\n\
         float4 devPosition       = localToDevice * float4(varyings.position, depth, 1.0);\n\
         stepLocalCoords = varyings.position;\n\
         {varying_assignments}"
    )
}

pub fn mesh_fragment_color_sksl(
    varying_names: &[&str],
    has_colors: bool,
    needs_color_conversion: bool,
) -> String {
    let mut s = String::from("Varyings varyings;\n");
    for &name in varying_names {
        let _ = writeln!(
            s,
            "varyings.{name} = {name}{MESH_VARYING_MANGLE_SUFFIX};"
        );
    }

    let out_color_name = if needs_color_conversion {
        s.push_str("float4 primitiveColorFloat4;\n");
        "primitiveColorFloat4"
    } else {
        "primitiveColor"
    };

    let method_call = if has_colors {
        format!("{MESH_FS_MAIN_NAME}(varyings, {out_color_name})")
    } else {
        format!("{MESH_FS_MAIN_NAME}(varyings)")
    };

    let _ = writeln!(s, "float2 {MESH_FS_LOCAL_COORDS_NAME} = {method_call};");
    if needs_color_conversion {
        let _ = writeln!(s, "primitiveColor = half4({out_color_name});");
    }
    s
}

// ============================================================================
// MiddleOutFanRenderStep
// ============================================================================

pub const MIDDLE_OUT_FAN_VERTEX_SKSL: &str =
    "float4 devPosition = localToDevice * float4(position, 0.0, 1.0);\n\
     devPosition.z = depth;\n\
     stepLocalCoords = position;\n";

// ============================================================================
// PerEdgeAAQuadRenderStep
// ============================================================================

pub const PER_EDGE_AA_QUAD_VERTEX_SKSL: &str =
    "float4 devPosition = per_edge_aa_quad_vertex_fn(\
     cornerID, normal, \
     edgeFlags, quadXs, quadYs, depth, \
     float3x3(mat0, mat1, mat2), \
     edgeDistances, \
     stepLocalCoords);\n";

pub const PER_EDGE_AA_QUAD_FRAGMENT_COVERAGE_SKSL: &str =
    "outputCoverage = per_edge_aa_quad_coverage_fn(sk_FragCoord, edgeDistances);";
pub const PER_EDGE_AA_QUAD_FRAGMENT_COVERAGE_SKSL_NUL: &[u8] =
    b"outputCoverage = per_edge_aa_quad_coverage_fn(sk_FragCoord, edgeDistances);\0";

// ============================================================================
// SDFTextRenderStep & SDFTextLCDRenderStep
// ============================================================================

pub const SDF_TEXT_VERTEX_SKSL: &str =
    "texIndex = half(indexAndFlags.x);\
     float4 devPosition = text_vertex_fn(float2(sk_VertexID >> 1, sk_VertexID & 1), \
     maskToDevice, localToDevice, atlasSizeInv, float2(size), float2(uvPos), xyPos, \
     strikeToSourceScale, depth, textureCoords, unormTexCoords, stepLocalCoords);";

pub fn sdf_text_textures_and_samplers_sksl(
    reqs: SamplerBindingRequirements,
    next_binding_index: &mut i32,
) -> String {
    let mut result = String::new();
    for i in 0..NUM_SDF_ATLAS_TEXTURES {
        result.push_str(&emit_sampler_layout(reqs, next_binding_index));
        let _ = writeln!(result, " sampler2D sdf_atlas_{i};");
    }
    result
}

pub const SDF_TEXT_FRAGMENT_COVERAGE_SKSL: &str =
    "outputCoverage = sdf_text_coverage_fn(sample_indexed_atlas(textureCoords, \
     int(texIndex + 0.5), sdf_atlas_0, sdf_atlas_1, sdf_atlas_2, sdf_atlas_3).r, \
     gammaParams, unormTexCoords);";
pub const SDF_TEXT_FRAGMENT_COVERAGE_SKSL_NUL: &[u8] =
    b"outputCoverage = sdf_text_coverage_fn(sample_indexed_atlas(textureCoords, int(texIndex + 0.5), sdf_atlas_0, sdf_atlas_1, sdf_atlas_2, sdf_atlas_3).r, gammaParams, unormTexCoords);\0";

pub const SDF_TEXT_LCD_FRAGMENT_COVERAGE_SKSL: &str =
    "outputCoverage = sdf_text_lcd_coverage_fn(textureCoords, pixelGeometryDelta, \
     gammaParams, unormTexCoords, int(texIndex + 0.5), \
     sdf_atlas_0, sdf_atlas_1, sdf_atlas_2, sdf_atlas_3);";
pub const SDF_TEXT_LCD_FRAGMENT_COVERAGE_SKSL_NUL: &[u8] =
    b"outputCoverage = sdf_text_lcd_coverage_fn(textureCoords, pixelGeometryDelta, gammaParams, unormTexCoords, int(texIndex + 0.5), sdf_atlas_0, sdf_atlas_1, sdf_atlas_2, sdf_atlas_3);\0";

// ============================================================================
// TessellateCurvesRenderStep, TessellateStrokesRenderStep, TessellateWedgesRenderStep
// ============================================================================

pub fn tessellate_curves_vertex_sksl(infinity_support: bool) -> String {
    let curve_type = if infinity_support {
        "curve_type_using_inf_support(p23)"
    } else {
        "curveType"
    };
    format!(
        "float2x2 vectorXform = float2x2(localToDevice[0].xy, localToDevice[1].xy);\n\
         float2 localCoord = tessellate_filled_curve(\
         vectorXform, resolveLevel_and_idx.x, resolveLevel_and_idx.y, p01, p23, {curve_type});\n\
         float4 devPosition = localToDevice * float4(localCoord, 0.0, 1.0);\n\
         devPosition.z = depth;\n\
         stepLocalCoords = localCoord;\n"
    )
}

pub fn tessellate_strokes_vertex_sksl(infinity_support: bool) -> String {
    let curve_type = if infinity_support {
        "curve_type_using_inf_support(p23)"
    } else {
        "curveType"
    };
    format!(
        "float edgeID = float(sk_VertexID >> 1);\n\
         if ((sk_VertexID & 1) != 0) {{edgeID = -edgeID;}}\n\
         float2x2 affine = float2x2(affineMatrix.xy, affineMatrix.zw);\n\
         float4 devAndLocalCoords = tessellate_stroked_curve(\
         edgeID, 16383, affine, translate, maxScale, p01, p23, prevPoint,\
         stroke, {curve_type});\n\
         float4 devPosition = float4(devAndLocalCoords.xy, depth, 1.0);\n\
         stepLocalCoords = devAndLocalCoords.zw;\n"
    )
}

pub fn tessellate_wedges_vertex_sksl(infinity_support: bool) -> String {
    let curve_type = if infinity_support {
        "curve_type_using_inf_support(p23)"
    } else {
        "curveType"
    };
    format!(
        "float2 localCoord;\n\
         if (resolveLevel_and_idx.x < 0) {{\n\
         localCoord = fanPointAttrib;\n\
         }} else {{\n\
         float2x2 vectorXform = float2x2(localToDevice[0].xy, localToDevice[1].xy);\n\
         localCoord = tessellate_filled_curve(\
         vectorXform, resolveLevel_and_idx.x, resolveLevel_and_idx.y, p01, p23, {curve_type});\n\
         }}\n\
         float4 devPosition = localToDevice * float4(localCoord, 0.0, 1.0);\n\
         devPosition.z = depth;\n\
         stepLocalCoords = localCoord;\n"
    )
}

// ============================================================================
// VerticesRenderStep
// ============================================================================

#[inline]
pub const fn vertices_vertex_sksl(has_color: bool, has_tex_coords: bool) -> &'static str {
    match (has_color, has_tex_coords) {
        (true, true) => {
            "color = half4(vertColor.bgr * vertColor.a, vertColor.a);\n\
             float4 devPosition = localToDevice * float4(position, 0.0, 1.0);\n\
             devPosition.z = depth;\n\
             stepLocalCoords = texCoords;\n"
        }
        (false, true) => {
            "float4 devPosition = localToDevice * float4(position, 0.0, 1.0);\n\
             devPosition.z = depth;\n\
             stepLocalCoords = texCoords;\n"
        }
        (true, false) => {
            "color = half4(vertColor.bgr * vertColor.a, vertColor.a);\n\
             float4 devPosition = localToDevice * float4(position, 0.0, 1.0);\n\
             devPosition.z = depth;\n\
             stepLocalCoords = position;\n"
        }
        (false, false) => {
            "float4 devPosition = localToDevice * float4(position, 0.0, 1.0);\n\
             devPosition.z = depth;\n\
             stepLocalCoords = position;\n"
        }
    }
}

#[inline]
pub const fn vertices_fragment_color_sksl(has_color: bool) -> &'static str {
    if has_color {
        "primitiveColor = color;\n"
    } else {
        ""
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sampler_layout_emission() {
        let mut idx = 0;
        let combined = SamplerBindingRequirements {
            separate_texture_and_sampler_binding: false,
            texture_sampler_set_idx: 1,
        };
        assert_eq!(
            analytic_blur_textures_and_samplers_sksl(combined, &mut idx),
            "layout(set=1, binding=0) sampler2D s;"
        );
        assert_eq!(idx, 1);

        let mut wg_idx = 2;
        let separate = SamplerBindingRequirements {
            separate_texture_and_sampler_binding: true,
            texture_sampler_set_idx: 0,
        };
        assert_eq!(
            coverage_mask_textures_and_samplers_sksl(separate, &mut wg_idx),
            "layout(webgpu, set=0, sampler=2, texture=3) sampler2D pathAtlas;"
        );
        assert_eq!(wg_idx, 4);

        let mut text_idx = 0;
        let bt = bitmap_text_textures_and_samplers_sksl(combined, &mut text_idx);
        assert_eq!(text_idx, 4);
        assert!(bt.contains("text_atlas_0;"));
        assert!(bt.contains("text_atlas_3;"));
    }

    #[test]
    fn mesh_sksl_codegen() {
        let vs = mesh_vertex_sksl(&["pos", "uv"], &["v_uv"]);
        assert!(vs.contains("attributes.pos = pos;\n"));
        assert!(vs.contains("attributes.uv = uv;\n"));
        assert!(vs.contains("Varyings varyings = drawMeshVSMain(attributes);\n"));
        assert!(vs.contains("v_uv_SkMeshSpecificationUniform = varyings.v_uv;\n"));

        let fs_conv = mesh_fragment_color_sksl(&["v_uv"], true, true);
        assert!(fs_conv.contains("float4 primitiveColorFloat4;\n"));
        assert!(fs_conv.contains("float2 meshLocalCoordsOverride = drawMeshFSMain(varyings, primitiveColorFloat4);\n"));
        assert!(fs_conv.contains("primitiveColor = half4(primitiveColorFloat4);\n"));

        let fs_nocolor = mesh_fragment_color_sksl(&[], false, false);
        assert!(fs_nocolor.contains("float2 meshLocalCoordsOverride = drawMeshFSMain(varyings);\n"));
        assert!(!fs_nocolor.contains("primitiveColor"));
    }

    #[test]
    fn tess_and_vertices_sksl_variants() {
        assert!(tessellate_curves_vertex_sksl(true).contains("curve_type_using_inf_support(p23)"));
        assert!(tessellate_curves_vertex_sksl(false).contains(", curveType);"));
        assert!(tessellate_strokes_vertex_sksl(true).contains("16383"));
        assert!(tessellate_wedges_vertex_sksl(false).contains("fanPointAttrib"));

        assert_eq!(vertices_fragment_color_sksl(true), "primitiveColor = color;\n");
        assert_eq!(vertices_fragment_color_sksl(false), "");
        assert!(vertices_vertex_sksl(true, true).contains("stepLocalCoords = texCoords;"));
        assert!(vertices_vertex_sksl(false, false).contains("stepLocalCoords = position;"));
    }
}
