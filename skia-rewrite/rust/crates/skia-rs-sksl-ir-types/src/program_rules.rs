//! SkSL `Program`, `ProgramInterface`, and `Program::getFunction` / `Program::description` rules
//! (`SkSLProgram.cpp`).

/// Bitflag constants matching `SkSL::ProgramInterface::RTFlip`.
pub struct RTFlip;

impl RTFlip {
    pub const NONE: u8 = 0b0000_0000;
    pub const FRAG_COORD: u8 = 0b0000_0001;
    pub const CLOCKWISE: u8 = 0b0000_0010;
    pub const DERIVATIVE: u8 = 0b0000_0100;
}

/// Mirror of `SkSL::ProgramInterface`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ProgramInterface {
    pub rt_flip_uniform: u8,
    pub use_last_frag_color: bool,
    pub output_secondary_color: bool,
    pub use_subgroups: bool,
}

/// Formats `Program::description()` byte-for-byte.
pub fn format_program_description(version_desc: &str, element_descs: &[&str]) -> String {
    let total_len = version_desc.len() + element_descs.iter().map(|s| s.len()).sum::<usize>();
    let mut result = String::with_capacity(total_len);
    result.push_str(version_desc);
    for elem in element_descs {
        result.push_str(elem);
    }
    result
}

/// Validates whether a looked-up symbol satisfies `Program::getFunction`.
pub const fn is_valid_program_function(
    symbol_found: bool,
    is_function_decl: bool,
    has_definition: bool,
) -> bool {
    symbol_found && is_function_decl && has_definition
}
