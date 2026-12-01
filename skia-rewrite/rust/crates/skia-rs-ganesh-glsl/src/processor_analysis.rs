//! Safe Rust port of:
//! - `src/gpu/ganesh/GrProcessorAnalysis.cpp`
//! - `src/gpu/ganesh/GrProcessorSet.cpp`
//! - `src/gpu/ganesh/GrPaint.cpp`

use crate::types::PMColor4f;
use crate::xfer_processor::xp_analysis_props;

/// Exact mirror of `enum class GrProcessorAnalysisCoverage`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum ProcessorAnalysisCoverage {
    None = 0,
    SingleChannel = 1,
    LCD = 2,
}

impl ProcessorAnalysisCoverage {
    #[inline]
    pub const fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::None),
            1 => Some(Self::SingleChannel),
            2 => Some(Self::LCD),
            _ => None,
        }
    }
}

/// Exact mirror of `GrProcessorAnalysisColor`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ProcessorAnalysisColor {
    pub flags: u32,
    pub color: PMColor4f,
}

impl ProcessorAnalysisColor {
    pub const COLOR_IS_KNOWN_FLAG: u32 = 0x1;
    pub const IS_OPAQUE_FLAG: u32 = 0x2;

    #[inline]
    pub const fn unknown(opaque: bool) -> Self {
        Self {
            flags: if opaque { Self::IS_OPAQUE_FLAG } else { 0 },
            color: PMColor4f::TRANSPARENT,
        }
    }

    #[inline]
    pub fn constant(color: PMColor4f) -> Self {
        let flags = if color.is_opaque() {
            Self::COLOR_IS_KNOWN_FLAG | Self::IS_OPAQUE_FLAG
        } else {
            Self::COLOR_IS_KNOWN_FLAG
        };
        Self { flags, color }
    }

    #[inline]
    pub const fn is_opaque(&self) -> bool {
        (self.flags & Self::IS_OPAQUE_FLAG) != 0
    }

    #[inline]
    pub const fn is_constant(&self) -> Option<PMColor4f> {
        if (self.flags & Self::COLOR_IS_KNOWN_FLAG) != 0 {
            Some(self.color)
        } else {
            None
        }
    }
}

/// State of `GrColorFragmentProcessorAnalysis`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ColorFPAnalysisState {
    pub is_opaque: bool,
    pub compatible_with_coverage_as_alpha: bool,
    pub uses_local_coords: bool,
    pub will_read_dst_color: bool,
    pub output_color_known: bool,
    pub processors_to_eliminate: i32,
    pub last_known_output_color: PMColor4f,
}

impl ColorFPAnalysisState {
    /// Initializes analysis state from `input` color (exact match to constructor preamble).
    pub fn new(input: ProcessorAnalysisColor) -> Self {
        let (output_color_known, last_known_output_color) = match input.is_constant() {
            Some(c) => (true, c),
            None => (false, PMColor4f::TRANSPARENT),
        };
        Self {
            is_opaque: input.is_opaque(),
            compatible_with_coverage_as_alpha: true,
            uses_local_coords: false,
            will_read_dst_color: false,
            output_color_known,
            processors_to_eliminate: 0,
            last_known_output_color,
        }
    }

    /// Processes a single FP step where constant output was computed for the known input color.
    pub fn step_constant_output(&mut self, new_output: PMColor4f) {
        self.last_known_output_color = new_output;
        self.processors_to_eliminate += 1;
        self.is_opaque = new_output.is_opaque();
        // Reset these flags since earlier fragment processors are eliminated.
        self.compatible_with_coverage_as_alpha = true;
        self.uses_local_coords = false;
        self.will_read_dst_color = false;
    }

    /// Processes a single FP step where constant output could not be folded.
    pub fn step_non_constant(
        &mut self,
        preserves_opaque_input: bool,
        compatible_with_coverage_as_alpha: bool,
        uses_sample_coords: bool,
        will_read_dst_color: bool,
    ) {
        self.output_color_known = false;
        if self.is_opaque && !preserves_opaque_input {
            self.is_opaque = false;
        }
        if self.compatible_with_coverage_as_alpha && !compatible_with_coverage_as_alpha {
            self.compatible_with_coverage_as_alpha = false;
        }
        if uses_sample_coords {
            self.uses_local_coords = true;
        }
        if will_read_dst_color {
            self.will_read_dst_color = true;
        }
    }

    /// Exact port of `GrColorFragmentProcessorAnalysis::requiresDstTexture(const GrCaps&)`.
    #[inline]
    pub const fn requires_dst_texture(&self, dst_read_in_shader_support: bool) -> bool {
        self.will_read_dst_color && !dst_read_in_shader_support
    }
}

/// Exact mirror of `GrProcessorSet::Analysis::InputColorType`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum AnalysisInputColorType {
    Original = 0,
    Overridden = 1,
    Ignored = 2,
}

