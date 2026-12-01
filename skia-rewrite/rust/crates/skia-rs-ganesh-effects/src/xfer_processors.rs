//! Safe Rust port of Ganesh Xfer Processors:
//! - `src/gpu/ganesh/effects/GrDisableColorXP.cpp`
//! - `src/gpu/ganesh/effects/GrCoverageSetOpXP.cpp`
//! - `src/gpu/ganesh/effects/GrCustomXfermode.cpp`
//! - `src/gpu/ganesh/effects/GrPorterDuffXferProcessor.cpp`

use skia_rs_gpu_shared::blend::{BlendCoeff, BlendEquation, BlendMode};
use skia_rs_gpu_shared::blend_formula::{
    get_blend_formula, get_lcd_blend_formula, BlendFormula, OutputType,
};

// ============================================================================
// Shared enum/flag constants matching Ganesh headers
// ============================================================================

/// Matches `GrXPFactory::AnalysisProperties`.
pub const ANALYSIS_NONE: u32 = 0x0;
pub const ANALYSIS_READS_DST_IN_SHADER: u32 = 0x1;
pub const ANALYSIS_COMPATIBLE_WITH_COVERAGE_AS_ALPHA: u32 = 0x2;
pub const ANALYSIS_IGNORES_INPUT_COLOR: u32 = 0x4;
pub const ANALYSIS_REQUIRES_DST_TEXTURE: u32 = 0x10;
pub const ANALYSIS_REQUIRES_NON_OVERLAPPING_DRAWS: u32 = 0x20;
pub const ANALYSIS_USES_NON_COHERENT_HW_BLENDING: u32 = 0x40;
pub const ANALYSIS_UNAFFECTED_BY_DST_VALUE: u32 = 0x80;

/// Matches `GrProcessorAnalysisCoverage`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum AnalysisCoverage {
    None = 0,
    SingleChannel = 1,
    LCD = 2,
}

impl AnalysisCoverage {
    #[inline]
    pub const fn from_i32(v: i32) -> Self {
        match v {
            0 => Self::None,
            1 => Self::SingleChannel,
            _ => Self::LCD,
        }
    }
}

/// Matches `GrClampType`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ClampType {
    Auto = 0,
    Manual = 1,
    None = 2,
}

impl ClampType {
    #[inline]
    pub const fn from_i32(v: i32) -> Self {
        match v {
            0 => Self::Auto,
            1 => Self::Manual,
            _ => Self::None,
        }
    }
}

/// Matches `GrCaps::BlendEquationSupport`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum BlendEquationSupport {
    Basic = 0,
    Advanced = 1,
    AdvancedCoherent = 2,
}

impl BlendEquationSupport {
    #[inline]
    pub const fn from_i32(v: i32) -> Self {
        match v {
            1 => Self::Advanced,
            2 => Self::AdvancedCoherent,
            _ => Self::Basic,
        }
    }
}

/// Matches `GrXferBarrierType`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum XferBarrierType {
    None = 0,
    Texture = 1,
    Blend = 2,
}

/// Matches `SkRegion::Op`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum RegionOp {
    Difference = 0,
    Intersect = 1,
    Union = 2,
    Xor = 3,
    ReverseDifference = 4,
    Replace = 5,
}

impl RegionOp {
    #[inline]
    pub const fn from_i32(v: i32) -> Self {
        match v {
            0 => Self::Difference,
            1 => Self::Intersect,
            2 => Self::Union,
            3 => Self::Xor,
            4 => Self::ReverseDifference,
            _ => Self::Replace,
        }
    }
}

// ============================================================================
// 1. GrDisableColorXP (`GrDisableColorXP.cpp`)
// ============================================================================

/// Exact port of `DisableColorXP::Impl::emitOutputsForBlendState`.
pub fn emit_disable_color_code(must_write_to_frag_color: bool, output_primary: &str) -> String {
    if must_write_to_frag_color {
        format!("{output_primary} = half4(0);")
    } else {
        String::new()
    }
}

// ============================================================================
// 2. GrCoverageSetOpXP (`GrCoverageSetOpXP.cpp`)
// ============================================================================

