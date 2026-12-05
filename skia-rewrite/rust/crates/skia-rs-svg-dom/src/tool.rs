//! Argument & dimension validation logic for `modules/svg/utils/SvgTool.cpp`.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum SvgToolValidation {
    Ok = 0,
    MissingInputOrOutput = 1,
    InvalidDimensions = 2,
}

/// Validates CLI flags for `SvgTool` matching `modules/svg/utils/SvgTool.cpp`.
pub fn validate_svg_tool_args(
    has_input: bool,
    has_output: bool,
    width: i32,
    height: i32,
) -> SvgToolValidation {
    if !has_input || !has_output {
        return SvgToolValidation::MissingInputOrOutput;
    }
    if width <= 0 || height <= 0 {
        return SvgToolValidation::InvalidDimensions;
    }
    SvgToolValidation::Ok
}
