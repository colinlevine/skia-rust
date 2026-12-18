//! SkSL optional codegen & validator helpers.
//!
//! Replaces logic from:
//! - `src/sksl/SkSLModuleDataFile.cpp`
//! - `src/sksl/codegen/SkSLHLSLCodeGenerator.cpp`
//! - `src/sksl/codegen/SkSLSPIRVValidator.cpp`
//! - `src/sksl/codegen/SkSLSPIRVtoHLSL.cpp`
//! - `src/sksl/codegen/SkSLWGSLValidator.cpp`

use std::path::{Path, PathBuf};

/// Resolves the path to an SkSL module file located alongside the executable.
pub fn resolve_module_path(exe_path: &str, filename: &str) -> PathBuf {
    let exe_dir = Path::new(exe_path).parent().unwrap_or_else(|| Path::new(""));
    if exe_dir.as_os_str().is_empty() {
        PathBuf::from(filename)
    } else {
        exe_dir.join(filename)
    }
}

/// Reads an SkSL module file next to `exe_path`.
/// Returns `Ok(contents)` or `Err(resolved_path_string)` on failure.
pub fn read_module_file(exe_path: &str, filename: &str) -> Result<String, String> {
    let path = resolve_module_path(exe_path, filename);
    std::fs::read_to_string(&path).map_err(|_| path.to_string_lossy().into_owned())
}

/// SPIRV-Cross HLSL compiler options matching `SkSLSPIRVtoHLSL.cpp`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HlslCompilerOptions {
    pub force_zero_initialized_variables: bool,
    pub shader_model: u32,
    pub point_coord_compat: bool,
    pub point_size_compat: bool,
}

impl Default for HlslCompilerOptions {
    fn default() -> Self {
        Self {
            force_zero_initialized_variables: true,
            shader_model: 51,
            point_coord_compat: true,
            point_size_compat: true,
        }
    }
}

/// SPIR-V magic number (`SpvMagicNumber`).
pub const SPIRV_MAGIC: u32 = 0x0723_0203;

/// Basic structural sanity check for a SPIR-V binary word stream.
pub fn is_valid_spirv_header(words: &[u32]) -> bool {
    words.len() >= 5 && words[0] == SPIRV_MAGIC && words[4] == 0
}

/// Formats a single SPIR-V validator message line, matching `SkSLSPIRVValidator.cpp`.
pub fn format_spirv_validation_line(message: &str) -> String {
    let mut out = String::with_capacity("SPIR-V validation error: ".len() + message.len() + 1);
    out.push_str("SPIR-V validation error: ");
    out.push_str(message);
    out.push('\n');
    out
}

/// Combines accumulated SPIR-V validation errors with optional disassembly text.
pub fn combine_spirv_error_and_disassembly(errors: &str, disassembly: Option<&str>) -> String {
    match disassembly {
        Some(dis) if !dis.is_empty() => {
            let mut out = String::with_capacity(errors.len() + dis.len());
            out.push_str(errors);
            out.push_str(dis);
            out
        }
        _ => errors.to_string(),
    }
}

/// WGSL extension identifiers enabled for Tint validation in `SkSLWGSLValidator.cpp`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum WgslAllowedExtension {
    ChromiumExperimentalPixelLocal = 0,
    ChromiumExperimentalFramebufferFetch = 1,
    DualSourceBlending = 2,
    F16 = 3,
    Subgroups = 4,
}

/// WGSL language feature identifiers enabled for Tint validation in `SkSLWGSLValidator.cpp`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum WgslAllowedFeature {
    UnrestrictedPointerParameters = 0,
    SubgroupId = 1,
    SubgroupUniformity = 2,
}

/// Static list of always-enabled WGSL extensions.
pub const WGSL_DEFAULT_EXTENSIONS: &[WgslAllowedExtension] = &[
    WgslAllowedExtension::ChromiumExperimentalPixelLocal,
    WgslAllowedExtension::ChromiumExperimentalFramebufferFetch,
    WgslAllowedExtension::DualSourceBlending,
    WgslAllowedExtension::F16,
    WgslAllowedExtension::Subgroups,
];

/// Returns the enabled WGSL language features for the given shader cap flag.
pub fn wgsl_allowed_features(subgroup_maximal_reconvergence: bool) -> Vec<WgslAllowedFeature> {
    let mut features = vec![
        WgslAllowedFeature::UnrestrictedPointerParameters,
        WgslAllowedFeature::SubgroupId,
    ];
    if !subgroup_maximal_reconvergence {
        features.push(WgslAllowedFeature::SubgroupUniformity);
    }
    features
}

/// Formats a WGSL validation failure message matching `SkSLWGSLValidator.cpp`.
pub fn format_wgsl_error(diag_plain: &str, wgsl: &str, verbose: bool) -> String {
    if verbose {
        let mut out = String::with_capacity(diag_plain.len() + 1 + wgsl.len());
        out.push_str(diag_plain);
        out.push('\n');
        out.push_str(wgsl);
        out
    } else {
        let mut out = String::with_capacity("Tint compilation failed.\n\n".len() + wgsl.len());
        out.push_str("Tint compilation failed.\n\n");
        out.push_str(wgsl);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn module_path_resolution() {
        let p = resolve_module_path("/usr/local/bin/skslc", "sksl_gpu.sksl");
        assert_eq!(p, PathBuf::from("/usr/local/bin/sksl_gpu.sksl"));
        let p2 = resolve_module_path("skslc", "sksl_shared.sksl");
        assert_eq!(p2, PathBuf::from("sksl_shared.sksl"));
    }

    #[test]
    fn hlsl_options_match_upstream() {
        let opts = HlslCompilerOptions::default();
        assert!(opts.force_zero_initialized_variables);
        assert_eq!(opts.shader_model, 51);
        assert!(opts.point_coord_compat);
        assert!(opts.point_size_compat);
    }

    #[test]
    fn spirv_header_and_error_formatting() {
        assert!(is_valid_spirv_header(&[SPIRV_MAGIC, 0x0001_0000, 0, 10, 0]));
        assert!(!is_valid_spirv_header(&[0x1234_5678, 0, 0, 0, 0]));
        assert!(!is_valid_spirv_header(&[SPIRV_MAGIC, 0, 0]));
        let line = format_spirv_validation_line("bad opcode");
        assert_eq!(line, "SPIR-V validation error: bad opcode\n");
        let combined = combine_spirv_error_and_disassembly(&line, Some("; SPIR-V\n"));
        assert_eq!(combined, "SPIR-V validation error: bad opcode\n; SPIR-V\n");
    }

    #[test]
    fn wgsl_features_and_diagnostics() {
        assert_eq!(WGSL_DEFAULT_EXTENSIONS.len(), 5);
        assert_eq!(wgsl_allowed_features(false).len(), 3);
        assert_eq!(wgsl_allowed_features(true).len(), 2);
        assert_eq!(
            format_wgsl_error("err: line 1", "fn main() {}", false),
            "Tint compilation failed.\n\nfn main() {}"
        );
        assert_eq!(
            format_wgsl_error("err: line 1", "fn main() {}", true),
            "err: line 1\nfn main() {}"
        );
    }
}