/// Exact port of `CoverageSetOpXP::onGetBlendInfo` (returns `(src_blend, dst_blend)`).
pub const fn coverage_set_op_blend_coeffs(op: RegionOp) -> (BlendCoeff, BlendCoeff) {
    match op {
        RegionOp::Replace => (BlendCoeff::One, BlendCoeff::Zero),
        RegionOp::Intersect => (BlendCoeff::DC, BlendCoeff::Zero),
        RegionOp::Union => (BlendCoeff::One, BlendCoeff::ISC),
        RegionOp::Xor => (BlendCoeff::IDC, BlendCoeff::ISC),
        RegionOp::Difference => (BlendCoeff::Zero, BlendCoeff::ISC),
        RegionOp::ReverseDifference => (BlendCoeff::IDC, BlendCoeff::Zero),
    }
}

/// Exact port of `CoverageSetOpXP::Impl::emitOutputsForBlendState`.
pub fn emit_coverage_set_op_code(
    invert_coverage: bool,
    output_primary: &str,
    input_coverage: &str,
) -> String {
    if invert_coverage {
        format!("{output_primary} = 1.0 - {input_coverage};")
    } else {
        format!("{output_primary} = {input_coverage};")
    }
}

// ============================================================================
// 3. GrCustomXfermode (`GrCustomXfermode.cpp`)
// ============================================================================

/// Exact port of `GrCustomXfermode::IsSupportedMode`.
#[inline]
pub const fn custom_xfermode_is_supported(mode: i32) -> bool {
    mode > (BlendMode::LAST_COEFF_MODE as i32) && mode <= (BlendMode::LAST_MODE as i32)
}

/// Exact port of `hw_blend_equation` in `GrCustomXfermode.cpp`.
#[inline]
pub const fn custom_xfermode_hw_blend_equation(mode: i32) -> BlendEquation {
    const EQ_OFFSET: i32 = (BlendEquation::Overlay as i32) - (BlendMode::Overlay as i32);
    if custom_xfermode_is_supported(mode) {
        match BlendEquation::from_u8((mode + EQ_OFFSET) as u8) {
            Some(eq) => eq,
            None => BlendEquation::Illegal,
        }
    } else {
        BlendEquation::Illegal
    }
}

/// Exact port of `can_use_hw_blend_equation` in `GrCustomXfermode.cpp`.
#[inline]
pub const fn custom_xfermode_can_use_hw(
    advanced_blend_support: bool,
    coverage: AnalysisCoverage,
    equation_disabled: bool,
) -> bool {
    advanced_blend_support && !matches!(coverage, AnalysisCoverage::LCD) && !equation_disabled
}

/// Exact port of `CustomXP::xferBarrierType`.
#[inline]
pub const fn custom_xfermode_barrier_type(
    has_hw_blend_eq: bool,
    advanced_coherent_support: bool,
) -> XferBarrierType {
    if has_hw_blend_eq && !advanced_coherent_support {
        XferBarrierType::Blend
    } else {
        XferBarrierType::None
    }
}

/// Exact port of `CustomXPFactory::analysisProperties`.
#[inline]
pub const fn custom_xfermode_analysis_properties(
    blend_eq_support: BlendEquationSupport,
    coverage: AnalysisCoverage,
    equation_disabled: bool,
) -> u32 {
    let advanced_support = !matches!(blend_eq_support, BlendEquationSupport::Basic);
    if custom_xfermode_can_use_hw(advanced_support, coverage, equation_disabled) {
        if matches!(blend_eq_support, BlendEquationSupport::AdvancedCoherent) {
            ANALYSIS_COMPATIBLE_WITH_COVERAGE_AS_ALPHA
        } else {
            ANALYSIS_COMPATIBLE_WITH_COVERAGE_AS_ALPHA
                | ANALYSIS_REQUIRES_NON_OVERLAPPING_DRAWS
                | ANALYSIS_USES_NON_COHERENT_HW_BLENDING
        }
    } else {
        ANALYSIS_COMPATIBLE_WITH_COVERAGE_AS_ALPHA | ANALYSIS_READS_DST_IN_SHADER
    }
}

