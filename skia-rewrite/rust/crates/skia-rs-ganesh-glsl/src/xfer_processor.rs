//! Safe Rust port of `src/gpu/ganesh/GrXferProcessor.cpp`.

use skia_rs_gpu_shared::swizzle::Swizzle;

use crate::processor_analysis::ProcessorAnalysisCoverage;

/// Exact mirror of `GrXPFactory::AnalysisProperties` bitflags.
pub mod xp_analysis_props {
    pub const NONE: u32 = 0x0;
    pub const READS_DST_IN_SHADER: u32 = 0x1;
    pub const COMPATIBLE_WITH_COVERAGE_AS_ALPHA: u32 = 0x2;
    pub const IGNORES_INPUT_COLOR: u32 = 0x4;
    pub const REQUIRES_DST_TEXTURE: u32 = 0x10;
    pub const REQUIRES_NON_OVERLAPPING_DRAWS: u32 = 0x20;
    pub const USES_NON_COHERENT_HW_BLENDING: u32 = 0x40;
    pub const UNAFFECTED_BY_DST_VALUE: u32 = 0x80;
}

/// Exact port of the post-processing in `GrXPFactory::GetAnalysisProperties`.
#[inline]
pub fn postprocess_xp_analysis_properties(
    mut result: u32,
    coverage: ProcessorAnalysisCoverage,
    dst_read_in_shader_support: bool,
) -> u32 {
    if coverage == ProcessorAnalysisCoverage::None {
        result |= xp_analysis_props::COMPATIBLE_WITH_COVERAGE_AS_ALPHA;
    }
    debug_assert_eq!(result & xp_analysis_props::REQUIRES_DST_TEXTURE, 0);
    if (result & xp_analysis_props::READS_DST_IN_SHADER) != 0 && !dst_read_in_shader_support {
        result |=
            xp_analysis_props::REQUIRES_DST_TEXTURE | xp_analysis_props::REQUIRES_NON_OVERLAPPING_DRAWS;
    }
    result
}

/// Exact port of `adjust_for_lcd_coverage` in `GrXferProcessor.cpp`.
pub fn emit_adjust_for_lcd_coverage(src_coverage: Option<&str>, is_lcd: bool) -> Option<String> {
    if let Some(cov) = src_coverage {
        if is_lcd {
            return Some(format!(
                "{cov}.a = max(max({cov}.r, {cov}.g), {cov}.b);"
            ));
        }
    }
    None
}

/// Exact port of the zero-coverage discard check in `GrXferProcessor::ProgramImpl::emitCode`.
pub fn emit_dst_read_zero_coverage_discard(
    has_dst_texture_sampler: bool,
    input_coverage: Option<&str>,
    does_write_stencil: bool,
) -> Option<String> {
    if has_dst_texture_sampler && !does_write_stencil {
        if let Some(cov) = input_coverage {
            return Some(format!(
                "if (all(lessThanEqual({cov}.rgb, half3(0)))) {{    discard;}}"
            ));
        }
    }
    None
}

/// Exact port of `GrXferProcessor::ProgramImpl::emitWriteSwizzle`.
pub fn emit_write_swizzle(
    swizzle: Swizzle,
    out_color: &str,
    out_color_secondary: Option<&str>,
) -> String {
    if swizzle == Swizzle::RGBA() {
        return String::new();
    }
    let s = swizzle.as_string_bytes();
    let swiz = core::str::from_utf8(&s[..4]).unwrap_or("rgba");
    let mut out = format!("{out_color} = {out_color}.{swiz};");
    if let Some(sec) = out_color_secondary {
        out.push_str(&format!("{sec} = {sec}.{swiz};"));
    }
    out
}

/// Exact port of `GrXferProcessor::ProgramImpl::DefaultCoverageModulation`.
pub fn emit_default_coverage_modulation(
    src_coverage: Option<&str>,
    dst_color: &str,
    out_color: &str,
    is_lcd: bool,
) -> String {
    let Some(cov) = src_coverage else {
        return String::new();
    };
    let mut out = String::new();
    if is_lcd {
        out.push_str(&format!(
            "half3 lerpRGB = mix({dst_color}.aaa, {out_color}.aaa, {cov}.rgb);"
        ));
    }
    out.push_str(&format!(
        "{out_color} = {cov} * {out_color} + (half4(1.0) - {cov}) * {dst_color};"
    ));
    if is_lcd {
        out.push_str(&format!(
            "{out_color}.a = max(max(lerpRGB.r, lerpRGB.b), lerpRGB.g);"
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xp_analysis_props_postprocess() {
        let p = postprocess_xp_analysis_properties(
            xp_analysis_props::READS_DST_IN_SHADER,
            ProcessorAnalysisCoverage::None,
            false,
        );
        assert_ne!(p & xp_analysis_props::COMPATIBLE_WITH_COVERAGE_AS_ALPHA, 0);
        assert_ne!(p & xp_analysis_props::REQUIRES_DST_TEXTURE, 0);
        assert_ne!(p & xp_analysis_props::REQUIRES_NON_OVERLAPPING_DRAWS, 0);

        let p2 = postprocess_xp_analysis_properties(
            xp_analysis_props::READS_DST_IN_SHADER,
            ProcessorAnalysisCoverage::SingleChannel,
            true,
        );
        assert_eq!(p2 & xp_analysis_props::COMPATIBLE_WITH_COVERAGE_AS_ALPHA, 0);
        assert_eq!(p2 & xp_analysis_props::REQUIRES_DST_TEXTURE, 0);
    }

    #[test]
    fn xfer_code_emission() {
        assert_eq!(
            emit_adjust_for_lcd_coverage(Some("cov"), true).as_deref(),
            Some("cov.a = max(max(cov.r, cov.g), cov.b);")
        );
        assert_eq!(emit_adjust_for_lcd_coverage(Some("cov"), false), None);

        assert_eq!(
            emit_dst_read_zero_coverage_discard(true, Some("cov"), false).as_deref(),
            Some("if (all(lessThanEqual(cov.rgb, half3(0)))) {    discard;}")
        );
        assert_eq!(
            emit_dst_read_zero_coverage_discard(true, Some("cov"), true),
            None
        );

        assert_eq!(emit_write_swizzle(Swizzle::RGBA(), "outC", None), "");
        assert_eq!(
            emit_write_swizzle(Swizzle::BGRA(), "outC", Some("outS")),
            "outC = outC.bgra;outS = outS.bgra;"
        );

        let mod_lcd = emit_default_coverage_modulation(Some("cov"), "dst", "out", true);
        assert_eq!(
            mod_lcd,
            "half3 lerpRGB = mix(dst.aaa, out.aaa, cov.rgb);out = cov * out + (half4(1.0) - cov) * dst;out.a = max(max(lerpRGB.r, lerpRGB.b), lerpRGB.g);"
        );
    }
}