/// Inputs to the `GrProcessorSet::finalize()` decision logic (after FP/XP queries).
#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct ProcessorSetFinalizeInputs {
    pub coverage_input: i32,
    pub has_color_fp: bool,
    pub has_coverage_fp: bool,
    pub coverage_fp_compat_with_caa: bool,
    pub coverage_fp_uses_coords: bool,
    pub has_clip_fp: bool,
    pub clip_fp_compat_with_caa: bool,
    pub clip_fp_uses_coords: bool,
    pub color_fps_to_eliminate: i32,
    pub color_analysis_requires_dst_tex: bool,
    pub color_analysis_compat_with_caa: bool,
    pub color_analysis_uses_local_coords: bool,
    pub xp_analysis_props: u32,
}

/// Output of `finalize_processor_set_analysis`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ProcessorSetFinalizeResult {
    pub uses_local_coords: bool,
    pub compatible_with_coverage_as_alpha: bool,
    pub requires_dst_texture: bool,
    pub requires_non_overlapping_draws: bool,
    pub has_color_fragment_processor: bool,
    pub is_initialized: bool,
    pub uses_non_coherent_hw_blending: bool,
    pub unaffected_by_dst_value: bool,
    pub input_color_type: u32,
    pub eliminate_color_fp: bool,
    pub output_coverage: i32,
}

/// Exact port of `GrProcessorSet::finalize` output-coverage derivation.
#[inline]
pub fn compute_output_coverage(
    coverage_input: ProcessorAnalysisCoverage,
    has_coverage_fp: bool,
    has_clip_fp: bool,
) -> ProcessorAnalysisCoverage {
    if coverage_input == ProcessorAnalysisCoverage::LCD {
        ProcessorAnalysisCoverage::LCD
    } else if has_coverage_fp
        || has_clip_fp
        || coverage_input == ProcessorAnalysisCoverage::SingleChannel
    {
        ProcessorAnalysisCoverage::SingleChannel
    } else {
        ProcessorAnalysisCoverage::None
    }
}

/// Exact port of `GrProcessorSet::finalize` analysis & FP elimination logic.
pub fn finalize_processor_set_analysis(
    inp: &ProcessorSetFinalizeInputs,
) -> ProcessorSetFinalizeResult {
    let cov_in = ProcessorAnalysisCoverage::from_i32(inp.coverage_input)
        .unwrap_or(ProcessorAnalysisCoverage::None);
    let mut compat = cov_in != ProcessorAnalysisCoverage::LCD;
    let mut cov_uses_coords = false;

    if inp.has_coverage_fp {
        if !inp.coverage_fp_compat_with_caa {
            compat = false;
        }
        cov_uses_coords |= inp.coverage_fp_uses_coords;
    }
    if inp.has_clip_fp {
        compat &= inp.clip_fp_compat_with_caa;
        cov_uses_coords |= inp.clip_fp_uses_coords;
    }

    let mut color_fps_to_eliminate = inp.color_fps_to_eliminate;
    let mut input_color_type = if color_fps_to_eliminate != 0 {
        AnalysisInputColorType::Overridden as u32
    } else {
        AnalysisInputColorType::Original as u32
    };

    let output_coverage = compute_output_coverage(cov_in, inp.has_coverage_fp, inp.has_clip_fp);

    let props = inp.xp_analysis_props;
    let requires_dst_texture = ((props & xp_analysis_props::REQUIRES_DST_TEXTURE) != 0)
        || inp.color_analysis_requires_dst_tex;
    compat &= (props & xp_analysis_props::COMPATIBLE_WITH_COVERAGE_AS_ALPHA) != 0;
    let requires_non_overlapping_draws =
        ((props & xp_analysis_props::REQUIRES_NON_OVERLAPPING_DRAWS) != 0) || requires_dst_texture;
    let uses_non_coherent_hw_blending =
        (props & xp_analysis_props::USES_NON_COHERENT_HW_BLENDING) != 0;
    let unaffected_by_dst_value = (props & xp_analysis_props::UNAFFECTED_BY_DST_VALUE) != 0;

    let uses_local_coords;
    if (props & xp_analysis_props::IGNORES_INPUT_COLOR) != 0 {
        color_fps_to_eliminate = if inp.has_color_fp { 1 } else { 0 };
        input_color_type = AnalysisInputColorType::Ignored as u32;
        uses_local_coords = cov_uses_coords;
    } else {
        compat &= inp.color_analysis_compat_with_caa;
        uses_local_coords = cov_uses_coords || inp.color_analysis_uses_local_coords;
    }

    let eliminate_color_fp = color_fps_to_eliminate != 0;
    let has_color_fp_after = inp.has_color_fp && !eliminate_color_fp;

    ProcessorSetFinalizeResult {
        uses_local_coords,
        compatible_with_coverage_as_alpha: compat,
        requires_dst_texture,
        requires_non_overlapping_draws,
        has_color_fragment_processor: has_color_fp_after,
        is_initialized: true,
        uses_non_coherent_hw_blending,
        unaffected_by_dst_value,
        input_color_type,
        eliminate_color_fp,
        output_coverage: output_coverage as i32,
    }
}