/// Exact port of `CustomXP::Impl::emitOutputsForBlendState`.
pub fn emit_custom_xp_hw_code(
    output_primary: &str,
    input_coverage: &str,
    input_color: &str,
) -> String {
    format!("{output_primary} = {input_coverage} * {input_color};")
}

// ============================================================================
// 4. GrPorterDuffXferProcessor (`GrPorterDuffXferProcessor.cpp`)
// ============================================================================

/// Exact port of `PorterDuffXferProcessor::onAddToKey`.
#[inline]
pub const fn porter_duff_key(primary_output: OutputType, secondary_output: OutputType) -> u32 {
    (primary_output as u32) | ((secondary_output as u32) << 3)
}

/// Exact port of `append_color_output` in `GrPorterDuffXferProcessor.cpp`.
pub fn emit_porter_duff_output_code(
    output_type: OutputType,
    output: &str,
    in_color: &str,
    in_coverage: &str,
) -> String {
    match output_type {
        OutputType::None => format!("{output} = half4(0.0);"),
        OutputType::Coverage => format!("{output} = {in_coverage};"),
        OutputType::Modulate => format!("{output} = {in_color} * {in_coverage};"),
        OutputType::SAModulate => format!("{output} = {in_color}.a * {in_coverage};"),
        OutputType::ISAModulate => format!("{output} = (1.0 - {in_color}.a) * {in_coverage};"),
        OutputType::ISCModulate => {
            format!("{output} = (half4(1.0) - {in_color}) * {in_coverage};")
        }
    }
}

/// Exact port of `PDLCDXferProcessor::Impl::emitOutputsForBlendState`.
pub fn emit_pdlcd_code(output_primary: &str, alpha_uni: &str, input_coverage: &str) -> String {
    format!("{output_primary} = {alpha_uni} * {input_coverage};")
}

/// Exact port of `PDLCDXferProcessor::Make` unpremul color constant computation.
/// Input `pm` is `[r, g, b, a]` premultiplied. Returns `(blend_constant_pm [r,g,b,1], alpha)`.
pub fn pdlcd_compute_params(pm: [f32; 4]) -> ([f32; 4], f32) {
    let a = pm[3];
    if a == 0.0 {
        ([0.0, 0.0, 0.0, 1.0], 0.0)
    } else {
        let inv_a = 1.0 / a;
        ([pm[0] * inv_a, pm[1] * inv_a, pm[2] * inv_a, 1.0], a)
    }
}

/// Result of selecting which XP implementation to instantiate in `GrPorterDuffXPFactory`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PorterDuffXPChoice {
    SimpleSrcOverNull = 0, // MakeSrcOverXferProcessor returning nullptr
    PDLCD = 1,
    ShaderPD = 2,
    PorterDuff = 3,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct PorterDuffXPDecision {
    pub choice: PorterDuffXPChoice,
    pub formula: BlendFormula,
}

/// Exact port of `GrPorterDuffXPFactory::makeXferProcessor`.
#[allow(clippy::too_many_arguments)]
pub fn porter_duff_select_xp(
    mode: BlendMode,
    color_is_opaque: bool,
    color_is_constant: bool,
    coverage: AnalysisCoverage,
    dual_source_blending: bool,
    dst_read_in_shader: bool,
    should_collapse_src_over_to_src: bool,
    clamp_type: ClampType,
) -> PorterDuffXPDecision {
    let is_lcd = coverage == AnalysisCoverage::LCD;
    let default_formula = get_blend_formula(false, false, BlendMode::SrcOver);

    if is_lcd
        && mode == BlendMode::SrcOver
        && color_is_constant
        && !dual_source_blending
        && !dst_read_in_shader
    {
        return PorterDuffXPDecision {
            choice: PorterDuffXPChoice::PDLCD,
            formula: default_formula,
        };
    }

    let formula = if is_lcd {
        get_lcd_blend_formula(mode)
    } else if mode == BlendMode::SrcOver
        && color_is_opaque
        && coverage == AnalysisCoverage::None
        && should_collapse_src_over_to_src
    {
        get_blend_formula(true, false, BlendMode::Src)
    } else {
        get_blend_formula(color_is_opaque, coverage != AnalysisCoverage::None, mode)
    };

    if (formula.has_secondary_output() && !dual_source_blending)
        || (is_lcd && mode != BlendMode::SrcOver)
        || (clamp_type != ClampType::Auto && mode == BlendMode::Plus)
    {
        PorterDuffXPDecision {
            choice: PorterDuffXPChoice::ShaderPD,
            formula,
        }
    } else {
        PorterDuffXPDecision {
            choice: PorterDuffXPChoice::PorterDuff,
            formula,
        }
    }
}

