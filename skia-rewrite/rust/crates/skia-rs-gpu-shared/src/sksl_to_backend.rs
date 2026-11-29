//! Safe Rust port of `src/gpu/SkSLToBackend.cpp` and `src/gpu/SkSLToBackend.h`.

use std::fmt::Write;

/// Decision flags for debug shader printing in `SkSLToBackend`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct BackendDebugPrintPlan {
    pub print_banner: bool,
    pub print_sksl: bool,
    pub print_post_compile_sksl: bool,
    pub print_backend_sl: bool,
}

impl BackendDebugPrintPlan {
    /// Computes which sections `SkSLToBackend` should print, matching compile-time
    /// `SK_PRINT_SKSL_SHADERS` / `SK_PRINT_NATIVE_SHADERS` flags and `backendLabel != nullptr`.
    pub const fn compute(
        compile_print_sksl: bool,
        compile_print_native: bool,
        has_backend_label: bool,
    ) -> Self {
        let print_sksl = compile_print_sksl;
        let print_post_compile_sksl = false;
        let print_backend_sl = compile_print_native && has_backend_label;
        let print_banner = print_sksl || print_post_compile_sksl || print_backend_sl;
        Self {
            print_banner,
            print_sksl,
            print_post_compile_sksl,
            print_backend_sl,
        }
    }
}

/// Formats a SPIR-V word stream as hex rows matching `SkShaderUtils::SpirvAsHexStream`.
pub fn spirv_as_hex_stream(spirv: &[u32]) -> String {
    let mut out = String::from(
        "Paste the following SPIR-V binary in https://www.khronos.org/spir/visualizer/\n\
         \x20     or pass to `spirv-dis` (optionally with `--comment --nested-indent`)\n",
    );
    const INDICES_PER_ROW: usize = 10;
    let mut row_offset = 0usize;
    for &word in spirv {
        if row_offset == INDICES_PER_ROW {
            out.push('\n');
            row_offset = 0;
        }
        let _ = write!(out, "0x{word:08X},");
        row_offset += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_print_plan_logic() {
        let off = BackendDebugPrintPlan::compute(false, false, true);
        assert!(!off.print_banner);
        let native_no_label = BackendDebugPrintPlan::compute(false, true, false);
        assert!(!native_no_label.print_banner);
        let native_with_label = BackendDebugPrintPlan::compute(false, true, true);
        assert!(native_with_label.print_banner && native_with_label.print_backend_sl);
    }

    #[test]
    fn spirv_hex_formatting() {
        let words = [0x0723_0203u32, 0x0001_0000];
        let hex = spirv_as_hex_stream(&words);
        assert!(hex.contains("0x07230203,0x00010000,"));
    }
}
