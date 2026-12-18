/*
 * Thin C++ bridge delegating SkSL standalone module reading, HLSL option setup,
 * and SPIR-V / WGSL validation diagnostics to safe Rust (`skia-rs-opt-backends`).
 *
 * Replaces:
 * - src/sksl/SkSLModuleDataFile.cpp
 * - src/sksl/codegen/SkSLHLSLCodeGenerator.cpp
 * - src/sksl/codegen/SkSLSPIRVValidator.cpp
 * - src/sksl/codegen/SkSLSPIRVtoHLSL.cpp
 * - src/sksl/codegen/SkSLWGSLValidator.cpp
 */

#include "src/rust_bridge/gen/skia_rs_opt_backends.h"

#include "include/private/SkDebug.h"
#include "src/core/SkTraceEvent.h"
#include "src/sksl/SkSLContext.h"  // IWYU pragma: keep
#include "src/sksl/SkSLErrorReporter.h"
#include "src/sksl/SkSLModule.h"
#include "src/sksl/SkSLOutputStream.h"
#include "src/sksl/SkSLPosition.h"
#include "src/sksl/SkSLUtil.h"
#include "src/sksl/codegen/SkSLHLSLCodeGenerator.h"
#include "src/sksl/codegen/SkSLSPIRVCodeGenerator.h"
#include "src/sksl/codegen/SkSLSPIRVValidator.h"
#include "src/sksl/codegen/SkSLSPIRVtoHLSL.h"
#include "src/sksl/codegen/SkSLWGSLValidator.h"
#include "src/sksl/ir/SkSLProgram.h"

#if defined(SKSL_STANDALONE)
#include "src/utils/SkGetExecutablePath.h"
#endif

#if __has_include(<spirv_hlsl.hpp>)
#define SKIA_RS_OPT_HAS_SPIRV_CROSS 1
#include <spirv_hlsl.hpp>
#else
#define SKIA_RS_OPT_HAS_SPIRV_CROSS 0
#endif

#if __has_include("spirv-tools/libspirv.hpp")
#define SKIA_RS_OPT_HAS_SPVTOOLS 1
#include "spirv-tools/libspirv.hpp"
#else
#define SKIA_RS_OPT_HAS_SPVTOOLS 0
#endif

#if __has_include("tint/tint.h")
#define SKIA_RS_OPT_HAS_TINT 1
#include "src/tint/lang/wgsl/enums.h"
#include "src/tint/lang/wgsl/reader/options.h"
#include "tint/tint.h"
#else
#define SKIA_RS_OPT_HAS_TINT 0
#endif

#include <cstdint>
#include <string>
#include <vector>