/// Exact port of `GrPorterDuffXPFactory::MakeSrcOverXferProcessor`.
pub fn porter_duff_select_src_over_xp(
    color_is_opaque: bool,
    color_is_constant: bool,
    coverage: AnalysisCoverage,
    dual_source_blending: bool,
    dst_read_in_shader: bool,
    should_collapse_src_over_to_src: bool,
) -> PorterDuffXPDecision {
    let default_formula = get_blend_formula(false, false, BlendMode::SrcOver);
    if coverage != AnalysisCoverage::LCD {
        if color_is_opaque && coverage == AnalysisCoverage::None && should_collapse_src_over_to_src
        {
            return PorterDuffXPDecision {
                choice: PorterDuffXPChoice::PorterDuff,
                formula: get_blend_formula(true, false, BlendMode::Src),
            };
        }
        return PorterDuffXPDecision {
            choice: PorterDuffXPChoice::SimpleSrcOverNull,
            formula: default_formula,
        };
    }

    if color_is_constant && !dual_source_blending && !dst_read_in_shader {
        return PorterDuffXPDecision {
            choice: PorterDuffXPChoice::PDLCD,
            formula: default_formula,
        };
    }

    let formula = get_lcd_blend_formula(BlendMode::SrcOver);
    if formula.has_secondary_output() && !dual_source_blending {
        PorterDuffXPDecision {
            choice: PorterDuffXPChoice::ShaderPD,
            formula,
        }
    } else {
        PorterDuffXPDecision {
            choice: PorterDuffXPChoice::PorterDuff,
            formula,
        }
    }
}