/// Exact port of `GrProcessorSet::dumpProcessors()`.
pub fn format_processor_set_dump(
    color_fp_dump: Option<&str>,
    coverage_fp_dump: Option<&str>,
    is_finalized: bool,
    xp_name: Option<&str>,
) -> String {
    let mut result = String::new();
    match color_fp_dump {
        Some(s) => {
            result.push_str("Color Fragment Processor:\n");
            result.push_str(s);
        }
        None => result.push_str("No color fragment processor.\n"),
    }
    match coverage_fp_dump {
        Some(s) => {
            result.push_str("Coverage Fragment Processor:\n");
            result.push_str(s);
        }
        None => result.push_str("No coverage fragment processors.\n"),
    }
    if is_finalized {
        result.push_str("Xfer Processor: ");
        match xp_name {
            Some(name) => {
                result.push_str(name);
                result.push('\n');
            }
            None => result.push_str("SrcOver\n"),
        }
    } else {
        result.push_str("XP Factory dumping not implemented.\n");
    }
    result
}

/// Exact port of `GrPaint::isConstantBlendedColor(SkPMColor4f*)`.
pub fn paint_is_constant_blended_color(
    is_clear_xp: bool,
    is_src_xp: bool,
    is_null_xp: bool,
    has_color_fp: bool,
    paint_color: PMColor4f,
) -> Option<PMColor4f> {
    if is_clear_xp {
        return Some(PMColor4f::TRANSPARENT);
    }
    if has_color_fp {
        return None;
    }
    if is_src_xp || (is_null_xp && paint_color.is_opaque()) {
        return Some(paint_color);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_fp_analysis_eliminates_constant_prefix() {
        let mut st = ColorFPAnalysisState::new(ProcessorAnalysisColor::constant(PMColor4f::new(
            0.5, 0.5, 0.5, 1.0,
        )));
        assert!(st.is_opaque);
        assert!(st.output_color_known);

        // First FP produces constant translucent color
        st.step_constant_output(PMColor4f::new(0.25, 0.25, 0.25, 0.5));
        assert_eq!(st.processors_to_eliminate, 1);
        assert!(!st.is_opaque);
        assert!(st.compatible_with_coverage_as_alpha);

        // Second FP is non-constant, reads dst color and uses coords
        st.step_non_constant(true, false, true, true);
        assert!(!st.output_color_known);
        assert!(!st.compatible_with_coverage_as_alpha);
        assert!(st.uses_local_coords);
        assert!(st.will_read_dst_color);
        assert!(st.requires_dst_texture(false));
        assert!(!st.requires_dst_texture(true));
    }

    #[test]
    fn processor_set_finalize_ignores_color_when_xp_ignores_input() {
        let res = finalize_processor_set_analysis(&ProcessorSetFinalizeInputs {
            coverage_input: ProcessorAnalysisCoverage::None as i32,
            has_color_fp: true,
            has_coverage_fp: false,
            coverage_fp_compat_with_caa: true,
            coverage_fp_uses_coords: false,
            has_clip_fp: false,
            clip_fp_compat_with_caa: true,
            clip_fp_uses_coords: false,
            color_fps_to_eliminate: 0,
            color_analysis_requires_dst_tex: false,
            color_analysis_compat_with_caa: false,
            color_analysis_uses_local_coords: true,
            xp_analysis_props: xp_analysis_props::IGNORES_INPUT_COLOR
                | xp_analysis_props::COMPATIBLE_WITH_COVERAGE_AS_ALPHA,
        });
        assert!(res.eliminate_color_fp);
        assert!(!res.has_color_fragment_processor);
        assert!(!res.uses_local_coords);
        assert!(res.compatible_with_coverage_as_alpha);
        assert_eq!(res.input_color_type, AnalysisInputColorType::Ignored as u32);
    }

    #[test]
    fn paint_constant_blended_color_cases() {
        let opaque = PMColor4f::new(1.0, 0.0, 0.0, 1.0);
        let trans = PMColor4f::new(0.5, 0.0, 0.0, 0.5);

        assert_eq!(
            paint_is_constant_blended_color(true, false, false, true, trans),
            Some(PMColor4f::TRANSPARENT)
        );
        assert_eq!(
            paint_is_constant_blended_color(false, true, false, true, opaque),
            None
        );
        assert_eq!(
            paint_is_constant_blended_color(false, true, false, false, trans),
            Some(trans)
        );
        assert_eq!(
            paint_is_constant_blended_color(false, false, true, false, opaque),
            Some(opaque)
        );
        assert_eq!(
            paint_is_constant_blended_color(false, false, true, false, trans),
            None
        );
    }
}
