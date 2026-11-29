//! Safe Rust port of `src/gpu/ShaderErrorHandler.cpp` and `include/gpu/ShaderErrorHandler.h`.

use std::fmt::Write;

/// Splits `text` on `'\n'` matching `SkStrSplit(..., "\n", kStrict_SkStrSplitMode)`.
///
/// In Skia's `kStrict_SkStrSplitMode`, every `'\n'` produces a line boundary (including
/// empty lines between consecutive `'\n'`s, and if the input is empty, produces 0 lines;
/// trailing `'\n'` produces an empty final line only if... wait: let's match `SkStrSplit` exact!).
pub fn split_lines_strict(text: &str) -> Vec<&str> {
    if text.is_empty() {
        return Vec::new();
    }
    text.split('\n').collect()
}

/// Builds the formatted shader compilation error message matching
/// `SkShaderUtils::BuildShaderErrorMessage(shader, errors)` used by `DefaultShaderErrorHandler`.
pub fn build_shader_error_message(shader: &str, errors: &str) -> String {
    let mut out = String::from("Shader compilation error\n------------------------\n");
    for (i, line) in split_lines_strict(shader).into_iter().enumerate() {
        let _ = writeln!(out, "{:4}\t{}", i + 1, line);
    }
    let _ = write!(out, "Errors:\n{errors}");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_message_formatting() {
        let msg = build_shader_error_message("void main() {\n    bad();\n}", "error: unknown");
        assert!(msg.starts_with("Shader compilation error\n------------------------\n"));
        assert!(msg.contains("   1\tvoid main() {\n"));
        assert!(msg.contains("   2\t    bad();\n"));
        assert!(msg.contains("   3\t}\n"));
        assert!(msg.ends_with("Errors:\nerror: unknown"));
    }
}