namespace SkSL {

namespace {

std::string take_rust_string(OptBackendsBytes buf) {
    std::string out;
    if (buf.ptr && buf.len > 0) {
        out.assign(reinterpret_cast<const char*>(buf.ptr), buf.len);
    }
    skia_rs_opt_free_bytes(buf);
    return out;
}

}  // namespace

// ============================================================================
// 1. SkSLModuleDataFile (standalone skslc / sksl-minify only)
// ============================================================================
#if defined(SKSL_STANDALONE)
std::string GetModuleData(ModuleType /*name*/, const char* filename) {
    std::string exePath = SkGetExecutablePath();
    OptBackendsBytes contents{};
    OptBackendsBytes errPath{};
    if (!skia_rs_opt_sksl_read_module_file(exePath.c_str(), filename, &contents, &errPath)) {
        std::string pathStr = take_rust_string(errPath);
        skia_rs_opt_free_bytes(contents);
        SK_ABORT("Error reading %s", pathStr.c_str());
    }
    skia_rs_opt_free_bytes(errPath);
    return take_rust_string(contents);
}
#endif

// ============================================================================
// 2. SkSLHLSLCodeGenerator & SkSLSPIRVtoHLSL
// ============================================================================
#if SKIA_RS_OPT_HAS_SPIRV_CROSS
void SPIRVtoHLSL(SkSpan<const uint32_t> spirv, std::string* hlsl) {
    spirv_cross::CompilerHLSL hlslCompiler(spirv.data(), spirv.size());
    OptBackendsHlslOptions opts = skia_rs_opt_sksl_hlsl_options();

    spirv_cross::CompilerGLSL::Options optionsGLSL;
    optionsGLSL.force_zero_initialized_variables = opts.force_zero_initialized_variables;

    spirv_cross::CompilerHLSL::Options optionsHLSL;
    optionsHLSL.shader_model = opts.shader_model;
    optionsHLSL.point_coord_compat = opts.point_coord_compat;
    optionsHLSL.point_size_compat = opts.point_size_compat;

    hlslCompiler.set_common_options(optionsGLSL);
    hlslCompiler.set_hlsl_options(optionsHLSL);
    hlsl->assign(hlslCompiler.compile());
}

bool ToHLSL(Program& program,
            const ShaderCaps* caps,
            OutputStream& out,
            ValidateSPIRVProc validateSPIRV) {
    TRACE_EVENT0("skia.shaders", "SkSL::ToHLSL");
    std::string hlsl;
    if (!ToHLSL(program, caps, &hlsl, validateSPIRV)) {
        return false;
    }
    out.writeString(hlsl);
    return true;
}

bool ToHLSL(Program& program,
            const ShaderCaps* caps,
            std::string* out,
            ValidateSPIRVProc validateSPIRV) {
    std::vector<uint32_t> spirv;
    if (!ToSPIRV(program, caps, &spirv, validateSPIRV)) {
        return false;
    }
    SPIRVtoHLSL(spirv, out);
    return true;
}
#endif

// ============================================================================
// 3. SkSLSPIRVValidator
// ============================================================================
#if SKIA_RS_OPT_HAS_SPVTOOLS
static bool validate_spirv(ErrorReporter& reporter,
                           SkSpan<const uint32_t> program,
                           bool disassemble) {
    spvtools::SpirvTools tools(SPV_ENV_VULKAN_1_1);
    std::string errors;
    auto msgFn = [&errors](spv_message_level_t, const char*, const spv_position_t&, const char* m) {
        errors += take_rust_string(skia_rs_opt_sksl_format_spirv_line(m));
    };
    tools.SetMessageConsumer(msgFn);

    if (tools.Validate(program.data(), program.size())) {
        return true;
    }
    if (disassemble) {
        std::string disassembly;
        uint32_t options = spvtools::SpirvTools::kDefaultDisassembleOption;
        options |= SPV_BINARY_TO_TEXT_OPTION_COMMENT |
                   SPV_BINARY_TO_TEXT_OPTION_INDENT |
                   SPV_BINARY_TO_TEXT_OPTION_NESTED_INDENT;
        const char* disPtr = nullptr;
        if (tools.Disassemble(program.data(), program.size(), &disassembly, options)) {
            disPtr = disassembly.c_str();
        }
        std::string full =
                take_rust_string(skia_rs_opt_sksl_combine_spirv_error(errors.c_str(), disPtr));
        reporter.error(Position(), full);
    } else {
        SkDEBUGFAILF("%s", errors.c_str());
    }
    return false;
}

bool ValidateSPIRV(ErrorReporter& reporter, SkSpan<const uint32_t> program) {
    return validate_spirv(reporter, program, false);
}

bool ValidateSPIRVAndDissassemble(ErrorReporter& reporter, SkSpan<const uint32_t> program) {
    return validate_spirv(reporter, program, true);
}
#endif

// ============================================================================
// 4. SkSLWGSLValidator
// ============================================================================
#if SKIA_RS_OPT_HAS_TINT
static bool validate_wgsl(ErrorReporter& reporter,
                          const ShaderCaps& caps,
                          std::string_view wgsl,
                          bool appendError,
                          std::string* warnings) {
    tint::wgsl::reader::Options options;
    int32_t exts[8];
    size_t extCount = skia_rs_opt_sksl_wgsl_extensions(exts, std::size(exts));
    for (size_t i = 0; i < extCount && i < std::size(exts); ++i) {
        switch (exts[i]) {
            case 0:
                options.allowed_features.extensions.insert(
                        tint::wgsl::Extension::kChromiumExperimentalPixelLocal);
                break;
            case 1:
                options.allowed_features.extensions.insert(
                        tint::wgsl::Extension::kChromiumExperimentalFramebufferFetch);
                break;
            case 2:
                options.allowed_features.extensions.insert(
                        tint::wgsl::Extension::kDualSourceBlending);
                break;
            case 3:
                options.allowed_features.extensions.insert(tint::wgsl::Extension::kF16);
                break;
            case 4:
                options.allowed_features.extensions.insert(tint::wgsl::Extension::kSubgroups);
                break;
            default:
                break;
        }
    }

    int32_t feats[8];
    size_t featCount = skia_rs_opt_sksl_wgsl_features(
            caps.fSubgroupMaximalReconvergence, feats, std::size(feats));
    for (size_t i = 0; i < featCount && i < std::size(feats); ++i) {
        switch (feats[i]) {
            case 0:
                options.allowed_features.features.insert(
                        tint::wgsl::LanguageFeature::kUnrestrictedPointerParameters);
                break;
            case 1:
                options.allowed_features.features.insert(
                        tint::wgsl::LanguageFeature::kSubgroupId);
                break;
            case 2:
                options.allowed_features.features.insert(
                        tint::wgsl::LanguageFeature::kSubgroupUniformity);
                break;
            default:
                break;
        }
    }

    tint::Source::File srcFile("", wgsl);
    tint::Program program(tint::wgsl::reader::Parse(&srcFile, options));

    if (program.Diagnostics().ContainsErrors()) {
        std::string diagPlain;
        if (appendError) {
            tint::diag::Formatter diagFormatter;
            diagPlain = diagFormatter.Format(program.Diagnostics()).Plain();
        }
        std::string msg = take_rust_string(skia_rs_opt_sksl_format_wgsl_error(
                diagPlain.c_str(),
                reinterpret_cast<const uint8_t*>(wgsl.data()),
                wgsl.size(),
                appendError));
        if (appendError) {
            SkDEBUGFAILF("%s", msg.c_str());
        } else {
            reporter.error(Position(), msg);
        }
        return false;
    }

    if (!program.Diagnostics().empty()) {
        tint::diag::Formatter diagFormatter;
        *warnings = diagFormatter.Format(program.Diagnostics()).Plain();
    }
    return true;
}

bool ValidateWGSL(ErrorReporter& reporter,
                  const ShaderCaps& caps,
                  std::string_view wgsl,
                  std::string* warnings) {
    return validate_wgsl(reporter, caps, wgsl, false, warnings);
}

bool ValidateWGSLVerbose(ErrorReporter& reporter,
                         const ShaderCaps& caps,
                         std::string_view wgsl,
                         std::string* warnings) {
    return validate_wgsl(reporter, caps, wgsl, true, warnings);
}
#endif

}  // namespace SkSL