/// Exact port of `analysis_properties` in `GrPorterDuffXferProcessor.cpp`.
pub fn porter_duff_analysis_properties(
    mode: BlendMode,
    color_is_opaque: bool,
    color_is_constant: bool,
    coverage: AnalysisCoverage,
    dual_source_blending: bool,
    dst_read_in_shader: bool,
    clamp_type: ClampType,
) -> u32 {
    let mut props = ANALYSIS_NONE;
    let has_coverage = coverage != AnalysisCoverage::None;
    let is_lcd = coverage == AnalysisCoverage::LCD;

    let formula = if is_lcd {
        get_lcd_blend_formula(mode)
    } else {
        get_blend_formula(color_is_opaque, has_coverage, mode)
    };

    if formula.can_tweak_alpha_for_coverage() && !is_lcd {
        props |= ANALYSIS_COMPATIBLE_WITH_COVERAGE_AS_ALPHA;
    }

    if is_lcd {
        if mode == BlendMode::SrcOver
            && color_is_constant
            && !dual_source_blending
            && !dst_read_in_shader
        {
            props |= ANALYSIS_IGNORES_INPUT_COLOR;
        } else if mode != BlendMode::SrcOver
            || (formula.has_secondary_output() && !dual_source_blending)
        {
            props |= ANALYSIS_READS_DST_IN_SHADER;
        }
    } else if !dual_source_blending && formula.has_secondary_output() {
        props |= ANALYSIS_READS_DST_IN_SHADER;
    }

    if clamp_type != ClampType::Auto && mode == BlendMode::Plus {
        props |= ANALYSIS_READS_DST_IN_SHADER;
    }

    if !formula.modifies_dst() || !formula.uses_input_color() {
        props |= ANALYSIS_IGNORES_INPUT_COLOR;
    }
    if formula.unaffected_by_dst()
        || (formula.unaffected_by_dst_if_opaque() && color_is_opaque && !has_coverage)
    {
        props |= ANALYSIS_UNAFFECTED_BY_DST_VALUE;
    }
    props
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coverage_set_op_and_disable_color() {
        assert_eq!(
            coverage_set_op_blend_coeffs(RegionOp::Union),
            (BlendCoeff::One, BlendCoeff::ISC)
        );
        assert_eq!(
            coverage_set_op_blend_coeffs(RegionOp::Xor),
            (BlendCoeff::IDC, BlendCoeff::ISC)
        );
        assert_eq!(
            emit_coverage_set_op_code(true, "outP", "inCov"),
            "outP = 1.0 - inCov;"
        );
        assert_eq!(emit_disable_color_code(false, "outP"), "");
        assert_eq!(emit_disable_color_code(true, "outP"), "outP = half4(0);");
    }

    #[test]
    fn custom_xfermode_rules() {
        assert!(!custom_xfermode_is_supported(BlendMode::SrcOver as i32));
        assert!(custom_xfermode_is_supported(BlendMode::Overlay as i32));
        assert!(custom_xfermode_is_supported(BlendMode::Luminosity as i32));
        assert_eq!(
            custom_xfermode_hw_blend_equation(BlendMode::Multiply as i32),
            BlendEquation::Multiply
        );
        assert_eq!(
            custom_xfermode_hw_blend_equation(BlendMode::Hue as i32),
            BlendEquation::HSLHue
        );
        assert_eq!(
            custom_xfermode_analysis_properties(
                BlendEquationSupport::Advanced,
                AnalysisCoverage::SingleChannel,
                false
            ),
            ANALYSIS_COMPATIBLE_WITH_COVERAGE_AS_ALPHA
                | ANALYSIS_REQUIRES_NON_OVERLAPPING_DRAWS
                | ANALYSIS_USES_NON_COHERENT_HW_BLENDING
        );
        assert_eq!(
            custom_xfermode_analysis_properties(
                BlendEquationSupport::AdvancedCoherent,
                AnalysisCoverage::LCD,
                false
            ),
            ANALYSIS_COMPATIBLE_WITH_COVERAGE_AS_ALPHA | ANALYSIS_READS_DST_IN_SHADER
        );
    }

    #[test]
    fn porter_duff_selection_and_analysis() {
        // SrcOver LCD with constant color and no dual-source/dst-read -> PDLCD
        let d = porter_duff_select_xp(
            BlendMode::SrcOver,
            false,
            true,
            AnalysisCoverage::LCD,
            false,
            false,
            false,
            ClampType::Auto,
        );
        assert_eq!(d.choice, PorterDuffXPChoice::PDLCD);

        // Plus on unclamped float config -> ShaderPD
        let d2 = porter_duff_select_xp(
            BlendMode::Plus,
            true,
            false,
            AnalysisCoverage::None,
            true,
            true,
            false,
            ClampType::None,
        );
        assert_eq!(d2.choice, PorterDuffXPChoice::ShaderPD);

        // Opaque SrcOver with no coverage collapses to Src when enabled
        let d3 = porter_duff_select_src_over_xp(true, false, AnalysisCoverage::None, true, true, true);
        assert_eq!(d3.choice, PorterDuffXPChoice::PorterDuff);
        assert_eq!(d3.formula.dst_coeff, BlendCoeff::Zero);

        // Analysis properties for Dst: ignores input color
        let p = porter_duff_analysis_properties(
            BlendMode::Dst,
            false,
            false,
            AnalysisCoverage::None,
            false,
            false,
            ClampType::Auto,
        );
        assert_ne!(p & ANALYSIS_IGNORES_INPUT_COLOR, 0);

        // PDLCD unpremul math
        let (bc, a) = pdlcd_compute_params([0.25, 0.5, 0.0, 0.5]);
        assert_eq!(a, 0.5);
        assert_eq!(bc, [0.5, 1.0, 0.0, 1.0]);
    }
}
